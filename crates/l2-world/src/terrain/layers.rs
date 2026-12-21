//! Regional L2T1 descriptors. Layer order is also the RGBA mask channel order.
use std::io::{Error, ErrorKind, Result};

pub const MAX_LAYERS: usize = 8;
pub const START_REGIONS: [[i32; 2]; 2] = [[17, 22], [17, 23]];

pub fn directory([x, y]: [i32; 2]) -> String {
    format!("world/regions/{x}_{y}/terrain")
}

#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub slice: u32,
    pub uv: [f32; 4],
    pub effect: [[f32; 4]; 8],
}

#[derive(Debug)]
pub struct Layers {
    pub region: [i32; 2],
    pub diffuse_depth: u32,
    pub entries: Vec<Layer>,
}

fn invalid() -> Error {
    Error::new(
        ErrorKind::InvalidData,
        "Invalid terrain layer descriptor (L2T1)",
    )
}

impl Layers {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let extended = bytes.starts_with(b"L2T2");
        let stride = if extended { 148 } else { 20 };
        if bytes.len() < 20 || (!extended && &bytes[..4] != b"L2T1") {
            return Err(invalid());
        }
        let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let region = [u32_at(4) as i32, u32_at(8) as i32];
        let diffuse_depth = u32_at(12);
        let count = u32_at(16) as usize;
        if !(1..=MAX_LAYERS).contains(&count)
            || bytes.len() != 20 + count * stride
            || diffuse_depth == 0
        {
            return Err(invalid());
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let offset = 20 + i * stride;
            let slice = u32_at(offset);
            let uv = std::array::from_fn(|j| f32::from_bits(u32_at(offset + 4 + 4 * j)));
            if slice >= diffuse_depth || !uv.iter().all(|x| x.is_finite()) {
                return Err(invalid());
            }
            let mut effect = [[0.; 4]; 8];
            if extended {
                effect = std::array::from_fn(|k| {
                    std::array::from_fn(|j| f32::from_bits(u32_at(offset + 20 + k * 16 + j * 4)))
                });
                let [mode, start, n, _] = effect[0];
                if !effect
                    .iter()
                    .flatten()
                    .all(|v| v.is_finite() && v.abs() < 1_000_000.)
                    || diffuse_depth > 128
                    || n.fract() != 0.
                    || n < 1.
                    || n > (diffuse_depth - slice) as f32
                    || !match mode {
                        -20. | -21. => n == 2.,
                        -12. | -13. | 0. => n == 1.,
                        fps => {
                            fps > 0.
                                && fps <= 240.
                                && start.fract() == 0.
                                && start >= -1.
                                && start < n
                        }
                    }
                {
                    return Err(invalid());
                }
            }
            entries.push(Layer { slice, uv, effect });
        }
        Ok(Self {
            region,
            diffuse_depth,
            entries,
        })
    }
}

#[test]
fn terrain_effects_are_bounded_by_the_palette() {
    let mut bytes = vec![0; 168];
    bytes[..4].copy_from_slice(b"L2T2");
    bytes[12] = 4;
    bytes[16] = 1;
    bytes[20] = 2;
    bytes[40..44].copy_from_slice(&12f32.to_le_bytes());
    bytes[48..52].copy_from_slice(&2f32.to_le_bytes());
    assert_eq!(Layers::decode(&bytes).unwrap().entries[0].effect[0][0], 12.);
    assert!(Layers::decode(&bytes[..167]).is_err());
    bytes[20] = 3;
    assert!(Layers::decode(&bytes).is_err());
    bytes[20] = 0;
    bytes[60..64].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(Layers::decode(&bytes).is_err());
}
