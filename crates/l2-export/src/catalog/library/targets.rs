//! Resolve automatic assignments only for the exact edited source revision.
use super::*;
fn automatic(root: &Path, state: &V, bsp_only: bool) -> R<V> {
    let mut result = json!({});
    let mut edits = HashMap::new();
    for m in array(&state["materials"])? {
        if m["source"].is_object() {
            edits.insert(text(&m["id"])?, &m["source"]);
        }
    }
    if edits.is_empty() {
        return Ok(result);
    }
    let idx = history(pointer(root)?.as_deref())?;
    if idx.is_null() {
        return Ok(result);
    }
    let snapshot: V =
        serde_json::from_slice(&read_catalog(root, "snapshot", text(&idx["current"])?)?)?;
    let assets = array(&snapshot["assets"])?;
    let mut names = HashMap::new();
    let mut matched = HashSet::new();
    for a in assets {
        if a["kind"] != "material" && a["kind"] != "texture" {
            continue;
        }
        let id = text(&a["id"])?;
        names
            .entry(text(&a["path"])?.to_lowercase())
            .and_modify(|v| *v = None)
            .or_insert(Some(id));
        if a["kind"] == "material"
            && let Some(pin) = edits.get(id)
            && pin["id"] == id
            && pin["hash"] == a["packageHash"]
            && pin["ref"] == a["ref"]
            && pin["hash"].as_str().is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase())
            })
        {
            matched.insert(id);
        }
    }
    let path = root.join("content/Maps/17_22/BSP/base/surfaces.json");
    safe(&path)?;
    if path.try_exists()? {
        let bytes = fs::read_to_string(path)?;
        let doc: V = serde_json::from_str(&bytes)?;
        // The publisher hashes the compact catalog before wrapping it. Preserve
        // exact decimals, including ties that round differently across runtimes.
        let prefix = format!(r#"{{"schema":1,"checksum":{},"catalog":"#, doc["checksum"]);
        let compact = bytes
            .trim()
            .strip_prefix(&prefix)
            .and_then(|s| s.strip_suffix('}'));
        let exact = if let Some(raw) = compact {
            hash(raw.as_bytes())? == doc["checksum"]
                && serde_json::from_str::<V>(raw)? == doc["catalog"]
        } else {
            false
        };
        if doc["schema"] != 1
            || !exact
                && hash(crate::content::compact_json(&doc["catalog"])?.as_bytes())?
                    != doc["checksum"]
        {
            return Err("Повреждены поверхности BSP".into());
        }
        for (key, face) in doc["catalog"].as_object().ok_or("catalog")? {
            let name = text(&face["name"])?.to_lowercase();
            let Some(entry) = names.get(&name) else {
                continue;
            };
            let id = entry.ok_or_else(|| format!("Неоднозначное имя Content · {name}"))?;
            if matched.contains(id)
                && !matches!(face["material"].as_i64(), Some(-118 | -93 | -261 | -129))
                && !face["wall"].as_array().is_some_and(Vec::is_empty)
            {
                result[format!("b:{key}")] = json!(id)
            }
        }
    }
    if !bsp_only {
        for mesh in assets.iter().filter(|a| a["kind"] == "mesh") {
            for l in array(&mesh["links"])? {
                if let (Some(target), Some(slot)) = (l["targetId"].as_str(), l["slot"].as_u64())
                    && matched.contains(target)
                {
                    result[format!("m:{}:{slot}", text(&mesh["id"])?)] = json!(target)
                }
            }
        }
    }
    Ok(result)
}
pub fn targets(root: &Path, state: &V, keys: &V, bsp_only: bool) -> R<V> {
    let mut bindings = automatic(root, state, bsp_only)?;
    for (k, id) in state["bindings"].as_object().ok_or("bindings")? {
        if !bsp_only || k.starts_with("b:") {
            bindings[k] = id.clone()
        }
    }
    let input = json!({"materials":state["materials"],"bindings":bindings});
    Ok(l2_materials::editor::assignments(&input, keys)?)
}
