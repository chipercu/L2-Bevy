use super::polygon::Polygon;
/// Subdivide edges at existing vertices. Does not move vertices or alter UV basis.
/// Exact collinearity only; tolerance-based welding is a separate operation.
pub fn subdivide_edges(polygons: &[Polygon], budget: usize) -> Result<Vec<Polygon>, &'static str> {
    subdivide_edges_near(polygons, budget, 0.)
}
pub fn subdivide_edges_near(
    polygons: &[Polygon],
    mut budget: usize,
    tolerance: f64,
) -> Result<Vec<Polygon>, &'static str> {
    if !tolerance.is_finite() || !(0. ..=1e-8).contains(&tolerance) {
        return Err("subdivision tolerance limits");
    }
    let points: Vec<_> = polygons
        .iter()
        .flat_map(|p| p.vertices.iter().copied())
        .collect();
    if !points.iter().flatten().all(|x| x.is_finite()) {
        return Err("nonfinite vertex");
    }
    let mut unique = points;
    unique.sort_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then(a[1].total_cmp(&b[1]))
            .then(a[2].total_cmp(&b[2]))
    });
    unique.dedup();
    let mut axes: [Vec<[f64; 3]>; 3] = std::array::from_fn(|_| unique.clone());
    for (axis, ps) in axes.iter_mut().enumerate() {
        ps.sort_by(|a, b| a[axis].total_cmp(&b[axis]));
    }
    let mut out = Vec::new();
    for p in polygons {
        if p.vertices.len() < 3 {
            return Err("invalid polygon");
        }
        let mut q = p.clone();
        q.vertices.clear();
        for i in 0..p.vertices.len() {
            let a = p.vertices[i];
            let b = p.vertices[(i + 1) % p.vertices.len()];
            let e: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let axis = (0..3)
                .max_by(|&i, &j| e[i].abs().total_cmp(&e[j].abs()))
                .unwrap();
            if e[axis] == 0. || !e.iter().all(|x| x.is_finite()) {
                return Err("invalid edge");
            }
            let lo = a[axis].min(b[axis]);
            let hi = a[axis].max(b[axis]);
            let mut candidates = &axes[axis][axes[axis].partition_point(|v| v[axis] <= lo)
                ..axes[axis].partition_point(|v| v[axis] < hi)];
            // Intersect with the tightest coordinate slab before testing collinearity.
            for k in 0..3 {
                if k == axis {
                    continue;
                }
                let lower = a[k].min(b[k]) - tolerance;
                let upper = a[k].max(b[k]) + tolerance;
                let ps = &axes[k];
                let slab = &ps
                    [ps.partition_point(|v| v[k] < lower)..ps.partition_point(|v| v[k] <= upper)];
                if slab.len() < candidates.len() {
                    candidates = slab;
                }
            }
            budget = budget
                .checked_sub(candidates.len() + 1)
                .ok_or("repair budget exceeded")?;
            let mut cuts = Vec::new();
            for &v in candidates {
                let t = (v[axis] - a[axis]) / e[axis];
                if t > 0. && t < 1. {
                    let d: [f64; 3] = std::array::from_fn(|k| a[k] + t * e[k] - v[k]);
                    if d[0].hypot(d[1]).hypot(d[2]) <= tolerance {
                        cuts.push((t, v));
                    }
                }
            }
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            cuts.dedup_by(|a, b| a.1 == b.1);
            q.vertices.push(a);
            let distance =
                |x: [f64; 3], y: [f64; 3]| (x[0] - y[0]).hypot(x[1] - y[1]).hypot(x[2] - y[2]);
            for (_, v) in cuts {
                if distance(*q.vertices.last().unwrap(), v) > 1e-8 && distance(v, b) > 1e-8 {
                    q.vertices.push(v);
                }
            }
        }
        if p.validate_boundary(1e-8, true) && !q.validate_boundary(1e-8, true) {
            out.push(p.clone());
        } else {
            out.push(q);
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::super::polygon::Surface;
    use super::*;
    fn poly(vertices: Vec<[f64; 3]>) -> Polygon {
        Polygon {
            vertices,
            surface: Surface {
                brush_ref: 1,
                polygon_index: 0,
                material_ref: -1,
                flags: 0,
                base: [0.; 3],
                normal: [0., 0., 1.],
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        }
    }
    #[test]
    fn welding_is_bounded_and_preserves_input() {
        let a = poly(vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]]);
        let b = poly(vec![[0.0001, 0., 0.], [0., -2., 0.], [2., -2., 0.]]);
        let input = vec![a, b];
        let out = weld_vertices(&input, 0.001, 1e-8, 1000).unwrap();
        assert_eq!(out[1].vertices[0], [0.; 3]);
        assert_eq!(input[1].vertices[0], [0.0001, 0., 0.]);
        assert_eq!(out[1].surface, input[1].surface);
        assert!(weld_vertices(&input, 0.001, 1e-8, 0).is_err());
        assert!(weld_vertices(&input, 3., 1e-8, 1000).is_err());
        assert_eq!(weld_vertices(&input, 0.001, 1e-8, 1000).unwrap(), out);
    }
    #[test]
    fn inserts_existing_midpoint_without_moving_geometry() {
        let a = poly(vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]]);
        let b = poly(vec![[1., 0., 0.], [0., -1., 0.], [2., -1., 0.]]);
        let input = vec![a.clone(), b];
        let out = subdivide_edges(&input, 1000).unwrap();
        assert_eq!(
            out[0].vertices,
            vec![[0., 0., 0.], [1., 0., 0.], [2., 0., 0.], [0., 2., 0.]]
        );
        assert_eq!(out[0].surface, a.surface);
        assert_eq!(subdivide_edges(&out, 1000).unwrap(), out);
        assert!(subdivide_edges(&input, 0).is_err());
    }
}

/// Snap to the first existing representative within tolerance.
/// No transitive clustering; every displacement is bounded by tolerance.
/// Reject the entire result if snapping invalidates a polygon.
pub fn weld_vertices(
    polygons: &[Polygon],
    tolerance: f64,
    epsilon: f64,
    mut budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    if !tolerance.is_finite() || tolerance <= 0. || !epsilon.is_finite() || epsilon <= 0. {
        return Err("invalid tolerance");
    }
    let mut representatives: Vec<[f64; 3]> = Vec::new();
    let mut out = polygons.to_vec();
    for p in &mut out {
        for v in &mut p.vertices {
            if !v.iter().all(|x| x.is_finite()) {
                return Err("nonfinite vertex");
            }
            let mut found = None;
            for &r in &representatives {
                if budget == 0 {
                    return Err("weld budget exceeded");
                }
                budget -= 1;
                let d = (v[0] - r[0]).hypot(v[1] - r[1]).hypot(v[2] - r[2]);
                if d <= tolerance {
                    found = Some(r);
                    break;
                }
            }
            if let Some(r) = found {
                *v = r;
            } else {
                representatives.push(*v);
            }
        }
        if !p.validate_boundary(epsilon, true) {
            return Err("welding invalidated polygon");
        }
    }
    Ok(out)
}

