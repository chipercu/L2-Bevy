//! Decide which working files can stay or move while holding the tree lock.
use super::*;
use serde_json::json;

pub(super) fn prepare(root: &Path, q: &mut V, old: &V, previous: &HashMap<&str, &V>) -> R<bool> {
    let candidates = q["candidates"].take();
    let mut input = candidates.as_array().ok_or("missing candidates")?.iter();
    let mut remove = Vec::new();
    let mut changes = Vec::new();
    let mut ids = HashSet::new();
    let clips = q["animationsOnly"] == true;
    let doc = &mut q["tree"];
    for row in doc["rows"].as_array_mut().ok_or("missing rows")? {
        let id = text(&row["id"])?.to_owned();
        if !ids.insert(id.clone()) {
            return Err("duplicate AssetId".into());
        }
        let before = previous.get(id.as_str()).copied().unwrap_or(&V::Null);
        if clips && row["ext"] != ".anim.json" {
            if before != row {
                return Err("unexpected non-animation change".into());
            }
            continue;
        }
        let c = input.next().ok_or("missing Content candidate")?;
        let dest = location(root, row)?;
        let data = c["data"].as_str();
        let same = !before.is_null() && c["same"] == true;
        row["sha"] = if let Some(data) = data {
            json!(hash(data.as_bytes())?)
        } else if !before.is_null()
            && row["digest"] == before["digest"]
            && row["ext"] == before["ext"]
            && (row["ext"] != ".ktx2"
                || ["format", "width", "height", "levels"]
                    .iter()
                    .all(|&k| row[k] == before[k]))
        {
            before["sha"].clone()
        } else {
            V::Null
        };
        if same
            && row["name"] == before["name"]
            && row["dir"] == before["dir"]
            && row["sha"] == before["sha"]
            && dest.is_file()
        {
            continue;
        }
        if !same && dest.try_exists()? {
            return Err(format!(
                "В папке уже есть файл {}{}",
                text(&row["name"])?,
                text(&row["ext"])?
            )
            .into());
        }
        if !before.is_null() && location(root, before)?.try_exists()? {
            remove.push(json!(id));
            if !same && row["sha"] == before["sha"] {
                changes.push(json!({"id":id,"move":remove.len()-1}));
                continue;
            }
        }
        if data.is_none() {
            let name = text(&c["source"])?;
            let digest = text(&row["digest"])?;
            let mesh = row["ext"] == ".glb";
            let expected = if row["ext"] == ".ktx2" {
                let suffix = if row["format"] == "G16" { "-g16" } else { "" };
                format!(
                    "{digest}-{}x{}-{}{suffix}.ktx2",
                    row["width"], row["height"], row["levels"]
                )
            } else {
                format!("{digest}{}", text(&row["ext"])?)
            };
            if !component(name) || name != expected {
                return Err("invalid Content source".into());
            }
            let folder = if mesh { "meshes" } else { "textures" };
            let src = root.join("content/.registry").join(folder).join(name);
            let sha = hash(&read(&src, 256 << 20)?)?;
            if mesh {
                if sha != digest {
                    return Err("GLB digest mismatch".into());
                }
            } else {
                row["sha"] = V::Null;
                preview(root, row, false, false)?;
            }
            row["sha"] = json!(sha);
        }
        changes.push(json!({"id":id,"data":data,"source":c["source"]}));
    }
    if input.next().is_some() {
        return Err("extra Content candidate".into());
    }
    for row in old["rows"].as_array().ok_or("missing rows")? {
        if !ids.contains(text(&row["id"])?) && location(root, row)?.try_exists()? {
            remove.push(row["id"].clone())
        }
    }
    if changes.is_empty()
        && remove.is_empty()
        && ["current", "materials", "layout"]
            .iter()
            .all(|&k| old[k] == doc[k])
        && q["pending"].is_null()
        && q["force"] != true
    {
        return Ok(false);
    }
    q["changes"] = V::Array(changes);
    q["remove"] = V::Array(remove);
    Ok(true)
}
