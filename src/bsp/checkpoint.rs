//! Intermediate CSG checkpoint; caller supplies verified input/build identity.
use super::polygon::{Polygon, Surface};
pub struct Checkpoint {
    pub identity: [u8; 32],
    pub step: u32,
    pub remaining: u32,
    pub groups: Vec<Vec<Polygon>>,
}
const LIMIT: usize = 64 * 1024 * 1024;
pub fn encode(c: &Checkpoint) -> Result<Vec<u8>, &'static str> {
    let mut out = b"BSC1".to_vec();
    out.extend(c.identity);
    out.extend(c.step.to_le_bytes());
    out.extend(c.remaining.to_le_bytes());
    let count = u32::try_from(c.groups.len()).map_err(|_| "group count")?;
    out.extend(count.to_le_bytes());
    for g in &c.groups {
        if g.is_empty() {
            return Err("empty group");
        }
        out.extend(
            u32::try_from(g.len())
                .map_err(|_| "polygon count")?
                .to_le_bytes(),
        );
        for p in g {
            if !p.validate_convex(1e-8) || p.vertices.len() > 4096 {
                return Err("invalid checkpoint polygon");
            }
            let s = &p.surface;
            for x in [
                s.brush_ref as u32,
                s.polygon_index,
                s.material_ref as u32,
                s.flags,
                p.vertices.len() as u32,
            ] {
                out.extend(x.to_le_bytes());
            }
            for v in [s.base, s.normal, s.texture_u, s.texture_v]
                .iter()
                .chain(&p.vertices)
            {
                for x in v {
                    if !x.is_finite() {
                        return Err("nonfinite checkpoint");
                    }
                    out.extend(x.to_le_bytes());
                }
            }
            if out.len() > LIMIT {
                return Err("checkpoint size");
            }
        }
    }
    Ok(out)
}
pub fn decode(bytes: &[u8], identity: [u8; 32]) -> Result<Checkpoint, &'static str> {
    if bytes.len() > LIMIT || bytes.len() < 48 || &bytes[..4] != b"BSC1" || bytes[4..36] != identity
    {
        return Err("checkpoint identity or size");
    }
    let mut pos = 36usize;
    fn take<const N: usize>(b: &[u8], p: &mut usize) -> Result<[u8; N], &'static str> {
        let end = p.checked_add(N).ok_or("checkpoint overflow")?;
        let v = b
            .get(*p..end)
            .ok_or("truncated checkpoint")?
            .try_into()
            .unwrap();
        *p = end;
        Ok(v)
    }
    fn u(b: &[u8], p: &mut usize) -> Result<u32, &'static str> {
        Ok(u32::from_le_bytes(take(b, p)?))
    }
    fn vec3(b: &[u8], p: &mut usize) -> Result<[f64; 3], &'static str> {
        let mut v = [0.; 3];
        for x in &mut v {
            *x = f64::from_le_bytes(take(b, p)?);
            if !x.is_finite() {
                return Err("nonfinite checkpoint");
            }
        }
        Ok(v)
    }
    let step = u(bytes, &mut pos)?;
    let remaining = u(bytes, &mut pos)?;
    let count = u(bytes, &mut pos)?;
    if step > 10000 || remaining > 10000000 || count > 10000 {
        return Err("checkpoint limits");
    }
    let mut groups = Vec::new();
    for _ in 0..count {
        let n = u(bytes, &mut pos)? as usize;
        if n == 0 || n > (bytes.len() - pos) / 188 {
            return Err("checkpoint polygon count");
        }
        let mut g = Vec::new();
        for _ in 0..n {
            let brush_ref = u(bytes, &mut pos)? as i32;
            let polygon_index = u(bytes, &mut pos)?;
            let material_ref = u(bytes, &mut pos)? as i32;
            let flags = u(bytes, &mut pos)?;
            let nv = u(bytes, &mut pos)? as usize;
            if brush_ref <= 0 || !(3..=4096).contains(&nv) {
                return Err("checkpoint polygon limits");
            }
            let surface = Surface {
                brush_ref,
                polygon_index,
                material_ref,
                flags,
                base: vec3(bytes, &mut pos)?,
                normal: vec3(bytes, &mut pos)?,
                texture_u: vec3(bytes, &mut pos)?,
                texture_v: vec3(bytes, &mut pos)?,
            };
            let mut vertices = Vec::new();
            for _ in 0..nv {
                vertices.push(vec3(bytes, &mut pos)?);
            }
            let p = Polygon { vertices, surface };
            if !p.validate_convex(1e-8) {
                return Err("invalid checkpoint polygon");
            }
            g.push(p);
        }
        groups.push(g);
    }
    if pos != bytes.len() {
        return Err("checkpoint trailing bytes");
    }
    Ok(Checkpoint {
        identity,
        step,
        remaining,
        groups,
    })
}
#[cfg(test)]
#[test]
fn empty_state_roundtrip_and_rejection() {
    let c = Checkpoint {
        identity: [7; 32],
        step: 2,
        remaining: 100,
        groups: vec![],
    };
    let b = encode(&c).unwrap();
    assert_eq!(decode(&b, [7; 32]).unwrap().step, 2);
    assert!(decode(&b, [8; 32]).is_err());
    assert!(decode(&b[..47], [7; 32]).is_err());
}
