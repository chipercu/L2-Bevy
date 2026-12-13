//! L2H1 v2 wire format. Independent of Bevy and rendering conventions.
use std::fmt;

pub const HEADER_SIZE: usize = 40;
pub const FLAG_VISIBILITY: u16 = 1;
pub const FLAG_EDGE_TURN: u16 = 2;
pub const FLAG_INVERTED: u16 = 4;
// Provisional safety budget per region, including header and bitmaps.
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct HeightfieldHeader {
    pub version: u16,
    pub width: u16,
    pub height: u16,
    pub flags: u16,
    pub origin: [f32; 3],
    pub scale: [f32; 3],
    pub yaw: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Heightfield {
    header: HeightfieldHeader,
    samples: Vec<u16>,
    visibility: Option<Vec<u8>>,
    edge_turn: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeightfieldError {
    InvalidHeader,
    InvalidMagic,
    UnsupportedVersion(u16),
    InvalidDimensions,
    UnknownFlags(u16),
    InvalidParameters,
    SizeLimit,
    InvalidFileSize { expected: usize, actual: usize },
}
impl fmt::Display for HeightfieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "L2H1: {self:?}")
    }
}
impl std::error::Error for HeightfieldError {}

impl Heightfield {
    pub fn decode(bytes: &[u8]) -> Result<Self, HeightfieldError> {
        use HeightfieldError::*;
        if bytes.len() < 6 {
            return Err(InvalidHeader);
        }
        if &bytes[..4] != b"L2H1" {
            return Err(InvalidMagic);
        }
        let u16_at = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let version = u16_at(4);
        if version != 2 {
            return Err(UnsupportedVersion(version));
        }
        if bytes.len() < HEADER_SIZE {
            return Err(InvalidHeader);
        }
        let width = u16_at(6);
        let height = u16_at(8);
        let flags = u16_at(10);
        if width < 2 || height < 2 {
            return Err(InvalidDimensions);
        }
        if flags & !7 != 0 {
            return Err(UnknownFlags(flags & !7));
        }
        let f32_at = |i: usize| f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let origin = [f32_at(12), f32_at(16), f32_at(20)];
        let scale = [f32_at(24), f32_at(28), f32_at(32)];
        if !origin.iter().chain(scale.iter()).all(|v| v.is_finite()) {
            return Err(InvalidParameters);
        }
        let yaw = i32::from_le_bytes(bytes[36..40].try_into().unwrap());
        let w = usize::from(width);
        let h = usize::from(height);
        let sample_bytes = w
            .checked_mul(h)
            .and_then(|n| n.checked_mul(2))
            .ok_or(SizeLimit)?;
        let bitmap_bytes = (w - 1).checked_mul(h - 1).ok_or(SizeLimit)?.div_ceil(8);
        let bitmap_count =
            (flags & FLAG_VISIBILITY != 0) as usize + (flags & FLAG_EDGE_TURN != 0) as usize;
        let expected = HEADER_SIZE
            .checked_add(sample_bytes)
            .and_then(|n| {
                bitmap_bytes
                    .checked_mul(bitmap_count)
                    .and_then(|b| n.checked_add(b))
            })
            .ok_or(SizeLimit)?;
        if expected > MAX_FILE_BYTES || bytes.len() > MAX_FILE_BYTES {
            return Err(SizeLimit);
        }
        if bytes.len() != expected {
            return Err(InvalidFileSize {
                expected,
                actual: bytes.len(),
            });
        }
        let mut cursor = HEADER_SIZE + sample_bytes;
        let samples = bytes[HEADER_SIZE..cursor]
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect();
        let mut bitmap = |flag| {
            if flags & flag == 0 {
                return None;
            }
            let data = bytes[cursor..cursor + bitmap_bytes].to_vec();
            cursor += bitmap_bytes;
            Some(data)
        };
        let visibility = bitmap(FLAG_VISIBILITY);
        let edge_turn = bitmap(FLAG_EDGE_TURN);
        Ok(Self {
            header: HeightfieldHeader {
                version,
                width,
                height,
                flags,
                origin,
                scale,
                yaw,
            },
            samples,
            visibility,
            edge_turn,
        })
    }
    pub fn header(&self) -> &HeightfieldHeader {
        &self.header
    }
    pub fn samples(&self) -> &[u16] {
        &self.samples
    }
    pub fn width(&self) -> usize {
        self.header.width.into()
    }
    pub fn height(&self) -> usize {
        self.header.height.into()
    }
    pub fn quads_x(&self) -> usize {
        self.width() - 1
    }
    pub fn quads_y(&self) -> usize {
        self.height() - 1
    }
    pub fn inverted(&self) -> bool {
        self.header.flags & FLAG_INVERTED != 0
    }
    pub fn sample(&self, x: usize, y: usize) -> Option<u16> {
        if x >= self.width() || y >= self.height() {
            return None;
        }
        self.samples.get(y * self.width() + x).copied()
    }
    pub fn height_ue(&self, x: usize, y: usize) -> Option<f64> {
        Some(
            f64::from(self.header.origin[2])
                + (f64::from(self.sample(x, y)?) - 32768.0) * f64::from(self.header.scale[2])
                    / 256.0,
        )
    }
    fn quad_index(&self, x: usize, y: usize) -> Option<usize> {
        if x >= self.quads_x() || y >= self.quads_y() {
            return None;
        }
        Some(y * self.quads_x() + x)
    }
    fn bit(data: Option<&[u8]>, index: usize, default: bool) -> bool {
        data.map_or(default, |b| b[index / 8] & (1 << (index % 8)) != 0)
    }
    pub fn quad_visible(&self, x: usize, y: usize) -> Option<bool> {
        Some(Self::bit(
            self.visibility.as_deref(),
            self.quad_index(x, y)?,
            true,
        ))
    }
    pub fn quad_edge_turned(&self, x: usize, y: usize) -> Option<bool> {
        Some(Self::bit(
            self.edge_turn.as_deref(),
            self.quad_index(x, y)?,
            false,
        ))
    }
}
