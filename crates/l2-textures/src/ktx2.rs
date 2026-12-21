//! Editor RGBA8 KTX2 profile. Frames contain full mip chains, largest first.
//! KTX2 payloads are stored smallest first with all layers of a level together.
use std::io::{self, Error};
use zstd::zstd_safe::{CCtx, InBuffer, OutBuffer, get_error_name, zstd_sys::ZSTD_EndDirective};

// Keep the Node zlib output chunk size. With a larger destination Zstd can
// switch to a one-shot path, changing the bytes and the content address.
fn compress(ctx: &mut CCtx<'_>, raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let mut input = InBuffer { src: raw, pos: 0 };
    let mut chunk = [0; 16384];
    loop {
        let mut buffer = OutBuffer::around(&mut chunk[..]);
        let remaining = ctx
            .compress_stream2(&mut buffer, &mut input, ZSTD_EndDirective::ZSTD_e_end)
            .map_err(|code| Error::other(get_error_name(code)))?;
        let used = buffer.pos();
        out.extend_from_slice(&chunk[..used]);
        if remaining == 0 {
            return Ok(());
        }
    }
}

pub fn chain_size(side: usize) -> io::Result<usize> {
    if !side.is_power_of_two() || side > 1024 {
        return Err(Error::other("invalid material dimensions"));
    }
    Ok(4 * (4 * side * side - 1) / 3)
}

pub fn encode(side: usize, frames: &[Vec<u8>], srgb: bool) -> io::Result<Vec<u8>> {
    let size = chain_size(side)?;
    if !(1..=256).contains(&frames.len())
        || frames.len() * side * side * 4 > 64 * 1024 * 1024
        || frames.iter().any(|frame| frame.len() != size)
    {
        return Err(Error::other("invalid texture array"));
    }
    let count = side.ilog2() as usize + 1;
    let header = 80 + 24 * count;
    let mut out = vec![0u8; header + 92];
    out[..12].copy_from_slice(b"\xabKTX 20\xbb\r\n\x1a\n");
    let layers = if frames.len() == 1 { 0 } else { frames.len() };
    let fields = [
        if srgb { 43 } else { 37 },
        1,
        side,
        side,
        0,
        layers,
        1,
        count,
        2,
        header,
        92,
    ];
    for (dst, value) in out[12..].chunks_exact_mut(4).zip(fields) {
        dst.copy_from_slice(&(value as u32).to_le_bytes());
    }
    let dfd = &mut out[header..];
    dfd[0] = 92;
    dfd[8..16].copy_from_slice(&[2, 0, 88, 0, 1, 1, if srgb { 2 } else { 1 }, 0]);
    dfd[20] = 4;
    let alpha = if srgb { 31 } else { 15 };
    for (sample, channel) in dfd[28..].chunks_exact_mut(16).zip([0, 1, 2, alpha]) {
        sample[0] = channel.min(3) * 8;
        sample[2] = 7;
        sample[3] = channel;
        sample[12] = 255;
    }
    let mut end = size;
    let mut raw = Vec::new();
    let mut compressor = CCtx::create();
    for i in (0..count).rev() {
        let w = side >> i;
        let start = end - w * w * 4;
        raw.clear();
        for frame in frames {
            raw.extend_from_slice(&frame[start..end]);
        }
        let offset = out.len();
        compress(&mut compressor, &raw, &mut out)?;
        let at = 80 + 24 * i;
        let index = [offset, out.len() - offset, raw.len()];
        for (dst, value) in out[at..].chunks_exact_mut(8).zip(index) {
            dst.copy_from_slice(&(value as u64).to_le_bytes());
        }
        end = start;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_payloads_are_level_major_and_preserve_pixels() {
        let frames = [vec![3; 20], vec![7; 20]];
        for srgb in [true, false] {
            let data = encode(2, &frames, srgb).unwrap();
            assert_eq!(data[12], if srgb { 43 } else { 37 });
            assert_eq!(data[32], 2);
            for (i, n) in [(0, 16), (1, 4)] {
                let at = 80 + i * 24;
                let field =
                    |p: usize| u64::from_le_bytes(data[p..p + 8].try_into().unwrap()) as usize;
                let start = field(at);
                let raw = &data[start..start + field(at + 8)];
                let pixels = zstd::bulk::decompress(raw, field(at + 16)).unwrap();
                assert_eq!(pixels, [vec![3; n], vec![7; n]].concat());
            }
        }
        assert!(encode(0, &frames, true).is_err());
        assert!(encode(2, &[], true).is_err());
        assert!(encode(2, &[vec![0; 16]], true).is_err());
    }
}
