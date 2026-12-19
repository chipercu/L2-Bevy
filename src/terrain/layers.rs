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
        if bytes.len() < 20 || &bytes[..4] != b"L2T1" {
            return Err(invalid());
        }
        let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let region = [u32_at(4) as i32, u32_at(8) as i32];
        let diffuse_depth = u32_at(12);
        let count = u32_at(16) as usize;
        if !(1..=MAX_LAYERS).contains(&count)
            || bytes.len() != 20 + count * 20
            || diffuse_depth == 0
        {
            return Err(invalid());
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let offset = 20 + i * 20;
            let slice = u32_at(offset);
            let uv = std::array::from_fn(|j| f32::from_bits(u32_at(offset + 4 + 4 * j)));
            if slice >= diffuse_depth || !uv.iter().all(|x| x.is_finite()) {
                return Err(invalid());
            }
            entries.push(Layer { slice, uv });
        }
        Ok(Self {
            region,
            diffuse_depth,
            entries,
        })
    }
}
