use super::*;
use std::{fs, io::Write, path::Path};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
pub fn hash(data: &[u8]) -> R<String> {
    let mut out = [0u8; 32];
    // SAFETY: both buffers stay alive and their exact sizes are passed to CNG.
    let n = data.len().try_into()?;
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            n,
            out.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return Err("SHA-256 failed".into());
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}
pub fn safe(p: &Path) -> R<()> {
    for a in p.ancestors().filter(|a| !a.as_os_str().is_empty()) {
        match fs::symlink_metadata(a) {
            Ok(m) if m.is_symlink() => return Err("symlink in export path".into()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => (),
        }
    }
    Ok(())
}
mod catalog;
mod collections;
pub use catalog::read_catalog;
pub use collections::{publish_collection, retained_ids};

pub fn verified(root: &Path, folder: &str, digest: &str) -> R<V> {
    Ok(serde_json::from_slice(&verified_bytes(
        root, folder, digest,
    )?)?)
}
fn verified_bytes(root: &Path, folder: &str, digest: &str) -> R<Vec<u8>> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid revision".into());
    }
    let path = root.join(folder).join(format!("{digest}.json"));
    safe(&path)?;
    let data = fs::read(path)?;
    if hash(&data)? != digest {
        return Err("Не совпадает SHA-256 реестра".into());
    }
    Ok(data)
}
pub fn store(stage: &Path, dest: &Path, data: &[u8], mutable: bool) -> R<()> {
    safe(dest)?;
    if dest.try_exists()? {
        if fs::read(dest)? == data {
            return Ok(());
        }
        if !mutable {
            return Err(format!("conflicting file {}", dest.display()).into());
        }
    }
    fs::create_dir_all(dest.parent().ok_or("missing folder")?)?;
    let temp = stage.join("write.tmp");
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    out.write_all(data)?;
    drop(out);
    fs::rename(temp, dest)?;
    Ok(())
}
pub fn pointer(root: &Path) -> R<Option<Vec<u8>>> {
    if root.join("content/registry.json").try_exists()? {
        return Err("Migrate legacy Content first".into());
    }
    let file = root.join("content/.registry/registry.json");
    safe(&file)?;
    if file.try_exists()? {
        Ok(Some(fs::read(file)?))
    } else {
        Ok(None)
    }
}

pub fn history(initial: Option<&[u8]>) -> R<V> {
    let index = match initial {
        Some(b) => {
            let value: V = serde_json::from_slice(b)?;
            if value.is_null() {
                return Err("invalid registry".into());
            }
            value
        }
        None => V::Null,
    };
    if !index.is_null()
        && (index["schema"] != 1
            || !array(&index["versions"])?.contains(&index["current"])
            || !array(&index["versions"])?
                .iter()
                .all(|v| v.as_str().is_some_and(|s| lower_hex(s, 64))))
    {
        return Err("invalid registry".into());
    }

    Ok(index)
}

struct Registry<'a> {
    root: &'a Path,
    stage: &'a Path,
    initial: Option<Vec<u8>>,
    index: V,
}

impl<'a> Registry<'a> {
    fn new(root: &'a Path, stage: &'a Path, initial: Option<Vec<u8>>) -> R<Self> {
        let index = history(initial.as_deref())?;
        Ok(Self {
            root,
            stage,
            initial,
            index,
        })
    }
    fn commit(
        self,
        manifest: Vec<u8>,
        build: String,
        doc: Vec<u8>,
        repair: bool,
        publish_files: impl FnOnce() -> R<()>,
    ) -> R<String> {
        let Self {
            root,
            stage,
            initial,
            index,
        } = self;
        let current = hash(&doc)?;
        if pointer(root)? != initial {
            return Err("Registry changed during export".into());
        }
        publish_files()?;
        store(
            stage,
            &root.join(format!("assets/registry/{build}.json")),
            &manifest,
            repair,
        )?;
        store(
            stage,
            &root.join(format!("content/.registry/versions/{current}.json")),
            &doc,
            false,
        )?;
        let mut versions = vec![json!(current)];
        if !index.is_null() {
            versions.extend(
                array(&index["versions"])?
                    .iter()
                    .filter(|v| **v != current)
                    .cloned(),
            )
        }
        if pointer(root)? != initial {
            return Err("Registry changed during export".into());
        }
        if index["current"] != current {
            store(
                stage,
                &root.join("content/.registry/registry.json"),
                &serde_json::to_vec(&json!({"schema":1,"current":current,"versions":versions}))?,
                true,
            )?;
        }
        Ok(current)
    }
}
pub fn publish(
    root: &Path,
    stage: &Path,
    assets: Vec<V>,
    imports: V,
    outputs: &HashMap<String, V>,
    initial: Option<Vec<u8>>,
    publish_files: impl FnOnce() -> R<()>,
) -> R<String> {
    collections::owners(&assets, &imports)?;
    let manifest = manifest(&assets, outputs)?;
    let build = hash(&manifest)?;
    let doc =
        serde_json::to_vec(&json!({"schema":1,"assets":assets,"imports":imports,"build":build}))?;

    Registry::new(root, stage, initial)?.commit(manifest, build, doc, false, publish_files)
}

