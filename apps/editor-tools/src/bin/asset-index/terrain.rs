//! Offline terrain resources. Reuse the editor's texture and binding operations.
use l2_assets::{hash, safe, store};
use serde_json::{Value as V, json};
use std::{collections::HashMap, fs, path::Path};
type R<T> = Result<T, Box<dyn std::error::Error>>;
const DEFAULT: [f32; 32] = [
    0., 0., 1., 0., 0., 0., 0., 0., 1., 1., 0., 0., 0., 0., 0., 0., 1., 1., 1., 0., 1., 1., 1., 0.,
    0.8, 0., 0., 0., 0., 0., 0., 0.5,
];
fn num(v: &V) -> R<f32> {
    v.as_f64()
        .map(|x| x as f32)
        .filter(|x| x.is_finite())
        .ok_or("invalid layer parameter".into())
}
fn text(v: &V) -> R<&str> {
    v.as_str().ok_or("invalid layer name".into())
}
fn profile(b: &V) -> R<[f32; 32]> {
    let mut p = DEFAULT;
    for (field, dest) in [("profile", 4..32), ("layers", 0..4)] {
        if let Some(v) = b.get(field) {
            let vals = v
                .as_array()
                .filter(|a| a.len() == dest.len())
                .ok_or("invalid terrain profile")?;
            for (i, x) in dest.zip(vals) {
                p[i] = num(x)?
            }
        }
    }
    if b.get("layers").is_some() {
        if !matches!((p[0], p[2]), (-12. | -13., 1.) | (-20. | -21., 2.)) {
            return Err("unsupported terrain layers".into());
        }
    } else if let Some(a) = b.get("animation") {
        p[..3].copy_from_slice(&[num(&a["fps"])?, num(&a["loopStart"])?, num(&a["count"])?]);
    }
    if ["uvChannel", "secondaryUV", "maskUV", "normal"]
        .iter()
        .any(|k| !b[*k].is_null())
        || [7, 27, 25].iter().any(|i| p[*i] != 0.)
        || p[2].fract() != 0.
        || !(1.0..=128.).contains(&p[2])
    {
        return Err("unsupported terrain material".into());
    }
    Ok(p)
}
fn op(header: &[u32], data: &[u8]) -> R<Vec<u8>> {
    let mut input = Vec::with_capacity(4 * header.len() + data.len());
    input.extend(header.iter().flat_map(|n| n.to_le_bytes()));
    input.extend_from_slice(data);
    Ok(l2_textures::stream::process(&input)?)
}
fn image(root: &Path, s: &V) -> R<(u32, u32, u32, Vec<u8>)> {
    let d = text(&s["digest"])?;
    let dim = |key: &str| {
        s[key]
            .as_u64()
            .filter(|n| (1..=4096).contains(n))
            .map(|n| n as u32)
            .ok_or("invalid extent")
    };
    let (w, h, n) = (dim("width")?, dim("height")?, dim("levels")?);
    if d.len() != 64
        || !d.bytes().all(|x| x.is_ascii_hexdigit())
        || s["format"] == "G16"
        || n > w.max(h).ilog2() + 1
    {
        return Err("invalid terrain source".into());
    }
    let file = root.join(format!("content/.registry/textures/{d}-{w}x{h}-{n}.ktx2"));
    safe(&file)?;
    let mut pixels = op(&[2, w, h, n, 1, 0], &fs::read(file)?)?;
    pixels.truncate(
        (0..n)
            .map(|i| 4 * (w >> i).max(1) * (h >> i).max(1))
            .sum::<u32>() as usize,
    );
    if hash(&pixels)? != d {
        return Err("terrain source digest mismatch".into());
    }
    Ok((w, h, n, pixels))
}
fn frames(
    dir: &Path,
    root: &Path,
    d: &str,
    count: usize,
    sample: Option<&[u8]>,
) -> R<Vec<Vec<u8>>> {
    if d.len() != 64 || !d.bytes().all(|x| x.is_ascii_hexdigit()) {
        return Err("invalid texture id".into());
    }
    let mut file = dir.join(format!("{d}.ktx2"));
    if !file.try_exists()? {
        file = root.join(format!("assets/textures/{d}.ktx2"))
    }
    safe(&file)?;
    let bytes = if let Some(b) = sample {
        b.to_vec()
    } else {
        fs::read(file)?
    };
    if hash(&bytes)? != d {
        return Err("override hash mismatch".into());
    }
    let raw = l2_textures::ktx2::terrain_frames(&bytes, count)?;
    let side = usize::min(256, u32::from_le_bytes(bytes[20..24].try_into()?) as usize);
    raw.chunks_exact(side * side * 4)
        .map(|frame| {
            let mut tile = Vec::with_capacity(256 * 256 * 4);
            for y in 0..256 {
                for x in 0..256 {
                    let i = ((y * side / 256) * side + x * side / 256) * 4;
                    tile.extend_from_slice(&frame[i..i + 4]);
                }
            }
            op(&[1, 256, 256, 1, 1, 0], &tile)
        })
        .collect()
}

