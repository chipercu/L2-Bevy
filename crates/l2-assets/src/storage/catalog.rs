//! Consistent read views for the editor. Recovery reads must not require
//! a generated manifest, which may be missing or damaged.
use super::*;
use std::collections::HashSet;

pub fn read_catalog(root: &Path, mode: &str, revision: &str) -> R<Vec<u8>> {
    let index = history(pointer(root)?.as_deref())?;
    if index.is_null() || !array(&index["versions"])?.iter().any(|v| v == revision) {
        return Err("Нет такой версии".into());
    }
    let raw = verified_bytes(root, "content/.registry/versions", revision)?;
    let mut state: V = serde_json::from_slice(&raw)?;
    let build = text(&state["build"])?;
    if state["schema"] != 1 || !lower_hex(build, 64) {
        return Err("invalid snapshot".into());
    }
    let assets = array(&state["assets"])?;
    collections::owners(assets, &state["imports"])?;
    if mode == "snapshot" {
        manifest(assets, &HashMap::new())?;
        return Ok(raw);
    }
    let exists = root
        .join(format!("assets/registry/{build}.json"))
        .try_exists()?;
    let mut files = HashMap::new();
    let mut runtime = V::Null;
    if exists {
        runtime = verified(root, "assets/registry", build)?;
        for v in array(&runtime["assets"])? {
            if !v["file"].is_null() {
                files.insert(text(&v["id"])?.to_owned(), v.clone());
            }
        }
    } else if mode == "inputs" {
        return Err("Пересоберите модели".into());
    }
    let expected = manifest(assets, &files)?;
    if exists && hash(&expected)? != build {
        return Err("Generated manifest differs from Content".into());
    }
    match mode {
        "inputs" => {
            let snapshot: &serde_json::value::RawValue = serde_json::from_slice(&raw)?;
            Ok(serde_json::to_vec(&(snapshot, &runtime["assets"]))?)
        }
        "plan" => plan(root, assets, &files),
        "catalog" => {
            let mut report = state["imports"]["staticMesh"].take();
            if report.is_null() {
                report = json!({})
            }
            let fields = report.as_object_mut().ok_or("invalid mesh report")?;
            let order = fields.remove("models").unwrap_or_else(|| json!([]));
            let issues = fields.remove("issues").unwrap_or(json!(0));
            fields.remove("ids");
            let assets = state["assets"].as_array_mut().ok_or("missing assets")?;
            let mut models = Vec::new();
            let mut seen = HashSet::new();
            let mut lookup = HashMap::new();
            for asset in assets.iter_mut() {
                if asset["kind"] == "mesh" {
                    lookup.insert(text(&asset["id"])?.to_owned(), asset);
                }
            }
            for key in array(&order)? {
                let id = text(key)?;
                let mesh = lookup.get_mut(id).ok_or("missing mesh")?;
                if !seen.insert(id) || mesh["working"]["assetId"] != id {
                    return Err("Неверная привязка GLB".into());
                }
                let mut model = mesh["working"].take();
                if exists {
                    let file = files.get(id).ok_or("Нет сборки модели")?;
                    model["game"] = json!({"digest":file["sha256"],"bytes":file["bytes"]});
                }
                models.push(model);
            }
            Ok(serde_json::to_vec(&(
                assets,
                models,
                files.into_values().collect::<Vec<_>>(),
                report,
                issues,
            ))?)
        }
        _ => Err("invalid catalog mode".into()),
    }
}

fn plan(root: &Path, assets: &[V], files: &HashMap<String, V>) -> R<Vec<u8>> {
    let mut checked = HashMap::new();
    let mut intact = |path: std::path::PathBuf, digest: &str| {
        *checked.entry(path.clone()).or_insert_with(|| {
            safe(&path).is_ok()
                && fs::read(path)
                    .ok()
                    .and_then(|bytes| hash(&bytes).ok())
                    .as_deref()
                    == Some(digest)
        })
    };
    let mut entries = vec![];
    for a in assets {
        let id = text(&a["id"])?;
        let file = files.get(id).unwrap_or(&V::Null);
        let mut entry = json!({"file":a["file"],"ref":a["ref"],"classPath":a["classPath"],"hash":a["packageHash"]});
        if let Some(p) = a["surface"].get("palette") {
            entry["palette"] = p.clone()
        }
        let key = if a["qualified"] == true {
            format!("@{id}")
        } else {
            text(&a["path"])?.to_lowercase()
        };
        match text(&a["kind"])? {
            "texture" => {
                entry["state"] = json!(if a["surface"].is_null() {
                    "registered"
                } else {
                    "repair"
                });
                entries.push(json!([key, entry, a["surface"], file["sha256"]]));
            }
            "mesh" | "material" => {
                let working = if a["kind"] == "mesh" {
                    let d = a["working"]["digest"].as_str().unwrap_or("");
                    lower_hex(d, 64)
                        && intact(root.join(format!("content/.registry/meshes/{d}.glb")), d)
                } else {
                    !a["surface"].is_null()
                };
                let valid = working
                    && !file.is_null()
                    && intact(
                        root.join("assets").join(text(&file["file"])?),
                        text(&file["sha256"])?,
                    );
                entry["state"] = json!(if valid {
                    "verified"
                } else if !a["surface"].is_null() || !a["working"].is_null() {
                    "repair"
                } else {
                    "registered"
                });
                entries.push(json!([key, entry]));
            }
            _ => (),
        }
    }
    Ok(serde_json::to_vec(&entries)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_distinguishes_registered_and_missing_payloads() -> R<()> {
        let assets = vec![
            json!({"id":"a","path":"A.B","kind":"mesh"}),
            json!({"id":"b","qualified":true,"path":"A.B","kind":"mesh","working":{"digest":"bad"}}),
            json!({"id":"c","path":"A.C","kind":"material","surface":{}}),
        ];
        let rows: V = serde_json::from_slice(&plan(Path::new("."), &assets, &HashMap::new())?)?;
        assert_eq!(rows[0][0], "a.b");
        assert_eq!(rows[0][1]["state"], "registered");
        assert_eq!(rows[1][0], "@b");
        assert_eq!(rows[1][1]["state"], "repair");
        assert_eq!(rows[2][1]["state"], "repair");
        Ok(())
    }
}
