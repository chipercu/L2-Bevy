//! Project a verified registry revision into the editor's model catalog.
use super::*;
use l2_materials::editor::{attributes, catalog_bindings};

fn optional(path: &Path) -> R<V> {
    safe(path)?;
    if !path.try_exists()? {
        return Ok(V::Null);
    }
    Ok(serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(path)?,
    ))?)
}
pub(super) fn patch(root: &Path, revision: &str, assets: &mut V) -> R<V> {
    let dir = root.join("content/.registry/attributes");
    let doc = optional(&dir.join(format!("{revision}.json")))?;
    let flags = if array(assets)?.is_empty() {
        V::Null
    } else {
        optional(&dir.join(format!("{revision}.billboards.json")))?
    };
    if doc.is_null() && flags.is_null() {
        return Ok(V::Null);
    }
    let patches = attributes(assets, &doc, &flags, &json!(revision))?;
    for a in assets.as_array_mut().ok_or("assets")? {
        if let Some(p) = patches[text(&a["id"])?].as_object() {
            for (k, v) in p {
                if k == "ir" && a[k].is_object() {
                    for (field, value) in v.as_object().ok_or("invalid IR")? {
                        a[k][field] = value.clone()
                    }
                } else {
                    a[k] = v.clone()
                }
            }
        }
    }
    Ok(doc["meshes"].clone())
}
pub fn binding(mesh: &V, slot: &V, by_id: &HashMap<&str, &V>, files: &HashMap<&str, &V>) -> R<V> {
    let link = &mesh["links"][number(slot)?];
    if link["status"] == "null" && link["ref"] == 0 && link["targetId"].is_null() {
        return Ok(json!({"slot":slot,"empty":true}));
    }
    let id = text(&link["targetId"])?;
    let asset = by_id.get(id).ok_or("missing slot input")?;
    let shader = asset["kind"] == "material";
    let s = &asset["surface"];
    let texture = if shader { text(&s["texture"])? } else { id };
    let file = files
        .get(texture)
        .filter(|f| f["kind"] == "texture")
        .ok_or("Нет сборки текстуры")?;
    let mut row = json!({"slot":slot,"id":id,"texture":texture,"digest":file["sha256"],"shader":shader,"alpha":s["hasAlpha"]});
    if shader {
        for k in ["type", "mode", "outputBlending"] {
            if let Some(v) = s.get(k) {
                row[k] = v.clone()
            }
        }
        row["material"] = files.get(id).ok_or("missing material")?["sha256"].clone()
    } else if s["hasAlpha"] == true {
        row["ir"] = asset["ir"].clone()
    }
    Ok(row)
}
fn index(rows: &V) -> R<HashMap<&str, &V>> {
    array(rows)?
        .iter()
        .map(|a| Ok((text(&a["id"])?, a)))
        .collect()
}
pub fn editor_view(root: &Path, mode: &str, revision: &str) -> R<Vec<u8>> {
    let history = history(pointer(root)?.as_deref())?;
    if history.is_null() && revision == "current" {
        return Ok(br#"{"schema":1,"models":[]}"#.to_vec());
    }
    let rev = if revision == "current" {
        text(&history["current"])?
    } else {
        revision
    };
    let inputs = mode == "mesh-inputs";
    let mut data: V = serde_json::from_slice(&read_catalog(
        root,
        if inputs { "inputs" } else { "catalog" },
        rev,
    )?)?;
    if inputs {
        patch(root, rev, &mut data[0]["assets"])?;
        return Ok(serde_json::to_vec(&data)?);
    }
    let mut assets = data[0].take();
    let colors = patch(root, rev, &mut assets)?;
    let by_id = index(&assets)?;
    let mut models = data[1].take();
    let files = index(&data[2])?;
    for model in models.as_array_mut().ok_or("models")? {
        let id = text(&model["assetId"])?.to_owned();
        let mesh = by_id.get(id.as_str()).ok_or("unknown model")?;
        if !model["game"].is_object() {
            if mesh["billboard"] == true {
                model["billboard"] = json!(true)
            }
            continue;
        }
        let game = &mut model["game"];
        if mesh["billboard"] == true {
            game["billboard"] = json!(true)
        }
        if colors[&id].is_string() {
            game["colors"] = colors[&id].clone()
        }
        if mesh["surface"].is_object() {
            let rows = array(&mesh["surface"]["slots"])?
                .iter()
                .map(|slot| binding(mesh, slot, &by_id, &files))
                .collect::<R<Vec<_>>>()?;
            game["surfaces"] = catalog_bindings(&V::Array(rows))?;
        }
    }
    for a in assets.as_array_mut().unwrap() {
        let keep = mode == "editor-textures" && a["kind"] == "texture" && a["surface"].is_object();
        let fields = a.as_object_mut().ok_or("asset")?;
        fields.shift_remove("working");
        if !keep {
            fields.shift_remove("surface");
        }
    }
    let mut out = json!({"schema":1});
    out["models"] = models;
    if let Some(report) = data[3].as_object() {
        for (k, v) in report {
            out[k] = v.clone()
        }
    }
    out["registry"] = json!({"schema":1,"issues":data[4]});
    out["registry"]["assets"] = assets;
    out["revision"] = json!(rev);
    out["current"] = history["current"].clone();
    out["versions"] = history["versions"].clone();
    Ok(serde_json::to_vec(&out)?)
}
