//! Import an older static-mesh catalog through the normal rebuild and publication paths.
use super::*;
pub fn legacy_meshes(root: &Path, stage: &Path, input: Option<&[u8]>) -> R<String> {
    let initial = pointer(root)?;
    let old = root.join("data/static-mesh");
    let file = old.join("catalog.json");
    let mut doc: V = if let Some(data) = input {
        serde_json::from_slice(data)?
    } else {
        safe(&file)?;
        if initial.is_some() || !file.try_exists()? {
            return Ok("false".into());
        }
        let value: V = serde_json::from_reader(std::io::BufReader::new(fs::File::open(file)?))?;
        if value["registry"].is_null() {
            return Ok("false".into());
        }
        value
    };
    if doc["schema"] != 1 || doc["registry"]["schema"] != 1 || array(&doc["models"])?.is_empty() {
        return Err("Invalid legacy catalog".into());
    }
    let mut assets = doc["registry"]["assets"].take();
    let current = if let Some(b) = &initial {
        let h = history(Some(b))?;
        let rows = array(&assets)?
            .iter()
            .map(|a| {
                json!({
                    "id": a["id"], "kind": a["kind"], "packageHash": a["packageHash"],
                    "ref": a["ref"], "links": a["links"],
                    "checkAlpha": a["surface"].is_null() && !a["ir"].is_null()
                })
            })
            .collect::<Vec<_>>();
        let keep: V = serde_json::from_slice(&carry(
            root,
            text(&h["current"])?,
            serde_json::to_vec(&rows)?.as_slice(),
        )?)?;
        for a in assets.as_array_mut().unwrap() {
            if let Some(s) = keep.get(text(&a["id"])?) {
                a["surface"] = s.clone()
            }
        }
        h["current"].clone()
    } else {
        V::Null
    };
    let mut index = HashMap::new();
    for (i, a) in array(&assets)?.iter().enumerate() {
        if index.insert(text(&a["id"])?.to_owned(), i).is_some() {
            return Err("Повтор AssetId".into());
        }
    }
    let mut order = vec![];
    for m in doc["models"].as_array_mut().unwrap() {
        let id = text(&m["assetId"])?.to_owned();
        let a = &mut assets[*index.get(&id).ok_or("Unknown AssetId")?];
        if a["kind"] != "mesh" || !a["working"].is_null() {
            return Err("Invalid GLB AssetId".into());
        }
        if input.is_none() {
            let digest = text(&m["digest"])?;
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Invalid digest".into());
            }
            let name = format!("{digest}.glb");
            let glb = read(&old.join(&name))?;
            if hash(&glb)? != digest {
                return Err("Не совпадает SHA-256 GLB".into());
            }
            store(
                stage,
                &root.join("content/.registry/meshes").join(name),
                &glb,
                false,
            )?;
        }
        m.as_object_mut().ok_or("model")?.shift_remove("game");
        a["working"] = m.take();
        order.push(json!(id));
    }
    let mut outputs = HashMap::new();
    rebuild(
        root,
        stage,
        array(&assets)?,
        &order,
        &HashSet::new(),
        &mut outputs,
    )?;
    let report = json!({
        "errors":doc["errors"],
        "warnings": doc["warnings"],
        "unlinked": doc["unlinked"],
        "issues": doc["registry"]["issues"],
        "models": order
    });
    let request = json!([current, "staticMesh", outputs, assets, report]);
    l2_assets::publish_collection(
        root,
        stage,
        crate::content::compact_json(&request)?.as_bytes(),
    )
}
