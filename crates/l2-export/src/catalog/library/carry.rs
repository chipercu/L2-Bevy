//! Reuse a mesh only when the complete set of referenced surfaces still matches.
use super::*;
fn select(previous: &V, assets: &V) -> R<V> {
    let mut current = HashMap::new();
    for a in array(assets)? {
        if current.insert(text(&a["id"])?, a).is_some() {
            return Err("Повтор AssetId".into());
        }
    }
    let mut matching = HashMap::new();
    for old in array(previous)? {
        let id = text(&old["id"])?;
        if !old["surface"].is_null()
            && let Some(next) = current.get(id)
            && next["packageHash"] == old["packageHash"]
            && next["ref"] == old["ref"]
            && serde_json::to_vec(&next["links"])? == serde_json::to_vec(&old["links"])?
        {
            matching.insert(id, &old["surface"]);
        }
    }
    let mut keep = json!({});
    'mesh: for mesh in array(assets)? {
        if mesh["kind"] != "mesh" {
            continue;
        }
        let id = text(&mesh["id"])?;
        let Some(surface) = matching.get(id) else {
            continue;
        };
        let mut ids = vec![id];
        for slot in array(&surface["slots"])? {
            let link = &mesh["links"][slot.as_u64().ok_or("invalid slot")? as usize];
            if link["status"] == "null" && link["ref"] == 0 && link["targetId"].is_null() {
                continue;
            }
            let Some(target) = link["targetId"].as_str() else {
                continue 'mesh;
            };
            let Some(entry) = matching.get(target) else {
                continue 'mesh;
            };
            ids.push(target);
            if entry["type"] != "texture" {
                let Some(key) = entry["texture"].as_str() else {
                    continue 'mesh;
                };
                if !matching.get(key).is_some_and(|a| a["type"] == "texture") {
                    continue 'mesh;
                }
                ids.push(key);
            }
        }
        for key in ids {
            if keep[key].is_null() {
                keep[key] = matching[key].clone()
            }
        }
    }
    Ok(keep)
}
pub fn carry(root: &Path, revision: &str, input: impl Read) -> R<Vec<u8>> {
    let mut raw = Vec::new();
    input.take((256 << 20) + 1).read_to_end(&mut raw)?;
    if raw.len() > 256 << 20 {
        return Err("surface plan size".into());
    }
    let assets: V = serde_json::from_slice(&raw)?;
    drop(raw);
    let old: V = serde_json::from_slice(&read_catalog(root, "snapshot", revision)?)?;
    let mut keep = select(&old["assets"], &assets)?;
    for a in array(&assets)? {
        let id = text(&a["id"])?;
        let Some(entry) = keep.get_mut(id) else {
            continue;
        };
        if a["checkAlpha"] == true
            && entry["type"] == "texture"
            && entry["format"] != "G16"
            && entry["hasAlpha"] != true
            && inspect_texture(root, entry)?.1
        {
            entry["hasAlpha"] = json!(true);
        }
    }
    Ok(serde_json::to_vec(&keep)?)
}
#[test]
fn changed_leaf_invalidates_whole_model() {
    let old = json!([{"kind":"mesh","id":"m","surface":{"slots":[0]},"links":[{"targetId":"s"}]},
 {"id":"s","surface":{"texture":"t"}},{"id":"t","ref":3,"surface":{"type":"texture"}}]);
    let mut next = old.clone();
    assert_eq!(select(&old, &next).unwrap().as_object().unwrap().len(), 3);
    next[2]["ref"] = json!(4);
    assert_eq!(select(&old, &next).unwrap(), json!({}));
}
