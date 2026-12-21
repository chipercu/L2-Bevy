use l2_materials::{pyramid, render};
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
    let mut header = [0; 4];
    while input.read(&mut header[..1])? != 0 {
        input.read_exact(&mut header[1..])?;
        let len = u32::from_le_bytes(header) as usize;
        if !(8..=LIMIT).contains(&len) {
            return Err(io::Error::other("material size"));
        }
        let mut data = vec![0; len];
        input.read_exact(&mut data)?;
        let side = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let pixels = if data.starts_with(b"MIP1") {
            data.split_off(8)
        } else {
            render(&data).map_err(io::Error::other)?
        };
        let levels = pyramid(pixels, side).map_err(io::Error::other)?;
        output.write_all(&(levels.len() as u32).to_le_bytes())?;
        output.write_all(&levels)?;
        output.flush()?;
    }
    Ok(())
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