/// The first line carries the expected revision and generated files. Retain
/// the original compact JSON for editor numbers (e.g. 0.000001 vs 1e-6).
pub fn publish_editor(root: &Path, stage: &Path, input: impl std::io::Read) -> R<String> {
    use std::io::Read;
    const LIMIT: u64 = 512 * 1024 * 1024;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("snapshot input limit".into());
    }
    let (head, raw) = bytes.split_at(
        bytes
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("missing snapshot")?,
    );
    let (expected, outputs): (Option<String>, HashMap<String, V>) = serde_json::from_slice(head)?;
    let registry = Registry::new(root, stage, pointer(root)?)?;
    if registry.index["current"] != json!(expected) {
        return Err("Версия изменилась. Обновите библиотеку.".into());
    }
    let raw = &raw[1..];
    let state: V = serde_json::from_slice(raw)?;
    if state["schema"] != 1
        || !state["imports"].is_object()
        || state.as_object().is_none_or(|o| o.len() != 3)
        || !raw.ends_with(b"}")
    {
        return Err("invalid snapshot".into());
    }
    collections::owners(array(&state["assets"])?, &state["imports"])?;
    let manifest = manifest(array(&state["assets"])?, &outputs)?;
    drop(state);
    let build = hash(&manifest)?;
    let mut doc = raw[..raw.len() - 1].to_vec();
    doc.extend_from_slice(format!(r#","build":"{build}"}}"#).as_bytes());
    registry.commit(manifest, build, doc, true, || Ok(()))
}

/// Rebuild only derived data. Do not create a snapshot or move the pointer.
pub fn restore_manifest(
    root: &Path,
    stage: &Path,
    expected: &str,
    input: impl std::io::Read,
) -> R<String> {
    let data = read_manifest(input)?;
    let build = hash(&data)?;
    if build != expected {
        return Err(format!("Generated manifest differs from Content: {build}").into());
    }
    store(
        stage,
        &root.join(format!("assets/registry/{build}.json")),
        &data,
        true,
    )?;
    Ok(build)
}

pub fn rollback(root: &Path, stage: &Path, current: &str, previous: &[u8]) -> R<()> {
    let initial = pointer(root)?;
    let index = history(initial.as_deref())?;
    let old = history(Some(previous))?;
    let mut versions = vec![json!(current)];
    versions.extend(
        array(&old["versions"])?
            .iter()
            .filter(|v| **v != current)
            .cloned(),
    );
    if index["current"] != current
        || index["versions"] != V::Array(versions)
        || pointer(root)? != initial
    {
        return Err("Registry changed during export".into());
    }
    store(
        stage,
        &root.join("content/.registry/registry.json"),
        previous,
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_history_is_not_empty() {
        assert!(history(None).unwrap().is_null());
        assert!(history(Some(b"null")).is_err());
        assert!(history(Some(br#"{"schema":1,"versions":["x"],"current":"x"}"#)).is_err());
        let id = "a".repeat(64);
        let data = json!({"schema":1,"current":id,"versions":["b".repeat(64)]});
        assert!(history(Some(data.to_string().as_bytes())).is_err());
    }

    #[test]
    fn editor_snapshot_and_recovery() -> R<()> {
        let root = std::env::temp_dir().join(format!(
            "l2-editor-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let raw = r#"{"schema":1,"assets":[],"imports":{"example":{"scale":0.000001}}}"#;
        let request = format!("[null,{{}}]\n{raw}");
        let first = publish_editor(&root, &root, request.as_bytes())?;
        let original = pointer(&root)?.unwrap();
        let build = hash(br#"{"schema":1,"assets":[]}"#)?;
        let expected = format!(r#"{},"build":"{build}"}}"#, &raw[..raw.len() - 1]);
        assert_eq!(first, hash(expected.as_bytes())?);
        assert!(publish_editor(&root, &root, request.as_bytes()).is_err());
        let next = format!("[\"{first}\",{{}}]\n{}", raw.replace("0.000001", "1"));
        let second = publish_editor(&root, &root, next.as_bytes())?;
        assert!(rollback(&root, &root, &first, &original).is_err());
        rollback(&root, &root, &second, &original)?;
        let path = root.join(format!("assets/registry/{build}.json"));
        fs::write(&path, b"invalid")?;
        let graph = &b"[[],{}]"[..];
        assert!(restore_manifest(&root, &root, "wrong", graph).is_err());
        assert_eq!(fs::read(&path)?, b"invalid");
        assert_eq!(restore_manifest(&root, &root, &build, graph)?, build);
        assert_eq!(hash(&fs::read(path)?)?, build);
        assert_eq!(pointer(&root)?.unwrap(), original);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