#[derive(Debug, PartialEq, Eq)]
pub enum RepairKind {
    AlreadyClosed,
    ExactSubdivision,
    WeldedSubdivision,
}
/// Diagnostic derived boundary only. Collinear vertices may remain; not CSG-ready.
pub fn closed_candidate(
    polygons: &[Polygon],
    epsilon: f64,
    weld: Option<f64>,
    budget: usize,
) -> Result<(RepairKind, Vec<Polygon>), &'static str> {
    if !epsilon.is_finite() || epsilon <= 0. || budget == 0 || budget > 50_000_000 {
        return Err("invalid repair limits");
    }
    if weld.is_some_and(|t| !t.is_finite() || t <= 0.) {
        return Err("invalid weld tolerance");
    }
    for p in polygons {
        if let Some(e) = p.boundary_error(epsilon, true) {
            return Err(e);
        }
    }
    if super::csg::validate_closed_edges(polygons, epsilon) {
        return Ok((RepairKind::AlreadyClosed, polygons.to_vec()));
    }
    let exact_budget = if weld.is_some() { budget / 3 } else { budget };
    let exact = subdivide_edges(polygons, exact_budget)?;
    if super::csg::validate_closed_edges(&exact, epsilon) {
        return Ok((RepairKind::ExactSubdivision, exact));
    }
    if let Some(t) = weld {
        let snapped = weld_vertices(polygons, t, epsilon, budget / 3)?;
        let repaired = subdivide_edges(&snapped, budget - 2 * (budget / 3))?;
        if super::csg::validate_closed_edges(&repaired, epsilon) {
            return Ok((RepairKind::WeldedSubdivision, repaired));
        }
    }
    Err("boundary remains open")
}
#[cfg(test)]
#[test]
fn closed_candidate_repairs_split_edge() {
    use super::polygon::Surface;
    let a = [0., 0., 0.];
    let b = [2., 0., 0.];
    let c = [0., 2., 0.];
    let d = [0., 0., 2.];
    let m = [1., 0., 0.];
    let faces = [
        (vec![a, c, b], [0., 0., -1.]),
        (vec![a, m, b, d], [0., -1., 0.]),
        (vec![b, c, d], [1., 1., 1.]),
        (vec![c, a, d], [-1., 0., 0.]),
    ];
    let ps: Vec<_> = faces
        .into_iter()
        .enumerate()
        .map(|(i, (vertices, normal))| Polygon {
            vertices,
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
        .collect();
    // Surface base must lie on its own plane.
    let mut ps = ps;
    for p in &mut ps {
        p.surface.base = p.vertices[0];
    }
    let (kind, out) = closed_candidate(&ps, 1e-8, None, 10000).unwrap();
    assert_eq!(kind, RepairKind::ExactSubdivision);
    assert_eq!(ps[0].vertices.len(), 3);
    assert_eq!(out[0].vertices.len(), 4);
    let strict = strict_candidate(&ps, 1e-8, None, 10000).unwrap();
    assert!(strict.iter().all(|p| p.validate_convex(1e-8)));
    assert!(super::csg::validate_closed_edges(&strict, 1e-8));
    assert!(
        strict
            .iter()
            .all(|p| ps.iter().any(|q| q.surface == p.surface))
    );
    assert!((signed_volume(&strict).unwrap() - 8. / 6.).abs() < 1e-10);
    assert_eq!(
        diagnose_candidate(&ps, 10000).unwrap().0,
        CandidateMethod::Strict
    );
    assert!(diagnose_candidate(&ps, 0).is_err());
    let mut reversed = strict.clone();
    for p in &mut reversed {
        p.flip();
    }
    assert!((signed_volume(&reversed).unwrap() + 8. / 6.).abs() < 1e-10);
    assert!(diagnose_candidate(&reversed, 10000).is_err());
    // A missing face must not be silently synthesized by any repair policy.
    let open = ps[..3].to_vec();
    let original = open.clone();
    assert!(matches!(
        diagnose_candidate(&open, 10000),
        Err("no positive closed candidate")
    ));
    assert_eq!(open, original);
    // A successful diagnostic must be deterministic and leave source data intact.
    let original = ps.clone();
    let (method_a, out_a) = diagnose_candidate(&ps, 10000).unwrap();
    let (method_b, out_b) = diagnose_candidate(&ps, 10000).unwrap();
    assert_eq!(method_a, method_b);
    assert_eq!(out_a, out_b);
    assert_eq!(ps, original);
    assert!(closed_candidate(&ps[..1], 1e-8, None, 10000).is_err());
}

/// Convert repaired convex boundaries into strict CSG polygons, preserving all edge segments.
pub fn strict_candidate(
    polygons: &[Polygon],
    epsilon: f64,
    weld: Option<f64>,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    let (_, boundary) = closed_candidate(polygons, epsilon, weld, budget)?;
    let mut out = Vec::new();
    let mut remaining = budget;
    for p in boundary {
        remaining = remaining
            .checked_sub(
                p.vertices
                    .len()
                    .checked_mul(p.vertices.len())
                    .ok_or("validation overflow")?,
            )
            .ok_or("strict validation budget")?;
        if p.validate_convex(epsilon) {
            out.push(p);
            continue;
        }
        let (vertices, triangles) =
            super::triangulation::boundary_fan(&p, epsilon).ok_or("invalid repaired face")?;
        for t in triangles {
            remaining = remaining.checked_sub(1).ok_or("triangle budget")?;
            let q = Polygon {
                vertices: t.map(|i| vertices[i as usize]).to_vec(),
                surface: p.surface.clone(),
            };
            if !q.validate_convex(epsilon) {
                return Err("invalid repaired triangle");
            }
            out.push(q);
        }
    }
    if !super::csg::validate_closed_edges(&out, epsilon) {
        return Err("strict boundary open");
    }
    Ok(out)
}

/// Signed volume diagnostic, translated to the first vertex to reduce cancellation.
/// Positive volume alone does not establish a valid manifold or exclude intersections.
pub fn signed_volume(polygons: &[Polygon]) -> Result<f64, &'static str> {
    let origin = *polygons
        .first()
        .and_then(|p| p.vertices.first())
        .ok_or("empty boundary")?;
    let mut sum = 0.;
    for p in polygons {
        if p.vertices.len() < 3 {
            return Err("invalid face");
        }
        let relative = |v: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| v[i] - origin[i]) };
        let a = relative(p.vertices[0]);
        for pair in p.vertices[1..].windows(2) {
            let b = relative(pair[0]);
            let c = relative(pair[1]);
            sum += a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
        }
    }
    if !sum.is_finite() {
        return Err("invalid volume");
    }
    Ok(sum / 6.)
}

