//! Regression tests for the synthetic doorway, without a window or original assets.
use bevy::prelude::Mesh;
use l2_bevy::bsp::{brush::Brush, edit::Editor, placement::Placement, transform::Affine};
use l2_bevy::{
    bsp::{
        csg::{Operation, boolean},
        mesh::render_buffers,
        polygon::{Polygon, Surface},
        repair::subdivide_edges,
    },
    bsp_render::to_bevy_mesh,
};
fn cuboid(lo: [f64; 3], hi: [f64; 3], id: i32) -> Vec<Polygon> {
    let [x, y, z] = lo;
    let [a, b, c] = hi;
    let v = [
        [x, y, z],
        [a, y, z],
        [a, b, z],
        [x, b, z],
        [x, y, c],
        [a, y, c],
        [a, b, c],
        [x, b, c],
    ];
    let faces = [
        ([0, 3, 2, 1], [0., 0., -1.]),
        ([4, 5, 6, 7], [0., 0., 1.]),
        ([0, 1, 5, 4], [0., -1., 0.]),
        ([3, 7, 6, 2], [0., 1., 0.]),
        ([0, 4, 7, 3], [-1., 0., 0.]),
        ([1, 2, 6, 5], [1., 0., 0.]),
    ];
    faces
        .into_iter()
        .enumerate()
        .map(|(i, (ids, normal))| Polygon {
            vertices: ids.map(|j| v[j]).to_vec(),
            surface: Surface {
                brush_ref: id,
                polygon_index: i as u32,
                material_ref: -id,
                flags: 0,
                base: [0.; 3],
                normal,
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        })
        .collect()
}
fn build(offset: f64) -> Result<Vec<(i32, Mesh)>, &'static str> {
    let wall = cuboid([-4., 0., -0.5], [4., 4., 0.5], 1);
    let door = cuboid([-1. + offset, -1., -1.], [1. + offset, 2.5, 1.], 2);
    let cut = boolean(wall, door, Operation::Subtract, 1e-8, 100000)?;
    let repaired = subdivide_edges(&cut, 100000)?;
    if !l2_bevy::bsp::csg::validate_closed_edges(&repaired, 1e-8) {
        return Err("open boundary");
    }
    render_buffers(&repaired, 1e-8)?
        .into_iter()
        .map(|(id, b)| Ok((id, to_bevy_mesh(b, [1., 1.])?)))
        .collect()
}

#[test]
fn history_roundtrip() {
    let brush = Brush {
        source_ref: 1,
        order_index: 0,
        raw_operation: None,
        polygons: cuboid([-100.; 3], [100.; 3], 1),
    };
    let placement = Placement {
        source_ref: 1,
        world: Affine::scale([1.; 3]).unwrap(),
    };
    let mut editor = Editor::new(vec![brush], vec![placement], [0.; 3], 1e-8).unwrap();
    let bounds = editor.previews()[0].bounds;
    assert!(editor.translate(1, [0.5, 0., 0.]).unwrap());
    let moved = editor.previews()[0].bounds;
    assert_ne!(moved, bounds);
    assert!(editor.translate(1, [0.5, 0., 0.]).unwrap());
    assert!(editor.undo().unwrap());
    assert_eq!(editor.previews()[0].bounds, moved);
    assert!(editor.undo().unwrap());
    assert_eq!(editor.previews()[0].bounds, bounds);
    assert!(editor.redo().unwrap());
    assert_eq!(editor.previews()[0].bounds, moved);
    assert!(editor.translate(1, [-0.25, 0., 0.]).unwrap());
    assert!(!editor.redo().unwrap());
}
#[test]
fn doorway_positions() {
    for i in -5..=5 {
        let meshes = build(i as f64 * 0.5).unwrap_or_else(|e| panic!("offset {i}: {e}"));
        assert!(!meshes.is_empty());
        assert!(meshes.iter().all(|(_, m)| m.count_vertices() > 0));
    }
}
