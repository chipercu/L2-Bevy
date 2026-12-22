//! GPU release profiles. The original lossless KTX2 always remains the fallback.
use std::io::{Error, Result};
fn check(ok: bool) -> Result<()> {
    ok.then_some(())
        .ok_or_else(|| Error::other("Invalid release KTX2"))
}
fn word(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
fn index(b: &[u8], i: usize) -> usize {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) as usize
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Profile {
    Bc1,
    Bc5,
    Bc7,
    Astc,
    Etc,
}
impl Profile {
    pub fn target(self) -> &'static str {
        match self {
            Self::Bc1 => "bc1",
            Self::Bc5 => "bc5",
            Self::Bc7 => "bc7",
            Self::Astc => "astc",
            Self::Etc => "etc-rgba",
        }
    }
    pub fn path(self) -> &'static str {
        match self {
            Self::Bc1 | Self::Bc7 => "desktop/bc",
            Self::Bc5 => "desktop/bc5",
            Self::Astc => "mobile/astc",
            Self::Etc => "mobile/etc2",
        }
    }
    fn format(self, srgb: bool) -> usize {
        let s = usize::from(srgb);
        match self {
            Self::Bc1 => 131 + s,
            Self::Bc5 => 141,
            Self::Bc7 => 145 + s,
            Self::Astc => 157 + s,
            Self::Etc => 151 + s,
        }
    }
}
pub struct Source<'a> {
    bytes: &'a [u8],
    levels: usize,
}
impl<'a> Source<'a> {
    pub fn parse(b: &'a [u8]) -> Result<Self> {
        check(
            b.len() >= 104
                && b.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n")
                && matches!(word(b, 12), 37 | 43)
                && word(b, 36) == 1
                && word(b, 28) == 0,
        )?;
        let levels = word(b, 40);
        check(
            (1..=13).contains(&levels)
                && b.len() >= 80 + 24 * levels
                && (1..=16384).contains(&word(b, 20))
                && (1..=16384).contains(&word(b, 24))
                && word(b, 32) <= 2048,
        )?;
        Ok(Self { bytes: b, levels })
    }
    fn opaque(&self) -> Result<bool> {
        let b = self.bytes;
        if word(b, 44) != 2 {
            return Ok(false);
        }
        for i in 0..self.levels {
            let p = 80 + 24 * i;
            let at = index(b, p);
            let n = index(b, p + 8);
            check(at <= b.len() && n <= b.len() - at)?;
            let pixels = zstd::bulk::decompress(&b[at..at + n], 64 << 20)?;
            check(!pixels.is_empty() && pixels.len() % 4 == 0)?;
            if pixels.chunks_exact(4).any(|p| p[3] != 255) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    pub fn profiles(&self, usage: &str) -> Result<Vec<Profile>> {
        if word(self.bytes, 20) % 4 != 0 || word(self.bytes, 24) % 4 != 0 {
            return Ok(vec![]);
        }
        let desktop = match usage {
            "normal" => Profile::Bc5,
            "color" if self.opaque()? => Profile::Bc1,
            _ => Profile::Bc7,
        };
        Ok(vec![desktop, Profile::Astc, Profile::Etc])
    }
    pub fn verify(&self, b: &[u8], target: Profile) -> Result<()> {
        let src = self.bytes;
        let header = 80 + 24 * self.levels;
        check(
            b.len() >= header
                && b[..12] == src[..12]
                && b[20..44] == src[20..44]
                && word(b, 12) == target.format(word(src, 12) == 43)
                && word(b, 44) == 0,
        )?;
        let mut end = b.len();
        for i in 0..self.levels {
            let p = 80 + 24 * i;
            let at = index(b, p);
            let blocks = |offset| (word(b, offset) >> i).max(1).div_ceil(4);
            let n = word(b, 32).max(1)
                * blocks(20)
                * blocks(24)
                * if target == Profile::Bc1 { 8 } else { 16 };
            check(
                at >= header
                    && at <= end
                    && n <= end - at
                    && index(b, p + 8) == n
                    && index(b, p + 16) == n,
            )?;
            end = at;
        }
        Ok(())
    }
}
#[test]
fn invalid_release_inputs() {
    for n in [0, 12, 103, 104, 108] {
        assert!(Source::parse(&vec![0; n]).is_err())
    }
}

#[test]
fn reject_overlapping_or_truncated_blocks() -> Result<()> {
    let src = crate::ktx2::encode(4, &[vec![255; 84]], true)?;
    let image = Source::parse(&src)?;
    assert_eq!(image.profiles("color")?[0], Profile::Bc1);
    assert_eq!(image.profiles("normal")?[0], Profile::Bc5);
    let mut blocks = src[..152].to_vec();
    blocks.resize(176, 0);
    blocks[12..16].copy_from_slice(&132u32.to_le_bytes());
    blocks[44..48].fill(0);
    for i in 0..3 {
        let at = 80 + i * 24;
        blocks[at..at + 8].copy_from_slice(&(168u64 - 8 * i as u64).to_le_bytes());
        for off in [8, 16] {
            blocks[at + off..at + off + 8].copy_from_slice(&8u64.to_le_bytes())
        }
    }
    image.verify(&blocks, Profile::Bc1)?;
    assert!(image.verify(&blocks[..175], Profile::Bc1).is_err());
    blocks[104..112].copy_from_slice(&168u64.to_le_bytes());
    assert!(image.verify(&blocks, Profile::Bc1).is_err());
    Ok(())
}