/// Experimental repair of mildly nonplanar convex faces. No original vertex moves.
/// Project only for validation; output triangles use original coordinates and UV basis.
pub fn triangulate_warped(
    p: &Polygon,
    epsilon: f64,
    max_warp: f64,
) -> Result<Vec<Polygon>, &'static str> {
    if !epsilon.is_finite()
        || epsilon <= 0.
        || !max_warp.is_finite()
        || max_warp < epsilon
        || p.vertices.len() < 3
        || p.vertices.len() > 4096
    {
        return Err("warp limits");
    }
    let n = p.surface.normal;
    let len = n[0].hypot(n[1]).hypot(n[2]);
    if !len.is_finite() || len == 0. {
        return Err("invalid normal");
    }
    let n = n.map(|x| x / len);
    let a = p.vertices[0];
    let mut projected = p.clone();
    for v in &mut projected.vertices {
        let d = (0..3).map(|k| (v[k] - a[k]) * n[k]).sum::<f64>();
        if !d.is_finite() || d.abs() > max_warp {
            return Err("warp exceeds limit");
        }
        for k in 0..3 {
            v[k] -= d * n[k];
        }
    }
    if !projected.validate_boundary(epsilon, true) {
        return Err("projected face not convex");
    }
    let mut out = Vec::new();
    let (vertices, triangles) = if projected.validate_convex(epsilon) {
        (
            p.vertices.clone(),
            super::triangulation::convex_fan(p.vertices.len()).ok_or("fan failed")?,
        )
    } else {
        let mut v = p.vertices.clone();
        let count = v.len();
        v.push(std::array::from_fn(|k| {
            p.vertices.iter().map(|x| x[k] / count as f64).sum()
        }));
        (
            v,
            (0..count)
                .map(|i| [count as u32, i as u32, ((i + 1) % count) as u32])
                .collect(),
        )
    };
    for t in triangles {
        let vertices = t.map(|i| vertices[i as usize]);
        let u: [f64; 3] = std::array::from_fn(|k| vertices[1][k] - vertices[0][k]);
        let v: [f64; 3] = std::array::from_fn(|k| vertices[2][k] - vertices[0][k]);
        let c = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = c[0].hypot(c[1]).hypot(c[2]);
        if !l.is_finite() || l == 0. {
            return Err("degenerate triangle");
        }
        let normal = c.map(|x| x / l);
        if (0..3).map(|k| normal[k] * n[k]).sum::<f64>() < 0.999 {
            return Err("triangle normal deviates");
        }
        let mut surface = p.surface.clone();
        surface.normal = normal;
        let q = Polygon {
            vertices: vertices.to_vec(),
            surface,
        };
        if !q.validate_convex(epsilon) {
            return Err("invalid triangle");
        }
        out.push(q);
    }
    Ok(out)
}
/// Diagnostic only: repair face geometry, then require strict closed boundary.
pub fn warped_candidate(
    polygons: &[Polygon],
    epsilon: f64,
    max_warp: f64,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    let mut out = Vec::new();
    let mut remaining = budget;
    for p in polygons {
        let n = p.vertices.len();
        remaining = remaining
            .checked_sub(n.checked_mul(n).ok_or("warp overflow")?)
            .ok_or("warp budget")?;
        match p.boundary_error(epsilon, true) {
            None => out.push(p.clone()),
            Some("nonplanar face") => out.extend(triangulate_warped(p, epsilon, max_warp)?),
            Some(e) => return Err(e),
        }
    }
    strict_candidate(&out, epsilon, None, remaining)
}
#[cfg(test)]
#[test]
fn warped_face_preserves_vertices_and_uv() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [2., 2., 0.001], [0., 2., 0.]],
        surface: Surface {
            brush_ref: 1,
            polygon_index: 0,
            material_ref: 7,
            flags: 0,
            base: [0.; 3],
            normal: [0., 0., 1.],
            texture_u: [1., 0., 0.],
            texture_v: [0., 1., 0.],
        },
    };
    assert!(triangulate_warped(&p, 1e-8, 0.0001).is_err());
    let q = triangulate_warped(&p, 1e-8, 0.01).unwrap();
    assert_eq!(q.len(), 2);
    assert!(q.iter().all(|t| t.validate_convex(1e-8)
        && t.vertices.iter().all(|v| p.vertices.contains(v))
        && t.surface.base == p.surface.base
        && t.surface.texture_u == p.surface.texture_u
        && t.surface.material_ref == 7));
    assert!(warped_candidate(&[p], 1e-8, 0.01, 10000).is_err());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateMethod {
    Strict,
    WarpSmall,
    WarpLarge,
    WeldSmall,
    WeldLarge,
    CombinedSmall,
    CombinedLarge,
    CombinedExtended,
    RedundantFace,
    PartialOverlap,
}
/// Diagnostic policy in source UE units. Each attempt has its own bounded budget.
/// Never changes source geometry; never relaxes the strict output epsilon.
pub fn diagnose_candidate(
    polygons: &[Polygon],
    budget: usize,
) -> Result<(CandidateMethod, Vec<Polygon>), &'static str> {
    if budget == 0 || budget > 1_000_000 {
        return Err("diagnostic budget");
    }
    if polygons.len() < 2 {
        return Err("not a solid candidate");
    }
    let epsilon = 1e-8;
    let mut failures = Vec::new();
    let mut attempt =
        |method: CandidateMethod, result: Result<Vec<Polygon>, &'static str>| match result {
            Ok(q) => match signed_volume(&q) {
                Ok(v) if v > 0. => Some((method, q)),
                Ok(v) => {
                    failures.push(format!("{method:?}: nonpositive volume {v:e}"));
                    None
                }
                Err(e) => {
                    failures.push(format!("{method:?}: {e}"));
                    None
                }
            },
            Err(e) => {
                failures.push(format!("{method:?}: {e}"));
                None
            }
        };
    if let Some(q) = attempt(
        CandidateMethod::Strict,
        strict_candidate(polygons, epsilon, None, budget),
    ) {
        return Ok(q);
    }
    for (method, t) in [
        (CandidateMethod::WarpSmall, 0.0001),
        (CandidateMethod::WarpLarge, 0.01),
    ] {
        if let Some(q) = attempt(method, warped_candidate(polygons, epsilon, t, budget)) {
            return Ok(q);
        }
    }
    for (method, t) in [
        (CandidateMethod::WeldSmall, 0.0001),
        (CandidateMethod::WeldLarge, 0.01),
    ] {
        if let Some(q) = attempt(
            method,
            weld_vertices(polygons, t, epsilon, budget)
                .and_then(|snapped| strict_candidate(&snapped, epsilon, None, budget)),
        ) {
            return Ok(q);
        }
    }
    for (method, t) in [
        (CandidateMethod::CombinedSmall, 0.0001),
        (CandidateMethod::CombinedLarge, 0.01),
        (CandidateMethod::CombinedExtended, 0.02),
    ] {
        if let Some(q) = attempt(method, combined_candidate(polygons, epsilon, t, budget)) {
            return Ok(q);
        }
    }
    if let Some(q) = attempt(
        CandidateMethod::RedundantFace,
        redundant_candidate(polygons, epsilon, budget),
    ) {
        return Ok(q);
    }
    if let Some(q) = attempt(
        CandidateMethod::PartialOverlap,
        partial_overlap_candidate(polygons, epsilon, budget),
    ) {
        return Ok(q);
    }
    eprintln!(
        "brush {:?}: {} source polygons; repair attempts: {}",
        polygons.first().map(|p| p.surface.brush_ref),
        polygons.len(),
        failures.join("; ")
    );
    report_source_edges(polygons, budget);
    match open_contours(polygons, budget) {
        Ok(loops) => {
            eprintln!("source exact boundary loops: {}", loops.len());
            for (i, points) in loops.iter().take(16).enumerate() {
                let min: [f64; 3] = std::array::from_fn(|k| {
                    points.iter().map(|v| v[k]).fold(f64::INFINITY, f64::min)
                });
                let max: [f64; 3] = std::array::from_fn(|k| {
                    points
                        .iter()
                        .map(|v| v[k])
                        .fold(f64::NEG_INFINITY, f64::max)
                });
                eprintln!(
                    "source loop {i}: {} vertices; min {:?}; max {:?}",
                    points.len(),
                    min,
                    max
                );
                match contour_plane(points, epsilon) {
                    Ok((normal, deviation)) => {
                        eprintln!(
                            "source loop {i}: planar normal {:?}; max deviation {deviation:e}",
                            normal
                        );
                        eprintln!(
                            "source loop {i}: strict convex contour {:?}",
                            strict_convex_contour(points, epsilon, budget)
                        );
                    }
                    Err(e) => eprintln!("source loop {i}: plane rejected: {e}"),
                }
                for v in points.iter().take(64) {
                    eprintln!("source loop {i} vertex {:?}", v);
                }
            }
        }
        Err(e) => eprintln!("source exact boundary loops unavailable: {e}"),
    }

    for p in polygons.iter().take(64) {
        if let Some(e) = p.boundary_error(epsilon, true) {
            eprintln!(
                "source polygon {}: {} vertices: {}",
                p.surface.polygon_index,
                p.vertices.len(),
                e
            );
        }
    }
    Err("no positive closed candidate")
}

