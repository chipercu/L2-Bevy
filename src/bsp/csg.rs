use super::{
    polygon::Polygon,
    tree::{Node, build},
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Union,
    Subtract,
    Intersect,
}
/// Prepare a bounded partition tree for a solid. Boolean clipping and orientation
/// reversal are intentionally not exposed until solid validation is implemented.
pub fn prepare_solid(
    polygons: Vec<Polygon>,
    epsilon: f64,
    budget: usize,
) -> Result<Option<Box<Node>>, &'static str> {
    let mut budget = budget;
    build(polygons, epsilon, 128, &mut budget)
}

/// Experimental boolean operations on caller-validated closed outward-oriented solids.
/// Does not yet validate manifold topology or repair T-junctions.
pub fn boolean(
    a: Vec<Polygon>,
    b: Vec<Polygon>,
    op: Operation,
    epsilon: f64,
    mut budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    boolean_with_budget(a, b, op, epsilon, &mut budget)
}
/// Share a partition/clipping budget across multiple operations.
pub fn boolean_with_budget(
    a: Vec<Polygon>,
    b: Vec<Polygon>,
    op: Operation,
    epsilon: f64,
    budget: &mut usize,
) -> Result<Vec<Polygon>, &'static str> {
    if !epsilon.is_finite() || epsilon <= 0.0 {
        return Err("invalid epsilon");
    }
    for (side, ps) in [("accumulator", &a), ("brush", &b)] {
        for p in ps {
            if let Some(reason) = p.boundary_error(epsilon, false) {
                eprintln!(
                    "CSG {side}: brush {} polygon {} vertices {}: {reason}",
                    p.surface.brush_ref,
                    p.surface.polygon_index,
                    p.vertices.len()
                );
                return Err("invalid input polygon");
            }
        }
    }
    if a.is_empty() || b.is_empty() {
        return Ok(match op {
            Operation::Union => a.into_iter().chain(b).collect(),
            Operation::Subtract => a,
            Operation::Intersect => Vec::new(),
        });
    }
    // Strictly separated bounding boxes cannot interact. Preserve exact geometry.
    if separated_bounds(&a, &b, epsilon) {
        return Ok(match op {
            Operation::Union => a.into_iter().chain(b).collect(),
            Operation::Subtract => a,
            Operation::Intersect => Vec::new(),
        });
    }
    // The BSP trees classify space. Their build-time partitions are not boundary
    // edges of the Boolean result. Emit fragments of the original operands only.
    let brush_bounds = Bounds::of(&b);
    let mut tree_a = build(a.clone(), epsilon, 128, budget)?.ok_or("empty A")?;
    let mut tree_b = build(b.clone(), epsilon, 128, budget)?.ok_or("empty B")?;
    if op != Operation::Union {
        tree_a.invert();
    }
    if op == Operation::Intersect {
        tree_b.invert();
    }

    let mut out = Vec::new();
    let mut touching = Vec::new();
    for mut p in a {
        if brush_bounds.separated(&Bounds::of(std::slice::from_ref(&p)), epsilon) {
            if op != Operation::Intersect {
                out.push(p);
            }
        } else {
            if op != Operation::Union {
                p.flip();
            }
            touching.push(p);
        }
    }
    let mut kept = tree_b.clip_polygons(touching, epsilon, budget)?;
    if op != Operation::Union {
        for p in &mut kept {
            p.flip();
        }
    }
    out.extend(kept);

    // The accumulator owns coincident exterior faces. Check both sides of
    // incoming coplanar fragments, including coplanar splitter extensions.
    let mut incoming = tree_a.clip_polygons(b, epsilon, budget)?;
    for p in &mut incoming {
        p.flip();
    }
    let mut incoming = tree_a.clip_polygons(incoming, epsilon, budget)?;
    if op != Operation::Subtract {
        for p in &mut incoming {
            p.flip();
        }
    }
    out.extend(incoming);
    finish_fragments(out, epsilon, budget)
}

