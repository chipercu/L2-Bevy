//! Restore generated files without changing the active Content revision.
use super::*;
mod view;
pub use view::{binding, editor_view};
mod targets;
pub use targets::targets;
mod files;
pub use files::material_file;
mod animations;
pub use animations::scan_animations;
mod batch;
mod import;
pub use import::{Selection, animation_report, import_attributes, import_batch};
mod carry;
pub use batch::batch;
pub use carry::carry;
use l2_assets::{history, manifest, read_catalog, store};
use l2_textures::stream::process;

fn read(path: &Path) -> R<Vec<u8>> {
    safe(path)?;
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > 24 << 20 {
        return Err("invalid texture file".into());
    }
    Ok(fs::read(path)?)
}
fn transform(header: &[u32], payload: &[u8]) -> R<Vec<u8>> {
    let mut input: Vec<u8> = header.iter().flat_map(|x| x.to_le_bytes()).collect();
    input.extend_from_slice(payload);
    Ok(process(&input)?)
}
fn texture(root: &Path, s: &V) -> R<V> {
    Ok(inspect_texture(root, s)?.0)
}
fn inspect_texture(root: &Path, s: &V) -> R<(V, bool)> {
    let digest = text(&s["digest"])?;
    let size = |v: &V| {
        v.as_u64()
            .filter(|x| (1..=4096).contains(x))
            .map(|x| x as u32)
            .ok_or("invalid size")
    };
    let (w, h) = (size(&s["width"])?, size(&s["height"])?);
    let n = s.get("levels").map(size).transpose()?.unwrap_or(1);
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || w * h > 2048 * 2048
        || n > w.max(h).ilog2() + 1
    {
        return Err("invalid texture metadata".into());
    }
    let g16 = s["format"] == "G16";
    let suffix = if g16 { "-g16" } else { "" };
    let dir = root.join("content/.registry/textures");
    let file = dir.join(format!("{digest}-{w}x{h}-{n}{suffix}.ktx2"));
    safe(&file)?;
    let alpha;
    let data = if file.try_exists()? || g16 {
        let data = read(&file)?;
        let stride = if g16 { 2 } else { 4 };
        let raw = transform(&[2, w, h, n, 1, if g16 { 2 } else { 0 }], &data)?;
        // KTX may also contain synthesized lower levels.
        let len = (0..n)
            .map(|i| (w >> i).max(1) * (h >> i).max(1) * stride)
            .sum::<u32>();
        if hash(raw.get(..len as usize).ok_or("short texture")?)? != digest {
            return Err("texture digest mismatch".into());
        }
        alpha = !g16 && raw[..len as usize].chunks_exact(4).any(|v| v[3] != 255);
        data
    } else {
        let legacy = dir.join(format!("{digest}.rgba"));
        let raw = if legacy.try_exists()? {
            read(&legacy)?
        } else {
            transform(&[4], &read(&legacy.with_extension("rgba.zst"))?)?
        };
        if hash(&raw)? != digest {
            return Err("legacy texture digest mismatch".into());
        }
        alpha = raw.chunks_exact(4).any(|v| v[3] != 255);
        transform(&[0, w, h, n, 1, 0], &raw)?
    };
    let sha = hash(&data)?;
    Ok((
        json!({"file":format!("textures/{sha}.ktx2"),"sha256":sha,"bytes":data.len()}),
        alpha,
    ))
}

/// Only promote a repair candidate after checking both pixels and encoded bytes.
pub fn plan_entries(root: &Path, revision: &str) -> R<V> {
    let catalog: V = serde_json::from_slice(&read_catalog(root, "plan", revision)?)?;
    let mut entries = json!({});
    for record in array(&catalog)? {
        let mut entry = record[1].clone();
        if record[3].is_string()
            && let Ok(image) = texture(root, &record[2])
            && image["sha256"] == record[3]
        {
            entry["state"] = json!("verified");
        }
        entries[text(&record[0])?] = entry;
    }
    Ok(entries)
}

fn link<'a>(a: &'a V, name: &str) -> &'a V {
    a["links"]
        .as_array()
        .and_then(|links| links.iter().find(|v| v["property"] == name))
        .unwrap_or(&V::Null)
}
fn validate(a: &V, by_id: &HashMap<&str, &V>) -> R<()> {
    let s = &a["surface"];
    let edge = link(
        a,
        if s["type"] == "finalBlend" {
            "Material"
        } else {
            "Diffuse"
        },
    );
    let mut record = s.clone();
    record["textureRef"] = edge["ref"].clone();
    let mut graph = V::Null;
    if s["type"] == "layerPreview" {
        let get = |v: &V| {
            by_id
                .get(v["targetId"].as_str().unwrap_or(""))
                .copied()
                .unwrap_or(&V::Null)
        };
        let target = get(edge);
        graph = json!({"target":target,"base":get(link(target,"Material1")),"fade":get(link(target,"Material2"))});
    }
    let mut actual = l2_materials::editor::surface(a, &record, &graph)?;
    normalize_fade(&mut actual);
    if &actual != s {
        return Err(format!("material descriptor mismatch {}", a["id"]).into());
    }
    Ok(())
}

