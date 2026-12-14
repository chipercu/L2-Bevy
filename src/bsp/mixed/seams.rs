use super::{
    Polygon, VertexKey, apply_local_residual, residual_edges, vertex_distance, vertex_key,
};
use std::collections::{BTreeMap, BTreeSet};

/// Reconcile a straight edge with one oppositely oriented chain.
pub(super) fn conform_straight_chains(
    ps: &[Polygon],
    epsilon: f64,
    mut budget: usize,
) -> Vec<Polygon> {
    let mut out = ps.to_vec();
    let mut edges = residual_edges(ps);
    let mut outgoing = BTreeMap::<VertexKey, Vec<VertexKey>>::new();
    let mut incoming = BTreeMap::<VertexKey, usize>::new();
    for (&(a, b), &n) in &edges {
        if n == 1 && !edges.contains_key(&(b, a)) {
            outgoing.entry(a).or_default().push(b);
            *incoming.entry(b).or_default() += 1;
        }
    }
    let mut incidence = BTreeMap::<VertexKey, BTreeSet<usize>>::new();
    for (i, p) in ps.iter().enumerate() {
        for &v in &p.vertices {
            incidence.entry(vertex_key(v)).or_default().insert(i);
        }
    }
    let mut visited = BTreeSet::new();
    let mut repaired = 0;
    for &start in outgoing.keys() {
        if visited.contains(&start) {
            continue;
        }
        let mut ring = Vec::new();
        let mut v = start;
        while visited.insert(v) {
            let Some([next]) = outgoing.get(&v).map(Vec::as_slice) else {
                break;
            };
            if incoming.get(&v) != Some(&1) {
                break;
            }
            ring.push(v);
            v = *next;
        }
        if v != start || !(3..=32).contains(&ring.len()) {
            continue;
        }
        let longest = (0..ring.len())
            .max_by(|&i, &j| {
                let length = |k| vertex_distance(ring[k], ring[(k + 1) % ring.len()]);
                length(i).total_cmp(&length(j))
            })
            .unwrap();
        ring.rotate_left(longest);
        let (a, b) = (ring[0], ring[1]);
        let Some(&owner) = incidence[&a].intersection(&incidence[&b]).find(|&&i| {
            (0..out[i].vertices.len()).any(|j| {
                vertex_key(out[i].vertices[j]) == a
                    && vertex_key(out[i].vertices[(j + 1) % out[i].vertices.len()]) == b
            })
        }) else {
            continue;
        };
        let surface = &out[owner].surface;
        let same_surface = ring[2..].iter().all(|key| {
            incidence[key].iter().all(|&i| {
                out[i].surface.brush_ref == surface.brush_ref
                    && out[i].surface.polygon_index == surface.polygon_index
            })
        });
        let candidate = straight_cuts(a, b, &ring[2..], epsilon).or_else(|| {
            if same_surface && ring.len() == 3 {
                let trial = straight_cuts_bounded(a, b, &ring[2..], epsilon, true);
                eprintln!(
                    "V31 same-source triangular seam trial: brush {}, face {}, projected {}",
                    surface.brush_ref,
                    surface.polygon_index,
                    trial.is_some()
                );
                trial
            } else {
                None
            }
        });
        let Some(cuts) = candidate else {
            let start = a.map(f64::from_bits);
            let end = b.map(f64::from_bits);
            let d: [f64; 3] = std::array::from_fn(|k| end[k] - start[k]);
            let axis = (0..3)
                .max_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs()))
                .unwrap();
            if d[axis] != 0. {
                for &key in &ring[2..] {
                    let p = key.map(f64::from_bits);
                    let t = (p[axis] - start[axis]) / d[axis];
                    let projected = std::array::from_fn(|k| d[k].mul_add(t, start[k]));
                    let gap = vertex_distance(key, vertex_key(projected));
                    let owners: Vec<_> = incidence[&key]
                        .iter()
                        .map(|&i| (out[i].surface.brush_ref, out[i].surface.polygon_index))
                        .collect();
                    eprintln!(
                        "V29 rejected chain: owner ({}, {}), point {:?}, t {}, gap {:e}, epsilon {:e}, incident {:?}",
                        out[owner].surface.brush_ref,
                        out[owner].surface.polygon_index,
                        p,
                        t,
                        gap,
                        epsilon,
                        owners
                    );
                }
            }
            continue;
        };
        if cuts
            .iter()
            .any(|&(from, to)| from != to && incidence.contains_key(&to))
        {
            continue;
        }
        let mut touched = BTreeSet::from([owner]);
        for &(from, to) in &cuts {
            if from != to {
                touched.extend(&incidence[&from]);
            }
        }
        let mut changes = Vec::new();
        for i in touched {
            let p = &out[i];
            let size = p.vertices.len() + cuts.len();
            let cost = size.saturating_mul(size);
            if cost > budget {
                return out;
            }
            budget -= cost;
            let mut q = p.clone();
            q.vertices.clear();
            for (j, &point) in p.vertices.iter().enumerate() {
                let key = vertex_key(point);
                q.vertices.push(
                    cuts.iter()
                        .find(|&&(from, _)| from == key)
                        .map_or(point, |&(_, to)| to.map(f64::from_bits)),
                );
                if i == owner && key == a && vertex_key(p.vertices[(j + 1) % p.vertices.len()]) == b
                {
                    q.vertices
                        .extend(cuts.iter().map(|&(_, to)| to.map(f64::from_bits)));
                }
            }
            changes.push((i, q));
        }
        let accepted = apply_local_residual(&mut out, &mut edges, changes, epsilon);
        if same_surface && ring.len() == 3 {
            eprintln!("V31 triangular seam validation: {accepted}");
        }
        if accepted {
            for &(from, to) in &cuts {
                if from != to {
                    incidence.insert(to, incidence[&from].clone());
                }
            }
            repaired += 1;
        }
    }
    eprintln!("straight boundary chains conformed: {repaired}");
    out
}

