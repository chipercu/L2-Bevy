//! One ranged-reader session for all animation links in a committed revision.
use super::*;
use std::io::Write;
pub fn scan_animations(
    root: &Path,
    revision: &str,
    mut input: impl Read,
    mut output: impl Write,
) -> R<()> {
    if history(pointer(root)?.as_deref())?["current"] != revision {
        return Err("Изменилась версия библиотеки".into());
    }
    let snapshot: V = serde_json::from_slice(&read_catalog(root, "snapshot", revision)?)?;
    let mut textures = vec![];
    let mut files = json!({});
    let mut ids = HashMap::new();
    for a in array(&snapshot["assets"])? {
        if a["kind"] != "texture" {
            continue;
        }
        let file = text(&a["file"])?;
        let digest = text(&a["packageHash"])?;
        if !files[file].is_null() && files[file] != digest {
            return Err("Неверная запись анимации".into());
        }
        files[file] = json!(digest);
        ids.insert((file, a["ref"].as_i64()), &a["id"]);
        let mut asset =
            json!({"id":a["id"],"path":a["path"],"file":file,"ref":a["ref"],"packageHash":digest});
        if !a["surface"].is_null() {
            for k in ["width", "height", "format"] {
                if let Some(v) = a["surface"].get(k) {
                    asset["surface"][k] = v.clone()
                }
            }
        }
        textures.push(asset);
    }
    let mut rows = Vec::new();
    let files = files.as_object().ok_or("missing files")?;
    for (i, (file, digest)) in files.iter().enumerate() {
        let stem = Path::new(file)
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid file")?;
        writeln!(
            output,
            "{}",
            json!({"file":file,"packageHash":digest,"index":i+1,"total":files.len()})
        )?;
        output.flush()?;
        let mut word = [0; 4];
        input.read_exact(&mut word)?;
        let report = l2_ue2::texture::animation::scan(
            stem,
            &mut input,
            &mut output,
            u32::from_le_bytes(word) as usize,
        )
        .map_err(Error::other)?;
        let objects: V = serde_json::from_str(&report)?;
        for row in array(&objects["objects"])? {
            let mut r = row.clone();
            r["file"] = json!(file);
            let reference = r["ref"].as_i64().ok_or("invalid AnimNext ref")?;
            // A regional catalog contains only the textures reachable from its meshes.
            // The scanner reads the entire package. Resolve links from catalogued rows only.
            let Some(id) = ids.get(&(file.as_str(), Some(reference))) else {
                continue;
            };
            writeln!(
                output,
                "{}",
                json!({"key":[r.get("min").is_some()||r.get("max").is_some(),r["path"],id]})
            )?;
            rows.push(r)
        }
    }
    // Retain the editor's locale-aware numeric collation for equal-rate cycles.
    writeln!(output, "{}", json!({"sort":rows.len()}))?;
    output.flush()?;
    let mut word = [0; 4];
    input.read_exact(&mut word)?;
    let n = u32::from_le_bytes(word) as usize;
    if n > 160 << 20 {
        return Err("animation input limit".into());
    }
    let mut bytes = vec![0; n];
    input.read_exact(&mut bytes)?;
    let (order, old): (Vec<usize>, Vec<V>) = serde_json::from_slice(&bytes)?;
    if order.len() != rows.len()
        || order.iter().copied().collect::<HashSet<_>>().len() != rows.len()
        || order.iter().any(|&i| i >= rows.len())
    {
        return Err("invalid animation order".into());
    }
    let links = rows
        .iter()
        .filter(|a| a["next"].as_i64().unwrap_or_default() != 0)
        .count();
    let cross = rows
        .iter()
        .filter(|a| a["next"].as_i64().unwrap_or_default() < 0)
        .count();
    let resolved: V = serde_json::from_slice(&l2_textures::animation::resolve(
        &serde_json::to_vec(&(textures, rows, order))?,
    )?)?;
    let clips = array(&resolved["clips"])?;
    let animations: V = serde_json::from_slice(&l2_textures::animation::resolve(
        &serde_json::to_vec(&(old, clips, V::Null))?,
    )?)?;
    let report = json!({"revision":revision,"links":links,"clips":clips.len(),"loops":clips.iter().filter(|c|c["loop"]==true).count(),"cross":cross,"issues":resolved["issues"]});
    for clip in array(&animations)? {
        writeln!(output, "{}", json!({"clip":clip}))?;
    }
    writeln!(output, "{}", json!({"report":report}))?;
    Ok(())
}
