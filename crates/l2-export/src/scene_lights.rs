//! Offline conversion only. Keep source units and class defaults out of the shader.
use l2_world::terrain::reference::REFERENCE_ORIGIN;
use std::io::{self, Read, Write};

fn invalid() -> io::Error {
    io::Error::other("Invalid environment source")
}
pub(crate) fn compile(text: &str) -> io::Result<Vec<u8>> {
    let mut out = b"L2E1".to_vec();
    let count = u32::try_from(text.lines().count()).map_err(|_| invalid())?;
    if count > 4096 {
        return Err(invalid());
    }
    out.extend(count.to_le_bytes());
    for line in text.lines() {
        let values = line
            .split_ascii_whitespace()
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| invalid())?;
        let [x, y, z, r, b, h, s, kind, zone, ambient, corona] = values[..] else {
            return Err(invalid());
        };
        if !values.iter().all(|n| n.is_finite())
            || [x, y, z].iter().any(|n| n.abs() > 10_000_000.)
            || !(0.0..=4096.).contains(&r)
            || !(0.0..=100000.).contains(&b)
            || [h, s, kind, zone, ambient]
                .iter()
                .any(|n| n.fract() != 0. || !(0.0..=255.).contains(n))
            || !matches!(corona, 0. | 1.)
        {
            return Err(invalid());
        }
        let [ox, oy, oz] = REFERENCE_ORIGIN;
        for n in [(x - ox) / 100., (z - oz) / 100., (y - oy) / 100., r, b] {
            out.extend((n as f32).to_le_bytes());
        }
        out.extend([
            h as u8,
            s as u8,
            kind as u8,
            zone as u8,
            ambient as u8,
            corona as u8,
            0,
            0,
        ]);
    }
    Ok(out)
}
pub fn export() -> io::Result<()> {
    let mut text = String::new();
    io::stdin().take(1_048_577).read_to_string(&mut text)?;
    if text.len() > 1_048_576 {
        return Err(invalid());
    }
    io::stdout().write_all(&compile(&text)?)
}
#[test]
fn lights_keep_zone_and_use_the_same_origin_as_terrain() {
    let valid = "-81820 147756 200 15 140 25 100 1 3 80 0";
    let bytes = compile(valid).unwrap();
    assert_eq!(bytes.len(), 36);
    for (chunk, v) in bytes[8..20].chunks_exact(4).zip([1., 2., 3.]) {
        assert_eq!(f32::from_le_bytes(chunk.try_into().unwrap()), v);
    }
    assert_eq!(bytes[31], 3);
    assert!(compile(&valid.replace("140", "NaN")).is_err());
    assert!(compile(&valid.replace("25", "256")).is_err());
    assert!(compile(&valid.repeat(3)).is_err());
}
