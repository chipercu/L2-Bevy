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
    pack(
        side,
        side,
        frames,
        srgb,
        false,
        side.ilog2() as usize + 1,
        frames.len() > 1,
    )
}

pub(crate) fn pack(
    width: usize,
    height: usize,
    frames: &[Vec<u8>],
    srgb: bool,
    g16: bool,
    count: usize,
    array: bool,
) -> io::Result<Vec<u8>> {
    let stride = if g16 { 2 } else { 4 };
    let size: usize = (0..count)
        .map(|i| (width >> i).max(1) * (height >> i).max(1) * stride)
        .sum();
    if frames.iter().any(|v| v.len() != size) {
        return Err(Error::other("invalid texture chain"));
    }
    let descriptor = if g16 { 44 } else { 92 };
    let header = 80 + 24 * count;
    let mut out = vec![0u8; header + descriptor];
    out[..12].copy_from_slice(b"\xabKTX 20\xbb\r\n\x1a\n");
    let layers = if array { frames.len() } else { 0 };
    let fields = [
        if g16 {
            70
        } else if srgb {
            43
        } else {
            37
        },
        if g16 { 2 } else { 1 },
        width,
        height,
        0,
        layers,
        1,
        count,
        2,
        header,
        descriptor,
    ];
    for (dst, value) in out[12..].chunks_exact_mut(4).zip(fields) {
        dst.copy_from_slice(&(value as u32).to_le_bytes());
    }
    let dfd = &mut out[header..];
    dfd[0] = descriptor as u8;
    dfd[8..16].copy_from_slice(&[
        2,
        0,
        (descriptor - 4) as u8,
        0,
        1,
        1,
        if srgb { 2 } else { 1 },
        0,
    ]);
    dfd[20] = stride as u8;
    let alpha = if srgb { 31 } else { 15 };
    for (sample, channel) in dfd[28..].chunks_exact_mut(16).zip([0, 1, 2, alpha]) {
        sample[0] = channel.min(3) * 8;
        sample[2] = if g16 { 15 } else { 7 };
        if g16 {
            sample[13] = 255;
        }
        sample[3] = channel;
        sample[12] = 255;
    }
    let mut end = size;
    let mut raw = Vec::new();
    let mut compressor = CCtx::create();
    for i in (0..count).rev() {
        let start = end - (width >> i).max(1) * (height >> i).max(1) * stride;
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

/// Read a single authored sRGB KTX2 texture. Include generated tail levels,
/// so callers can verify the authored prefix and select a specific mip.
pub fn read_rgba(bytes: &[u8], width: usize, height: usize) -> io::Result<Vec<Vec<u8>>> {
    unpack(bytes, width, height, false, false, false)
}

pub(crate) fn unpack(
    bytes: &[u8],
    width: usize,
    height: usize,
    g16: bool,
    single: bool,
    first: bool,
) -> io::Result<Vec<Vec<u8>>> {
    let invalid = || Error::other("Invalid Content RGBA KTX2");
    if width == 0
        || height == 0
        || (!single && (!width.is_power_of_two() || !height.is_power_of_two()))
        || width.max(height) > 4096
        || width * height > 2048 * 2048
        || bytes.len() < 148
        || bytes.len() > 24 * 1024 * 1024
        || !bytes.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n")
    {
        return Err(invalid());
    }
    let u = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    let count = u(40);
    let max = width.max(height).ilog2() as usize + 1;
    if count == 0 || count > max || (single && count != 1) || (!single && !g16 && count != max) {
        return Err(invalid());
    }
    let stride = if g16 { 2 } else { 4 };
    let descriptor = if g16 { 44 } else { 92 };
    let format = if g16 {
        70
    } else if single && u(12) == 37 {
        37
    } else {
        43
    };
    let d = 80 + 24 * count;
    if [
        u(12),
        u(16),
        u(20),
        u(24),
        u(28),
        u(32),
        u(36),
        u(40),
        u(44),
        u(48),
        u(52),
    ] != [
        format,
        if g16 { 2 } else { 1 },
        width,
        height,
        0,
        0,
        1,
        count,
        2,
        d,
        descriptor,
    ] || bytes[56..80].iter().any(|v| *v != 0)
        || d + descriptor > bytes.len()
        || u(d) != descriptor
        || u(d + 8) != (descriptor - 4) * 65536 + 2
        || bytes[d + 12] != 1
        || bytes[d + 14] != if format == 43 { 2 } else { 1 }
        || bytes[d + 20] != stride as u8
        || (g16
            && [
                u(d + 4),
                u(d + 12),
                u(d + 16),
                u(d + 20),
                u(d + 24),
                u(d + 28),
                u(d + 32),
                u(d + 36),
                u(d + 40),
            ] != [0, 0x010101, 0, 2, 0, 0xf0000, 0, 0, 65535])
    {
        return Err(invalid());
    }
    let mut offset = d + descriptor;
    let mut levels = Vec::new();
    for i in (0..count).rev() {
        let p = 80 + 24 * i;
        let size = (width >> i).max(1) * (height >> i).max(1) * stride;
        let n = u(p + 8);
        if u(p) != offset
            || u(p + 16) != size
            || u(p + 4) | u(p + 12) | u(p + 20) != 0
            || n == 0
            || n > bytes.len() - offset
        {
            return Err(invalid());
        }
        if first && i != 0 {
            offset += n;
            continue;
        }
        let pixels = zstd::bulk::decompress(&bytes[offset..offset + n], size)?;
        if pixels.len() != size {
            return Err(invalid());
        }
        levels.push(pixels);
        offset += n;
    }
    if offset != bytes.len() {
        return Err(invalid());
    }
    levels.reverse();
    Ok(levels)
}

#[cfg(test)]
mod read_tests {
    use super::*;
    #[test]
    fn rejects_invalid_texture_headers_and_offsets() {
        for size in [0, 12, 147, 148, 256] {
            let b = vec![0; size];
            assert!(read_rgba(&b, 512, 512).is_err());
        }
        let frames = vec![crate::pyramid(vec![42; 16 * 16 * 4], 16).unwrap()];
        let mut data = encode(16, &frames, true).unwrap();
        // Single-image Content uses layerCount=0 rather than a one-layer array.
        data[32..36].fill(0);
        let levels = read_rgba(&data, 16, 16).unwrap();
        assert_eq!(levels.concat(), frames[0]);
        data[80] ^= 1;
        assert!(read_rgba(&data, 16, 16).is_err());
    }
}

/// Read only the mip used for a 256px terrain tile. Frames share a level.
pub fn terrain_frames(bytes: &[u8], count: usize) -> io::Result<Vec<u8>> {
    let invalid = || Error::other("invalid terrain material KTX2");
    if bytes.len() < 172
        || !bytes.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n")
        || !(1..=128).contains(&count)
    {
        return Err(invalid());
    }
    let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    let size = word(20);
    if word(12) != 43
        || word(44) != 2
        || word(32) != if count == 1 { 0 } else { count }
        || !size.is_power_of_two()
        || size > 2048
        || size != word(24)
    {
        return Err(invalid());
    }
    let mip = size.ilog2().saturating_sub(8) as usize;
    if word(40) <= mip {
        return Err(invalid());
    }
    let at = 80 + 24 * mip;
    let wide = |i: usize| -> io::Result<usize> {
        let n = u64::from_le_bytes(bytes.get(i..i + 8).ok_or_else(invalid)?.try_into().unwrap());
        n.try_into().map_err(|_| invalid())
    };
    let start = wide(at)?;
    let end = start.checked_add(wide(at + 8)?).ok_or_else(invalid)?;
    let expected = 4 * (size >> mip).pow(2) * count;
    if wide(at + 16)? != expected || start < at + 24 {
        return Err(invalid());
    }
    let data = zstd::bulk::decompress(bytes.get(start..end).ok_or_else(invalid)?, expected)?;
    if data.len() != expected {
        return Err(invalid());
    }
    Ok(data)
}
#[test]
fn terrain_mip_checks_layer_count_and_offset() {
    let frame = vec![7; chain_size(512).unwrap()];
    let mut array = encode(512, &[frame.clone(), frame], true).unwrap();
    assert_eq!(
        terrain_frames(&array, 2).unwrap(),
        vec![7; 256 * 256 * 4 * 2]
    );
    assert!(terrain_frames(&array, 1).is_err());
    array[104..112].fill(255);
    assert!(terrain_frames(&array, 2).is_err());
}
