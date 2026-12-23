//! CPU texture formats shared by package import and native editor tools.
mod png;
pub use png::{compressed_png, gray16_png, png};
pub mod ktx2;
mod mips;
pub mod release;
pub use mips::pyramid;

#[derive(Clone, Copy)]
pub enum Format {
    Indexed(i32),
    G16,
    Bgra8,
    Dxt1,
    Dxt3,
    Dxt5,
}
impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Indexed(_) => "P8",
            Self::G16 => "G16",
            Self::Bgra8 => "BGRA8",
            Self::Dxt1 => "DXT1",
            Self::Dxt3 => "DXT3",
            Self::Dxt5 => "DXT5",
        }
    }
    pub fn size(self, w: usize, h: usize) -> usize {
        match self {
            Self::Indexed(_) => w * h,
            Self::G16 => w * h * 2,
            Self::Bgra8 => w * h * 4,
            Self::Dxt1 => w.div_ceil(4) * h.div_ceil(4) * 8,
            _ => w.div_ceil(4) * h.div_ceil(4) * 16,
        }
    }
}
pub struct Mip<'a> {
    pub w: usize,
    pub h: usize,
    pub data: &'a [u8],
}

fn rgb565(x: u16) -> [u8; 4] {
    let scale = |n: u16, d: u16| ((n * 255 + d / 2) / d) as u8;
    [
        scale(x >> 11, 31),
        scale((x >> 5) & 63, 63),
        scale(x & 31, 31),
        255,
    ]
}
fn mix(a: u8, b: u8, k: u16, d: u16) -> u8 {
    ((u16::from(a) * (d - k) + u16::from(b) * k) / d) as u8
}
fn decode_block(block: &[u8], fmt: Format) -> [[u8; 4]; 16] {
    let colors = &block[block.len() - 8..];
    let a = u16::from_le_bytes([colors[0], colors[1]]);
    let b = u16::from_le_bytes([colors[2], colors[3]]);
    let indices = u32::from_le_bytes(colors[4..].try_into().unwrap());
    let (first, second) = (rgb565(a), rgb565(b));
    let blend = |k, d| std::array::from_fn(|i| mix(first[i], second[i], k, d));
    let palette = if matches!(fmt, Format::Dxt1) && a <= b {
        [first, second, blend(1, 2), [0; 4]]
    } else {
        [first, second, blend(1, 3), blend(2, 3)]
    };
    let alpha = u64::from_le_bytes(block[..8].try_into().unwrap());
    std::array::from_fn(|j| {
        let mut pixel = palette[((indices >> (2 * j)) & 3) as usize];
        pixel[3] = match fmt {
            Format::Dxt3 => ((alpha >> (4 * j)) & 15) as u8 * 17,
            Format::Dxt5 => {
                let (lo, hi) = (block[0], block[1]);
                match (alpha >> (16 + 3 * j)) & 7 {
                    0 => lo,
                    1 => hi,
                    6 if lo <= hi => 0,
                    7 if lo <= hi => 255,
                    i => mix(lo, hi, i as u16 - 1, if lo > hi { 7 } else { 5 }),
                }
            }
            _ => pixel[3],
        };
        pixel
    })
}
impl Mip<'_> {
    pub fn rgba(&self, fmt: Format, palette: Option<&[u8; 1024]>) -> Result<Vec<u8>, &'static str> {
        if self.w.max(self.h) > 4096 {
            return Err("preview pixel limit");
        }
        self.archive_rgba(fmt, palette)
    }
    /// Full archive output permits larger levels than interactive previews.
    pub fn archive_rgba(
        &self,
        fmt: Format,
        palette: Option<&[u8; 1024]>,
    ) -> Result<Vec<u8>, &'static str> {
        let Self { w, h, data } = *self;
        if w == 0 || h == 0 || w > 8192 || h > 8192 || data.len() != fmt.size(w, h) {
            return Err("preview pixel limit");
        }
        if matches!(fmt, Format::Indexed(_)) {
            let table = palette.ok_or("missing palette")?;
            let mut out = Vec::with_capacity(w * h * 4);
            for &index in data {
                let base = index as usize * 4;
                out.extend_from_slice(&table[base..base + 4]);
            }
            return Ok(out);
        }
        if matches!(fmt, Format::G16) {
            // Inspector only. The import stream keeps both bytes.
            return Ok(data
                .chunks_exact(2)
                .flat_map(|v| [v[1], v[1], v[1], 255])
                .collect());
        }
        if matches!(fmt, Format::Bgra8) {
            let mut pixels = data.to_vec();
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            return Ok(pixels);
        }
        let mut pixels = vec![0; w * h * 4];
        let cols = w.div_ceil(4);
        for (i, b) in data.chunks_exact(fmt.size(4, 4)).enumerate() {
            for (j, pixel) in decode_block(b, fmt).iter().enumerate() {
                let x = i % cols * 4 + j % 4;
                let y = i / cols * 4 + j / 4;
                if x < w && y < h {
                    let off = (y * w + x) * 4;
                    pixels[off..off + 4].copy_from_slice(pixel);
                }
            }
        }
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alpha_and_color_modes() {
        let mut block = [0u8; 16];
        block[12] = 0b1110_0100;
        block[10..12].copy_from_slice(&0xf800u16.to_le_bytes());
        let pixels = decode_block(&block[8..], Format::Dxt1);
        assert_eq!(pixels[2], [127, 0, 0, 255]);
        assert_eq!(pixels[3], [0; 4]);
        block[1] = 0x53;
        assert_eq!(decode_block(&block, Format::Dxt3)[3], [170, 0, 0, 85]);
        block[2] = 6 | (7 << 3);
        let pixels = decode_block(&block, Format::Dxt5);
        assert_eq!((pixels[0][3], pixels[1][3]), (0, 255));
        block[0] = 255;
        block[1] = 0;
        assert_eq!(decode_block(&block, Format::Dxt5)[1][3], 36);
    }
}

pub mod animation;
pub mod stream;
