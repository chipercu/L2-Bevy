use l2_bevy::{
    bsp::{
        collision::CollisionMesh,
        collision_world::{CollisionWorld, Walker},
        spatial::Cell,
    },
    bsp_render::scene::decode,
};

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
    assert_eq!(scene.picker.as_ref().unwrap().mesh.len(), 9558);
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
    let offset = 12 + 24 * u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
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
    let before = CollisionMesh::from_canonical_bytes(&base, 9540).unwrap();
    for p in cells[12..end].chunks_exact_mut(24) {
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
    let n = u32::from_le_bytes(cells[8..12].try_into().unwrap()) as usize;
    let first = 12 + n * 24;
    cells.copy_within(first..first + 56, first + 56);
    assert!(l2_bevy::bsp_render::scene::decode_game(&base, &cells).is_err());
}
