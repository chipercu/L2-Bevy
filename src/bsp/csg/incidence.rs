//! Check for unsplit contacts only after exact directed pairing succeeds.
type Point = [f64; 3];
type Key = [u64; 3];

pub(super) fn has_interior_vertex(edges: impl Iterator<Item = (Key, Key)>) -> bool {
    let segments: Vec<_> = edges
        .map(|(a, b)| (a.map(f64::from_bits), b.map(f64::from_bits)))
        .collect();
    let mut points: Vec<_> = segments.iter().flat_map(|&(a, b)| [a, b]).collect();
    points.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
    points.dedup();
    let axes: [Vec<Point>; 3] = std::array::from_fn(|axis| {
        let mut sorted = points.clone();
        sorted.sort_unstable_by(|a, b| a[axis].total_cmp(&b[axis]));
        sorted
    });
    segments.iter().any(|&(a, b)| {
        // A strict interior point is strictly inside every nonconstant
        // coordinate interval. Search only the least populated slab.
        let mut candidates = points.as_slice();
        for (k, sorted) in axes.iter().enumerate() {
            let lo = a[k].min(b[k]);
            let hi = a[k].max(b[k]);
            let range = if lo == hi {
                sorted.partition_point(|p| p[k] < lo)..sorted.partition_point(|p| p[k] <= hi)
            } else {
                sorted.partition_point(|p| p[k] <= lo)..sorted.partition_point(|p| p[k] < hi)
            };
            if range.is_empty() {
                return false;
            }
            if range.len() < candidates.len() {
                candidates = &sorted[range];
            }
        }
        candidates.iter().any(|&p| interior(a, b, p))
    })
}

fn interior(a: Point, b: Point, p: Point) -> bool {
    let mut axis = None;
    for k in 0..3 {
        if a[k] == b[k] {
            if p[k] != a[k] {
                return false;
            }
        } else if p[k] <= a[k].min(b[k]) || p[k] >= a[k].max(b[k]) {
            return false;
        } else if let Some(i) = axis {
            if !aligned([a[i], a[k]], [b[i], b[k]], [p[i], p[k]]) {
                return false;
            }
        } else {
            axis = Some(k);
        }
    }
    axis.is_some()
}

// Evaluate the signed area without interpolating a rounded parameter t.
// Each product contributes its rounded value and fused residual. TwoSum
// retains the low terms when the six products cancel in regional coordinates.
fn aligned([x, y]: [f64; 2], [u, v]: [f64; 2], [s, t]: [f64; 2]) -> bool {
    let mut terms = [0.; 12];
    let mut n = 0;
    for (a, b) in [(x, v), (-y, u), (u, t), (-v, s), (s, y), (-t, x)] {
        let product = a * b;
        for mut sum in [a.mul_add(b, -product), product] {
            let mut next = 0;
            for i in 0..n {
                let old = terms[i];
                let total = sum + old;
                let hi = total - sum;
                let residual = (sum - (total - hi)) + (old - hi);
                if residual != 0. {
                    terms[next] = residual;
                    next += 1;
                }
                sum = total;
            }
            if sum != 0. {
                terms[next] = sum;
                next += 1;
            }
            n = next;
        }
    }
    n == 0
}

#[test]
fn oblique_contact_is_strict_and_independent_of_direction() {
    let a = [12345., -777., 29.];
    let b = [12360., -768., 50.];
    let p = [12350., -774., 36.];
    assert!(interior(a, b, p));
    assert!(interior(b, a, p));
    assert!(!interior(a, b, [p[0], p[1].next_up(), p[2]]));
    assert!(!interior(a, b, a));
    assert!(!interior(a, b, b));
}