pub fn restore_library(root: &Path, stage: &Path) -> R<(String, V)> {
    let initial = pointer(root)?;
    let index = history(initial.as_deref())?;
    let revision = text(&index["current"])?;
    let state: V = serde_json::from_slice(&read_catalog(root, "snapshot", revision)?)?;
    let imports = &state["imports"];
    let order = array(&imports["staticMesh"]["models"])?;
    let assets = array(&state["assets"])?;
    let mut outputs = HashMap::new();
    // A rebuild must not claim files owned by a different import.
    let mut retained = HashSet::new();
    if imports.as_object().is_some_and(|m| m.len() > 1) {
        let mut others = imports.clone();
        retained = l2_assets::retained_ids(assets, &mut others, "staticMesh")?;
        let runtime = l2_assets::verified(root, "assets/registry", text(&state["build"])?)?;
        for file in array(&runtime["assets"])? {
            let id = text(&file["id"])?;
            if retained.contains(id) && !file["file"].is_null() {
                outputs.insert(id.to_owned(), file.clone());
            }
        }
    }
    rebuild(root, stage, assets, order, &retained, &mut outputs)?;
    let bytes = manifest(assets, &outputs)?;
    let build = hash(&bytes)?;
    if state["build"] != build {
        return Err(format!("Generated manifest differs from Content: {build}").into());
    }
    if pointer(root)? != initial {
        return Err("Content changed during rebuild".into());
    }
    store(
        stage,
        &root.join(format!("assets/registry/{build}.json")),
        &bytes,
        true,
    )?;
    let mut models = Vec::with_capacity(order.len());
    for id in order {
        let file = outputs.get(text(id)?).ok_or("missing rebuilt mesh")?;
        models.push(json!({"assetId":id,"game":{"digest":file["sha256"],"bytes":file["bytes"]}}));
    }
    Ok((
        build,
        json!({"revision":revision,"scene":false,"models":models}),
    ))
}

fn normalize_fade(actual: &mut V) {
    // Fade channels are computed as doubles. JSON.stringify writes whole values as integers.
    if let Some(fade) = actual.get_mut("fade").and_then(V::as_array_mut) {
        for channel in fade {
            if let Some(f) = channel.as_f64()
                && f.fract() == 0.
                && f.abs() < 9007199254740992.0
            {
                *channel = json!(f as i64);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integral_channels_match_content_without_rounding_fractional_values() {
        let mut actual = json!({"fade":[1.0,0.0,0.9999999999999999,2.5]});
        normalize_fade(&mut actual);
        assert_eq!(actual, json!({"fade":[1,0,0.9999999999999999,2.5]}));
    }
    #[test]
    fn invalid_metadata_fails_before_accessing_texture() {
        let mut s = json!({"digest":"a".repeat(64),"width":4,"height":8,"levels":5});
        assert_eq!(
            texture(Path::new("."), &s).unwrap_err().to_string(),
            "invalid texture metadata"
        );
        s["levels"] = json!(1);
        s["digest"] = json!("../bad");
        assert_eq!(
            texture(Path::new("."), &s).unwrap_err().to_string(),
            "invalid texture metadata"
        );
    }
}

mod legacy;
pub use legacy::legacy_meshes;
fn rebuild(
    root: &Path,
    stage: &Path,
    assets: &[V],
    order: &[V],
    retained: &HashSet<String>,
    outputs: &mut HashMap<String, V>,
) -> R<()> {
    let by_id = assets
        .iter()
        .map(|a| Ok((text(&a["id"])?, a)))
        .collect::<R<HashMap<_, _>>>()?;
    let mut textures = vec![];
    let mut meshes = HashMap::new();
    let mut input = vec![];
    for a in assets {
        let id = text(&a["id"])?;
        if retained.contains(id) {
            continue;
        }
        let s = &a["surface"];
        if a["kind"] == "mesh" {
            meshes.insert(id, a);
            continue;
        }
        if s.is_null() {
            continue;
        }
        if s["type"] == "texture" {
            textures.push((id, s));
            continue;
        }
        validate(a, &by_id)?;
        let mut descriptor = json!({"schema":1});
        for (k, v) in s.as_object().ok_or("invalid material")? {
            descriptor[k] = v.clone()
        }
        serde_json::to_writer(
            &mut input,
            &json!({"id":id,"kind":"material","descriptor":descriptor.to_string()}),
        )?;
        input.push(b'\n');
    }
    for id in order {
        let a = meshes
            .remove(text(id)?)
            .ok_or("missing or duplicate model")?;
        let mut row = a.clone();
        row["model"] = row["working"].take();
        serde_json::to_writer(&mut input, &row)?;
        input.push(b'\n');
    }
    // Read independent immutable inputs concurrently. Manifest order is the snapshot order.
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(6);
    std::thread::scope(|scope| -> R<()> {
        let workers = textures
            .chunks(textures.len().div_ceil(threads).max(1))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|&(id, s)| {
                            texture(root, s)
                                .map(|value| (id.to_owned(), value))
                                .map_err(|e| format!("Texture {id}: {e}"))
                        })
                        .collect::<Result<Vec<_>, _>>()
                })
            })
            .collect::<Vec<_>>();
        for worker in workers {
            outputs.extend(worker.join().map_err(|_| "texture worker failed")??);
        }
        Ok(())
    })?;
    let files: Vec<(String, V)> = serde_json::from_str(&rebuild_assets(root, stage, &input[..])?)?;
    outputs.extend(files);
    if !meshes.is_empty() {
        return Err("Unbound mesh AssetId".into());
    }
    Ok(())
}