pub(super) fn finish_fragments(
    out: Vec<Polygon>,
    epsilon: f64,
    budget: &mut usize,
) -> Result<Vec<Polygon>, &'static str> {
    // Splitting may introduce collinear boundary vertices. Preserve all segments
    // by triangulating the convex boundary, rather than dropping vertices.
    let mut strict = Vec::new();
    for mut p in out {
        if negligible_triangle(&p, epsilon) {
            eprintln!(
                "CSG discarded numerical sliver brush {} polygon {}",
                p.surface.brush_ref, p.surface.polygon_index
            );
            trace_sliver(&p, epsilon, "discarded");
            continue;
        }
        if p.boundary_error(epsilon, true) == Some("short edge") {
            let original = p.vertices.len();
            let original_vertices = p.vertices.clone();
            let mut i = 0;
            while i < p.vertices.len() && p.vertices.len() > 3 {
                let j = (i + 1) % p.vertices.len();
                let a = p.vertices[i];
                let b = p.vertices[j];
                if (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]) <= epsilon {
                    p.vertices.remove(j);
                    i = 0;
                } else {
                    i += 1;
                }
            }
            if negligible_triangle(&p, epsilon) {
                eprintln!(
                    "CSG discarded collapsed numerical sliver brush {} polygon {}",
                    p.surface.brush_ref, p.surface.polygon_index
                );
                trace_sliver(&p, epsilon, "collapsed");
                continue;
            }
            if p.validate_boundary(epsilon, true) {
                eprintln!(
                    "CSG short-edge cleanup brush {} polygon {}: {} -> {} vertices",
                    p.surface.brush_ref,
                    p.surface.polygon_index,
                    original,
                    p.vertices.len()
                );
            } else {
                eprintln!(
                    "CSG short-edge cleanup rejected brush {} polygon {}: {:?}; original {:?}; remaining {:?}; normal {:?}",
                    p.surface.brush_ref,
                    p.surface.polygon_index,
                    p.boundary_error(epsilon, true),
                    original_vertices,
                    p.vertices,
                    p.surface.normal
                );
                return Err("unrepairable short edge");
            }
        }
        if p.validate_convex(epsilon) {
            strict.push(p);
            continue;
        }
        if p.vertices.len() == 3 && !p.validate_convex(epsilon) {
            eprintln!(
                "CSG invalid source triangle brush {} polygon {}: {:?}; vertices {:?}",
                p.surface.brush_ref,
                p.surface.polygon_index,
                p.boundary_error(epsilon, false),
                p.vertices
            );
            return Err("invalid derived triangle");
        }
        if !p.validate_boundary(epsilon, true) {
            eprintln!(
                "CSG output brush {} polygon {}: {:?}",
                p.surface.brush_ref,
                p.surface.polygon_index,
                p.boundary_error(epsilon, true)
            );
            return Err("invalid output polygon");
        }
        let n = p.vertices.len();
        *budget = budget
            .checked_sub(n.checked_mul(n).ok_or("output overflow")?)
            .ok_or("output repair budget")?;
        let (v, t) = super::triangulation::boundary_fan(&p, epsilon).ok_or("output fan failed")?;
        for ids in t {
            let q = Polygon {
                vertices: ids.map(|i| v[i as usize]).to_vec(),
                surface: p.surface.clone(),
            };
            if !q.validate_convex(epsilon) {
                if negligible_triangle(&q, epsilon) {
                    eprintln!(
                        "CSG discarded numerical fan sliver brush {} polygon {}",
                        q.surface.brush_ref, q.surface.polygon_index
                    );
                    continue;
                }
                eprintln!(
                    "CSG invalid fan triangle brush {} polygon {}: {:?}; triangle {:?}; parent {:?}; normal {:?}",
                    q.surface.brush_ref,
                    q.surface.polygon_index,
                    q.boundary_error(epsilon, false),
                    q.vertices,
                    p.vertices,
                    q.surface.normal
                );
                return Err("invalid output triangle");
            }
            strict.push(q);
        }
    }
    let before = strict.len();
    let merged = merge_fragments(strict, epsilon, budget);
    if merged.len() != before {
        eprintln!("CSG coplanar merge: {} -> {}", before, merged.len());
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::super::polygon::Surface;
    use super::*;
    fn cube(x: f64) -> Vec<Polygon> {
        let v = [
            [x, 0., 0.],
            [x + 1., 0., 0.],
            [x + 1., 1., 0.],
            [x, 1., 0.],
            [x, 0., 1.],
            [x + 1., 0., 1.],
            [x + 1., 1., 1.],
            [x, 1., 1.],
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
                    brush_ref: 1,
                    polygon_index: i as u32,
                    material_ref: -1,
                    flags: 0,
                    base: [0.; 3],
                    normal,
                    texture_u: [1., 0., 0.],
                    texture_v: [0., 1., 0.],
                },
            })
            .collect()
    }
    fn volume(ps: &[Polygon]) -> f64 {
        let mut sum = 0.;
        for p in ps {
            let a = p.vertices[0];
            for w in p.vertices[1..].windows(2) {
                let b = w[0];
                let c = w[1];
                sum += a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]);
            }
        }
        sum / 6.
    }
    #[test]
    fn nested_solids_and_material_provenance() {
        let outer = cube(0.);
        let mut inner = cube(0.);
        for p in &mut inner {
            p.surface.brush_ref = 2;
            p.surface.material_ref = -2;
            for v in &mut p.vertices {
                for x in v {
                    *x = 0.25 + *x * 0.5;
                }
            }
        }
        for (op, want) in [
            (Operation::Union, 1.),
            (Operation::Subtract, 0.875),
            (Operation::Intersect, 0.125),
        ] {
            let out = boolean(outer.clone(), inner.clone(), op, 1e-8, 100000).unwrap();
            assert!(
                (volume(&out) - want).abs() < 1e-8,
                "{op:?}: {}",
                volume(&out)
            );
            assert!(out.iter().all(|p| matches!(
                (p.surface.brush_ref, p.surface.material_ref),
                (1, -1) | (2, -2)
            )));
            if op == Operation::Subtract {
                assert!(out.iter().any(|p| p.surface.brush_ref == 2));
            }
        }
    }
    #[test]
    fn partial_wedge_contact_cannot_hide_behind_two_closed_shells() {
        let mut shells = cube(0.);
        let mut wedge = cube(0.25);
        for p in &mut wedge {
            p.surface.brush_ref = 2;
            p.surface.material_ref = -2;
            for [_, y, z] in &mut p.vertices {
                *y += 1. + (1. - *z) / 32.;
            }
            if p.surface.normal[1] != 0. {
                let sign = p.surface.normal[1];
                let scale = 32_f64.hypot(1.);
                p.surface.normal = [0., sign * 32. / scale, sign / scale];
            }
        }
        assert!(validate_closed_edges(&wedge, 1e-8));
        shells.extend(wedge);
        assert!(!validate_closed_edges(&shells, 1e-8));
        let split = super::super::repair::subdivide_edges(&shells, 100000).unwrap();
        assert!(!validate_closed_edges(&split, 1e-8));
        for face in &mut shells[6..] {
            for v in &mut face.vertices {
                v[1] += 1e-10;
            }
        }
        assert!(validate_closed_edges(&shells, 1e-8));
    }

    #[test]
    fn closed_edges_reject_missing_duplicate_and_flipped_faces() {
        let p = cube(0.);
        assert!(validate_closed_edges(&p, 1e-8));
        let mut q = p.clone();
        q.pop();
        assert!(!validate_closed_edges(&q, 1e-8));
        let mut q = p.clone();
        q.push(p[0].clone());
        assert!(!validate_closed_edges(&q, 1e-8));
        let mut q = p.clone();
        q[0].flip();
        assert!(!validate_closed_edges(&q, 1e-8));
    }
    #[test]
    fn rejects_exhausted_budget() {
        assert!(boolean(cube(0.), cube(0.5), Operation::Union, 1e-8, 1).is_err());
    }
    #[test]
    fn repaired_union_mesh() {
        let out = boolean(cube(0.), cube(0.5), Operation::Union, 1e-8, 100000).unwrap();
        let repaired = super::super::repair::subdivide_edges(&out, 100000).unwrap();
        assert!(validate_closed_edges(&repaired, 1e-8));
        assert!((volume(&repaired) - 1.5).abs() < 1e-8);
        for p in &repaired {
            let m = super::super::mesh::boundary_mesh(p, 1e-8).unwrap();
            assert_eq!(m.positions.len(), m.uv.len());
            assert_eq!(m.material_ref, p.surface.material_ref);
            assert_eq!(m.triangles.len(), p.vertices.len());
            for (i, t) in m.triangles.iter().enumerate() {
                assert_eq!(t[1] as usize, i);
                assert_eq!(t[2] as usize, (i + 1) % p.vertices.len());
                let [a, b, c] = t.map(|j| m.positions[j as usize]);
                let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
                let cross = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                assert!((0..3).map(|k| cross[k] * p.surface.normal[k]).sum::<f64>() > 0.);
            }
        }
    }
    #[test]
    fn cube_booleans() {
        for (x, expected) in [
            (0.5, [1.5, 0.5, 0.5]),
            (2., [2., 1., 0.]),
            (0., [1., 0., 1.]),
            (1., [2., 1., 0.]),
        ] {
            for (op, want) in [Operation::Union, Operation::Subtract, Operation::Intersect]
                .into_iter()
                .zip(expected)
            {
                let out = boolean(cube(0.), cube(x), op, 1e-8, 100000).unwrap();
                assert!(
                    (volume(&out) - want).abs() < 1e-8,
                    "{op:?} x={x}: {}",
                    volume(&out)
                );
            }
        }
    }
}

