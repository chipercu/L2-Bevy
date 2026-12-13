use bevy::prelude::*;
use l2_bevy::terrain::{
    format::Heightfield,
    reference::{self, GeometryOptions, REFERENCE_ORIGIN},
};

#[test]
fn canonical_roundtrip_and_camera_orientation() {
    let origin = REFERENCE_ORIGIN;
    let p = [origin[0] + 100., origin[1] + 200., 300.];
    assert_eq!(reference::ue_to_local(p, origin), [1., 3., 2.]);
    assert_eq!(reference::local_to_ue([1., 3., 2.], origin), p);
    let camera = Transform::from_xyz(0., 0., -10.).looking_at(Vec3::ZERO, Vec3::Y);
    let view = camera.rotation.inverse() * (Vec3::X - camera.translation);
    assert!(view.x < 0. && view.z < 0.);
}

#[test]
fn asymmetric_grid_preserves_source_indices_and_upward_faces() {
    let h = Heightfield::decode(include_bytes!("fixtures/l2h1-v2-default.bin")).unwrap();
    let options = GeometryOptions {
        apply_yaw: false,
        show_hidden: false,
    };
    let m = reference::build_with(&h, REFERENCE_ORIGIN, options).unwrap();
    assert!(m.positions[h.width()][2] > m.positions[0][2]);
    assert!(m.positions[1][0] > m.positions[0][0]);
    assert!(m.normals.iter().all(|n| n[1] > 0.));
    for y in 0..h.height() {
        for x in 0..h.width() {
            let p = reference::vertex_with(&h, x, y, REFERENCE_ORIGIN, options);
            let ue = reference::local_to_ue(p, REFERENCE_ORIGIN);
            assert!((ue[2] - h.height_ue(x, y).unwrap()).abs() < 1e-8);
        }
    }
}
