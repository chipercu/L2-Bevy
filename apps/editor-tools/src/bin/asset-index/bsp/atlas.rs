//! Lossless offline thumbnails. Stored DEFLATE blocks avoid a second image decoder.
use super::*;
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
pub(super) fn png(w: u32, h: u32, rgba: &[u8]) -> R<Vec<u8>> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || rgba.len() != w as usize * h as usize * 4 {
        return Err("invalid thumbnail dimensions".into());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = w.to_be_bytes().to_vec();
    head.extend(h.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);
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
    chunk(&mut out, b"IDAT", &stream);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}
pub(super) fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let mut a = [0; 4];
        a[1..1 + group.len()].copy_from_slice(group);
        let n = u32::from_be_bytes(a);
        for i in 0..4 {
            result.push(if i > group.len() {
                '='
            } else {
                ABC[((n >> (18 - 6 * i)) & 63) as usize] as char
            })
        }
    }
    result
}
#[cfg(test)]
#[test]
fn thumbnail_bounds_and_padding() {
    assert!(png(2, 1, &[1; 4]).is_err());
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(&png(1, 1, &[1; 4]).unwrap()[12..16], b"IHDR");
}