/// Snap only in a derived copy, then repair normals/warped faces and exact seams.
pub fn combined_candidate(
    polygons: &[Polygon],
    epsilon: f64,
    tolerance: f64,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    if !tolerance.is_finite() || tolerance < epsilon || budget < 3 || budget > 1_000_000 {
        return Err("combined limits");
    }
    let mut snapped = polygons.to_vec();
    let mut representatives: Vec<[f64; 3]> = Vec::new();
    let mut remaining = budget / 3;
    for p in &mut snapped {
        for v in &mut p.vertices {
            if !v.iter().all(|x| x.is_finite()) {
                return Err("nonfinite vertex");
            }
            let mut found = None;
            for r in &representatives {
                remaining = remaining.checked_sub(1).ok_or("combined weld budget")?;
                if (v[0] - r[0]).hypot(v[1] - r[1]).hypot(v[2] - r[2]) <= tolerance {
                    found = Some(*r);
                    break;
                }
            }
            if let Some(r) = found {
                *v = r;
            } else {
                representatives.push(*v);
            }
        }
    }
    let split = subdivide_edges(&snapped, budget / 3)?;
    warped_candidate(&split, epsilon, tolerance, budget - 2 * (budget / 3))
}

/// Try removing one geometrically covered, similarly oriented face.
/// Only accept a strict closed positive-volume result; source remains untouched.
pub fn redundant_candidate(
    ps: &[Polygon],
    epsilon: f64,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    if ps.len() < 4 || ps.len() > 64 {
        return Err("redundant face limits");
    }
    let mut remaining = budget;
    for (i, p) in ps.iter().enumerate() {
        for (j, q) in ps.iter().enumerate() {
            if i == j
                || p.surface.material_ref != q.surface.material_ref
                || p.surface.flags != q.surface.flags
            {
                continue;
            }
            remaining = remaining
                .checked_sub(
                    p.vertices
                        .len()
                        .checked_mul(q.vertices.len())
                        .ok_or("coverage overflow")?,
                )
                .ok_or("coverage budget")?;
            let n = q.surface.normal;
            let l = n[0].hypot(n[1]).hypot(n[2]);
            if l == 0. || !l.is_finite() {
                continue;
            }
            let n = n.map(|x| x / l);
            let m = p.surface.normal;
            let ml = m[0].hypot(m[1]).hypot(m[2]);
            if ml == 0.
                || !ml.is_finite()
                || (0..3).map(|k| m[k] * n[k] / ml).sum::<f64>() < 0.99999
            {
                continue;
            }
            if !q.validate_boundary(0.02, true) {
                continue;
            }
            let covered = p.vertices.iter().all(|v| {
                let d = (0..3)
                    .map(|k| (v[k] - q.vertices[0][k]) * n[k])
                    .sum::<f64>();
                if d.abs() > 0.02 {
                    return false;
                }
                let mut pos = false;
                let mut neg = false;
                for k in 0..q.vertices.len() {
                    let a = q.vertices[k];
                    let b = q.vertices[(k + 1) % q.vertices.len()];
                    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                    let w: [f64; 3] = std::array::from_fn(|k| v[k] - a[k]);
                    let len = u[0].hypot(u[1]).hypot(u[2]);
                    if len == 0. {
                        return false;
                    }
                    let c = [
                        u[1] * w[2] - u[2] * w[1],
                        u[2] * w[0] - u[0] * w[2],
                        u[0] * w[1] - u[1] * w[0],
                    ];
                    let side = (0..3).map(|k| c[k] * n[k] / len).sum::<f64>();
                    pos |= side > 0.02;
                    neg |= side < -0.02;
                }
                !(pos && neg)
            });
            if !covered {
                continue;
            }
            let candidate: Vec<_> = ps
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != i)
                .map(|(_, p)| p.clone())
                .collect();
            let attempt = remaining.min(100_000) / 2;
            remaining = remaining.checked_sub(attempt).ok_or("redundant budget")?;
            if let Ok(out) = combined_candidate(&candidate, epsilon, 0.02, attempt) {
                if signed_volume(&out).is_ok_and(|v| v > 0.) {
                    return Ok(out);
                }
            }
        }
    }
    Err("no covered face repair")
}

