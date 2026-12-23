//! Preserve the stored blocks in BSP atlases. Compress embedded GLB textures.
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_be_bytes());
    let mut crc = !0u32;
    for b in kind.iter().chain(bytes) {
        crc ^= *b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ ((crc & 1).wrapping_neg() & 0xedb88320)
        }
    }
    out.extend(kind);
    out.extend(bytes);
    out.extend((!crc).to_be_bytes())
}
pub fn png(w: u32, h: u32, rgba: &[u8]) -> R<Vec<u8>> {
    encode(w, h, rgba, false)
}
pub fn compressed_png(w: u32, h: u32, rgba: &[u8]) -> R<Vec<u8>> {
    encode(w, h, rgba, true)
}
fn encode(w: u32, h: u32, rgba: &[u8], compressed: bool) -> R<Vec<u8>> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || rgba.len() != w as usize * h as usize * 4 {
        return Err("invalid thumbnail dimensions".into());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = w.to_be_bytes().to_vec();
    head.extend(h.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);
    let stream = if compressed {
        use std::io::Write;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        for row in rgba.chunks_exact(w as usize * 4) {
            encoder.write_all(&[0])?;
            encoder.write_all(row)?;
        }
        encoder.finish()?
    } else {
        let mut stream = vec![0x78, 1];
        let (mut a, mut b) = (1u32, 0u32);
        for (i, row) in rgba.chunks_exact(w as usize * 4).enumerate() {
            let n = row.len() as u16 + 1;
            stream.push(u8::from(i + 1 == h as usize));
            stream.extend(n.to_le_bytes());
            stream.extend((!n).to_le_bytes());
            stream.push(0);
            stream.extend(row);
            b = (b + a) % 65521;
            for &v in row {
                a = (a + v as u32) % 65521;
                b = (b + a) % 65521
            }
        }
        stream.extend(((b << 16) | a).to_be_bytes());
        stream
    };
    chunk(&mut out, b"IDAT", &stream);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}
