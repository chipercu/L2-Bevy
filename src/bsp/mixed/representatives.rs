use super::{Polygon, vertex_distance, vertex_key as key};
use std::collections::{BTreeMap, BTreeSet};

type Point = [f64; 3];

fn charge(budget: &mut usize, cost: usize) -> Result<(), &'static str> {
    *budget = budget.checked_sub(cost).ok_or("spatial weld budget")?;
    Ok(())
}

// Choose only original corners which satisfy every incident support plane
// to roundoff. Membership of weld groups and their topology stay fixed.
pub(super) fn refine(
    original: &[Polygon],
    welded: &mut Vec<Polygon>,
    epsilon: f64,
    mut remaining: usize,
) -> Result<(), &'static str> {
    let mut trial = welded.clone();
    refine_groups(original, &mut trial, epsilon, &mut remaining)?;
    *welded = trial;
    Ok(())
}

fn refine_groups(
    original: &[Polygon],
    welded: &mut Vec<Polygon>,
    epsilon: f64,
    budget: &mut usize,
) -> Result<(), &'static str> {
    if original.len() != welded.len()
        || original
            .iter()
            .zip(welded.iter())
            .any(|(a, b)| a.surface != b.surface)
    {
        return Ok(());
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (i, face) in welded.iter().enumerate() {
        charge(budget, face.vertices.len())?;
        for (j, &point) in face.vertices.iter().enumerate() {
            groups.entry(key(point)).or_default().push((i, j));
        }
    }
    let mut split = BTreeMap::new();
    let mut reserved = BTreeSet::new();
    for p in welded.iter() {
        for (i, &v) in p.vertices.iter().enumerate() {
            reserved.insert(edge(v, p.vertices[(i + 1) % p.vertices.len()]));
        }
    }
    let mut used = BTreeSet::new();
    for (&current, corners) in &groups {
        if corners.iter().any(|&(i, _)| split.contains_key(&i)) {
            continue;
        }
        let mut candidates = BTreeSet::new();

        for &(i, _) in corners {
            charge(budget, original[i].vertices.len())?;
            for &v in &original[i].vertices {
                if vertex_distance(current, key(v)) <= epsilon {
                    candidates.insert(key(v));
                }
            }
        }
        if candidates.len() < 2 {
            continue;
        }
        let fits = |point: Point, limit: f64| {
            corners.iter().all(|&(i, _)| {
                let from = original[i].vertices[0];
                let delta: Point = std::array::from_fn(|k| point[k] - from[k]);
                let normal = original[i].surface.normal;
                let length = normal[0].hypot(normal[1]).hypot(normal[2]);
                let offset = (0..3).map(|k| normal[k] * delta[k]).sum::<f64>().abs();
                let scale = point
                    .iter()
                    .chain(&from)
                    .map(|x| x.abs())
                    .fold(1., f64::max);
                offset <= length * limit.max(32. * f64::EPSILON * scale).min(epsilon)
            })
        };
        charge(budget, corners.len())?;
        // The closest source-occupancy sample is a quarter epsilon from
        // the face. Keep corners already inside that plane-distance bound.
        if fits(current.map(f64::from_bits), epsilon / 4.) {
            continue;
        }
        for candidate in candidates {
            charge(budget, corners.len())?;
            if groups.contains_key(&candidate) || used.contains(&candidate) {
                continue;
            }
            let point = candidate.map(f64::from_bits);
            if !fits(point, 0.) {
                continue;
            }
            for &(i, _) in corners {
                let n = welded[i].vertices.len();
                charge(budget, n.saturating_mul(n))?;
            }
            for &(i, j) in corners {
                welded[i].vertices[j] = point;
            }
            let mut pieces = Vec::new();
            let mut valid = true;
            for &(i, j) in corners {
                let p = &welded[i];
                match p.boundary_error(epsilon, true) {
                    None if oriented(p) => continue,
                    Some("nonconvex face") => {}
                    _ => {
                        valid = false;
                        break;
                    }
                }
                let Some((diagonal, faces)) = partition(p, j, epsilon, &reserved, budget)? else {
                    valid = false;
                    break;
                };
                if pieces.iter().any(|(_, d, _)| *d == diagonal) {
                    valid = false;
                    break;
                }
                pieces.push((i, diagonal, faces));
            }
            if valid {
                for (i, d, faces) in pieces {
                    reserved.insert(d);
                    split.insert(i, faces);
                }
                used.insert(candidate);
                break;
            }
            for &(i, j) in corners {
                welded[i].vertices[j] = current.map(f64::from_bits);
            }
        }
    }
    for (i, [a, b]) in split {
        welded[i] = a;
        welded.push(b);
    }
    let changed = used.len();
    if changed > 0 {
        eprintln!("Weld representatives restored to incident planes: {changed}");
    }
    Ok(())
}

