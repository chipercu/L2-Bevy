//! Ownership is independent of links. A collection may reference any asset,
//! but only the owner can replace its record and generated file.
use super::*;
use serde_json::value::RawValue;
use std::collections::{BTreeSet, HashSet};
use std::io::Read;

pub(super) fn owners<'a>(assets: &'a [V], imports: &'a V) -> R<HashMap<&'a str, &'a str>> {
    let groups = imports.as_object().ok_or("invalid imports")?;
    let mut owners = HashMap::new();
    for (name, info) in groups {
        if !info.is_object() {
            return Err("invalid collection".into());
        }
        if groups.len() == 1 && info.get("ids").is_none() {
            for a in assets {
                if owners.insert(text(&a["id"])?, name.as_str()).is_some() {
                    return Err("Повтор AssetId".into());
                }
            }
        } else {
            for id in array(&info["ids"])? {
                if owners.insert(text(id)?, name.as_str()).is_some() {
                    return Err("Повтор владельца AssetId".into());
                }
            }
        }
    }
    if owners.len() != assets.len()
        || assets
            .iter()
            .any(|a| !a["id"].as_str().is_some_and(|id| owners.contains_key(id)))
    {
        return Err("Не определён владелец AssetId".into());
    }
    Ok(owners)
}

pub fn retained_ids(assets: &[V], imports: &mut V, name: &str) -> R<HashSet<String>> {
    let retained = owners(assets, imports)?
        .into_iter()
        .filter(|(_, owner)| *owner != name)
        .map(|(id, _)| id.to_owned())
        .collect();
    for (group, info) in imports.as_object_mut().ok_or("imports")? {
        if group != name && info.get("ids").is_none() {
            info["ids"] = V::Array(assets.iter().map(|a| a["id"].clone()).collect())
        }
    }
    Ok(retained)
}

// Append registry-owned fields without reformatting numbers from the editor.
fn report(raw: &RawValue, ids: Option<&V>) -> R<String> {
    let mut s = raw.get().to_owned();
    if let Some(ids) = ids {
        let empty = s.trim_end_matches('}').trim() == "{";
        if s.pop() != Some('}') {
            return Err("invalid report".into());
        }
        if !empty {
            s.push(',')
        }
        s.push_str(r#""ids":"#);
        s.push_str(&serde_json::to_string(ids)?);
        s.push('}');
    }
    Ok(s)
}

type Request<'a> = (
    Option<String>,
    String,
    HashMap<String, V>,
    Vec<&'a RawValue>,
    &'a RawValue,
);

