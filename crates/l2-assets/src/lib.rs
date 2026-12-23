//! Content registry and deterministic runtime manifests for editor tools.
pub mod lighting;
use serde_json::{Value as V, json};
use std::collections::HashMap;
#[cfg(windows)]
mod storage;
#[cfg(windows)]
pub use storage::*;
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn text(v: &V) -> R<&str> {
    v.as_str().ok_or("missing string".into())
}
fn array(v: &V) -> R<&Vec<V>> {
    v.as_array().ok_or("missing array".into())
}
fn number(v: &V) -> R<u64> {
    v.as_u64().ok_or("missing integer".into())
}

fn lower_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub fn manifest(assets: &[V], outputs: &HashMap<String, V>) -> R<Vec<u8>> {
    let mut lookup = HashMap::new();
    for a in assets {
        let id = text(&a["id"])?;
        text(&a["kind"])?;
        text(&a["path"])?;
        if !lower_hex(id, 16) || lookup.insert(id, a).is_some() {
            return Err("Неверный или повторяющийся AssetId".into());
        }
    }
    let mut entries = vec![];
    for a in assets {
        let id = text(&a["id"])?;
        let mut deps = std::collections::BTreeSet::new();
        for l in array(&a["links"])? {
            if let Some(value) = l.get("targetId") {
                let t = text(value)?;
                let target = lookup.get(t).ok_or_else(|| format!("Нет связи {id}"))?;
                if text(&target["path"])?.to_lowercase() != text(&l["path"])?.to_lowercase() {
                    return Err(format!("Нет связи {id}").into());
                }
                deps.insert(t);
            }
        }
        if json!(deps) != a["dependencies"] {
            return Err(format!("Различаются зависимости {id}").into());
        }
        let mut v = json!({"id":id,"kind":a["kind"],"dependencies":a["dependencies"]});
        if let Some(file) = outputs.get(id) {
            let digest = text(&file["sha256"])?;
            let (dir, name) = text(&file["file"])?
                .split_once('/')
                .ok_or("invalid output")?;
            let (stem, ext) = name.split_once('.').ok_or("missing extension")?;
            if !lower_hex(digest, 64)
                || stem != digest
                || dir.is_empty()
                || !dir.bytes().all(|c| c.is_ascii_lowercase())
                || ext.is_empty()
                || !ext
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                || !(1..=9007199254740991).contains(&number(&file["bytes"])?)
            {
                return Err("invalid build entry".into());
            }
            for key in ["file", "sha256", "bytes"] {
                v[key] = file[key].clone();
            }
        }
        entries.push(v);
    }
    Ok(serde_json::to_vec(&json!({"schema":1,"assets":entries}))?)
}

/// Read a projected asset graph from the editor bridge, without working payloads.
pub fn read_manifest(input: impl std::io::Read) -> R<Vec<u8>> {
    use std::io::Read;
    const LIMIT: u64 = 256 * 1024 * 1024;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("manifest input limit".into());
    }
    let (assets, outputs): (Vec<V>, HashMap<String, V>) = serde_json::from_slice(&bytes)?;
    manifest(&assets, &outputs)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> V {
        json!({"id":"0123456789abcdef","path":"Pkg.Obj","kind":"mesh","links":[],"dependencies":[]})
    }
    #[test]
    fn canonical_bytes() {
        let a = sample();
        assert_eq!(
            manifest(&[a], &HashMap::new()).unwrap(),
            br#"{"schema":1,"assets":[{"id":"0123456789abcdef","kind":"mesh","dependencies":[]}]}"#
        );
    }
    #[test]
    fn rejects_invalid_graph() {
        let mut a = sample();
        let outputs = HashMap::new();
        assert!(manifest(&[a.clone(), a.clone()], &outputs).is_err());
        a["links"] = json!([{"targetId":"0123456789abcdef","path":"pkg.obj"}]);
        assert!(manifest(&[a.clone()], &outputs).is_err());
        a["dependencies"] = json!(["0123456789abcdef"]);
        assert!(manifest(&[a.clone()], &outputs).is_ok());
        a["links"][0]["path"] = json!("other");
        assert!(manifest(&[a], &outputs).is_err());
    }
    #[test]
    fn output_must_match_digest() {
        let digest = "a".repeat(64);
        let mut out = HashMap::from([(
            "0123456789abcdef".to_string(),
            json!({"sha256":digest,"file":format!("meshes/{digest}.l2m"),"bytes":42}),
        )]);
        assert!(manifest(&[sample()], &out).is_ok());
        out.get_mut("0123456789abcdef").unwrap()["file"] = json!(format!("../{digest}.l2m"));
        assert!(manifest(&[sample()], &out).is_err());
    }
    #[cfg(windows)]
    #[test]
    fn stale_or_failed_publication_preserves_pointer() -> R<()> {
        use std::fs;
        let root = std::env::temp_dir().join(format!(
            "l2-registry-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let run = |initial, fail| {
            publish(
                &root,
                &root,
                vec![sample()],
                json!({"staticMesh":{}}),
                &HashMap::new(),
                initial,
                || if fail { Err("payload".into()) } else { Ok(()) },
            )
        };
        let first = run(None, false)?;
        let old = pointer(&root)?;
        assert!(run(None, false).is_err());
        assert!(run(old.clone(), true).is_err());
        assert_eq!(first, run(old.clone(), false)?);
        assert_eq!(pointer(&root)?, old);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
