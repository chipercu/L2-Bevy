use l2_bevy::{
    bsp::{
        collision::CollisionMesh,
        collision_world::{CollisionWorld, Walker},
        spatial::Cell,
    },
    bsp_render::scene::decode,
};

fn records(bytes: &[u8]) -> usize {
    let end = 12 + 24 * u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if bytes.starts_with(b"BSPED228") {
        return end;
    }
    let effects = u32::from_le_bytes(bytes[end..end + 4].try_into().unwrap()) as usize;
    end + 4
        + effects
            * if bytes.starts_with(b"BSPED252") {
                48
            } else {
                160
            }
}

// Compare retained triangles with the original indexed mesh, including
// their order. Check all new triangles against the shared position table.
fn verify_walls(bytes: &[u8], canonical: &CollisionMesh, mesh: &CollisionMesh) {
    let mut faces: Vec<_> = bytes[records(bytes)..].chunks_exact(56).collect();
    let word = |r: &[u8], k: usize| u32::from_le_bytes(r[k..k + 4].try_into().unwrap()) as usize;
    faces.sort_by_key(|r| word(r, 0));
    let mut i = 0;
    for r in faces {
        let id = word(r, 0);
        if word(r, 12) == 7 || (9540..9806).contains(&id) {
            continue;
        }
        let expected = if id < 9540 {
            canonical.triangle(id).unwrap().vertices
        } else {
            [16, 20, 24].map(|offset| {
                let start = 12 + word(r, offset) * 24;
                std::array::from_fn(|k| {
                    f64::from_le_bytes(bytes[start + k * 8..start + k * 8 + 8].try_into().unwrap())
                })
            })
        };
        assert_eq!(mesh.triangle(i).unwrap().vertices, expected);
        i += 1;
    }
    assert_eq!((i, mesh.len()), (8161, 8161));
}

#[test]
fn rejects_truncated_scene() {
    for len in 0..12 {
        assert!(decode(&[], &[0; 12][..len]).is_err());
    }
}

#[test]
#[ignore = "requires private V188 + V228 game chunks"]
fn installed_game_scene() {
    let base = std::fs::read(std::env::var("L2_EDIT_BCI1").unwrap()).unwrap();
    let mut bytes = std::fs::read(std::env::var("L2_GAME_BSP").unwrap()).unwrap();
    let scene = decode(&base, &bytes).unwrap();
    if bytes.starts_with(b"BSPED277") {
        let before = CollisionMesh::from_canonical_bytes(&base, 9540).unwrap();
        verify_walls(&bytes, &before, &scene.solids);
        assert_eq!(scene.picker.as_ref().unwrap().mesh.len(), 8173);
        return;
    }
    assert_eq!(scene.solids.len(), 9540);
    let before = CollisionMesh::from_canonical_bytes(&base, 9540).unwrap();
    // The fixture moves a portal only. Every solid and its ordering must survive
    // the round trip through chunks, even when two positions coincide.
    for i in 0..before.len() {
        assert_eq!(
            before.triangle(i).unwrap().vertices,
            scene.solids.triangle(i).unwrap().vertices
        );
    }
    let reference = std::path::PathBuf::from(std::env::var("BSP_V198_DIR").unwrap());
    let landmarks = CollisionMesh::from_canonical_bytes(
        &std::fs::read(reference.join("diagnostic-collision.bci1")).unwrap(),
        9548,
    )
    .unwrap();
    // V217 landmarks at 151/299 and 272/309. Use only positions from V198,
    // never assign V198 triangle IDs to the installed mesh.
    for id in [8219, 8228, 3246] {
        let [_, a, b] = landmarks.triangle(id).unwrap().vertices;
        for t in [0.25, 0.5, 0.75] {
            for axis in [0, 2] {
                for sign in [-1., 1.] {
                    let mut start: [f64; 3] = std::array::from_fn(|i| a[i] + t * (b[i] - a[i]));
                    start[1] += Walker::RADIUS + Walker::HALF + 0.02;
                    start[axis] -= sign;
                    let mut delta = [0.; 3];
                    delta[axis] = sign * 2.;
                    let probe = |m: &CollisionMesh| {
                        m.sweep_capsule(start, Walker::HALF, Walker::RADIUS, delta, 100_000)
                            .unwrap()
                    };
                    let result = probe(&scene.solids);
                    assert_eq!(result, probe(&before));
                    eprintln!("landmark {id} {result:?}");
                }
            }
        }
    }
    assert!(matches!(
        scene.picker.as_ref().unwrap().mesh.len(),
        9558 | 9552
    ));
    assert_eq!(
        CollisionMesh::from_surface_csv(&scene.picker.as_ref().unwrap().surfaces, |_| true, 266)
            .unwrap()
            .len(),
        266
    );
    let floor = scene.solids.triangle(8969).unwrap();
    let mut center: [f64; 3] =
        std::array::from_fn(|k| floor.vertices.iter().map(|p| p[k]).sum::<f64>() / 3.);
    center[1] += Walker::RADIUS + Walker::HALF + 0.02;
    let world = CollisionWorld::diagnostic_region(Cell(0, 0), scene.solids).unwrap();
    let mut walker = Walker {
        center,
        vertical_speed: 0.,
        grounded: false,
    };
    for _ in 0..60 {
        walker.step(&world, [1., 0.], 1. / 60.).unwrap();
    }
    assert!(
        walker.grounded
            && walker.center[0] > center[0] + 0.9
            && (walker.center[1] - center[1]).abs() < 0.05,
        "{:?}",
        walker.center
    );
    let offset = records(&bytes);
    bytes.copy_within(offset..offset + 56, offset + 56);
    assert!(decode(&base, &bytes).is_err());
}