mod incidence;

/// Conservative topology check for already welded input.
/// Opposite pairs alone miss partially overlapping edges on closed shells.
pub fn validate_closed_edges(polygons: &[Polygon], epsilon: f64) -> bool {
    use std::collections::BTreeMap;
    if polygons.is_empty() {
        return false;
    }
    let key = |v: [f64; 3]| v.map(|x| if x == 0.0 { 0 } else { x.to_bits() });
    let mut edges = BTreeMap::<([u64; 3], [u64; 3]), (usize, usize)>::new();
    for p in polygons {
        if !p.validate_boundary(epsilon, true) {
            return false;
        }
        for i in 0..p.vertices.len() {
            let a = key(p.vertices[i]);
            let b = key(p.vertices[(i + 1) % p.vertices.len()]);
            if a == b {
                return false;
            }
            let (k, forward) = if a < b {
                ((a, b), true)
            } else {
                ((b, a), false)
            };
            let counts = edges.entry(k).or_default();
            if forward {
                counts.0 += 1;
            } else {
                counts.1 += 1;
            }
            if counts.0 > 1 || counts.1 > 1 {
                return false;
            }
        }
    }
    edges.values().all(|&(a, b)| a == 1 && b == 1)
        && !incidence::has_interior_vertex(edges.keys().copied())
}

