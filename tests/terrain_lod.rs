use l2_bevy::{
    streaming::ChunkId,
    terrain::{
        chunk::{CELLS, Window, bytes},
        format::Heightfield,
        lod::{self, Node},
        reference::{self, GeometryOptions, REFERENCE_ORIGIN, ReferenceMesh},
        surface,
    },
};
use std::collections::{BTreeMap, BTreeSet};

const OPTIONS: GeometryOptions = GeometryOptions {
    apply_yaw: false,
    show_hidden: false,
};
fn regions() -> [Heightfield; 2] {
    [
        Heightfield::decode(include_bytes!(
            "../assets/world/regions/17_22/terrain/height.bin"
        ))
        .unwrap(),
        Heightfield::decode(include_bytes!(
            "../assets/world/regions/17_23/terrain/height.bin"
        ))
        .unwrap(),
    ]
}

#[test]
fn tree_matches_exhaustive_search_and_bounds() {
    for h in regions() {
        let tiles: Vec<_> = Window::catalog(&h, OPTIONS)
            .into_iter()
            .map(|t| {
                (
                    ChunkId {
                        region: [17, 22],
                        x: (t.x / CELLS) as i32,
                        y: (t.y / CELLS) as i32,
                    },
                    t,
                )
            })
            .collect();
        let tree = Node::build(&tiles).unwrap();
        for p in [[0., 0.], [-300., -20.], [200., 300.], [2000., 0.]] {
            for r in [0., 100., 380., f32::INFINITY] {
                let mut hits = vec![];
                tree.search(p, r, &mut hits);
                let mut expected = BTreeSet::new();
                for (id, t) in &tiles {
                    for k in 0..3 {
                        assert!(tree.min[k] <= t.min[k] && tree.max[k] >= t.max[k]);
                    }
                    let dx = p[0] - p[0].clamp(t.min[0], t.max[0]);
                    let dz = p[1] - p[1].clamp(t.min[2], t.max[2]);
                    if dx.hypot(dz) <= r {
                        expected.insert(*id);
                    }
                }
                assert_eq!(hits.len(), expected.len());
                assert_eq!(
                    hits.into_iter().map(|(id, _)| id).collect::<BTreeSet<_>>(),
                    expected
                );
            }
        }
    }
}

#[test]
fn hysteresis_holes_and_teleports() {
    let mut tile = Window::catalog(&regions()[1], OPTIONS)[0];
    assert_eq!(lod::select(tile, 110., Some(0)), 0);
    assert_eq!(lod::select(tile, 90., Some(1)), 1);
    assert_eq!(lod::select(tile, 87., Some(1)), 0);
    assert_eq!(lod::select(tile, 500., Some(0)), 3);
    assert_eq!(lod::select(tile, 1., Some(3)), 0);
    tile.holes = true;
    assert_eq!(lod::select(tile, 500., Some(3)), 0);
}

type Position = [u32; 3];
fn boundary(m: &ReferenceMesh) -> BTreeSet<(Position, Position)> {
    let mut edges = BTreeMap::new();
    for t in m.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
        assert!((b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]) > 0.);
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let count = edges.entry((u.min(v), u.max(v))).or_insert((0, 0));
            count.0 += 1;
            count.1 += if u < v { 1 } else { -1 };
        }
    }
    let mut border = BTreeSet::new();
    for ((i, j), (n, sign)) in edges {
        if n == 2 {
            assert_eq!(sign, 0);
            continue;
        }
        assert_eq!(n, 1);
        let a = m.positions[i as usize].map(f32::to_bits);
        let b = m.positions[j as usize].map(f32::to_bits);
        border.insert((a.min(b), a.max(b)));
    }
    border
}

#[test]
fn all_levels_preserve_reference_edges_including_holes_and_partial_tiles() {
    let mut totals = [(0usize, 0u64); 4];
    for field in regions() {
        let mut r = reference::build_with(&field, REFERENCE_ORIGIN, OPTIONS).unwrap();
        surface::unify(std::slice::from_mut(&mut r));
        for tile in Window::catalog(&field, OPTIONS) {
            let base = tile.mesh(&field, &r.normals, OPTIONS);
            let edges = boundary(&base);
            for level in 0..=3 {
                let m = lod::simplify(base.clone(), tile, &field, level);
                let stat = &mut totals[level as usize];
                stat.0 += m.indices.len() / 3;
                stat.1 += bytes(&m);
                if tile.holes || level == 0 {
                    assert_eq!(m.indices, base.indices);
                } else {
                    assert!(m.indices.len() < base.indices.len());
                    assert!(m.positions.len() < base.positions.len());
                }
                assert_eq!(boundary(&m), edges);
            }
        }
    }
    println!("All patches (triangles, mesh bytes) by forced level: {totals:?}");
}
