//! Local indexed-mesh corrections. Never weld coincident vertices at contacts.
use super::mixed::contacts::{decode_indexed, encode_indexed};

/// Version key for local drafts, not an authenticity check.
pub fn key(bytes: &[u8]) -> String {
    let id = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    format!("17_22-v1-{id:016x}")
}

fn normal([a, b, c]: [[f64; 3]; 3]) -> [f64; 3] {
    let [x, y, z] = std::array::from_fn(|i| b[i] - a[i]);
    let [u, v, w] = std::array::from_fn(|i| c[i] - a[i]);
    [y * w - z * v, z * u - x * w, x * v - y * u]
}

/// Replay from the immutable input so undo and reset do not accumulate rounding.
/// The second field is a legacy corner (3 for all) or an explicit set of
/// indexed vertices. Shared vertices move once, even for an entire brush.
pub fn apply(base: &[u8], request: &str) -> Result<Vec<u8>, &'static str> {
    if request.len() > 2 * 1024 * 1024 {
        return Err("Patch too large");
    }
    let mut rows = request.split(';');
    if rows.next() != Some(key(base).as_str()) {
        return Err("Different BSP revision");
    }
    let (original, triangles) = decode_indexed(base, 1_000_000, 250_000)?;
    let mut points = original.clone();
    for (index, row) in rows.enumerate() {
        if index >= 512 {
            return Err("Too many edits");
        }
        let mut fields = row.split(',');
        let mut next = || fields.next().ok_or("Missing patch value");
        let id: usize = next()?.parse().map_err(|_| "Invalid triangle")?;
        let target = next()?;
        let ids = triangles.get(id).ok_or("Unknown triangle")?;
        let mut delta = [0.; 3];
        for d in &mut delta {
            *d = next()?.parse::<f64>().map_err(|_| "Invalid distance")?;
            if !d.is_finite() || d.abs() > 10000. {
                return Err("Invalid distance");
            }
        }
        if fields.next().is_some() || delta == [0.; 3] {
            return Err("Invalid edit");
        }
        let mut translate = |vertex: usize| {
            let p = points.get_mut(vertex).ok_or("Unknown vertex")?;
            for (x, d) in p.iter_mut().zip(delta) {
                *x += d / 1000.;
            }
            Ok::<_, &'static str>(())
        };
        if let Some(list) = target.strip_prefix("v:") {
            let mut previous = None;
            for field in list.split(':') {
                let vertex: usize = field.parse().map_err(|_| "Invalid vertex")?;
                if previous.is_some_and(|i| i >= vertex) {
                    return Err("Expected sorted unique indices");
                }
                translate(vertex)?;
                previous = Some(vertex);
            }
        } else if target == "3" {
            for &vertex in ids {
                translate(vertex)?;
            }
        } else {
            let corner: usize = target.parse().map_err(|_| "Invalid corner")?;
            translate(*ids.get(corner).ok_or("Invalid corner")?)?;
        }
    }
    for ids in &triangles {
        let before = normal(ids.map(|i| original[i]));
        let after = normal(ids.map(|i| points[i]));
        let dot = before.iter().zip(after).map(|(a, b)| a * b).sum::<f64>();
        if !dot.is_finite() || dot <= 0. {
            return Err("Collapsed or flipped triangle");
        }
    }
    encode_indexed(&points, &triangles)
}

#[cfg(test)]
mod tests {
    use super::super::collision::CollisionMesh;
    use super::*;
    fn tetra() -> Vec<u8> {
        encode_indexed(
            &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            &[[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
        )
        .unwrap()
    }
    #[test]
    #[ignore = "requires installed F2 diagnostic mesh"]
    fn installed_f2_vertex_round_trip() {
        let path = std::env::var("L2_EDIT_BCI1").unwrap();
        let bytes = std::fs::read(path).unwrap();
        let id = key(&bytes);
        let changed = apply(&bytes, &format!("{id};0,0,0,0,1")).unwrap();
        let original = CollisionMesh::from_canonical_bytes(&bytes, 250_000).unwrap();
        let draft = CollisionMesh::from_canonical_bytes(&changed, 250_000).unwrap();
        assert_eq!(draft.len(), 9540);
        let a = original.triangle(0).unwrap().vertices;
        let b = draft.triangle(0).unwrap().vertices;
        assert!((b[0][2] - a[0][2] - 0.001).abs() < 1e-10);
        assert_eq!(a[1..], b[1..]);
        assert_eq!(apply(&bytes, &id).unwrap(), bytes);
    }
    #[test]
    fn indexed_selection_moves_each_point_once() {
        let base = tetra();
        let run = |ids: &str| apply(&base, &format!("{};0,{ids},10,20,30", key(&base)));
        let (v, _) = decode_indexed(&run("v:0:1:2:3").unwrap(), 4, 4).unwrap();
        assert_eq!(v[0], [0.01, 0.02, 0.03]);
        assert_eq!(v[3], [0.01, 0.02, 1.03]);
        assert_eq!(run("v:0:1:2"), run("3"));
        for bad in ["v:", "v:0:0", "v:1:0", "v:4", "v:0:foo"] {
            assert!(run(bad).is_err());
        }
    }
    #[test]
    fn shared_vertices_and_collision_follow_the_draft() {
        let base = tetra();
        let patched = apply(&base, &format!("{};0,3,0,0,100;0,0,0,0,50", key(&base))).unwrap();
        let mesh = CollisionMesh::from_canonical_bytes(&patched, 4).unwrap();
        let a = mesh.triangle(0).unwrap().vertices;
        assert_eq!(mesh.triangle(1).unwrap().vertices[0], a[0]);
        assert!((a[0][2] - 0.15).abs() < 1e-12);
        assert_eq!(a[1][2], 0.1);
        let hit = mesh
            .raycast([0.25, 0.25, -1.], [0., 0., 1.], 10., 100)
            .unwrap()
            .unwrap();
        assert_eq!(hit.triangle, 0);
        assert!((hit.distance - 1.125).abs() < 1e-12);
        assert_eq!(apply(&base, &key(&base)).unwrap(), base);
    }
    #[test]
    fn reject_wrong_revision_and_bad_geometry_including_neighbors() {
        let base = tetra();
        assert!(apply(&base, "wrong").is_err());
        for row in [
            "4,0,1,0,0",
            "0,4,1,0,0",
            "0,0,NaN,0,0",
            "0,0,0,0,0",
            "0,3,0,0,1000",
            "0,3,0,0,1500",
            "0,0,1,0,0;1,0,0,0,inf",
        ] {
            assert!(
                apply(&base, &format!("{};{row}", key(&base))).is_err(),
                "{row}"
            );
        }
    }
}
