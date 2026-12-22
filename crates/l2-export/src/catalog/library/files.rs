//! Restricted, content-addressed storage for editor inputs and baked material maps.
use super::*;
fn library(dir: &Path) -> R<V> {
    let path = dir.join("library.json");
    safe(&path)?;
    if !path.try_exists()? {
        return Ok(json!({"schema":1,"revision":0,"materials":[],"bindings":{}}));
    }
    let doc: V = serde_json::from_reader(std::io::BufReader::new(fs::File::open(path)?))?;
    validate(&doc)?;
    Ok(doc)
}
fn validate(doc: &V) -> R<()> {
    if doc["schema"] != 1
        || !doc["materials"].is_array()
        || !doc["bindings"].is_object()
        || !doc["revision"]
            .as_u64()
            .is_some_and(|n| n <= 9007199254740991)
    {
        return Err("Неверные данные материала".into());
    }
    Ok(())
}
fn digest(value: &str) -> R<&str> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err("invalid digest".into());
    }
    Ok(value)
}
fn packet(dir: &Path, id: &str) -> R<Vec<u8>> {
    let path = dir.join(format!("{id}.input.ktx2"));
    safe(&path)?;
    let bytes = if path.try_exists()? {
        let data = read(&path)?;
        let head = data.get(20..28).ok_or("KTX2 header")?;
        let w = u32::from_le_bytes(head[..4].try_into()?);
        let h = u32::from_le_bytes(head[4..].try_into()?);
        let mut out = head.to_owned();
        out.extend(transform(&[2, w, h, 1, 1, 1], &data)?);
        out
    } else {
        read(&dir.join(format!("{id}.rgba")))?
    };
    if hash(&bytes)? != id {
        return Err("Повреждён ресурс материала".into());
    }
    Ok(bytes)
}
pub fn material_file(
    root: &Path,
    stage: &Path,
    folder: &Path,
    op: &str,
    id: &str,
    bytes: &[u8],
) -> R<Vec<u8>> {
    let dir = folder.join("material-editor");
    safe(&dir)?;
    match op {
        "targets" | "bsp-targets" => {
            let (state, keys): (V, V) = serde_json::from_slice(bytes)?;
            Ok(serde_json::to_vec(&targets(
                root,
                &state,
                &keys,
                op == "bsp-targets",
            )?)?)
        }
        "state" => {
            let mut doc = library(&dir)?;
            let config: V = serde_json::from_slice(bytes)?;
            let mut slots = vec![];
            let mut keys = vec![];
            for (region, rows) in config.as_object().ok_or("terrain config")? {
                for (i, r) in array(rows)?.iter().enumerate() {
                    let key = format!("t:{region}:{i}");
                    let mut row = json!({"key":key,"region":region,"slot":i,"ref":r["ref"]});
                    if let Some(mask) = r.get("mask") {
                        row["mask"] = mask.clone()
                    }
                    keys.push(json!(key));
                    slots.push(row);
                }
            }
            doc["targets"] = targets(root, &doc, &V::Array(keys), false)?;
            doc["terrainSlots"] = V::Array(slots);
            Ok(serde_json::to_vec(&doc)?)
        }
        "colors" => {
            let path = root.join(format!("content/.registry/attributes/{}.bgra", digest(id)?));
            let data = read(&path)?;
            if data.len() > 262144 || hash(&data)? != id {
                return Err("Повреждён цвет вершин".into());
            }
            Ok(data)
        }
        "attributes" => {
            let mut assets: V = serde_json::from_slice(bytes)?;
            let colors = super::view::patch(root, digest(id)?, &mut assets)?;
            Ok(serde_json::to_vec(&(colors, assets))?)
        }
        "library" => Ok(serde_json::to_vec(&library(&dir)?)?),
        "commit" => {
            let doc: V = serde_json::from_slice(bytes)?;
            validate(&doc)?;
            let prev = library(&dir)?;
            if prev["revision"].as_u64().and_then(|n| n.checked_add(1)) != doc["revision"].as_u64()
            {
                return Err("Библиотека изменилась".into());
            }
            store(
                stage,
                &dir.join("library.json"),
                &serde_json::to_vec_pretty(&doc)?,
                true,
            )?;
            Ok(vec![])
        }
        "input" => packet(&dir, digest(id)?),
        "image" => {
            let id = hash(bytes)?;
            let w = u32::from_le_bytes(bytes.get(..4).ok_or("width")?.try_into()?);
            let h = u32::from_le_bytes(bytes.get(4..8).ok_or("height")?.try_into()?);
            let data = transform(&[0, w, h, 1, 1, 1], &bytes[8..])?;
            let path = dir.join(format!("{id}.input.ktx2"));
            safe(&path)?;
            if !path.try_exists()? {
                store(stage, &path, &data, false)?;
            }
            if packet(&dir, &id)? != bytes {
                return Err("input mismatch".into());
            }
            Ok(id.into_bytes())
        }
        "blob" => {
            let id = hash(bytes)?;
            store(stage, &dir.join(format!("{id}.ktx2")), bytes, false)?;
            Ok(id.into_bytes())
        }
        "map" => {
            let name = format!("{}.ktx2", digest(id)?);
            for path in [dir.join(&name), root.join("assets/textures").join(&name)] {
                safe(&path)?;
                if path.try_exists()? {
                    let data = fs::read(path)?;
                    if hash(&data)? != id {
                        return Err("Повреждена текстура материала".into());
                    }
                    return Ok(data);
                }
            }
            Ok(vec![])
        }
        _ => Err("unknown material operation".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_files_verify_pixels_revisions_and_ids() -> R<()> {
        let root = std::env::temp_dir().join(format!("material-io-{}", std::process::id()));
        fs::create_dir(&root)?;
        let run =
            |op: &str, id: &str, bytes: &[u8]| material_file(&root, &root, &root, op, id, bytes);
        let pixels = [1, 0, 0, 0, 1, 0, 0, 0, 255, 2, 3, 4];
        let id = String::from_utf8(run("image", "-", &pixels)?)?;
        assert_eq!(run("input", &id, &[])?, pixels);
        assert!(run("input", "../", &[]).is_err());
        assert!(run("image", "-", &pixels[..10]).is_err());
        let doc = br#"{"schema":1,"revision":1,"bindings":{},"materials":[]}"#;
        run("commit", "-", doc)?;
        assert!(run("commit", "-", doc).is_err());
        let current: V = serde_json::from_slice(&run("library", "-", &[])?)?;
        assert_eq!(current["revision"], 1);
        fs::write(
            root.join(format!("material-editor/{id}.input.ktx2")),
            b"bad",
        )?;
        assert!(run("input", &id, &[]).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
