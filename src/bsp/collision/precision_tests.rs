//! Diagnostic queries against shared indexed positions. No mesh is installed.
use super::{CollisionMesh, Triangle, cross, sub};
use std::{env, fs, path::PathBuf};

#[test]
fn sliver_raycast_survives_cyclic_order_and_reversal() {
    let mut vertices = [[0., 0., 0.], [1., 0., 0.], [1.000001, 2e-13, 0.]];
    for _ in 0..2 {
        for _ in 0..3 {
            let mesh = CollisionMesh::from_open_triangles(
                vec![Triangle {
                    vertices,
                    material: 7,
                }],
                1,
            )
            .unwrap();
            for sign in [-1., 1.] {
                let hit = mesh
                    .raycast([0.75, 5e-14, sign], [0., 0., -sign], 2., 8)
                    .unwrap()
                    .unwrap();
                assert!((hit.distance - 1.).abs() < 1e-9);
            }
            // Outside the narrow edge and almost parallel to the plane.
            assert!(
                mesh.raycast([0.75, -5e-14, 1.], [0., 0., -1.], 2., 8)
                    .unwrap()
                    .is_none()
            );
            assert!(
                mesh.raycast([0.25, 5e-14, 5e-15], [1., 0., -1e-14], 2., 8)
                    .unwrap()
                    .is_none()
            );
            vertices.rotate_left(1);
        }
        vertices.reverse();
    }
}

fn rounded(bytes: &[u8], residual: bool) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    for chunk in out[16..16 + 24 * count].chunks_exact_mut(8) {
        let x = f64::from_le_bytes(chunk[..].try_into().unwrap());
        let hi = x as f32 as f64;
        let lo = if residual { (x - hi) as f32 as f64 } else { 0. };
        chunk.copy_from_slice(&(hi + lo).to_le_bytes());
    }
    out
}

// One axis ray on each side of every original triangle centroid. Keep all
// probes in the original coordinate frame, even when testing the split mesh.
fn check_rays(reference: &CollisionMesh, mesh: &CollisionMesh) -> Vec<usize> {
    let mut nearest = Vec::new();
    let mut others = 0;
    let mut worst = 0.0_f64;
    for (id, t) in reference.triangles.iter().enumerate() {
        let [a, b, c] = t.vertices;
        let n = cross(sub(b, a), sub(c, a));
        let axis = (0..3)
            .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
            .unwrap();
        let center = std::array::from_fn::<_, 3, _>(|i| (a[i] + b[i] + c[i]) / 3.);
        let isolated = CollisionMesh::from_open_triangles(vec![mesh.triangles[id]], 1).unwrap();
        for sign in [-1., 1.] {
            let mut d = [0.; 3];
            d[axis] = sign;
            let mut origin = center;
            origin[axis] -= sign * 1e-6;
            let hit = mesh.raycast(origin, d, 2e-6, 50000).unwrap().unwrap();
            nearest.push(hit.triangle);
            if hit.triangle != id {
                others += 1;
            }
            let single = isolated.raycast(origin, d, 2e-6, 8).unwrap().unwrap();
            assert!(
                hit.distance <= single.distance,
                "missed closer triangle {id}"
            );
            worst = worst.max((1e-6 - single.distance).abs());
        }
    }
    assert_eq!(others, 335);
    assert!(worst < 1e-10);
    eprintln!(
        "{} rays, {others} other nearest triangles, worst isolated error {worst:e}",
        nearest.len()
    );
    nearest
}

#[test]
#[ignore = "requires verified V198 visual-preview in BSP_V198_DIR"]
fn v217_collision_queries() {
    let root = PathBuf::from(env::var_os("BSP_V198_DIR").expect("set BSP_V198_DIR"));
    let bytes = fs::read(root.join("diagnostic-collision.bci1")).unwrap();
    let mesh = CollisionMesh::from_canonical_bytes(&bytes, 9548).unwrap();
    assert_eq!(mesh.len(), 9548);
    assert!(matches!(
        CollisionMesh::from_canonical_bytes(&rounded(&bytes, false), 9548),
        Err("invalid canonical triangle")
    ));
    let pair = CollisionMesh::from_canonical_bytes(&rounded(&bytes, true), 9548).unwrap();
    let original = check_rays(&mesh, &mesh);
    let split = check_rays(&mesh, &pair);
    let differences = original.iter().zip(&split).filter(|(a, b)| a != b).count();
    assert_eq!(differences, 0);
    for candidate in [&mesh, &pair] {
        // Three distinct geometric edges, four incident triangles per edge.
        for ids in [
            [8219, 8257, 8326, 8362],
            [8228, 8258, 8332, 8361],
            [3246, 3266, 3845, 3860],
        ] {
            let [_, a, b] = mesh.triangle(ids[0]).unwrap().vertices;
            for f in [0.25, 0.5, 0.75] {
                let p = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f);
                let hits = candidate.capsule_contacts(p, 0., 1e-9, 50000).unwrap();
                let mut found: Vec<_> = hits.iter().map(|h| h.triangle).collect();
                found.sort_unstable();
                let mut expected = ids.to_vec();
                // The next 272/4 triangle is also within 1 nm of this line.
                if ids[0] == 3246 {
                    expected.insert(2, 3267);
                }
                assert_eq!(found, expected);
            }
        }
    }
}