pub fn publish_collection(root: &Path, stage: &Path, input: impl Read) -> R<String> {
    const LIMIT: u64 = 512 * 1024 * 1024;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("collection input limit".into());
    }
    let (expected, name, mut outputs, records, info): Request = serde_json::from_slice(&bytes)?;
    if !(1..=64).contains(&name.len())
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name.bytes().all(|c| c.is_ascii_alphanumeric())
    {
        return Err("invalid collection name".into());
    }
    let incoming_report: V = serde_json::from_str(info.get())?;
    if !incoming_report.is_object() || incoming_report.get("ids").is_some() {
        return Err("Список ID назначает реестр".into());
    }
    let registry = Registry::new(root, stage, pointer(root)?)?;
    if registry.index["current"] != json!(expected) {
        return Err("Версия изменилась. Обновите библиотеку.".into());
    }
    let mut incoming = BTreeSet::new();
    let mut rows = Vec::with_capacity(records.len());
    for raw in records {
        let a: V = serde_json::from_str(raw.get())?;
        if !incoming.insert(text(&a["id"])?.to_string()) {
            return Err("Повтор AssetId".into());
        }
        rows.push((a, raw));
    }
    if outputs.keys().any(|id| !incoming.contains(id)) {
        return Err("Чужой файл AssetId".into());
    }
    let mut reports = vec![];
    let old_bytes;
    if let Some(current) = expected {
        old_bytes = verified_bytes(root, "content/.registry/versions", &current)?;
        let old: HashMap<String, &RawValue> = serde_json::from_slice(&old_bytes)?;
        let field = |k: &str| old.get(k).map(|v| v.get()).ok_or("invalid snapshot");
        if field("schema")? != "1" {
            return Err("invalid schema".into());
        }
        let build: String = serde_json::from_str(field("build")?)?;
        if !lower_hex(&build, 64) {
            return Err("invalid build".into());
        }
        let mut imports: V = serde_json::from_str(field("imports")?)?;
        let raw_reports: HashMap<String, &RawValue> = serde_json::from_str(field("imports")?)?;
        let old_assets: Vec<V> = serde_json::from_str(field("assets")?)?;
        manifest(&old_assets, &HashMap::new())?;
        let retained = retained_ids(&old_assets, &mut imports, &name)?;
        for (group, data) in imports.as_object().ok_or("imports")? {
            let raw = raw_reports[group];
            let added = if serde_json::from_str::<V>(raw.get())?.get("ids").is_none() {
                data.get("ids")
            } else {
                None
            };
            reports.push((group.clone(), report(raw, added)?));
        }
        if !retained.is_empty() {
            let raws: Vec<&RawValue> = serde_json::from_str(field("assets")?)?;
            for (asset, raw) in old_assets.into_iter().zip(raws) {
                let id = text(&asset["id"])?;
                if retained.contains(id) {
                    if incoming.contains(id) {
                        return Err(format!("Конфликт владельцев AssetId {id}").into());
                    }
                    rows.push((asset, raw));
                }
            }
            let built = verified(root, "assets/registry", &build)?;
            for file in array(&built["assets"])? {
                let id = text(&file["id"])?;
                if retained.contains(id) && !file["file"].is_null() {
                    outputs.insert(id.to_string(), file.clone());
                }
            }
        }
    }

    let multi = reports.iter().any(|(group, _)| *group != name);
    let ids = multi.then(|| json!(incoming));
    let replacement = report(info, ids.as_ref())?;
    if let Some((_, entry)) = reports.iter_mut().find(|(group, _)| *group == name) {
        *entry = replacement
    } else {
        reports.push((name, replacement))
    }
    if multi {
        rows.sort_unstable_by(|a, b| a.0["id"].as_str().cmp(&b.0["id"].as_str()))
    }
    let (assets, raws): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    let manifest = manifest(&assets, &outputs)?;
    drop(assets);
    let build = hash(&manifest)?;
    let mut doc = br#"{"schema":1,"assets":"#.to_vec();
    serde_json::to_writer(&mut doc, &raws)?;
    doc.extend_from_slice(br#","imports":{"#);
    for (i, (key, value)) in reports.iter().enumerate() {
        if i != 0 {
            doc.push(b',')
        }
        serde_json::to_writer(&mut doc, key)?;
        doc.push(b':');
        doc.extend_from_slice(value.as_bytes());
    }
    doc.extend_from_slice(format!(r#"}},"build":"{build}"}}"#).as_bytes());
    registry.commit(manifest, build, doc, true, || Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_owners() {
        let records = vec![json!({"id":"a"}), json!({"id":"b"})];
        for bad in [
            json!({"one":{"ids":["a"]},"two":{"ids":["a","b"]}}),
            json!({"one":{"ids":["a","x"]}}),
            json!({"one":{},"two":{"ids":["b"]}}),
            json!({"one":{"ids":["a"]}}),
        ] {
            assert!(owners(&records, &bad).is_err())
        }
        let mut imports = json!({"one":{}});
        assert_eq!(
            retained_ids(&records, &mut imports, "two").unwrap().len(),
            2
        );
        assert_eq!(imports["one"]["ids"], json!(["a", "b"]));
    }
    #[test]
    fn preserve_numeric_spelling() {
        let v: &RawValue = serde_json::from_str(r#"{"scale":0.000001}"#).unwrap();
        assert_eq!(
            report(v, Some(&json!([]))).unwrap(),
            r#"{"scale":0.000001,"ids":[]}"#
        );
    }
}