fn check_reference(dir: &Path, id: &str, rows: &[V]) -> R<()> {
    let file = dir.join("source/Maps").join(id).join("terrain-layers.json");
    safe(&file)?;
    let source: V = serde_json::from_slice(&fs::read(file)?)?;
    let layers: Vec<_> = source[0]["layers"]
        .as_array()
        .ok_or("missing terrain layers")?
        .iter()
        .filter(|v| v["Texture"].as_str().is_some_and(|s| !s.is_empty()))
        .collect();
    if layers.len() != rows.len() {
        return Err(format!("Layer count changed {id}").into());
    }
    for (row, layer) in rows.iter().zip(layers) {
        if row["ref"] != layer["Texture"] || row["mask"] != layer["AlphaMap"] {
            return Err(format!("Layer order changed {id}").into());
        }
        for (key, axis) in [("u", "X"), ("v", "Y")] {
            for (i, plane) in ["XPlane", "YPlane", "ZPlane", "WPlane"].iter().enumerate() {
                let value = layer["TerrainMatrix"][*plane][axis]
                    .as_f64()
                    .ok_or("invalid matrix")?;
                if (row[key][i].as_f64().ok_or("invalid axis")? - value).abs() > 1e-8 {
                    return Err(format!("Matrix changed {id}").into());
                }
            }
        }
    }
    Ok(())
}
pub fn build(root: &Path, stage: &Path, args: &[String]) -> R<String> {
    build_or_validate(root, stage, args, None, None)
}
/// Compile all candidate layers and check masks before committing an assignment.
pub(super) fn validate(root: &Path, bindings: &V) -> R<()> {
    // Reject incompatible slots before loading the full world snapshot.
    for (key, b) in bindings.as_object().ok_or("terrain bindings")? {
        if key.starts_with("t:") {
            profile(b)?;
        }
    }
    build_or_validate(root, root, &[], Some(bindings), None).map(|_| ())
}
fn build_or_validate(
    root: &Path,
    stage: &Path,
    args: &[String],
    candidate: Option<&V>,
    mut preview: Option<&mut Preview>,
) -> R<String> {
    let config: V = serde_json::from_str(include_str!(
        "../../../../../scripts/terrain-reference.json"
    ))?;
    let regions = config.as_object().ok_or("invalid regions")?;
    let out = args
        .get(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("assets"));
    let mut keys = vec![];
    for (id, list) in regions {
        if let Some(dir) = args.first() {
            check_reference(Path::new(dir), id, list.as_array().ok_or("invalid layers")?)?;
        }
        for i in 0..list.as_array().ok_or("invalid layer list")?.len() {
            keys.push(format!("t:{id}:{i}"))
        }
    }
    let dir = std::env::var_os("L2_BSP_PROJECT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("content/.registry"))
        .join("material-editor");
    let index = dir.join("library.json");
    safe(&index)?;
    let mut bindings: V = if let Some(next) = candidate {
        next.clone()
    } else if index.try_exists()? {
        let state: V = serde_json::from_slice(&fs::read(index)?)?;
        if state["schema"] != 1 || !state["revision"].is_u64() {
            return Err("invalid material library".into());
        }
        serde_json::from_slice(&l2_materials::editor::process(&serde_json::to_vec(
            &json!(["assignments", state, keys]),
        )?)?)?
    } else {
        json!({})
    };
    let initial = l2_assets::pointer(root)?;
    let history = l2_assets::history(initial.as_deref())?;
    if let Some(p) = preview.as_ref() {
        if let Some(slot) = p.args["slot"].as_str().filter(|s| !s.is_empty()) {
            if !keys.iter().any(|k| k == slot) || !p.args["sample"].is_object() {
                return Err("Обновите предпросмотр слоя".into());
            }
            bindings[slot] = p.args["sample"].clone();
        }
        let key = json!([history["current"], bindings]);
        if key == p.cache.key && !p.cache.files.is_empty() {
            return Ok(String::new());
        }
    }
    let state: V = if candidate.is_some() || preview.is_some() {
        // This check reads only referenced source layers. Verify the snapshot once.
        l2_assets::verified(
            root,
            "content/.registry/versions",
            text(&history["current"])?,
        )?
    } else {
        serde_json::from_slice(&l2_assets::read_catalog(
            root,
            "snapshot",
            text(&history["current"])?,
        )?)?
    };
    let mut names = HashMap::new();
    for a in state["assets"].as_array().ok_or("missing assets")? {
        if a["kind"] == "texture" || a["kind"] == "material" {
            names
                .entry(text(&a["path"])?.to_lowercase())
                .and_modify(|e| *e = None)
                .or_insert(Some(a));
        }
    }
    let levels = |v: &V| -> R<_> {
        let a = names
            .get(&text(v)?.to_lowercase())
            .copied()
            .flatten()
            .ok_or("missing or ambiguous terrain layer")?;
        if a["kind"] != "texture" {
            return Err("expected texture".into());
        }
        image(root, &a["surface"])
    };
    let mut files = vec![];
    let mut chains = vec![];
    let mut slices = HashMap::new();
    for (id, list) in regions {
        let rows = list.as_array().ok_or("invalid layers")?;
        let prefix = format!("world/regions/{id}/terrain/");
        let extended = (0..rows.len()).any(|i| !bindings[format!("t:{id}:{i}")].is_null());
        let mut bytes = if extended { b"L2T2" } else { b"L2T1" }.to_vec();
        for axis in id.split('_') {
            bytes.extend(axis.parse::<i32>()?.to_le_bytes())
        }
        bytes.extend([0; 4]);
        bytes.extend((rows.len() as u32).to_le_bytes());
        let mut masks = vec![];
        for (i, row) in rows.iter().enumerate() {
            let b = &bindings[format!("t:{id}:{i}")];
            let p = profile(b)?;
            let key = text(if b.is_null() {
                &row["ref"]
            } else {
                &b["digest"]
            })?;
            if !slices.contains_key(key) {
                if chains.len() + p[2] as usize > 128 {
                    return Err("terrain array exceeds 128 layers".into());
                }
                slices.insert(key, chains.len() as u32);
                if b.is_null() {
                    let (w, h, n, data) = levels(&row["ref"])?;
                    if (w, h) != (256, 256) {
                        return Err("invalid diffuse size".into());
                    }
                    chains.push(op(&[1, w, h, n, 1, 0], &data)?);
                } else {
                    let sample = preview
                        .as_ref()
                        .filter(|t| t.args["sample"]["digest"] == key)
                        .map(|t| t.pixels);
                    chains.extend(frames(&dir, root, key, p[2] as usize, sample)?)
                }
            }
            bytes.extend(slices[key].to_le_bytes());
            let (u, v) = (&row["u"], &row["v"]);
            if [&u[1], &u[2], &v[0], &v[2]]
                .iter()
                .any(|x| x.as_f64() != Some(0.))
            {
                return Err("unsupported terrain matrix".into());
            }
            for x in [&u[0], &v[1], &u[3], &v[3]] {
                bytes.extend(num(x)?.to_le_bytes())
            }
            if extended {
                bytes.extend(p.into_iter().flat_map(f32::to_le_bytes))
            }
            if preview.is_some() {
                continue;
            }
            let (w, h, n, data) = levels(&row["mask"])?;
            let mut mask: Vec<u8> = [w, h, n].into_iter().flat_map(u32::to_le_bytes).collect();
            mask.extend(data);
            masks.push(mask);
        }
        if preview.is_some() {
            files.push((format!("{prefix}layers.l2t"), bytes));
            continue;
        }
        let mut packed = vec![];
        for group in masks.chunks(4) {
            packed.extend(op(
                &[3, 1024, 1024, group.len() as u32, 1, 0],
                &group.concat(),
            )?)
        }
        // Validation does not publish files, so skip container compression.
        if candidate.is_some() {
            continue;
        }
        files.push((
            format!("{prefix}weights.ktx2"),
            op(&[0, 1024, 1024, 11, 2, 24], &packed)?,
        ));
        files.push((format!("{prefix}layers.l2t"), bytes));
    }
    if chains.len() == 1 {
        chains.push(chains[0].clone())
    }
    let depth = chains.len() as u32;
    for (name, data) in &mut files {
        if name.ends_with(".l2t") {
            data[12..16].copy_from_slice(&depth.to_le_bytes())
        }
    }
    if candidate.is_none() {
        files.push((
            "textures/terrain/diffuse.ktx2".into(),
            op(&[0, 256, 256, 9, depth, 16], &chains.concat())?,
        ));
    }
    if l2_assets::pointer(root)? != initial {
        return Err("Content changed during terrain build".into());
    }
    if candidate.is_some() {
        return Ok(String::new());
    }
    if let Some(p) = preview.take() {
        p.cache.key = json!([history["current"], bindings]);
        p.cache.files = files;
        return Ok(String::new());
    }
    for (name, data) in &files {
        store(stage, &out.join(name), data, true)?
    }
    Ok(format!(
        "{} terrain files verified from Content",
        files.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles() {
        assert_eq!(profile(&V::Null).unwrap(), DEFAULT);
        assert!(profile(&json!({"secondaryUV":0})).is_err());
        assert!(profile(&json!({"layers":[-12,0,2,0]})).is_err());
        assert_eq!(
            profile(&json!({"animation":{"fps":10,"loopStart":1,"count":3}})).unwrap()[..4],
            [10., 1., 3., 0.]
        );
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    key: V,
    files: Vec<(String, Vec<u8>)>,
}
struct Preview<'a> {
    cache: &'a mut Cache,
    args: &'a V,
    pixels: &'a [u8],
}
impl Cache {
    pub(crate) fn live(&mut self, root: &Path, args: &V, data: &[u8]) -> R<(u32, Vec<u8>)> {
        let path = args["path"].as_str();
        if l2_assets::pointer(root)?.is_none() {
            if path.is_some() {
                return Ok((204, vec![]));
            }
            return Err("Нет реестра Content".into());
        }
        let n = args["split"].as_u64().unwrap_or_default() as usize;
        let mut preview = Preview {
            cache: self,
            args,
            pixels: data.get(..n).ok_or("invalid terrain sample")?,
        };
        build_or_validate(root, root, &[], None, Some(&mut preview))?;
        if let Some(path) = path {
            return Ok(self
                .files
                .iter()
                .find(|(k, _)| k == path)
                .map(|(_, b)| (200, b.clone()))
                .unwrap_or((204, vec![])));
        }
        let mut out = b"L2TP".to_vec();
        for (_, v) in &self.files {
            out.extend((v.len() as u32).to_le_bytes());
            out.extend(v)
        }
        Ok((200, out))
    }
}
