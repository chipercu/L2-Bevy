//! Preflight an import against the committed catalog before creating staging files.
use super::*;
fn payload(root: &Path, name: &str, sha: &str) -> R<std::path::PathBuf> {
    let (dir, file) = name.split_once('/').ok_or("invalid asset path")?;
    let (stem, ext) = file.split_once('.').ok_or("invalid asset filename")?;
    if dir.is_empty()
        || !dir.bytes().all(|x| x.is_ascii_lowercase())
        || stem != sha
        || sha.len() != 64
        || !sha
            .bytes()
            .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase())
        || ext.is_empty()
        || !ext
            .bytes()
            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit())
    {
        return Err("invalid asset file".into());
    }
    let path = root.join("assets").join(name);
    safe(&path)?;
    Ok(path)
}
pub fn batch(root: &Path, revision: &str) -> R<Vec<u8>> {
    if history(pointer(root)?.as_deref())?["current"] != revision {
        return Err("Версия изменилась. Обновите библиотеку.".into());
    }
    let mut input: V = serde_json::from_slice(&read_catalog(root, "inputs", revision)?)?;
    let state = input[0].take();
    let assets: HashMap<_, _> = array(&state["assets"])?
        .iter()
        .map(|a| Ok((text(&a["id"])?, a)))
        .collect::<R<_>>()?;
    let models = array(&state["imports"]["staticMesh"]["models"])
        .map_err(|_| "Сначала экспортируйте модели.")?;
    if models.is_empty() {
        return Err("Сначала экспортируйте модели.".into());
    }
    let mut outputs = json!({});
    let mut cached = json!({});
    for entry in array(&input[1])? {
        let Some(name) = entry["file"].as_str().filter(|x| !x.is_empty()) else {
            continue;
        };
        let id = text(&entry["id"])?;
        let a = assets.get(id).ok_or("unknown asset")?;
        let sha = text(&entry["sha256"])?;
        let path = payload(root, name, sha)?;
        let surface = &a["surface"];
        if a["kind"] == "mesh" {
            let data = fs::read(path)?;
            if hash(&data)? != sha || entry["bytes"] != data.len() {
                return Err("Пересоберите модели".into());
            }
        } else if !surface.is_null() {
            let texture = a["kind"] == "texture";
            let mut alpha = false;
            if texture {
                let (image, transparent) = inspect_texture(root, surface)?;
                if image["sha256"] != sha {
                    return Err("Изменился KTX2".into());
                }
                alpha = transparent;
            }
            if surface["format"] != "G16" {
                cached[id] = json!(if alpha { 2 } else { 1 });
            }
            if !texture && (!path.try_exists()? || hash(&fs::read(path)?)? != sha) {
                continue;
            }
        }
        outputs[id] = json!({"file":name,"sha256":sha,"bytes":entry["bytes"]});
    }
    let mut pending = vec![];
    for model in models {
        let id = text(model)?;
        let a = assets.get(id).ok_or("unknown model")?;
        let digest = text(&a["working"]["digest"])?;
        if outputs[id].is_null()
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase())
        {
            return Err("Пересоберите модели".into());
        }
        if a["surface"].is_null() {
            pending.push(id)
        }
    }
    Ok(serde_json::to_vec(&(&state, outputs, cached, pending))?)
}
#[test]
fn reject_relative_output() {
    assert!(payload(Path::new("."), "../file.ktx2", "file").is_err());
}
