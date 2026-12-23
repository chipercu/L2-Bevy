use l2_materials::render;
use l2_textures::{ktx2, pyramid};
use std::io::{self, Read, Write};

const LIMIT: usize = 64 * 1024 * 1024;

pub fn export() -> io::Result<()> {
    let mut data = Vec::new();
    io::stdin().take(LIMIT as u64 + 1).read_to_end(&mut data)?;
    if data.len() > LIMIT {
        return Err(io::Error::other("material size"));
    }
    io::stdout()
        .lock()
        .write_all(&render(&data).map_err(io::Error::other)?)
}

pub fn stream() -> io::Result<()> {
    process(io::stdin().lock(), io::stdout().lock())
}

// Each request and response starts with its byte count (u32 LE).
// EOF between frames is normal. A malformed request terminates this job.
fn process(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    while let Some(data) = read_frame(&mut input)? {
        let side = word(&data[4..8]);
        let result = if data.starts_with(b"KTX1") {
            if data.len() != 16 {
                return Err(io::Error::other("invalid texture header"));
            }
            texture(&mut input, side, word(&data[8..12]), word(&data[12..]))?
        } else {
            levels(data, side)?
        };
        output.write_all(&(result.len() as u32).to_le_bytes())?;
        output.write_all(&result)?;
        output.flush()?;
    }
    Ok(())
}

fn word(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes.try_into().unwrap()) as usize
}

fn read_frame(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0; 4];
    if input.read(&mut header[..1])? == 0 {
        return Ok(None);
    }
    input.read_exact(&mut header[1..])?;
    let len = word(&header);
    if !(8..=LIMIT).contains(&len) {
        return Err(io::Error::other("material size"));
    }
    let mut data = vec![0; len];
    input.read_exact(&mut data)?;
    Ok(Some(data))
}

pub(super) fn levels(mut data: Vec<u8>, side: usize) -> io::Result<Vec<u8>> {
    let size = ktx2::chain_size(side)?;
    if word(&data[4..8]) != side {
        return Err(io::Error::other("inconsistent frame dimensions"));
    }
    if data.starts_with(b"RAW1") {
        if data.len() != size + 8 {
            return Err(io::Error::other("incomplete mip chain"));
        }
        return Ok(data.split_off(8));
    }
    let pixels = if data.starts_with(b"MIP1") {
        data.split_off(8)
    } else {
        render(&data).map_err(io::Error::other)?
    };
    pyramid(pixels, side).map_err(io::Error::other)
}

fn texture(input: &mut impl Read, side: usize, count: usize, flags: usize) -> io::Result<Vec<u8>> {
    ktx2::chain_size(side)?;
    if !(1..=256).contains(&count) || count * side * side * 4 > LIMIT || flags > 1 {
        return Err(io::Error::other("texture limits"));
    }
    let mut frames = Vec::with_capacity(count);
    let mut alpha = false;
    for i in 0..count {
        let data = read_frame(input)?.ok_or_else(|| io::Error::other("missing frame"))?;
        let frame = levels(data, side)?;
        if flags == 0 || i == 0 {
            alpha |= frame[..4 * side * side]
                .chunks_exact(4)
                .any(|p| p[3] != 255);
        }
        frames.push(frame);
    }
    let mut bytes = ktx2::encode(side, &frames, true)?;
    bytes.push(u8::from(alpha));
    Ok(bytes)
}

#[test]
fn framed_requests_are_independent_and_reject_truncation() {
    let mut frame = 12u32.to_le_bytes().to_vec();
    frame.extend(b"MIP1");
    frame.extend(1u32.to_le_bytes());
    frame.extend([9, 8, 7, 6]);
    let mut out = Vec::new();
    process(&frame.repeat(2)[..], &mut out).unwrap();
    assert_eq!(out, [4, 0, 0, 0, 9, 8, 7, 6].repeat(2));
    for len in 1..frame.len() {
        assert!(process(&frame[..len], io::sink()).is_err());
    }
    assert!(process(&u32::MAX.to_le_bytes()[..], io::sink()).is_err());
}

#[cfg(test)]
mod tests;