/// Exact directed boundary loops. Reject branching and inconsistent edge multiplicity.
pub fn open_contours(ps: &[Polygon], budget: usize) -> Result<Vec<Vec<[f64; 3]>>, &'static str> {
    use std::collections::{BTreeMap, BTreeSet};
    type Key = [u64; 3];
    let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
    let mut edges: BTreeMap<(Key, Key), usize> = BTreeMap::new();
    let mut remaining = budget;
    for p in ps {
        if p.vertices.len() < 3 {
            return Err("invalid contour face");
        }
        for i in 0..p.vertices.len() {
            remaining = remaining.checked_sub(1).ok_or("contour budget")?;
            let a = p.vertices[i];
            let b = p.vertices[(i + 1) % p.vertices.len()];
            if !a.iter().chain(&b).all(|x| x.is_finite()) || a == b {
                return Err("invalid contour edge");
            }
            *edges.entry((key(a), key(b))).or_default() += 1;
        }
    }
    let mut next = BTreeMap::new();
    let mut incoming = BTreeSet::new();
    for (&(a, b), &count) in &edges {
        if count != 1 {
            return Err("duplicate directed edge");
        }
        if edges.contains_key(&(b, a)) {
            continue;
        }
        if next.insert(a, b).is_some() || !incoming.insert(b) {
            return Err("branching boundary");
        }
    }
    if next.keys().any(|k| !incoming.contains(k)) {
        return Err("open boundary chain");
    }
    let mut loops = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let mut cur = start;
        let mut contour = Vec::new();
        loop {
            contour.push(cur.map(f64::from_bits));
            cur = next.remove(&cur).ok_or("broken contour")?;
            if cur == start {
                break;
            }
        }
        if contour.len() < 3 {
            return Err("short contour");
        }
        loops.push(contour);
    }
    Ok(loops)
}

/// Subtract a convex coplanar cover from a convex face, preserving source attributes.
/// Exact-plane primitive; approximate legacy planes must be repaired separately.
pub fn subtract_coplanar(
    p: &Polygon,
    q: &Polygon,
    epsilon: f64,
) -> Result<Vec<Polygon>, &'static str> {
    use super::{plane::Plane, polygon::PolygonSplit};
    if p.vertices.len() > 64
        || q.vertices.len() > 64
        || !p.validate_convex(epsilon)
        || !q.validate_convex(epsilon)
    {
        return Err("invalid overlap faces");
    }
    if p.surface.material_ref != q.surface.material_ref
        || p.surface.flags != q.surface.flags
        || p.surface.texture_u != q.surface.texture_u
        || p.surface.texture_v != q.surface.texture_v
        || p.surface.base != q.surface.base
    {
        return Err("overlap attributes differ");
    }
    let n = q.surface.normal;
    let l = n[0].hypot(n[1]).hypot(n[2]);
    let n = n.map(|x| x / l);
    let m = p.surface.normal;
    let ml = m[0].hypot(m[1]).hypot(m[2]);
    if (0..3).map(|k| m[k] * n[k] / ml).sum::<f64>() < 0.999999 {
        return Err("overlap normals differ");
    }
    if p.vertices.iter().any(|v| {
        (0..3)
            .map(|k| (v[k] - q.vertices[0][k]) * n[k])
            .sum::<f64>()
            .abs()
            > epsilon
    }) {
        return Err("overlap planes differ");
    }
    let center: [f64; 3] = std::array::from_fn(|k| {
        q.vertices
            .iter()
            .map(|v| v[k] / q.vertices.len() as f64)
            .sum()
    });
    let mut inside = p.clone();
    let mut outside = Vec::new();
    for i in 0..q.vertices.len() {
        let a = q.vertices[i];
        let b = q.vertices[(i + 1) % q.vertices.len()];
        let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
        let mut side = [
            u[1] * n[2] - u[2] * n[1],
            u[2] * n[0] - u[0] * n[2],
            u[0] * n[1] - u[1] * n[0],
        ];
        if (0..3).map(|k| side[k] * (center[k] - a[k])).sum::<f64>() > 0. {
            side = side.map(|x| -x);
        }
        let plane = Plane::from_point_normal(a, side).ok_or("invalid overlap plane")?;
        match inside
            .split(&plane, epsilon)
            .ok_or("overlap split failed")?
        {
            PolygonSplit::Front => return Ok(vec![p.clone()]),
            PolygonSplit::Back | PolygonSplit::Coplanar => {}
            PolygonSplit::Spanning { front, back } => {
                outside.push(front);
                inside = back;
            }
        }
    }
    if outside.iter().any(|p| !p.validate_boundary(epsilon, true)) {
        return Err("invalid overlap remainder");
    }
    Ok(outside)
}
#[cfg(test)]
#[test]
fn partial_overlap_preserves_attributes() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.]],
        surface: Surface {
            brush_ref: 1,
            polygon_index: 0,
            material_ref: 7,
            flags: 0,
            base: [0.; 3],
            normal: [0., 0., 1.],
            texture_u: [1., 0., 0.],
            texture_v: [0., 1., 0.],
        },
    };
    let mut q = p.clone();
    for v in &mut q.vertices {
        v[0] += 1.;
    }
    let out = subtract_coplanar(&p, &q, 1e-8).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].surface, p.surface);
    assert!(out[0].vertices.iter().all(|v| v[0] <= 1. + 1e-8));
    assert!(subtract_coplanar(&p, &p, 1e-8).unwrap().is_empty());
    q.surface.material_ref = 8;
    assert!(subtract_coplanar(&p, &q, 1e-8).is_err());
}

/// Try one bounded exact coplanar subtraction, then validate the entire solid.
pub fn partial_overlap_candidate(
    ps: &[Polygon],
    epsilon: f64,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    if ps.len() < 4 || ps.len() > 64 || budget > 1_000_000 {
        return Err("overlap candidate limits");
    }
    let mut remaining = budget;
    for (i, p) in ps.iter().enumerate() {
        for (j, q) in ps.iter().enumerate() {
            if i == j || p.vertices.len() > 64 || q.vertices.len() > 64 {
                continue;
            }
            let n = p.vertices.len() + q.vertices.len();
            remaining = remaining
                .checked_sub(n * n * n)
                .ok_or("overlap candidate budget")?;
            let Ok(parts) = subtract_coplanar(p, q, epsilon) else {
                continue;
            };
            if parts.is_empty() || parts.as_slice() == std::slice::from_ref(p) {
                continue;
            }
            let mut candidate = Vec::new();
            for (k, face) in ps.iter().enumerate() {
                if k == i {
                    candidate.extend(parts.iter().cloned());
                } else {
                    candidate.push(face.clone());
                }
            }
            let attempt = remaining / 2;
            remaining -= attempt;
            if let Ok(out) = strict_candidate(&candidate, epsilon, None, attempt) {
                if signed_volume(&out).is_ok_and(|v| v > 0.) {
                    return Ok(out);
                }
            }
        }
    }
    Err("no closed partial overlap candidate")
}

