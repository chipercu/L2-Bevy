use l2_bevy::terrain::{
    format::Heightfield,
    reference::{GeometryOptions, REFERENCE_ORIGIN},
    seam,
};
#[test]
fn real_border() {
    let a = Heightfield::decode(include_bytes!(
        "../assets/world/regions/17_22/terrain/height.bin"
    ))
    .unwrap();
    let b = Heightfield::decode(include_bytes!(
        "../assets/world/regions/17_23/terrain/height.bin"
    ))
    .unwrap();
    let options = GeometryOptions {
        apply_yaw: false,
        show_hidden: true,
    };
    let m = seam::build(&a, &b, REFERENCE_ORIGIN, options).unwrap();
    assert_eq!(m.positions.len(), 512);
    assert_eq!(m.indices.len(), 1530);
    for x in 0..255 {
        let p = m.positions[x * 2];
        let q = m.positions[x * 2 + 3];
        let y = seam::height_at(
            &m,
            (f64::from(p[0]) + f64::from(q[0])) / 2.,
            (f64::from(p[2]) + f64::from(q[2])) / 2.,
        )
        .unwrap();
        assert!((y - (f64::from(p[1]) + f64::from(q[1])) / 2.).abs() < 1e-5);
    }
    assert!(
        seam::build(
            &a,
            &b,
            REFERENCE_ORIGIN,
            GeometryOptions {
                apply_yaw: true,
                show_hidden: true
            }
        )
        .is_none()
    );
}

#[test]
fn shared_normals_and_uv() {
    let a = Heightfield::decode(include_bytes!(
        "../assets/world/regions/17_22/terrain/height.bin"
    ))
    .unwrap();
    let b = Heightfield::decode(include_bytes!(
        "../assets/world/regions/17_23/terrain/height.bin"
    ))
    .unwrap();
    let o = GeometryOptions {
        apply_yaw: false,
        show_hidden: false,
    };
    let mut parts = vec![
        l2_bevy::terrain::reference::build_with(&a, REFERENCE_ORIGIN, o).unwrap(),
        l2_bevy::terrain::reference::build_with(&b, REFERENCE_ORIGIN, o).unwrap(),
        seam::build(&a, &b, REFERENCE_ORIGIN, o).unwrap(),
    ];
    l2_bevy::terrain::surface::unify(&mut parts);
    for x in 0..256 {
        for (r, i, j) in [(0, 255 * 256 + x, 2 * x), (1, x, 2 * x + 1)] {
            assert_eq!(parts[r].positions[i], parts[2].positions[j]);
            assert_eq!(parts[r].normals[i], parts[2].normals[j]);
            assert_eq!(parts[r].uv[i], parts[2].uv[j]);
        }
    }
}
#[test]
fn four_tiles() {
    fn tile(x: f32, y: f32) -> Heightfield {
        let mut b = b"L2H1".to_vec();
        for v in [2u16, 2, 2, 0] {
            b.extend(v.to_le_bytes());
        }
        for v in [x, y, 0., 128., 128., 76.] {
            b.extend(v.to_le_bytes());
        }
        b.extend(0i32.to_le_bytes());
        for _ in 0..4 {
            b.extend(32768u16.to_le_bytes());
        }
        Heightfield::decode(&b).unwrap()
    }
    let fields = [
        tile(0., 0.),
        tile(256., 0.),
        tile(0., 256.),
        tile(256., 256.),
    ];
    let o = GeometryOptions {
        apply_yaw: false,
        show_hidden: false,
    };
    let m = seam::build_all(&fields, [0.; 3], o).unwrap();
    assert_eq!(m.indices.len(), 30);
    assert!(m.normals.iter().all(|n| n[1] > 0.99));
    assert_eq!(seam::height_at(&m, 0.64, -0.64), Some(0.));
}

#[test]
fn segmented_strip_preserves_shared_attributes_and_source_columns() {
    let a = Heightfield::decode(include_bytes!(
        "../assets/world/regions/17_22/terrain/height.bin"
    ))
    .unwrap();
    let b = Heightfield::decode(include_bytes!(
        "../assets/world/regions/17_23/terrain/height.bin"
    ))
    .unwrap();
    for show_hidden in [false, true] {
        let m = seam::build(
            &a,
            &b,
            REFERENCE_ORIGIN,
            GeometryOptions {
                apply_yaw: false,
                show_hidden,
            },
        )
        .unwrap();
        let mut indices = m.indices.chunks_exact(3);
        for (column, part) in seam::segments(&m, 64) {
            assert!(part.positions.len() <= 130);
            for t in part.indices.chunks_exact(3) {
                let source = indices.next().unwrap();
                assert_eq!(column, *source.iter().min().unwrap() as usize / 128);
                for (&i, &j) in t.iter().zip(source) {
                    assert_eq!(part.positions[i as usize], m.positions[j as usize]);
                    assert_eq!(part.normals[i as usize], m.normals[j as usize]);
                    assert_eq!(part.uv[i as usize], m.uv[j as usize]);
                }
            }
        }
        assert!(indices.next().is_none());
    }
}
