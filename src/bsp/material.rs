use super::polygon::Surface;
/// Unnormalized source texture coordinates; texture dimensions and pan are external.
pub fn source_uv(s: &Surface, p: [f64; 3]) -> Option<[f64; 2]> {
    let d: [f64; 3] = std::array::from_fn(|i| p[i] - s.base[i]);
    let uv = [
        (0..3).map(|i| d[i] * s.texture_u[i]).sum::<f64>(),
        (0..3).map(|i| d[i] * s.texture_v[i]).sum::<f64>(),
    ];
    uv.iter().all(|x| x.is_finite()).then_some(uv)
}

#[derive(Debug, PartialEq)]
pub struct Binding {
    pub texture: String,
    pub size: [f32; 2],
}
pub type Catalog = std::collections::BTreeMap<i32, Binding>;
/// BMT1: material reference, width, height, asset-relative texture path.
pub fn decode_catalog(bytes: &[u8]) -> Result<Catalog, &'static str> {
    if bytes.len() > 1024 * 1024 {
        return Err("catalog limit");
    }
    let mut lines = std::str::from_utf8(bytes)
        .map_err(|_| "invalid UTF8")?
        .lines();
    if lines.next() != Some("BMT1") {
        return Err("invalid catalog header");
    }
    let mut out = Catalog::new();
    for line in lines {
        let mut fields = line.split_ascii_whitespace();
        let id = fields
            .next()
            .ok_or("missing id")?
            .parse::<i32>()
            .map_err(|_| "invalid id")?;
        let mut size = [0.; 2];
        for v in &mut size {
            let n = fields
                .next()
                .ok_or("missing size")?
                .parse::<u32>()
                .map_err(|_| "invalid size")?;
            if n == 0 || n > 16384 {
                return Err("size limit");
            }
            *v = n as f32;
        }
        let texture = fields.next().ok_or("missing texture")?;
        if fields.next().is_some()
            || !texture.starts_with("world/bsp/textures/")
            || !texture.split('/').all(|s| {
                !s.is_empty()
                    && s != "."
                    && s != ".."
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            })
            || !texture.ends_with(".png")
        {
            return Err("invalid texture path");
        }
        if out
            .insert(
                id,
                Binding {
                    texture: texture.into(),
                    size,
                },
            )
            .is_some()
            || out.len() > 10000
        {
            return Err("duplicate or excess material");
        }
    }
    Ok(out)
}
#[cfg(test)]
#[test]
fn catalog_validation() {
    let c = decode_catalog(b"BMT1\n-7 256 512 world/bsp/textures/stone.png\n").unwrap();
    assert_eq!(c[&-7].size, [256., 512.]);
    assert!(decode_catalog(b"BMT1\n-7 0 512 world/bsp/textures/stone.png").is_err());
    assert!(decode_catalog(b"BMT1\n-7 1 1 world/bsp/textures/../stone.png").is_err());
    assert!(
        decode_catalog(b"BMT1\n1 1 1 world/bsp/textures/a.png\n1 1 1 world/bsp/textures/b.png")
            .is_err()
    );
}
