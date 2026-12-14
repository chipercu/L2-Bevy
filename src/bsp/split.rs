use super::plane::{Plane, Side};

#[derive(Debug, PartialEq)]
pub enum Split {
    Front,
    Back,
    Coplanar,
    Spanning {
        front: Vec<[f64; 3]>,
        back: Vec<[f64; 3]>,
    },
}

/// Splits an ordered convex polygon. Caller must validate planarity and convexity.
/// Preserves winding; does not yet remove degenerate fragments.
pub fn split_convex(vertices: &[[f64; 3]], plane: &Plane, epsilon: f64) -> Option<Split> {
    if vertices.len() < 3 {
        return None;
    }
    let sides: Vec<_> = vertices
        .iter()
        .map(|&v| plane.classify(v, epsilon))
        .collect::<Option<_>>()?;
    let front = sides.contains(&Side::Front);
    let back = sides.contains(&Side::Back);
    match (front, back) {
        (false, false) => return Some(Split::Coplanar),
        (true, false) => return Some(Split::Front),
        (false, true) => return Some(Split::Back),
        _ => {}
    }
    let (mut front, mut back) = (Vec::new(), Vec::new());
    for i in 0..vertices.len() {
        let j = (i + 1) % vertices.len();
        let (a, b) = (vertices[i], vertices[j]);
        let (sa, sb) = (sides[i], sides[j]);
        if sa != Side::Back {
            front.push(a);
        }
        if sa != Side::Front {
            back.push(a);
        }
        if matches!(
            (sa, sb),
            (Side::Front, Side::Back) | (Side::Back, Side::Front)
        ) {
            let da = plane.signed_distance(a)?;
            let db = plane.signed_distance(b)?;
            let denom = da - db;
            if !denom.is_finite() {
                return None;
            }
            let t = da / denom;
            // Canonical edge direction makes shared-edge intersections bit-identical.
            let (a, b, t) = if a.map(f64::to_bits) <= b.map(f64::to_bits) {
                (a, b, t)
            } else {
                (b, a, db / (db - da))
            };
            let v = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
            if !v.iter().all(|x| x.is_finite()) {
                return None;
            }
            front.push(v);
            back.push(v);
        }
    }
    // Remove only exactly repeated adjacent points, including the closing edge.
    for ring in [&mut front, &mut back] {
        ring.dedup();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if ring.len() < 3 {
            return None;
        }
    }
    Some(Split::Spanning { front, back })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_quad_with_identical_seam() {
        let p = Plane::from_point_normal([0.; 3], [1., 0., 0.]).unwrap();
        let v = [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]];
        let Split::Spanning { front, back } = split_convex(&v, &p, 1e-8).unwrap() else {
            panic!("expected split")
        };
        assert_eq!(front.len(), 4);
        assert_eq!(back.len(), 4);
        for point in [[0., -1., 0.], [0., 1., 0.]] {
            assert!(front.contains(&point) && back.contains(&point));
        }
    }
    #[test]
    fn coplanar_and_invalid() {
        let p = Plane::from_point_normal([0.; 3], [0., 0., 1.]).unwrap();
        let v = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        assert_eq!(split_convex(&v, &p, 0.), Some(Split::Coplanar));
        assert_eq!(split_convex(&v, &p, -1.), None);
    }
}
