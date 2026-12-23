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
    encode(w, h, rgba, false, false)
}
pub fn compressed_png(w: u32, h: u32, rgba: &[u8]) -> R<Vec<u8>> {
    encode(w, h, rgba, true, false)
}
/// Grayscale samples in network byte order, preserving both height bytes.
pub fn gray16_png(w: u32, h: u32, pixels: &[u8]) -> R<Vec<u8>> {
    encode(w, h, pixels, true, true)
}
fn encode(w: u32, h: u32, rgba: &[u8], compressed: bool, gray: bool) -> R<Vec<u8>> {
    let stride = w as usize * if gray { 2 } else { 4 };
    if w == 0 || h == 0 || w > 8192 || h > 8192 || rgba.len() != stride * h as usize {
        return Err("invalid thumbnail dimensions".into());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = w.to_be_bytes().to_vec();
    head.extend(h.to_be_bytes());
    head.extend(if gray {
        [16, 0, 0, 0, 0]
    } else {
        [8, 6, 0, 0, 0]
    });
    chunk(&mut out, b"IHDR", &head);
    let stream = if compressed {
        use std::io::Write;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        for row in rgba.chunks_exact(stride) {
            encoder.write_all(&[0])?;
            encoder.write_all(row)?;
        }
        encoder.finish()?
    } else {
        let mut stream = vec![0x78, 1];
        let (mut a, mut b) = (1u32, 0u32);
        for (i, row) in rgba.chunks_exact(stride).enumerate() {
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

#[test]
fn grayscale_retains_sixteen_bits() {
    use std::io::Read;
    let blob = gray16_png(2, 1, &[0, 255, 255, 0]).unwrap();
    assert_eq!(&blob[24..26], &[16, 0]);
    let mut row = vec![];
    flate2::read::ZlibDecoder::new(&blob[41..])
        .read_to_end(&mut row)
        .unwrap();
    assert_eq!(row, [0, 0, 255, 255, 0]);
    assert!(gray16_png(2, 1, &[0, 1]).is_err())
}
