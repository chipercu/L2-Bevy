//! Strict BSM1 decoder for standalone worker results.
use super::{edit::RebuiltMeshes, mesh::RenderBuffers};
pub fn decode(bytes: &[u8]) -> Result<RebuiltMeshes, &'static str> {
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("BSM1 size limit");
    }
    let mut rest = bytes;
    fn take<const N: usize>(r: &mut &[u8]) -> Result<[u8; N], &'static str> {
        let (a, b) = r.split_at_checked(N).ok_or("truncated BSM1")?;
        *r = b;
        Ok(a.try_into().unwrap())
    }
    if &take::<4>(&mut rest)? != b"BSM1" {
        return Err("invalid BSM1 magic");
    }
    let count = u32::from_le_bytes(take(&mut rest)?) as usize;
    if count > rest.len() / 12 {
        return Err("invalid batch count");
    }
    let mut out = RebuiltMeshes::new();
    fn vectors<const N: usize>(r: &mut &[u8], n: usize) -> Result<Vec<[f32; N]>, &'static str> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let mut v = [0.; N];
            for x in &mut v {
                *x = f32::from_le_bytes(take(r)?);
                if !x.is_finite() {
                    return Err("nonfinite mesh attribute");
                }
            }
            out.push(v);
        }
        Ok(out)
    }
    for _ in 0..count {
        let id = i32::from_le_bytes(take(&mut rest)?);
        let n = u32::from_le_bytes(take(&mut rest)?) as usize;
        let i = u32::from_le_bytes(take(&mut rest)?) as usize;
        if n == 0 || i == 0 || i % 3 != 0 || 32 * n as u64 + 4 * i as u64 > rest.len() as u64 {
            return Err("invalid batch size");
        }
        let positions = vectors(&mut rest, n)?;
        let normals = vectors(&mut rest, n)?;
        let uv = vectors(&mut rest, n)?;
        if normals
            .iter()
            .any(|v: &[f32; 3]| v.iter().all(|x| *x == 0.))
        {
            return Err("zero normal");
        }
        let mut indices = Vec::with_capacity(i);
        for _ in 0..i {
            let v = u32::from_le_bytes(take(&mut rest)?);
            if v as usize >= n {
                return Err("invalid mesh index");
            }
            indices.push(v);
        }
        if out
            .insert(
                id,
                RenderBuffers {
                    positions,
                    normals,
                    uv,
                    indices,
                },
            )
            .is_some()
        {
            return Err("duplicate material");
        }
    }
    if !rest.is_empty() {
        return Err("trailing BSM1 bytes");
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_validation() {
        let mut b = b"BSM1".to_vec();
        for x in [1i32, -7, 3, 3] {
            b.extend(x.to_le_bytes());
        }
        for x in [
            0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1.,
            0., 0., 1.,
        ] {
            b.extend(x.to_le_bytes());
        }
        for x in [0u32, 1, 2] {
            b.extend(x.to_le_bytes());
        }
        let m = decode(&b).unwrap();
        assert_eq!(m[&-7].indices, vec![0, 1, 2]);
        for n in 0..b.len() {
            assert!(decode(&b[..n]).is_err());
        }
        let mut bad = b.clone();
        let n = bad.len();
        bad[n - 4..].copy_from_slice(&3u32.to_le_bytes());
        assert!(decode(&bad).is_err());
        b.push(0);
        assert!(decode(&b).is_err());
        assert!(decode(b"BSM1\0\0\0\0").unwrap().is_empty());
    }
}

pub fn encode(meshes: &RebuiltMeshes) -> Result<Vec<u8>, &'static str> {
    let mut out = b"BSM1".to_vec();
    out.extend(
        u32::try_from(meshes.len())
            .map_err(|_| "batch count")?
            .to_le_bytes(),
    );
    for (&id, m) in meshes {
        let n = u32::try_from(m.positions.len()).map_err(|_| "vertex count")?;
        let i = u32::try_from(m.indices.len()).map_err(|_| "index count")?;
        if m.normals.len() != n as usize
            || m.uv.len() != n as usize
            || out.len() as u64 + 12 + 32 * n as u64 + 4 * i as u64 > 64 * 1024 * 1024
        {
            return Err("mesh output limit");
        }
        out.extend(id.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(i.to_le_bytes());
        for v in m
            .positions
            .iter()
            .flatten()
            .chain(m.normals.iter().flatten())
            .chain(m.uv.iter().flatten())
        {
            out.extend(v.to_le_bytes());
        }
        for v in &m.indices {
            out.extend(v.to_le_bytes());
        }
    }
    decode(&out)?;
    Ok(out)
}
#[cfg(test)]
#[test]
fn empty_roundtrip() {
    assert_eq!(encode(&RebuiltMeshes::new()).unwrap(), b"BSM1\0\0\0\0");
}
