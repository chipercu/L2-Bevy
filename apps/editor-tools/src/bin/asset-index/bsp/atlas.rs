pub(super) use l2_textures::png;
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