/// Exact source-edge diagnostics only; not a tolerance-based manifold test.
fn report_source_edges(ps: &[Polygon], budget: usize) {
    use std::collections::BTreeMap;
    let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
    let mut edges = BTreeMap::<([u64; 3], [u64; 3]), usize>::new();
    let mut remaining = budget;
    let mut invalid = 0usize;
    for p in ps {
        for i in 0..p.vertices.len() {
            if remaining == 0 {
                eprintln!("source edge diagnostics: budget exhausted");
                return;
            }
            remaining -= 1;
            let a = p.vertices[i];
            let b = p.vertices[(i + 1) % p.vertices.len()];
            if a == b || !a.iter().chain(&b).all(|x| x.is_finite()) {
                invalid += 1;
                continue;
            }
            *edges.entry((key(a), key(b))).or_default() += 1;
        }
    }
    let unmatched = edges
        .keys()
        .filter(|&&(a, b)| !edges.contains_key(&(b, a)))
        .count();
    let repeated = edges.values().filter(|&&n| n > 1).count();
    let imbalanced = edges
        .iter()
        .filter(|&(&(a, b), &n)| edges.get(&(b, a)).copied().unwrap_or(0) != n)
        .count();
    eprintln!(
        "source exact edges: unmatched directions {unmatched}, repeated directions {repeated}, imbalanced directions {imbalanced}, invalid edges {invalid}"
    );
    for (&(a, b), &n) in edges
        .iter()
        .filter(|&(&(a, b), &n)| n > 1 || edges.get(&(b, a)).copied().unwrap_or(0) != n)
        .take(16)
    {
        eprintln!(
            "source edge {:?} -> {:?}: forward {}, reverse {}",
            a.map(f64::from_bits),
            b.map(f64::from_bits),
            n,
            edges.get(&(b, a)).copied().unwrap_or(0)
        );
        if !edges.contains_key(&(b, a)) {
            let a = a.map(f64::from_bits);
            let b = b.map(f64::from_bits);
            let distance =
                |x: [f64; 3], y: [f64; 3]| (x[0] - y[0]).hypot(x[1] - y[1]).hypot(x[2] - y[2]);
            let mut best: Option<(f64, f64, f64)> = None;
            let mut complete = true;
            for (&(c, d), _) in &edges {
                if remaining == 0 {
                    complete = false;
                    break;
                }
                remaining -= 1;
                let c = c.map(f64::from_bits);
                let d = d.map(f64::from_bits);
                if c == a && d == b {
                    continue;
                }
                let da = distance(a, d);
                let db = distance(b, c);
                let score = da.max(db);
                if score.is_finite() && best.is_none_or(|(old, _, _)| score < old) {
                    best = Some((score, da, db));
                }
            }
            if let Some((score, da, db)) = best {
                eprintln!(
                    "nearest reverse-oriented endpoint match: max {score:e}, start {da:e}, end {db:e}, complete search {complete}"
                );
            } else {
                eprintln!(
                    "no reverse-oriented endpoint match inspected; complete search {complete}"
                );
            }
        }
    }
}

#[cfg(test)]
#[test]
fn open_contour_preserves_missing_face_boundary() {
    use super::polygon::Surface;
    let a = [0., 0., 0.];
    let b = [2., 0., 0.];
    let c = [0., 2., 0.];
    let d = [0., 0., 2.];
    let faces = [vec![a, b, d], vec![b, c, d], vec![c, a, d]];
    let ps: Vec<_> = faces
        .into_iter()
        .enumerate()
        .map(|(i, vertices)| Polygon {
            vertices,
            surface: Surface {
                brush_ref: 1,
                polygon_index: i as u32,
                material_ref: -1,
                flags: 0,
                base: [0.; 3],
                normal: [0., 0., 1.],
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        })
        .collect();
    let loops = open_contours(&ps, 100).unwrap();
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].len(), 3);
    for (u, v) in [(a, b), (b, c), (c, a)] {
        assert!((0..3).any(|i| loops[0][i] == u && loops[0][(i + 1) % 3] == v));
    }
    assert!(loops[0].iter().all(|v| v[2] == 0.));
    assert!(open_contours(&ps, 8).is_err());
    let mut duplicate = ps.clone();
    duplicate.push(ps[0].clone());
    assert!(open_contours(&duplicate, 100).is_err());
}

/// Fit an oriented plane to an ordered contour without moving any vertices.
/// This is not a simplicity or convexity test.
fn contour_plane(points: &[[f64; 3]], epsilon: f64) -> Result<([f64; 3], f64), &'static str> {
    if points.len() < 3
        || points.len() > 4096
        || !epsilon.is_finite()
        || epsilon <= 0.
        || !points.iter().flatten().all(|v| v.is_finite())
    {
        return Err("contour plane limits");
    }
    let origin = points[0];
    let relative = |v: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| v[k] - origin[k]) };
    let mut n = [0.; 3];
    for pair in points[1..].windows(2) {
        let a = relative(pair[0]);
        let b = relative(pair[1]);
        n[0] += a[1] * b[2] - a[2] * b[1];
        n[1] += a[2] * b[0] - a[0] * b[2];
        n[2] += a[0] * b[1] - a[1] * b[0];
    }
    let length = n[0].hypot(n[1]).hypot(n[2]);
    if !length.is_finite() || length <= epsilon * epsilon {
        return Err("degenerate contour plane");
    }
    let n = n.map(|v| v / length);
    let mut deviation = 0_f64;
    for &v in points {
        let d = relative(v);
        let distance = (0..3).map(|k| d[k] * n[k]).sum::<f64>().abs();
        if !distance.is_finite() {
            return Err("nonfinite contour deviation");
        }
        deviation = deviation.max(distance);
    }
    if deviation > epsilon {
        return Err("nonplanar contour");
    }
    Ok((n, deviation))
}
#[cfg(test)]
#[test]
fn contour_plane_checks_orientation_and_warp() {
    let mut p = vec![[0., 0., 3.], [2., 0., 3.], [2., 2., 3.], [0., 2., 3.]];
    assert_eq!(contour_plane(&p, 1e-8).unwrap(), ([0., 0., 1.], 0.));
    p.reverse();
    assert_eq!(contour_plane(&p, 1e-8).unwrap(), ([0., 0., -1.], 0.));
    p[0][2] += 0.01;
    assert!(contour_plane(&p, 1e-8).is_err());
    assert!(contour_plane(&[[0.; 3], [1., 0., 0.], [2., 0., 0.]], 1e-8).is_err());
}

