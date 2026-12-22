//! Stream verified release assets without retaining a second copy of the world.
use l2_assets::{hash, safe};
use serde_json::Value as V;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};
mod sections;
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn check(ok: bool) -> R<()> {
    if !ok {
        return Err("Invalid static mesh packet".into());
    }
    Ok(())
}
fn array(v: &V) -> R<&[V]> {
    Ok(v.as_array().ok_or("array")?)
}
fn num(v: &V) -> R<usize> {
    Ok(v.as_u64().ok_or("number")?.try_into()?)
}
fn hex(v: &V, n: usize) -> R<&str> {
    let s = v.as_str().ok_or("digest")?;
    check(
        s.len() == n
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
    )?;
    Ok(s)
}
fn read(root: &Path, dir: &str, id: &str, ext: &str, max: u64) -> R<Vec<u8>> {
    let path = root.join(format!("assets/{dir}/{id}.{ext}"));
    safe(&path)?;
    check(fs::metadata(&path)?.len() <= max)?;
    let bytes = fs::read(path)?;
    check(hash(&bytes)? == id)?;
    Ok(bytes)
}
pub fn stream(
    root: &Path,
    snapshot: &V,
    mut get: impl FnMut(&str, &str) -> R<Vec<u8>>,
    mut send: impl FnMut(&str, &str, &[u8]) -> R<()>,
) -> R<()> {
    let (placements, mut ids) = l2_world::placements::report::placement_packet(snapshot)?;
    if placements.is_empty() {
        return Ok(());
    }
    send("world/static.l2s", "color", &placements)?;
    let mut maps = BTreeMap::new();
    for model in array(&snapshot["models"])? {
        let id = hex(&model["assetId"], 16)?;
        if !ids.remove(id) {
            continue;
        }
        let game = &model["game"];
        let data = read(root, "meshes", hex(&game["digest"], 64)?, "l2m", 16 << 20)?;
        let packet = sections::packet(root, model, &data, &mut maps, |key| get("colors", key))?;
        send(&format!("world/meshes/{id}.l2s"), "color", &packet)?;
    }
    check(ids.is_empty())?;
    for (digest, kind) in maps {
        let mut bytes = get("map", &digest)?;
        if bytes.is_empty() {
            bytes = crate::content::image(root, &digest)?.ok_or("missing texture")?
        }
        check(hash(&bytes)? == digest)?;
        send(&format!("textures/{digest}.ktx2"), kind, &bytes)?;
    }
    Ok(())
}