type Edge = ([u64; 3], [u64; 3]);
fn edge(a: Point, b: Point) -> Edge {
    let (a, b) = (key(a), key(b));
    (a.min(b), a.max(b))
}

// A restored seam may have a shallow inward corner. Preserve the entire
// boundary and require opposite traversal of a previously unused diagonal.
fn partition(
    p: &Polygon,
    corner: usize,
    epsilon: f64,
    reserved: &BTreeSet<Edge>,
    budget: &mut usize,
) -> Result<Option<(Edge, [Polygon; 2])>, &'static str> {
    let n = p.vertices.len();
    let mut ring = p.vertices.clone();
    ring.rotate_left(corner);
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            charge(budget, n.saturating_mul(n).saturating_mul(2))?;
            let diagonal = edge(ring[i], ring[j]);
            if reserved.contains(&diagonal) {
                continue;
            }
            let a = Polygon {
                vertices: ring[i..=j].to_vec(),
                surface: p.surface.clone(),
            };
            let b = Polygon {
                vertices: ring[j..].iter().chain(&ring[..=i]).copied().collect(),
                surface: p.surface.clone(),
            };
            if [&a, &b]
                .iter()
                .all(|q| q.validate_boundary(epsilon, true) && oriented(q))
            {
                return Ok(Some((diagonal, [a, b])));
            }
        }
    }
    Ok(None)
}

fn oriented(p: &Polygon) -> bool {
    let a = p.vertices[0];
    let mut area = 0.;
    for pair in p.vertices[1..].windows(2) {
        let u: Point = std::array::from_fn(|k| pair[0][k] - a[k]);
        let v: Point = std::array::from_fn(|k| pair[1][k] - a[k]);
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        area += (0..3).map(|k| cross[k] * p.surface.normal[k]).sum::<f64>();
    }
    area.is_finite() && area > 0.
}

#[cfg(test)]
mod tests {
    use super::super::super::polygon::Surface;
    use super::super::super::repair::weld_spatial;
    use super::*;

    fn face(id: i32, normal: Point, vertices: [Point; 3]) -> Polygon {
        Polygon {
            vertices: vertices.to_vec(),
            surface: Surface {
                brush_ref: id,
                polygon_index: 0,
                material_ref: -id,
                flags: 8,
                base: [0.; 3],
                normal,
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        }
    }

    #[test]
    fn intersection_corner_wins_in_both_input_orders() {
        let a = face(
            1,
            [0., 0., 1.],
            [[9.5e-9, 0., 0.], [1., 0., 0.], [1., 1., 0.]],
        );
        let b = face(2, [1., 0., 0.], [[0.; 3], [0., 1., 0.], [0., 0., 1.]]);
        for input in [[a.clone(), b.clone()], [b.clone(), a.clone()]] {
            let mut out = weld_spatial(&input, 1e-8, 1e-8, 1000).unwrap();
            refine(&input, &mut out, 1e-8, 1000).unwrap();
            for (p, q) in input.iter().zip(out) {
                assert_eq!(q.vertices[0], [0.; 3]);
                assert_eq!(q.vertices[1..], p.vertices[1..]);
                assert_eq!(q.surface, p.surface);
            }
        }
        assert_eq!(a.vertices[0][0], 9.5e-9);
    }

    #[test]
    fn shallow_notch_preserves_perimeter_and_opposite_diagonal() {
        let mut p = face(3, [0., 0., 1.], [[0., 0., 0.], [2., 0., 0.], [2., 2., 0.]]);
        p.vertices.extend([[1., 2. - 1e-6, 0.], [0., 2., 0.]]);
        assert_eq!(p.boundary_error(1e-8, true), Some("nonconvex face"));
        let (diagonal, parts) = partition(&p, 3, 1e-8, &BTreeSet::new(), &mut 1000)
            .unwrap()
            .unwrap();
        let mut expected = super::super::residual_edges(std::slice::from_ref(&p));
        expected.insert(diagonal, 1);
        expected.insert((diagonal.1, diagonal.0), 1);
        assert_eq!(super::super::residual_edges(&parts), expected);
        assert!(
            parts
                .iter()
                .all(|q| q.surface == p.surface && q.validate_boundary(1e-8, true) && oriented(q))
        );
        assert!(partition(&p, 3, 1e-8, &BTreeSet::new(), &mut 0).is_err());
    }

    #[test]
    fn failed_refinement_preserves_input() {
        let a = face(
            1,
            [0., 0., 1.],
            [[9.5e-9, 0., 0.], [1., 0., 0.], [1., 1., 0.]],
        );
        let b = face(2, [1., 0., 0.], [[0.; 3], [0., 1., 0.], [0., 0., 1.]]);
        let input = [a, b];
        let before = weld_spatial(&input, 1e-8, 1e-8, 1000).unwrap();
        let mut trial = before.clone();
        assert!(refine(&input, &mut trial, 1e-8, 0).is_err());
        assert_eq!(trial, before);
    }
}