// Move the solid vertices in memory. Never write to the owner's scene.
#[test]
fn game_collision_follows_edited_cells_when_installed() {
    let file = std::path::Path::new("assets/world/regions/17_22/bsp/scene.l2b");
    if !file.exists() {
        return;
    }
    let bytes = std::fs::read(file).unwrap();
    assert_eq!(&bytes[..8], b"L2BSP001");
    let mut rest = &bytes[8..];
    let mut section = || {
        let n = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
        let (head, tail) = rest[4..].split_at(n);
        rest = tail;
        head
    };
    let topology = section();
    let mut cells = section().to_vec();
    let solid_count = u32::from_le_bytes(topology[8..12].try_into().unwrap()) as usize;
    let end = 12 + solid_count * 24;
    let base = [&topology[..16], &cells[12..end], &topology[16..]].concat();
    let original = CollisionMesh::from_canonical_bytes(&base, 9540).unwrap();
    let before = if cells.starts_with(b"BSPED277") {
        let scene = decode(&base, &cells).unwrap();
        verify_walls(&cells, &original, &scene.solids);
        let picker = scene.picker.unwrap();
        assert_eq!(picker.mesh.len(), 8173);
        assert_eq!(picker.surfaces.lines().count(), 267);
        assert!(matches!(
            scene
                .solids
                .sweep_capsule(
                    [11.5, -29.62, 33.74],
                    Walker::HALF,
                    Walker::RADIUS,
                    [1.4, 0., 0.],
                    100_000
                )
                .unwrap(),
            l2_bevy::bsp::collision::Sweep::Clear
        ));
        // The sloping ceiling above the guild seam must also be open.
        assert!(matches!(
            scene
                .solids
                .sweep_capsule(
                    [-26.7, -30.66, 24.02],
                    Walker::HALF,
                    Walker::RADIUS,
                    [0., 0., 1.2],
                    100_000
                )
                .unwrap(),
            l2_bevy::bsp::collision::Sweep::Clear
        ));
        scene.solids
    } else {
        std::sync::Arc::new(original)
    };
    let n = u32::from_le_bytes(cells[8..12].try_into().unwrap()) as usize;
    for p in cells[12..12 + n * 24].chunks_exact_mut(24) {
        let x = f64::from_le_bytes(p[..8].try_into().unwrap());
        p[..8].copy_from_slice(&(x + 1.).to_le_bytes());
    }
    let after = l2_bevy::bsp_render::scene::decode_game(&base, &cells).unwrap();
    assert_eq!(before.len(), after.solids.len());
    for i in 0..before.len() {
        let expected = before
            .triangle(i)
            .unwrap()
            .vertices
            .map(|[x, y, z]| [x + 1., y, z]);
        assert_eq!(expected, after.solids.triangle(i).unwrap().vertices);
    }
    let first = records(&cells);
    if cells.starts_with(b"BSPED277") {
        let mut invalid = cells.clone();
        let retired = invalid[first..]
            .chunks_exact_mut(56)
            .find(|r| r[12..16] == 7u32.to_le_bytes())
            .unwrap();
        retired[12..16].fill(0);
        assert!(decode(&base, &invalid).is_err());
    }
    cells.copy_within(first..first + 56, first + 56);
    assert!(l2_bevy::bsp_render::scene::decode_game(&base, &cells).is_err());
}