/// Every nonincident vertex must lie strictly inside every oriented edge.
/// Rejects concavity, self intersections, repeated points and collinear corners.
fn strict_convex_contour(
    points: &[[f64; 3]],
    epsilon: f64,
    budget: usize,
) -> Result<(), &'static str> {
    let n = points.len();
    if n.checked_mul(n).ok_or("contour overflow")? > budget {
        return Err("contour convexity budget");
    }
    let (normal, _) = contour_plane(points, epsilon)?;
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
        let length = u[0].hypot(u[1]).hypot(u[2]);
        if !length.is_finite() || length <= epsilon {
            return Err("short contour edge");
        }
        let u = u.map(|x| x / length);
        for (j, &v) in points.iter().enumerate() {
            if j == i || j == (i + 1) % n {
                continue;
            }
            let w: [f64; 3] = std::array::from_fn(|k| v[k] - a[k]);
            let c = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            let side = (0..3).map(|k| c[k] * normal[k]).sum::<f64>();
            if !side.is_finite() || side <= epsilon {
                return Err("contour not strictly convex");
            }
        }
    }
    Ok(())
}
#[cfg(test)]
#[test]
fn strict_contour_rejects_unsafe_boundaries() {
    let mut p = vec![[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.]];
    assert!(strict_convex_contour(&p, 1e-8, 16).is_ok());
    assert!(strict_convex_contour(&p, 1e-8, 15).is_err());
    p.reverse();
    assert!(strict_convex_contour(&p, 1e-8, 16).is_ok());
    p.swap(1, 2);
    assert!(strict_convex_contour(&p, 1e-8, 16).is_err());
    let concave = [
        [0., 0., 0.],
        [2., 0., 0.],
        [1., 0.5, 0.],
        [2., 2., 0.],
        [0., 2., 0.],
    ];
    assert!(strict_convex_contour(&concave, 1e-8, 25).is_err());
}

/// Explicit experimental cap construction. Caller supplies reviewed surface
/// attributes; never infer material or enable this in automatic repair.
pub fn planar_cap(
    points: &[[f64; 3]],
    surface: &super::polygon::Surface,
    epsilon: f64,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    strict_convex_contour(points, epsilon, budget)?;
    let (normal, _) = contour_plane(points, epsilon)?;
    let mut surface = surface.clone();
    surface.normal = normal.map(|v| -v);
    let vertices: Vec<_> = points.iter().rev().copied().collect();
    let mut out = Vec::new();
    for i in 1..vertices.len() - 1 {
        let p = Polygon {
            vertices: vec![vertices[0], vertices[i], vertices[i + 1]],
            surface: surface.clone(),
        };
        if !p.validate_convex(epsilon) {
            return Err("invalid cap triangle");
        }
        out.push(p);
    }
    Ok(out)
}
#[cfg(test)]
#[test]
fn planar_cap_closes_reviewed_tetrahedron() {
    use super::polygon::Surface;
    let a = [0., 0., 0.];
    let b = [2., 0., 0.];
    let c = [0., 2., 0.];
    let d = [0., 0., 2.];
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 3,
        material_ref: 7,
        flags: 0,
        base: a,
        normal: [0., 0., -1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let mut ps: Vec<_> = [
        (vec![a, b, d], [0., -1., 0.]),
        (vec![b, c, d], [1., 1., 1.]),
        (vec![c, a, d], [-1., 0., 0.]),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (vertices, normal))| {
        let mut s = surface.clone();
        s.polygon_index = i as u32;
        s.normal = normal;
        s.base = vertices[0];
        Polygon {
            vertices,
            surface: s,
        }
    })
    .collect();
    let loops = open_contours(&ps, 100).unwrap();
    let cap = planar_cap(&loops[0], &surface, 1e-8, 100).unwrap();
    assert_eq!(cap.len(), 1);
    assert_eq!(cap[0].surface, surface);
    ps.extend(cap);
    assert!(super::csg::validate_closed_edges(&ps, 1e-8));
    assert!(signed_volume(&ps).unwrap() > 0.);
}

/// Explicit single-hole repair with caller-reviewed cap attributes.
/// No automatic classification or material inference.
pub fn reviewed_cap_candidate(
    ps: &[Polygon],
    surface: &super::polygon::Surface,
    epsilon: f64,
    max_warp: f64,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    if budget < 4 || budget > 1_000_000 {
        return Err("cap repair budget");
    }
    if !epsilon.is_finite() || epsilon <= 0. || !max_warp.is_finite() || max_warp < epsilon {
        return Err("cap repair tolerance");
    }
    if ps.is_empty()
        || ps.iter().any(|p| {
            p.surface.brush_ref != surface.brush_ref
                || p.surface.polygon_index == surface.polygon_index
        })
    {
        return Err("cap provenance mismatch");
    }
    let mut remaining = budget / 4;
    let mut derived = Vec::new();
    for p in ps {
        let n = p.vertices.len();
        remaining = remaining
            .checked_sub(n.checked_mul(n).ok_or("cap repair overflow")?)
            .ok_or("cap face budget")?;
        match p.boundary_error(epsilon, true) {
            None => derived.push(p.clone()),
            Some("nonplanar face") => derived.extend(triangulate_warped(p, epsilon, max_warp)?),
            Some(e) => return Err(e),
        }
    }
    let loops = open_contours(&derived, budget / 4)?;
    if loops.len() != 1 {
        return Err("expected exactly one open contour");
    }
    derived.extend(planar_cap(&loops[0], surface, epsilon, budget / 4)?);
    let out = strict_candidate(&derived, epsilon, None, budget - 3 * (budget / 4))?;
    if signed_volume(&out)? <= 0. {
        return Err("nonpositive capped volume");
    }
    Ok(out)
}

#[cfg(test)]
#[test]
fn reviewed_cap_candidate_requires_explicit_valid_provenance() {
    use super::polygon::Surface;
    let a = [0., 0., 0.];
    let b = [2., 0., 0.];
    let c = [0., 2., 0.];
    let d = [0., 0., 2.];
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 3,
        material_ref: 7,
        flags: 0,
        base: a,
        normal: [0., 0., -1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let ps: Vec<_> = [
        (vec![a, b, d], [0., -1., 0.]),
        (vec![b, c, d], [1., 1., 1.]),
        (vec![c, a, d], [-1., 0., 0.]),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (vertices, normal))| {
        let mut s = surface.clone();
        s.polygon_index = i as u32;
        s.normal = normal;
        s.base = vertices[0];
        Polygon {
            vertices,
            surface: s,
        }
    })
    .collect();
    let original = ps.clone();
    let out = reviewed_cap_candidate(&ps, &surface, 1e-8, 0.0001, 10000).unwrap();
    assert!(out.iter().all(|p| p.validate_convex(1e-8)));
    assert!(super::csg::validate_closed_edges(&out, 1e-8));
    assert!((signed_volume(&out).unwrap() - 8. / 6.).abs() < 1e-10);
    assert_eq!(ps, original);
    assert_eq!(
        out,
        reviewed_cap_candidate(&ps, &surface, 1e-8, 0.0001, 10000).unwrap()
    );
    let mut wrong = surface.clone();
    wrong.brush_ref = 2;
    assert!(reviewed_cap_candidate(&ps, &wrong, 1e-8, 0.0001, 10000).is_err());
    wrong = surface.clone();
    wrong.polygon_index = 0;
    assert!(reviewed_cap_candidate(&ps, &wrong, 1e-8, 0.0001, 10000).is_err());
    assert!(reviewed_cap_candidate(&ps, &surface, 1e-8, 0.0001, 4).is_err());
    let mut extra = surface.clone();
    extra.polygon_index = 4;
    assert!(reviewed_cap_candidate(&out, &extra, 1e-8, 0.0001, 10000).is_err());
}

