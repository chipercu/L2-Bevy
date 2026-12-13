use l2_bevy::terrain::format::{Heightfield, HeightfieldError};
const DEFAULT: &[u8] = include_bytes!("fixtures/l2h1-v2-default.bin");
const FLAGS: &[u8] = include_bytes!("fixtures/l2h1-v2-flags.bin");

#[test]
fn exporter_default_fixture() {
    let h = Heightfield::decode(DEFAULT).unwrap();
    assert_eq!((h.width(), h.height()), (6, 3));
    assert_eq!(h.header().origin, [-100.0, 200.0, 50.0]);
    assert_eq!(h.header().yaw, -16384);
    assert_eq!(h.sample(5, 2), Some(32836));
    assert_eq!(h.height_ue(5, 2), Some(67.0));
    assert_eq!(h.sample(6, 0), None);
    assert_eq!(h.quad_visible(4, 1), Some(true));
    assert_eq!(h.quad_edge_turned(4, 1), Some(false));
    assert_eq!(h.quad_visible(5, 1), None);
    assert!(!h.inverted());
}
#[test]
fn exporter_bitmap_fixture() {
    let h = Heightfield::decode(FLAGS).unwrap();
    assert!(h.inverted());
    assert_eq!(h.quad_visible(0, 0), Some(true));
    assert_eq!(h.quad_visible(1, 0), Some(false));
    assert_eq!(h.quad_visible(3, 1), Some(true));
    assert_eq!(h.quad_visible(4, 1), Some(false));
    assert_eq!(h.quad_edge_turned(2, 1), Some(true));
    assert_eq!(h.quad_edge_turned(4, 1), Some(true));
}
#[test]
fn rejects_malformed() {
    for n in 0..FLAGS.len() {
        assert!(Heightfield::decode(&FLAGS[..n]).is_err());
    }
    let mut b = DEFAULT.to_vec();
    b.push(0);
    assert!(matches!(
        Heightfield::decode(&b),
        Err(HeightfieldError::InvalidFileSize { .. })
    ));
    for (offset, value, error) in [
        (0, 0, HeightfieldError::InvalidMagic),
        (4, 1, HeightfieldError::UnsupportedVersion(1)),
        (6, 1, HeightfieldError::InvalidDimensions),
        (10, 8, HeightfieldError::UnknownFlags(8)),
    ] {
        let mut b = DEFAULT.to_vec();
        b[offset] = value;
        assert_eq!(Heightfield::decode(&b), Err(error));
    }
    let mut b = DEFAULT.to_vec();
    b[12..16].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(
        Heightfield::decode(&b),
        Err(HeightfieldError::InvalidParameters)
    );
    let mut b = DEFAULT.to_vec();
    b[6..10].fill(255);
    assert_eq!(Heightfield::decode(&b), Err(HeightfieldError::SizeLimit));
}
