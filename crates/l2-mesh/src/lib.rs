//! Static mesh conversion for the native asset tool. No renderer or filesystem dependency.
mod geometry;
mod glb;
mod normals;
pub mod runtime;
mod uv1;

use l2_ue2::mesh::Source;
use std::io::{self, Error, Read, Write};

fn word(r: &mut impl Read) -> io::Result<usize> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b) as usize)
}

// One decoded USX package per batch followed by signed export references.
// A rejected mesh has a UTF-8 diagnostic instead of a GLB. Bad framing aborts the batch.
pub fn export(file: &str, hash: &str, mut r: impl Read, mut out: impl Write) -> io::Result<()> {
    let (stem, ext) = file
        .rsplit_once('.')
        .ok_or_else(|| Error::other("USX name"))?;
    if stem.is_empty()
        || file.len() > 512
        || file.contains(['/', '\\'])
        || !ext.eq_ignore_ascii_case("usx")
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Error::other("invalid USX identity"));
    }
    let n = word(&mut r)?;
    let count = word(&mut r)?;
    if !(36..=256 * 1024 * 1024).contains(&n) || !(1..=256).contains(&count) {
        return Err(Error::other("USX batch limit"));
    }
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes)?;
    let source = Source::new(&bytes, stem).map_err(Error::other)?;
    let mut refs = Vec::with_capacity(count);
    for _ in 0..count {
        let id = word(&mut r)?;
        if id == 0 || id > i32::MAX as usize {
            return Err(Error::other("invalid mesh reference"));
        }
        refs.push(id as i32);
    }
    if r.read(&mut [0])? != 0 {
        return Err(Error::other("trailing USX request"));
    }
    for id in refs {
        let data = source
            .mesh(id)
            .and_then(|mesh| {
                let g = geometry::decode(
                    &mesh,
                    mesh.native.as_ptr() as usize - bytes.as_ptr() as usize,
                )?;
                source.check_model(g.model_ref)?;
                glb::encode(file, hash, id, &mesh, g)
            })
            .unwrap_or_else(|err| format!("Invalid USX {err}").into_bytes());
        out.write_all(&(data.len() as u32).to_le_bytes())?;
        out.write_all(&data)?;
    }
    out.flush()
}

#[test]
fn rejects_unbounded_frames_before_allocation() {
    for header in [[0u32, 1], [36, 257], [u32::MAX, 1], [36, 1]] {
        let mut out = Vec::new();
        let data = header.map(u32::to_le_bytes).concat();
        assert!(export("test.usx", &"a".repeat(64), &data[..], &mut out).is_err());
        assert!(out.is_empty());
    }
}
