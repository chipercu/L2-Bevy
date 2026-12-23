use super::{
    brush::Brush,
    polygon::{Polygon, Surface},
};
struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], &'static str> {
        let (head, tail) = self.0.split_at_checked(N).ok_or("truncated BSP1")?;
        self.0 = tail;
        Ok(head.try_into().unwrap())
    }
    fn u(&mut self) -> Result<u32, &'static str> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn i(&mut self) -> Result<i32, &'static str> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    fn vec(&mut self) -> Result<[f64; 3], &'static str> {
        let mut v = [0.; 3];
        for x in &mut v {
            *x = f64::from_le_bytes(self.take()?);
            if !x.is_finite() {
                return Err("nonfinite vector");
            }
        }
        Ok(v)
    }
}
/// Raw UE source units; caller must resolve transforms and operations separately.
pub fn decode_geometry(bytes: &[u8]) -> Result<Vec<Brush>, &'static str> {
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("BSP1 size limit");
    }
    let mut r = Reader(bytes);
    if &r.take::<4>()? != b"BSP1" {
        return Err("invalid BSP1 magic");
    }
    let count = r.u()? as usize;
    if count == 0 || count > 10000 || count > r.0.len() / 20 {
        return Err("invalid brush count");
    }
    let mut out = Vec::new();
    let mut refs = std::collections::BTreeSet::new();
    let mut prev = None;
    for _ in 0..count {
        let id = r.i()?;
        let order = r.u()? as usize;
        if id <= 0 || !refs.insert(id) || prev.is_some_and(|p| p >= order) {
            return Err("invalid brush identity");
        }
        prev = Some(order);
        let present = r.u()?;
        let raw = r.i()?;
        let raw_operation = match (present, raw) {
            (0, 0) => None,
            (1, v) => Some(v),
            _ => return Err("invalid operation tag"),
        };
        let n = r.u()? as usize;
        if n == 0 || n > 100000 || n > r.0.len() / 180 {
            return Err("invalid polygon count");
        }
        let mut polygons = Vec::new();
        for index in 0..n {
            let material_ref = r.i()?;
            let flags = r.u()?;
            let nv = r.u()? as usize;
            if !(3..=4096).contains(&nv) || r.0.len() < 96 + 24 * nv {
                return Err("invalid vertex count");
            }
            let surface = Surface {
                brush_ref: id,
                polygon_index: index as u32,
                material_ref,
                flags,
                base: r.vec()?,
                normal: r.vec()?,
                texture_u: r.vec()?,
                texture_v: r.vec()?,
            };
            let mut vertices = Vec::with_capacity(nv);
            for _ in 0..nv {
                vertices.push(r.vec()?);
            }
            polygons.push(Polygon { surface, vertices });
        }
        out.push(Brush {
            source_ref: id,
            order_index: order,
            raw_operation,
            polygons,
        });
    }
    if !r.0.is_empty() {
        return Err("trailing BSP1 bytes");
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut b = b"BSP1".to_vec();
        for v in [1i32, 7, 0, 1, 2, 1, -9, 4, 3] {
            b.extend(v.to_le_bytes());
        }
        for v in [
            0f64, 0., 0., 0., 0., 1., 1., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 1., 0.,
        ] {
            b.extend(v.to_le_bytes());
        }
        b
    }
    #[test]
    fn decode_and_reject() {
        let b = fixture();
        let x = decode_geometry(&b).unwrap();
        assert_eq!(x[0].source_ref, 7);
        assert_eq!(x[0].raw_operation, Some(2));
        assert_eq!(x[0].polygons[0].surface.material_ref, -9);
        for n in 0..b.len() {
            assert!(decode_geometry(&b[..n]).is_err());
        }
        let mut extra = b.clone();
        extra.push(0);
        assert!(decode_geometry(&extra).is_err());
        let mut bad = b;
        bad[40..48].copy_from_slice(&f64::NAN.to_le_bytes());
        assert!(decode_geometry(&bad).is_err());
    }
}

#[cfg(test)]
#[test]
fn bsp1_encoder_fixture() {
    let Some(path) = std::env::var_os("BSP1_FIXTURE") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let b = decode_geometry(&bytes).unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(
        (b[0].source_ref, b[0].order_index, b[0].raw_operation),
        (7, 0, Some(2))
    );
    assert_eq!(
        (b[1].source_ref, b[1].order_index, b[1].raw_operation),
        (8, 3, None)
    );
    let p = &b[0].polygons[0];
    assert_eq!(p.surface.material_ref, -9);
    assert_eq!(p.surface.flags, 4);
    assert_eq!(p.surface.normal, [0., 0., 1.]);
    assert_eq!(p.surface.texture_u, [1., 0., 0.]);
    assert_eq!(p.surface.texture_v, [0., 1., 0.]);
    assert_eq!(p.vertices, vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    assert_eq!(b[1].polygons[0].surface.material_ref, -10);
}