fn trace_sliver(p: &Polygon, epsilon: f64, stage: &str) {
    eprintln!(
        "V29 CSG sliver {stage}: brush {} face {}, epsilon {:e}, vertices {:?}, source base {:?}, source normal {:?}",
        p.surface.brush_ref,
        p.surface.polygon_index,
        epsilon,
        p.vertices,
        p.surface.base,
        p.surface.normal
    );
}

fn negligible_triangle(p: &Polygon, epsilon: f64) -> bool {
    if p.vertices.len() != 3
        || !epsilon.is_finite()
        || epsilon <= 0.
        || !p.vertices.iter().flatten().all(|x| x.is_finite())
    {
        return false;
    }
    let [a, b, c] = [p.vertices[0], p.vertices[1], p.vertices[2]];
    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
    let len = |x: [f64; 3]| x[0].hypot(x[1]).hypot(x[2]);
    let w = std::array::from_fn(|k| c[k] - b[k]);
    let lengths = [len(u), len(v), len(w)];
    let longest = lengths.into_iter().fold(0., f64::max);

    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    longest == 0. || len(cross) / longest <= epsilon
}
#[cfg(test)]
#[test]
fn real_map_sliver_regression() {
    use super::polygon::Surface;
    let mut p = Polygon {
        vertices: vec![
            [-118.20880004882812, -36.535, 13.255937500000128],
            [-118.21220284693274, -36.535, 13.245937499999982],
            [-118.21220284963671, -36.535, 13.245937499999982],
        ],
        surface: Surface {
            brush_ref: 228,
            polygon_index: 4,
            material_ref: 0,
            flags: 0,
            base: [0.; 3],
            normal: [0., 1., 0.],
            texture_u: [1., 0., 0.],
            texture_v: [0., 0., 1.],
        },
    };
    assert!(negligible_triangle(&p, 1e-8));
    assert!(!negligible_triangle(&p, 1e-10));
    p.vertices[2][0] -= 0.001;
    assert!(!negligible_triangle(&p, 1e-8));
    p.vertices = vec![
        [-28.125937794287275, -29.916692089418476, 24.69337021058587],
        [-28.125937807884966, -29.91669209306385, 24.627343752260582],
        [-28.125937777767334, -29.916692078522658, 24.773586298738376],
    ];
    assert!(negligible_triangle(&p, 1e-8));
    p.vertices[0][1] += 0.0001;
    assert!(!negligible_triangle(&p, 1e-8));
}

