use super::*;
use l2_assets::{store, verified};

fn carry(root: &Path, index: &V, c: &mut Catalog, outputs: &mut HashMap<String, V>) -> R<V> {
    if index.is_null() {
        return Ok(json!({}));
    }
    let current = text(&index["current"])?;
    if index["schema"] != 1 || !array(&index["versions"])?.contains(&index["current"]) {
        return Err("invalid registry".into());
    }
    let mut prev = verified(root, "content/.registry/versions", current)?;
    let build = verified(root, "assets/registry", text(&prev["build"])?)?;
    let mut imports = prev["imports"].take();
    let mut retained = HashSet::new();
    for (name, info) in imports.as_object_mut().ok_or("imports")? {
        if name == "staticMesh" {
            continue;
        }
        if info["ids"].is_null() {
            info["ids"] = V::Array(
                array(&prev["assets"])?
                    .iter()
                    .map(|a| a["id"].clone())
                    .collect(),
            )
        }
        for id in array(&info["ids"])? {
            retained.insert(text(id)?.to_string());
        }
    }
    let mut matches = HashMap::new();
    for old in array(&prev["assets"])? {
        let id = text(&old["id"])?;
        if retained.contains(id) {
            if c.assets.insert(id.into(), old.clone()).is_some() {
                return Err("duplicate owner".into());
            }
        } else if !old["surface"].is_null()
            && let Some(a) = c.assets.get(id)
            && a["packageHash"] == old["packageHash"]
            && a["ref"] == old["ref"]
            && a["links"] == old["links"]
        {
            matches.insert(id, &old["surface"]);
        }
    }
    let mut keep = retained;
    for (id, a) in &c.assets {
        if a["kind"] != "mesh" {
            continue;
        }
        let Some(surface) = matches.get(id.as_str()) else {
            continue;
        };
        let mut ids = vec![id.clone()];
        let mut ok = true;
        for slot in array(&surface["slots"])? {
            let link = &a["links"][number(slot)?];
            if link["status"] == "null" && link["ref"] == 0 && link["targetId"].is_null() {
                continue;
            }
            let Some(key) = link["targetId"].as_str() else {
                ok = false;
                break;
            };
            let Some(target) = matches.get(key) else {
                ok = false;
                break;
            };
            ids.push(key.to_string());
            if target["type"] != "texture" {
                let tex = text(&target["texture"])?;
                if !matches.get(tex).is_some_and(|t| t["type"] == "texture") {
                    ok = false;
                    break;
                }
                ids.push(tex.into());
            }
        }
        if ok {
            keep.extend(ids)
        }
    }
    for id in &keep {
        if let Some(surface) = matches.get(id.as_str()) {
            c.assets.get_mut(id).ok_or("missing asset")?["surface"] = (*surface).clone();
        }
    }
    for v in array(&build["assets"])? {
        let id = text(&v["id"])?;
        if keep.contains(id) && !v["file"].is_null() && !outputs.contains_key(id) {
            outputs.insert(id.into(), v.clone());
        }
    }
    Ok(imports)
}
pub(super) fn publish(
    root: &Path,
    stage: &Path,
    mut c: Catalog,
    unlinked: usize,
    initial: Option<Vec<u8>>,
    trial: bool,
) -> R<V> {
    if c.models.is_empty() {
        return Err("No valid USX exports".into());
    }
    let index: V = match &initial {
        Some(b) => serde_json::from_slice(b)?,
        None => V::Null,
    };
    let mut issues = 0;
    let mut lookup = HashMap::new();
    for (id, a) in &c.assets {
        if a["kind"] == "mesh" {
            lookup.insert(
                (text(&a["packageHash"])?.to_string(), number(&a["ref"])?),
                id.clone(),
            );
        }
        if a["kind"] == "unsupported" {
            issues += 1
        }
        for link in array(&a["links"])? {
            if !matches!(
                link["status"].as_str(),
                Some("absent" | "null" | "local" | "external")
            ) {
                issues += 1
            }
        }
    }
    if !trial && issues > 0 {
        c.warnings
            .push(format!("Проверьте связи ресурсов · {issues}"))
    }
    let mut order = vec![];
    let mut outputs = HashMap::new();
    for model in &mut c.models {
        let id = lookup
            .remove(&(
                text(&model["packageHash"])?.to_string(),
                number(&model["ref"])?,
            ))
            .ok_or("missing mesh binding")?;
        let a = c.assets.get_mut(&id).ok_or("missing asset")?;
        let (sha, size) = runtime(model, a, stage)?;
        model["assetId"] = json!(id);
        // Append working after inherited surfaces to preserve canonical field order.
        outputs.insert(
            id.clone(),
            json!({"file":format!("meshes/{sha}.l2m"),"sha256":sha,"bytes":size}),
        );
        order.push(id);
    }
    if !lookup.is_empty() {
        return Err("unbound mesh".into());
    }
    let incoming = c.assets.keys().cloned().collect::<Vec<_>>();
    let mut imports = carry(root, &index, &mut c, &mut outputs)?;
    for model in &mut c.models {
        let id = text(&model["assetId"])?;
        let a = c.assets.get_mut(id).ok_or("missing mesh")?;
        a["working"] = model.take();
    }
    let mut report = json!({"errors":c.errors,"warnings":c.warnings,"unlinked":unlinked,"issues":issues,"models":order});
    if imports
        .as_object()
        .unwrap()
        .keys()
        .any(|k| k != "staticMesh")
    {
        report["ids"] = json!(incoming)
    }
    imports["staticMesh"] = report;

    for (id, a) in &c.assets {
        if let Some(file) = outputs.get(id) {
            let digest = text(&file["sha256"])?;
            if a["kind"] == "material" && !a["surface"].is_null() {
                let mut descriptor = json!({"schema":1});
                for (k, v) in a["surface"].as_object().ok_or("invalid material")? {
                    descriptor[k] = v.clone();
                }
                let bytes = serde_json::to_vec(&descriptor)?;
                if hash(&bytes)? != digest || file["file"] != format!("materials/{digest}.json") {
                    return Err("material digest".into());
                }
                fs::write(stage.join(format!("{digest}.json")), bytes)?;
            }
        }
    }
    let current = l2_assets::publish(
        root,
        stage,
        c.assets.into_values().collect(),
        imports,
        &outputs,
        initial,
        || {
            let files = fs::read_dir(stage)?.collect::<std::io::Result<Vec<_>>>()?;
            for entry in files {
                let file = entry.path();
                let name = file.file_name().ok_or("stage file")?;
                let folder = match file.extension().and_then(|s| s.to_str()) {
                    Some("glb") => "content/.registry/meshes",
                    Some("l2m") => "assets/meshes",
                    Some("json") => "assets/materials",
                    _ => return Err("unexpected staging file".into()),
                };
                store(
                    stage,
                    &root.join(folder).join(name),
                    &fs::read(file)?,
                    false,
                )?;
            }
            Ok(())
        },
    )?;
    Ok(
        json!({"revision":current,"models":order.len(),"warnings":c.warnings,"errors":c.errors,"issues":issues,"unlinked":unlinked}),
    )
}