#[cfg(test)]
#[test]
fn subdivision_skips_near_endpoint_cuts() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 0,
        material_ref: -1,
        flags: 0,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        surface: surface.clone(),
    };
    let b = Polygon {
        vertices: vec![[1e-10, 0., 0.], [1., -1., 0.], [0., -1., 0.]],
        surface,
    };
    let out = subdivide_edges(&[a.clone(), b], 1000).unwrap();
    assert_eq!(out[0], a);
    assert!(out[0].validate_boundary(1e-8, true));
}

/// Bounded deterministic spatial welding for derived geometry only.
pub fn weld_spatial(
    ps: &[Polygon],
    tolerance: f64,
    epsilon: f64,
    mut budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    use std::collections::BTreeMap;
    if !tolerance.is_finite() || tolerance <= 0. || !epsilon.is_finite() || epsilon <= 0. {
        return Err("invalid weld limits");
    }
    let cell = |v: [f64; 3]| -> Result<[i64; 3], &'static str> {
        let q = v.map(|x| (x / tolerance).floor());
        if q.iter().any(|x| !x.is_finite() || x.abs() > 1e15) {
            return Err("weld cell range");
        }
        Ok(q.map(|x| x as i64))
    };
    let mut grid = BTreeMap::<[i64; 3], Vec<[f64; 3]>>::new();
    let mut out = ps.to_vec();
    for p in &mut out {
        for v in &mut p.vertices {
            budget = budget.checked_sub(27).ok_or("spatial weld budget")?;
            let c = cell(*v)?;
            let mut best: Option<(f64, [f64; 3])> = None;
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        if let Some(rs) = grid.get(&[c[0] + x, c[1] + y, c[2] + z]) {
                            for &r in rs {
                                budget = budget.checked_sub(1).ok_or("spatial weld budget")?;
                                let d = (v[0] - r[0]).hypot(v[1] - r[1]).hypot(v[2] - r[2]);
                                if d <= tolerance && best.is_none_or(|(old, _)| d < old) {
                                    best = Some((d, r));
                                }
                            }
                        }
                    }
                }
            }
            if let Some((_, r)) = best {
                *v = r;
            } else {
                grid.entry(c).or_default().push(*v);
            }
        }
    }
    // Roll back entire representative groups globally, never individual occurrences.
    let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
    let mut blocked = std::collections::BTreeSet::new();
    loop {
        let mut invalid = false;
        let mut changed = false;
        for (original, p) in ps.iter().zip(&out) {
            budget = budget
                .checked_sub(p.vertices.len())
                .ok_or("spatial weld budget")?;
            if !p.validate_boundary(epsilon, true) {
                invalid = true;
                for (&a, &b) in original.vertices.iter().zip(&p.vertices) {
                    if a != b {
                        changed |= blocked.insert(key(b));
                    }
                }
            }
        }
        if !invalid {
            return Ok(out);
        }
        if !changed {
            return Err("spatial welding invalidated polygon");
        }
        for (original, p) in ps.iter().zip(&mut out) {
            budget = budget
                .checked_sub(p.vertices.len())
                .ok_or("spatial weld budget")?;
            for (&a, b) in original.vertices.iter().zip(&mut p.vertices) {
                if blocked.contains(&key(*b)) {
                    *b = a;
                }
            }
        }
    }
}
#[cfg(test)]
#[test]
fn spatial_weld_is_bounded_and_deterministic() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 0,
        material_ref: -1,
        flags: 0,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        surface: surface.clone(),
    };
    let b = Polygon {
        vertices: vec![[-1e-10, 0., 0.], [0., -2., 0.], [2., -2., 0.]],
        surface,
    };
    let input = vec![a, b];
    let out = weld_spatial(&input, 1e-9, 1e-8, 1000).unwrap();
    assert_eq!(out[1].vertices[0], [0.; 3]);
    assert_eq!(input[1].vertices[0], [-1e-10, 0., 0.]);
    assert_eq!(out, weld_spatial(&input, 1e-9, 1e-8, 1000).unwrap());
    assert!(weld_spatial(&input, 1e-9, 1e-8, 1).is_err());
    let safe = weld_spatial(&input, 3., 1e-8, 1000).unwrap();
    assert!(safe.iter().all(|p| p.validate_boundary(1e-8, true)));
    assert_eq!(safe, weld_spatial(&input, 3., 1e-8, 1000).unwrap());
}

#[cfg(test)]
#[test]
fn near_subdivision_preserves_existing_vertex_and_surface() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 0,
        material_ref: -1,
        flags: 0,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        surface: surface.clone(),
    };
    let b = Polygon {
        vertices: vec![[1., -1e-10, 0.], [0., -1., 0.], [2., -1., 0.]],
        surface,
    };
    let input = vec![a.clone(), b];
    assert_eq!(subdivide_edges(&input, 1000).unwrap()[0], a);
    let out = subdivide_edges_near(&input, 1000, 1e-9).unwrap();
    assert_eq!(out[0].vertices[1], input[1].vertices[0]);
    assert_eq!(out[0].surface, a.surface);
    assert!(out[0].validate_boundary(1e-8, true));
    assert!(subdivide_edges_near(&input, 1000, 1e-3).is_err());
}

#[cfg(test)]
#[test]
fn subdivision_uses_narrow_coordinate_slab() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 0,
        material_ref: -1,
        flags: 0,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [100., 0., 0.], [0., 2., 0.]],
        surface: surface.clone(),
    };
    let b = Polygon {
        vertices: vec![[50., 0., 0.], [50., -2., 0.], [51., -2., 0.]],
        surface: surface.clone(),
    };
    let mut input = vec![a, b];
    for i in 1..100 {
        let x = i as f64;
        input.push(Polygon {
            vertices: vec![[x, 100., 0.], [x + 0.25, 100., 0.], [x, 101., 0.]],
            surface: surface.clone(),
        });
    }
    let out = subdivide_edges(&input, 100000).unwrap();
    assert_eq!(out[0].vertices[1], [50., 0., 0.]);
    assert_eq!(out[0].surface, input[0].surface);
    assert_eq!(out[2..], input[2..]);
    assert_eq!(subdivide_edges(&out, 100000).unwrap(), out);
}