pub(super) struct Bounds {
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Bounds {
    pub(super) fn of(polygons: &[Polygon]) -> Self {
        let mut bounds = Self {
            lo: [f64::INFINITY; 3],
            hi: [f64::NEG_INFINITY; 3],
        };
        for vertex in polygons.iter().flat_map(|p| &p.vertices) {
            for (axis, &coordinate) in vertex.iter().enumerate() {
                bounds.lo[axis] = bounds.lo[axis].min(coordinate);
                bounds.hi[axis] = bounds.hi[axis].max(coordinate);
            }
        }
        bounds
    }

    pub(super) fn separated(&self, other: &Self, epsilon: f64) -> bool {
        (0..3).any(|k| other.lo[k] - self.hi[k] > epsilon || self.lo[k] - other.hi[k] > epsilon)
    }
}

pub(super) fn separated_bounds(a: &[Polygon], b: &[Polygon], epsilon: f64) -> bool {
    Bounds::of(a).separated(&Bounds::of(b), epsilon)
}

// Exact reversed shared edge, identical provenance, strictly convex result.
// Optional optimization: bounded work, never consume more than 5% of remaining budget.
fn merge_fragments(mut ps: Vec<Polygon>, epsilon: f64, budget: &mut usize) -> Vec<Polygon> {
    use std::collections::BTreeMap;
    let mut allowance = (*budget / 20).min(200000);
    let initial = allowance;
    let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
    for _ in 0..4 {
        let mut edges = BTreeMap::new();
        let mut pairs = Vec::new();
        for (i, p) in ps.iter().enumerate() {
            for j in 0..p.vertices.len() {
                if allowance == 0 {
                    break;
                }
                allowance -= 1;
                let a = key(p.vertices[j]);
                let b = key(p.vertices[(j + 1) % p.vertices.len()]);
                let prefix = (p.surface.brush_ref, p.surface.polygon_index);
                if let Some(&(k, l)) = edges.get(&(prefix, b, a)) {
                    pairs.push((k, l, i, j));
                }
                edges.insert((prefix, a, b), (i, j));
            }
            if allowance == 0 {
                break;
            }
        }
        let mut removed = vec![false; ps.len()];
        let mut modified = vec![false; ps.len()];
        let mut changed = false;
        for (i, j, k, l) in pairs {
            if i == k
                || removed[i]
                || removed[k]
                || modified[i]
                || modified[k]
                || ps[i].surface != ps[k].surface
            {
                continue;
            }
            let n = ps[i].vertices.len();
            let m = ps[k].vertices.len();
            if j >= n || l >= m || n + m > 66 {
                continue;
            }
            if ps[i].vertices[j] != ps[k].vertices[(l + 1) % m]
                || ps[i].vertices[(j + 1) % n] != ps[k].vertices[l]
            {
                continue;
            }
            let cost = (n + m) * (n + m);
            if allowance < cost {
                break;
            }
            allowance -= cost;
            let mut v = Vec::with_capacity(n + m - 2);
            for q in 0..n {
                v.push(ps[i].vertices[(j + 1 + q) % n]);
            }
            for q in 1..m - 1 {
                v.push(ps[k].vertices[(l + 1 + q) % m]);
            }
            let candidate = Polygon {
                vertices: v,
                surface: ps[i].surface.clone(),
            };
            if candidate.validate_convex(epsilon) {
                ps[i] = candidate;
                removed[k] = true;
                modified[i] = true;
                changed = true;
            }
        }
        let mut i = 0;
        ps.retain(|_| {
            let keep = !removed[i];
            i += 1;
            keep
        });
        if !changed || allowance == 0 {
            break;
        }
    }
    *budget -= initial - allowance;
    ps
}

#[cfg(test)]
#[test]
fn merge_preserves_boundary_and_provenance() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 0,
        material_ref: -7,
        flags: 16,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]],
        surface: surface.clone(),
    };
    let b = Polygon {
        vertices: vec![[0., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        surface: surface.clone(),
    };
    let out = merge_fragments(vec![a.clone(), b.clone()], 1e-8, &mut 100000);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].vertices.len(), 4);
    assert_eq!(out[0].surface, surface);
    let mut other = b.clone();
    other.surface.material_ref = -8;
    assert_eq!(
        merge_fragments(vec![a.clone(), other], 1e-8, &mut 100000).len(),
        2
    );
    assert_eq!(merge_fragments(vec![a, b], 1e-8, &mut 0).len(), 2);
}
