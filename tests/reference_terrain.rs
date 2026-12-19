use l2_bevy::terrain::{
    format::Heightfield,
    reference::{REFERENCE_ORIGIN, build, height_at, vertex},
};
#[test]
fn real_regions() {
    for bytes in [
        include_bytes!("../assets/world/regions/17_22/terrain/height.bin").as_slice(),
        include_bytes!("../assets/world/regions/17_23/terrain/height.bin").as_slice(),
    ] {
        let h = Heightfield::decode(bytes).unwrap();
        let m = build(&h, REFERENCE_ORIGIN).unwrap();
        assert_eq!(m.positions.len(), 65536);
        let mut visible = 0;
        for y in 0..255 {
            for x in 0..255 {
                if h.quad_visible(x, y) == Some(true) {
                    visible += 1;
                }
            }
        }
        assert_eq!(m.indices.len(), visible * 6);
        assert!(m.indices.iter().all(|i| *i < 65536));
        assert!(m.normals.iter().flatten().all(|v| v.is_finite()));
        for y in 1..255 {
            for x in 1..255 {
                if h.quad_visible(x, y) == Some(true) {
                    let p = vertex(&h, x, y, REFERENCE_ORIGIN);
                    // Interior point avoids floating point ambiguity at quad boundaries.
                    let q = vertex(&h, x + 1, y + 1, REFERENCE_ORIGIN);
                    let mid = [(p[0] + q[0]) * 0.5, (p[2] + q[2]) * 0.5];
                    let expected = if h.quad_edge_turned(x, y) == Some(true) {
                        (vertex(&h, x + 1, y, REFERENCE_ORIGIN)[1]
                            + vertex(&h, x, y + 1, REFERENCE_ORIGIN)[1])
                            * 0.5
                    } else {
                        (p[1] + q[1]) * 0.5
                    };
                    assert!(
                        (height_at(&h, REFERENCE_ORIGIN, mid[0], mid[1]).unwrap() - expected).abs()
                            < 1e-8
                    );
                }
            }
        }
        assert!(height_at(&h, REFERENCE_ORIGIN, 1e9, 1e9).is_none());
    }
}
