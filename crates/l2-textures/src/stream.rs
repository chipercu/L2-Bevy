//! Length-prefixed requests from the synchronous editor bridge.
use crate::{ktx2, mips};
use std::io::{self, Error, Read, Write};
const LIMIT: usize = 160 * 1024 * 1024;
fn invalid() -> Error {
    Error::other("Invalid texture request")
}
fn word(input: &mut &[u8]) -> io::Result<usize> {
    let mut n = [0; 4];
    input.read_exact(&mut n)?;
    Ok(u32::from_le_bytes(n) as usize)
}
fn extent(w: usize, h: usize, single: bool) -> io::Result<()> {
    if w == 0
        || h == 0
        || w.max(h) > 4096
        || w * h > 2048 * 2048
        || (!single && (!w.is_power_of_two() || !h.is_power_of_two()))
    {
        return Err(invalid());
    }
    Ok(())
}
fn take<'a>(src: &mut &'a [u8], size: usize) -> io::Result<&'a [u8]> {
    let (head, rest) = src.split_at_checked(size).ok_or_else(invalid)?;
    *src = rest;
    Ok(head)
}

pub fn process(mut input: &[u8]) -> io::Result<Vec<u8>> {
    let op = word(&mut input)?;
    if op == 4 {
        return zstd::bulk::decompress(input, 24 * 1024 * 1024);
    }
    if op == 5 {
        if input.len() % 2 != 0 || input.len() > 8 * 1024 * 1024 {
            return Err(invalid());
        }
        return Ok(input
            .chunks_exact(2)
            .flat_map(|px| [px[1], px[1], px[1], 255])
            .collect());
    }
    if op == 9 {
        return crate::animation::resolve(input);
    }
    let w = word(&mut input)?;
    let h = word(&mut input)?;
    let n = word(&mut input)?;
    let frames = word(&mut input)?;
    let flags = word(&mut input)?;
    let single = flags & 1 != 0;
    let g16 = flags & 2 != 0;
    extent(w, h, single)?;
    let max = w.max(h).ilog2() as usize + 1;
    if n == 0 || (op != 3 && n > max) || !(1..=256).contains(&frames) || flags > 31 {
        return Err(invalid());
    }
    if op == 2 {
        let levels = ktx2::unpack(input, w, h, g16, single, flags & 4 != 0)?;
        let count = u32::from_le_bytes(input[40..44].try_into().unwrap()) as usize;
        if n > count || g16 && n != count {
            return Err(invalid());
        }
        return Ok(levels.concat());
    }
    if op == 3 {
        return masks(input, w, n);
    }
    if op > 1 || single && n != 1 {
        return Err(invalid());
    }
    let count = if single || g16 { n } else { max };
    let stride = if g16 { 2 } else { 4 };
    let size = |i: usize| (w >> i).max(1) * (h >> i).max(1) * stride;
    if (0..count).map(size).sum::<usize>() * frames > LIMIT {
        return Err(invalid());
    }
    let mut chains = Vec::new();
    for _ in 0..frames {
        let authored = (0..n).map(size).sum();
        let mut data = take(&mut input, authored)?.to_vec();
        if n < count {
            let last = data.split_off(authored - size(n - 1));
            data.extend(mips::complete(
                last,
                (w >> (n - 1)).max(1),
                (h >> (n - 1)).max(1),
            ));
        }
        chains.push(data);
    }
    if !input.is_empty() {
        return Err(invalid());
    }
    if op == 1 {
        return Ok(chains.concat());
    }
    ktx2::pack(
        w,
        h,
        &chains,
        !g16 && flags & 8 == 0,
        g16,
        count,
        frames > 1 || flags & 16 != 0,
    )
}

pub fn serve(input: impl Read, output: impl Write) -> io::Result<()> {
    serve_with(input, output, process)
}
pub fn serve_with(
    mut input: impl Read,
    mut output: impl Write,
    dispatch: impl Fn(&[u8]) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    loop {
        let mut size = [0; 4];
        if input.read(&mut size[..1])? == 0 {
            return Ok(());
        }
        input.read_exact(&mut size[1..])?;
        let n = u32::from_le_bytes(size) as usize;
        if n > LIMIT {
            return Err(invalid());
        }
        let mut data = vec![0; n];
        input.read_exact(&mut data)?;
        let (status, body) = match dispatch(&data) {
            Ok(v) => (0u32, v),
            Err(e) => (1, e.to_string().into_bytes()),
        };
        output.write_all(&status.to_le_bytes())?;
        output.write_all(&(body.len() as u32).to_le_bytes())?;
        output.write_all(&body)?;
        output.flush()?;
    }
}