fn straight_cuts(
    a: VertexKey,
    b: VertexKey,
    reverse: &[VertexKey],
    epsilon: f64,
) -> Option<Vec<(VertexKey, VertexKey)>> {
    straight_cuts_bounded(a, b, reverse, epsilon, false)
}

fn straight_cuts_bounded(
    a: VertexKey,
    b: VertexKey,
    reverse: &[VertexKey],
    epsilon: f64,
    local_surface: bool,
) -> Option<Vec<(VertexKey, VertexKey)>> {
    let start = a.map(f64::from_bits);
    let end = b.map(f64::from_bits);
    let d: [f64; 3] = std::array::from_fn(|k| end[k] - start[k]);
    let axis = (0..3).max_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs()))?;
    if d[axis] == 0. {
        return None;
    }
    let scale = start.iter().chain(&end).map(|v| v.abs()).fold(1., f64::max);
    let uncertainty = if local_surface {
        epsilon
    } else {
        (32. * f64::EPSILON * scale).min(epsilon)
    };
    let mut cuts = Vec::new();
    let mut last_t = 0.;
    for &from in reverse.iter().rev() {
        let v = from.map(f64::from_bits);
        let t = (v[axis] - start[axis]) / d[axis];
        if !(last_t < t && t < 1.) {
            return None;
        }
        let mut projected = std::array::from_fn(|i| d[i].mul_add(t, start[i]));
        projected[axis] = v[axis];
        let to = vertex_key(projected);
        if vertex_distance(from, to) > uncertainty {
            return None;
        }
        cuts.push((from, to));
        last_t = t;
    }
    Some(cuts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_projection_respects_epsilon() {
        let a = vertex_key([0., 0., 0.]);
        let b = vertex_key([2., 0., 0.]);
        assert!(
            straight_cuts_bounded(a, b, &[vertex_key([1., 8.74e-9, 0.])], 1e-8, true).is_some()
        );
        assert!(
            straight_cuts_bounded(a, b, &[vertex_key([1., 1.01e-8, 0.])], 1e-8, true).is_none()
        );
    }
    #[test]
    fn projection_rejects_real_gap() {
        let a = vertex_key([0., 0., 0.]);
        let b = vertex_key([2., 0., 0.]);
        assert!(straight_cuts(a, b, &[vertex_key([1., 1e-10, 0.])], 1e-8).is_none());
        assert_eq!(
            straight_cuts(a, b, &[vertex_key([1., 1e-16, 0.])], 1e-8).unwrap()[0].1,
            vertex_key([1., 0., 0.])
        );
    }
}
