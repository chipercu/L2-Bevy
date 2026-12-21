//! Versioned, lossless transport for prepared reference chunk meshes.
//! Canonical L2H1 heightfields remain the source of truth.
use super::reference::ReferenceMesh;

/// Non-cryptographic fingerprint for detecting accidental cache changes.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

#[test]
fn fingerprint_vectors() {
    assert_eq!(fingerprint(b""), 0xcbf29ce484222325);
    assert_eq!(fingerprint(b"hello"), 0xa430d84680aabd0b);
    assert_ne!(fingerprint(b"hello"), fingerprint(b"Hello"));
}

const MAGIC: &[u8; 4] = b"L2C1";
const HEADER: usize = 12;
const MAX_VERTICES: usize = 65 * 65;
const MAX_INDICES: usize = 64 * 64 * 6;

pub fn encode(mesh: &ReferenceMesh) -> Option<Vec<u8>> {
    let n = mesh.positions.len();
    let k = mesh.indices.len();
    if n == 0
        || n > MAX_VERTICES
        || k > MAX_INDICES
        || k % 3 != 0
        || mesh.normals.len() != n
        || mesh.uv.len() != n
        || mesh.indices.iter().any(|&i| i as usize >= n)
        || mesh
            .positions
            .iter()
            .flatten()
            .chain(mesh.normals.iter().flatten())
            .chain(mesh.uv.iter().flatten())
            .any(|v| !v.is_finite())
    {
        return None;
    }
    let mut out = Vec::with_capacity(HEADER + n * 32 + k * 4);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&(k as u32).to_le_bytes());
    for i in 0..n {
        for v in mesh.positions[i]
            .into_iter()
            .chain(mesh.normals[i])
            .chain(mesh.uv[i])
        {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    for i in &mesh.indices {
        out.extend_from_slice(&i.to_le_bytes());
    }
    Some(out)
}

pub fn decode(data: &[u8]) -> Option<ReferenceMesh> {
    if data.len() < HEADER || &data[..4] != MAGIC {
        return None;
    }
    let n = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
    let k = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
    if n == 0
        || n > MAX_VERTICES
        || k > MAX_INDICES
        || k % 3 != 0
        || data.len() != HEADER + n * 32 + k * 4
    {
        return None;
    }
    let mut mesh = ReferenceMesh {
        positions: Vec::with_capacity(n),
        normals: Vec::with_capacity(n),
        uv: Vec::with_capacity(n),
        indices: Vec::with_capacity(k),
    };
    for vertex in data[HEADER..HEADER + n * 32].chunks_exact(32) {
        let mut v = [0.; 8];
        for (i, bytes) in vertex.chunks_exact(4).enumerate() {
            v[i] = f32::from_le_bytes(bytes.try_into().ok()?);
            if !v[i].is_finite() {
                return None;
            }
        }
        mesh.positions.push([v[0], v[1], v[2]]);
        mesh.normals.push([v[3], v[4], v[5]]);
        mesh.uv.push([v[6], v[7]]);
    }
    for bytes in data[HEADER + n * 32..].chunks_exact(4) {
        let i = u32::from_le_bytes(bytes.try_into().ok()?);
        if i as usize >= n {
            return None;
        }
        mesh.indices.push(i);
    }
    Some(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{
        chunk::Window,
        format::Heightfield,
        reference::{self, GeometryOptions, REFERENCE_ORIGIN},
        surface,
    };

    #[test]
    fn real_chunks_roundtrip_and_reject_corruption() {
        for data in [
            include_bytes!("../../../../assets/world/regions/17_22/terrain/height.bin").as_slice(),
            include_bytes!("../../../../assets/world/regions/17_23/terrain/height.bin").as_slice(),
        ] {
            let field = Heightfield::decode(data).unwrap();
            let opts = GeometryOptions {
                apply_yaw: false,
                show_hidden: false,
            };
            let mut reference = reference::build_with(&field, REFERENCE_ORIGIN, opts).unwrap();
            surface::unify(std::slice::from_mut(&mut reference));
            for tile in Window::catalog(&field, opts) {
                let mesh = tile.mesh(&field, &reference.normals, opts);
                let bytes = encode(&mesh).unwrap();
                let restored = decode(&bytes).unwrap();
                assert_eq!(encode(&restored).unwrap(), bytes);
                assert!(decode(&bytes[..bytes.len() - 1]).is_none());
                let mut corrupt = bytes.clone();
                corrupt[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
                assert!(decode(&corrupt).is_none());
                corrupt = bytes.clone();
                corrupt[12..16].copy_from_slice(&f32::NAN.to_le_bytes());
                assert!(decode(&corrupt).is_none());
            }
        }
    }
}