fn masks(mut input: &[u8], side: usize, channels: usize) -> io::Result<Vec<u8>> {
    if channels > 4 || !side.is_power_of_two() {
        return Err(invalid());
    }
    let mut layers = vec![];
    for _ in 0..channels {
        let w = word(&mut input)?;
        let h = word(&mut input)?;
        let count = word(&mut input)?;
        extent(w, h, false)?;
        if count == 0 || count > w.max(h).ilog2() as usize + 1 {
            return Err(invalid());
        }
        let mut levels = vec![];
        for i in 0..count {
            let (x, y) = ((w >> i).max(1), (h >> i).max(1));
            levels.push((x, y, take(&mut input, x * y * 4)?));
        }
        layers.push(levels);
    }
    if !input.is_empty() {
        return Err(invalid());
    }
    let mut out = vec![];
    let mut size = side;
    while size > 0 {
        let mut packed = vec![0; size * size * 4];
        for (c, levels) in layers.iter().enumerate() {
            let i = levels[0].0.ilog2().saturating_sub(size.ilog2()) as usize;
            if let Some(&(w, h, src)) = levels.get(i) {
                let coord = |i: usize, n: usize| {
                    let v =
                        ((i as f64 + 0.5) * n as f64 / size as f64 - 0.5).clamp(0., (n - 1) as f64);
                    (v as usize, (v as usize + 1).min(n - 1), v.fract())
                };
                for y in 0..size {
                    let (top, bottom, fy) = coord(y, h);
                    for x in 0..size {
                        let (l, r, fx) = coord(x, w);
                        let sample = |y| {
                            src[4 * (y * w + l) + 3] as f64 * (1. - fx)
                                + src[4 * (y * w + r) + 3] as f64 * fx
                        };
                        packed[4 * (y * size + x) + c] =
                            (sample(top) * (1. - fy) + sample(bottom) * fy).round() as u8;
                    }
                }
            } else {
                let start = out
                    .len()
                    .checked_sub(16 * size * size)
                    .ok_or_else(invalid)?;
                for y in 0..size {
                    for x in 0..size {
                        let base = start + 16 * y * size + 8 * x + c;
                        let sum: u32 = [0, 4, 8 * size, 8 * size + 4]
                            .iter()
                            .map(|d| out[base + d] as u32)
                            .sum();
                        packed[4 * (y * size + x) + c] = ((sum + 2) / 4) as u8;
                    }
                }
            }
        }
        out.extend(packed);
        size /= 2;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|n| n.to_le_bytes()).collect()
    }
    #[test]
    fn g16_preserves_authored_samples_and_separate_preview() {
        let source = [1, 2, 255, 3, 5, 6, 7, 8, 9, 10];
        let mut frame = words(&[0, 4, 1, 2, 1, 2]);
        frame.extend(source);
        assert!(process(&frame).is_err());
        frame.extend([11, 12]);
        let data = process(&frame).unwrap();
        let mut request = words(&[2, 4, 1, 2, 1, 2]);
        request.extend(data);
        assert_eq!(process(&request).unwrap(), frame[24..]);
        let mut preview = words(&[5]);
        preview.extend([1, 2, 255, 3]);
        assert_eq!(process(&preview).unwrap(), [2, 2, 2, 255, 3, 3, 3, 255]);
    }
    #[test]
    fn malformed_request_does_not_desynchronise_next_frame() {
        let mut input = words(&[4, 99, 6, 5]);
        input.extend([1, 7]);
        let mut out = Vec::new();
        serve(input.as_slice(), &mut out).unwrap();
        let mut cursor = out.as_slice();
        assert_eq!(word(&mut cursor).unwrap(), 1);
        let length = word(&mut cursor).unwrap();
        take(&mut cursor, length).unwrap();
        assert_eq!(word(&mut cursor).unwrap(), 0);
        assert_eq!(word(&mut cursor).unwrap(), 4);
        assert_eq!(cursor, [7, 7, 7, 255]);
        assert!(serve(&input[..input.len() - 1], Vec::new()).is_err());
    }
}
