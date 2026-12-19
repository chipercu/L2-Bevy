//! Explicit experimental separation of solid CSG and independent surfaces.
pub(crate) mod contacts;
#[cfg(not(target_arch = "wasm32"))]
mod history;
mod representatives;
mod seams;
use super::{
    brush::{Brush, ResolvedBrush},
    edit::RebuiltMeshes,
    mesh::render_buffers,
    polygon::Polygon,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Solid,
    Surface,
}
pub struct MixedMeshes {
    pub solids: RebuiltMeshes,
    pub surfaces: RebuiltMeshes,
}
/// Independent surfaces are not clipped by CSG and are not collision solids.
pub fn compile(
    entries: &[ResolvedBrush<'_>],
    roles: &[Role],
    epsilon: f64,
    budget: usize,
    repair_budget: usize,
) -> Result<MixedMeshes, &'static str> {
    compile_with_repair(entries, roles, epsilon, budget, repair_budget, false)
}
pub fn compile_with_repair(
    entries: &[ResolvedBrush<'_>],
    roles: &[Role],
    epsilon: f64,
    budget: usize,
    repair_budget: usize,
    experimental: bool,
) -> Result<MixedMeshes, &'static str> {
    compile_observed(
        entries,
        roles,
        epsilon,
        budget,
        repair_budget,
        experimental,
        None,
        |_, _, _| Ok(()),
    )
}
pub fn compile_observed(
    entries: &[ResolvedBrush<'_>],
    roles: &[Role],
    epsilon: f64,
    budget: usize,
    repair_budget: usize,
    experimental: bool,
    resume: Option<super::checkpoint::Checkpoint>,
    observe: impl FnMut(usize, usize, &[Vec<Polygon>]) -> Result<(), &'static str>,
) -> Result<MixedMeshes, &'static str> {
    compile_observed_with_cap(
        entries,
        roles,
        epsilon,
        budget,
        repair_budget,
        experimental,
        resume,
        None,
        observe,
    )
}
pub fn compile_observed_with_cap(
    entries: &[ResolvedBrush<'_>],
    roles: &[Role],
    epsilon: f64,
    budget: usize,
    repair_budget: usize,
    experimental: bool,
    resume: Option<super::checkpoint::Checkpoint>,
    cap: Option<&super::polygon::Surface>,
    observe: impl FnMut(usize, usize, &[Vec<Polygon>]) -> Result<(), &'static str>,
) -> Result<MixedMeshes, &'static str> {
    compile_in_frame(
        entries,
        roles,
        epsilon,
        budget,
        repair_budget,
        experimental,
        resume,
        cap,
        None,
        observe,
    )
}

// Imported geometry has two coordinate systems. Finish placement in region-relative
// UE units before converting to metres, so a shared world point rounds only once.
pub(super) fn compile_in_frame(
    entries: &[ResolvedBrush<'_>],
    roles: &[Role],
    epsilon: f64,
    budget: usize,
    repair_budget: usize,
    experimental: bool,
    resume: Option<super::checkpoint::Checkpoint>,
    cap: Option<&super::polygon::Surface>,
    frame: Option<&super::transform::Affine>,
    observe: impl FnMut(usize, usize, &[Vec<Polygon>]) -> Result<(), &'static str>,
) -> Result<MixedMeshes, &'static str> {
    if cap.is_some() && resume.is_some() {
        return Err("reviewed cap requires fresh compilation");
    }
    if cap.is_some() && !experimental {
        return Err("cap requires experimental mode");
    }
    if cap.is_some_and(|c| {
        entries
            .iter()
            .zip(roles)
            .filter(|(e, r)| e.brush.source_ref == c.brush_ref && **r == Role::Solid)
            .count()
            != 1
    }) {
        return Err("cap target must be one solid");
    }
    if experimental && epsilon != 1e-8 {
        return Err("experimental epsilon mismatch");
    }
    if entries.len() != roles.len()
        || entries.len() > 10000
        || !epsilon.is_finite()
        || epsilon <= 0.
        || budget == 0
        || budget
            > (if experimental && !cfg!(target_arch = "wasm32") {
                100_000_000
            } else {
                10_000_000
            })
        || repair_budget > 50_000_000
    {
        return Err("mixed request limits");
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut previous = None;
    let mut solids = Vec::new();
    let mut prepared = Vec::new();
    let mut input_repair = repair_budget / 2;
    let mut surfaces: Vec<Polygon> = Vec::new();
    let mut remaining = budget;
    for (e, role) in entries.iter().zip(roles) {
        if previous.is_some_and(|i| i >= e.brush.order_index) || !seen.insert(e.brush.source_ref) {
            return Err("invalid mixed order");
        }
        previous = Some(e.brush.order_index);
        let place = |polygons: Vec<Polygon>| -> Result<_, &'static str> {
            let (polygons, transform) = if let Some(frame) = frame {
                let positioned = polygons
                    .iter()
                    .map(|p| e.transform.polygon(p))
                    .collect::<Option<Vec<_>>>()
                    .ok_or("invalid world transform")?;
                (positioned, frame)
            } else {
                (polygons, e.transform)
            };
            Ok((
                Brush {
                    source_ref: e.brush.source_ref,
                    order_index: e.brush.order_index,
                    raw_operation: e.brush.raw_operation,
                    polygons,
                },
                transform,
                e.operation,
            ))
        };
        match role {
            Role::Solid => {
                let n = e
                    .brush
                    .polygons
                    .iter()
                    .try_fold(0usize, |a, p| a.checked_add(p.vertices.len()))
                    .ok_or("vertex overflow")?;
                let cost = n
                    .checked_mul(n)
                    .and_then(|v| v.checked_mul(4))
                    .ok_or("repair overflow")?;
                input_repair = input_repair
                    .checked_sub(cost)
                    .ok_or("input repair budget exceeded")?;
                let polygons = if let Some(surface) =
                    cap.filter(|c| c.brush_ref == e.brush.source_ref)
                {
                    // Descriptor uses raw brush coordinates, before placement and UE-to-local conversion.
                    input_repair = input_repair
                        .checked_sub(100_000)
                        .ok_or("reviewed cap budget exceeded")?;
                    let q = super::repair::reviewed_cap_candidate(
                        &e.brush.polygons,
                        surface,
                        epsilon,
                        0.0001,
                        100_000,
                    )?;
                    eprintln!("brush {}: explicit reviewed cap", e.brush.source_ref);
                    q
                } else if experimental {
                    let attempt = 100_000usize;
                    // Charge the strict attempt first; reserve the expensive fallback only when needed.
                    let strict =
                        super::repair::strict_candidate(&e.brush.polygons, epsilon, None, cost);
                    if let Ok(q) = strict.and_then(|q| {
                        if super::repair::signed_volume(&q).is_ok_and(|v| v > 0.) {
                            Ok(q)
                        } else {
                            Err("nonpositive volume")
                        }
                    }) {
                        eprintln!("brush {}: Strict", e.brush.source_ref);
                        q
                    } else {
                        // Per-brush bounded diagnostic matches the standalone inspector.
                        // Charge actual input complexity here; fallback has its own fixed cap.
                        input_repair = input_repair
                            .checked_sub(cost)
                            .ok_or("experimental repair budget exceeded")?;
                        match super::repair::diagnose_candidate(&e.brush.polygons, attempt) {
                            Ok((method, q)) => {
                                eprintln!("brush {}: {:?}", e.brush.source_ref, method);
                                q
                            }
                            Err(err) => {
                                eprintln!(
                                    "brush {}: order {}, raw operation {:?}, resolved operation {:?}, role {:?}",
                                    e.brush.source_ref,
                                    e.brush.order_index,
                                    e.brush.raw_operation,
                                    e.operation,
                                    role
                                );
                                eprintln!("brush {}: {}", e.brush.source_ref, err);
                                return Err(err);
                            }
                        }
                    }
                } else {
                    super::repair::strict_candidate(&e.brush.polygons, epsilon, None, cost)?
                };
                prepared.push(place(polygons)?);
            }
            Role::Surface => {
                for p in &e.brush.polygons {
                    remaining = remaining
                        .checked_sub(p.vertices.len())
                        .ok_or("surface budget exceeded")?;
                }
                let polygons = if experimental {
                    let mut polygons = Vec::new();
                    for p in &e.brush.polygons {
                        let q = if p.validate_convex(1e-8) {
                            vec![p.clone()]
                        } else if p.validate_boundary(1e-8, true) {
                            let (v, t) = super::triangulation::boundary_fan(p, 1e-8)
                                .ok_or("surface fan failed")?;
                            t.into_iter()
                                .map(|ids| Polygon {
                                    vertices: ids.map(|i| v[i as usize]).to_vec(),
                                    surface: p.surface.clone(),
                                })
                                .collect()
                        } else {
                            match super::repair::triangulate_warped(p, 1e-8, 0.01) {
                                Ok(q) => q,
                                Err(err) => {
                                    eprintln!(
                                        "surface brush {} polygon {}: {}",
                                        e.brush.source_ref, p.surface.polygon_index, err
                                    );
                                    return Err(err);
                                }
                            }
                        };
                        polygons.extend(q);
                    }
                    polygons
                } else {
                    e.brush.polygons.clone()
                };
                let (derived, transform, _) = place(polygons)?;
                surfaces.extend(derived.transformed(transform, epsilon)?);
                if experimental {
                    eprintln!("surface brush {}: prepared", e.brush.source_ref);
                }
            }
        }
    }
    for (brush, transform, operation) in &prepared {
        solids.push(ResolvedBrush {
            brush,
            transform,
            operation: *operation,
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    let mut trace = if experimental && cap.is_some() && frame.is_some() {
        std::env::var_os("L2_BSP_HISTORY_PROBES")
            .map(|path| history::Trace::open(std::path::Path::new(&path)))
            .transpose()?
    } else {
        None
    };
    let mut observe = observe;
    let solid =
        super::brush::rebuild_resume(&solids, epsilon, remaining, resume, |step, left, groups| {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(trace) = &mut trace {
                trace.step(&solids[step - 1], groups, epsilon)?;
            }
            observe(step, left, groups)
        })?;
    let solid = if solid.is_empty() {
        solid
    } else {
        let mut repaired =
            super::repair::subdivide_edges(&solid, repair_budget - repair_budget / 2)?;
        let mut best_trial_score = usize::MAX;
        let mut best_trial_tolerance = None;
        if experimental && !super::csg::validate_closed_edges(&repaired, epsilon) {
            // Independent diagnostic trials. Native experimental runs may spend a
            // separate bounded final-topology allowance; ordinary/WASM limits stay unchanged.
            let allowance = if cfg!(target_arch = "wasm32") {
                (repair_budget / 2) / 4
            } else {
                repair_budget / 2
            };
            eprintln!("spatial boundary trial allowance: {allowance} per tolerance");
            for tolerance in [1e-10, 1e-9, 1e-8, 1e-7] {
                let candidate = super::repair::weld_spatial(
                    &solid,
                    tolerance,
                    epsilon,
                    allowance / 4,
                )
                .and_then(|welded| {
                    let moved = solid
                        .iter()
                        .zip(&welded)
                        .map(|(a, b)| {
                            a.vertices
                                .iter()
                                .zip(&b.vertices)
                                .filter(|(x, y)| x != y)
                                .count()
                        })
                        .sum::<usize>();
                    eprintln!(
                        "spatial weld tolerance {tolerance:e}: moved vertex occurrences {moved}"
                    );
                    if super::csg::validate_closed_edges(&welded, epsilon) {
                        return Ok(welded);
                    }
                    super::repair::subdivide_edges_near(
                        &welded,
                        allowance - allowance / 4,
                        tolerance.min(epsilon),
                    )
                });
                match candidate {
                    Ok(candidate) => {
                        let closed = super::csg::validate_closed_edges(&candidate, epsilon);
                        let invalid = candidate
                            .iter()
                            .filter(|p| !p.validate_boundary(epsilon, true))
                            .count();
                        let mut edges =
                            std::collections::BTreeMap::<([u64; 3], [u64; 3]), usize>::new();
                        let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
                        for p in &candidate {
                            for i in 0..p.vertices.len() {
                                *edges
                                    .entry((
                                        key(p.vertices[i]),
                                        key(p.vertices[(i + 1) % p.vertices.len()]),
                                    ))
                                    .or_default() += 1;
                            }
                        }
                        let missing = edges
                            .keys()
                            .filter(|&&(a, b)| !edges.contains_key(&(b, a)))
                            .count();
                        let repeated = edges.values().filter(|&&n| n > 1).count();
                        eprintln!(
                            "spatial boundary trial tolerance {tolerance:e}: polygons {}, invalid {invalid}, missing reverse {missing}, repeated {repeated}, closed {closed}",
                            candidate.len()
                        );
                        if closed {
                            repaired = candidate;
                            break;
                        }
                        // Only identical oriented vertex cycles with identical surface attributes
                        // qualify for deduplication. Never remove opposite-facing or material variants.
                        let dedup = deduplicate_identical(&candidate);
                        if dedup.len() < candidate.len() {
                            let closed_dedup = super::csg::validate_closed_edges(&dedup, epsilon);
                            eprintln!(
                                "spatial duplicate trial: removed {}, closed {closed_dedup}",
                                candidate.len() - dedup.len()
                            );
                            if closed_dedup {
                                repaired = dedup;
                                break;
                            }
                            let mut counts =
                                std::collections::BTreeMap::<([u64; 3], [u64; 3]), usize>::new();
                            for p in &dedup {
                                for i in 0..p.vertices.len() {
                                    *counts
                                        .entry((
                                            key(p.vertices[i]),
                                            key(p.vertices[(i + 1) % p.vertices.len()]),
                                        ))
                                        .or_default() += 1;
                                }
                            }
                            let missing_dedup = counts
                                .keys()
                                .filter(|&&(a, b)| !counts.contains_key(&(b, a)))
                                .count();
                            let repeated_dedup = counts.values().filter(|&&n| n > 1).count();
                            let score_dedup = missing_dedup.saturating_add(repeated_dedup);
                            eprintln!(
                                "spatial duplicate metrics: missing reverse {missing_dedup}, repeated {repeated_dedup}"
                            );
                            if invalid == 0
                                && score_dedup < missing.saturating_add(repeated)
                                && score_dedup < best_trial_score
                            {
                                best_trial_score = score_dedup;
                                best_trial_tolerance = Some(tolerance);
                                repaired = dedup;
                            }
                        }
                        let score = missing.saturating_add(repeated);
                        if invalid == 0 && score < best_trial_score {
                            best_trial_score = score;
                            best_trial_tolerance = Some(tolerance);
                            repaired = candidate;
                        }
                    }
                    Err(reason) => eprintln!(
                        "spatial boundary trial tolerance {tolerance:e}: rejected {reason}"
                    ),
                }
            }
        }
        // A second subdivision pass can expose vertices introduced by the first pass.
        // Keep it experimental and accept only a strictly closed result.
        if experimental
            && best_trial_tolerance.is_some()
            && !super::csg::validate_closed_edges(&repaired, epsilon)
        {
            let allowance = repair_budget / 2;
            match super::repair::subdivide_edges_near(&repaired, allowance, epsilon) {
                Ok(candidate) => {
                    let closed = super::csg::validate_closed_edges(&candidate, epsilon);
                    let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
                    let mut counts =
                        std::collections::BTreeMap::<([u64; 3], [u64; 3]), usize>::new();
                    for p in &candidate {
                        for i in 0..p.vertices.len() {
                            *counts
                                .entry((
                                    key(p.vertices[i]),
                                    key(p.vertices[(i + 1) % p.vertices.len()]),
                                ))
                                .or_default() += 1;
                        }
                    }
                    let missing = counts
                        .keys()
                        .filter(|&&(a, b)| !counts.contains_key(&(b, a)))
                        .count();
                    let repeated = counts.values().filter(|&&n| n > 1).count();
                    let invalid = candidate
                        .iter()
                        .filter(|p| !p.validate_boundary(epsilon, true))
                        .count();
                    eprintln!(
                        "spatial second subdivision: missing reverse {missing}, repeated {repeated}, invalid {invalid}, closed {closed}"
                    );
                    if closed
                        || (invalid == 0 && missing.saturating_add(repeated) < best_trial_score)
                    {
                        repaired = candidate;
                    }
                }
                Err(reason) => eprintln!("spatial second subdivision: rejected {reason}"),
            }
        }
        if experimental
            && !cfg!(target_arch = "wasm32")
            && !super::csg::validate_closed_edges(&repaired, epsilon)
        {
            match residual_repair(&repaired, epsilon, repair_budget / 2) {
                Ok(q) => {
                    eprintln!(
                        "V11 residual score {} -> {}",
                        residual_score(&repaired),
                        residual_score(&q)
                    );
                    repaired = q;
                    representatives::refine(&solid, &mut repaired, epsilon, repair_budget / 10)?;
                    let q = closed_duplicate_resolution(&repaired, epsilon, repair_budget / 10);
                    eprintln!(
                        "V11 cross-brush duplicate resolution: removed {}",
                        repaired.len() - q.len()
                    );
                    repaired = q;
                }
                Err(e) => eprintln!("V10 residual repair rejected: {e}"),
            }
        }
        if !super::csg::validate_closed_edges(&repaired, epsilon) {
            if experimental {
                eprintln!(
                    "rebuilt diagnostic candidate tolerance {:?}; not accepted",
                    best_trial_tolerance
                );
                use std::collections::BTreeMap;
                let mut edges = BTreeMap::<([u64; 3], [u64; 3]), Vec<(i32, u32)>>::new();
                let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
                let mut invalid = 0;
                let mut reasons = BTreeMap::<&str, usize>::new();
                let mut before = BTreeMap::<&str, usize>::new();
                for p in &solid {
                    if let Some(reason) = p.boundary_error(epsilon, true) {
                        *before.entry(reason).or_default() += 1;
                    }
                }
                for p in &repaired {
                    if let Some(reason) = p.boundary_error(epsilon, true) {
                        invalid += 1;
                        *reasons.entry(reason).or_default() += 1;
                        if invalid <= 16 {
                            eprintln!(
                                "invalid rebuilt polygon: brush {} polygon {} reason {} vertices {:?}",
                                p.surface.brush_ref, p.surface.polygon_index, reason, p.vertices
                            );
                        }
                    }
                    for i in 0..p.vertices.len() {
                        edges
                            .entry((
                                key(p.vertices[i]),
                                key(p.vertices[(i + 1) % p.vertices.len()]),
                            ))
                            .or_default()
                            .push((p.surface.brush_ref, p.surface.polygon_index));
                    }
                }
                let mut bad = 0;
                let mut missing = 0;
                let mut repeated = 0;
                let mut owners = BTreeMap::<i32, usize>::new();
                for (&(a, b), v) in &edges {
                    let reverse = edges.get(&(b, a)).map_or(0, Vec::len);
                    if v.len() == 1 && reverse == 1 && a != b {
                        continue;
                    }
                    bad += 1;
                    if reverse == 0 {
                        missing += 1;
                    }
                    if v.len() > 1 {
                        repeated += 1;
                    }
                    for &(brush, _) in v {
                        *owners.entry(brush).or_default() += 1;
                    }
                    if bad <= 32 {
                        eprintln!(
                            "rebuilt edge {:?} -> {:?}: forward {}, reverse {}, owners {:?}",
                            a.map(f64::from_bits),
                            b.map(f64::from_bits),
                            v.len(),
                            reverse,
                            &v[..v.len().min(8)]
                        );
                    }
                }
                eprintln!(
                    "rebuilt polygon reasons before subdivision {:?}, after subdivision {:?}",
                    before, reasons
                );
                // Diagnose connected components of unmatched directed edges without changing geometry.
                let mut adjacency = BTreeMap::<[u64; 3], Vec<[u64; 3]>>::new();
                for (&(a, b), v) in &edges {
                    if v.len() != 1 || edges.get(&(b, a)).map_or(0, Vec::len) != 1 {
                        adjacency.entry(a).or_default().push(b);
                        adjacency.entry(b).or_default().push(a);
                    }
                }
                // Compare unmatched edges with nearby reverse endpoints, bounded to diagnostic samples.
                let unmatched: Vec<_> = edges
                    .keys()
                    .filter(|&&(a, b)| !edges.contains_key(&(b, a)))
                    .copied()
                    .collect();
                let distance = |a: [u64; 3], b: [u64; 3]| {
                    let d: [f64; 3] =
                        std::array::from_fn(|k| f64::from_bits(a[k]) - f64::from_bits(b[k]));
                    d[0].hypot(d[1]).hypot(d[2])
                };
                if unmatched.len() <= 4096 {
                    for &(a, b) in unmatched.iter().take(32) {
                        let nearest = unmatched
                            .iter()
                            .filter(|&&(c, d)| (c, d) != (a, b))
                            .map(|&(c, d)| (distance(a, d).max(distance(b, c)), c, d))
                            .min_by(|x, y| x.0.total_cmp(&y.0));
                        if let Some((gap, c, d)) = nearest {
                            eprintln!(
                                "rebuilt reverse candidate: {:?} -> {:?}, nearest {:?} -> {:?}, endpoint gap {gap:e}",
                                a.map(f64::from_bits),
                                b.map(f64::from_bits),
                                c.map(f64::from_bits),
                                d.map(f64::from_bits)
                            );
                        }
                    }
                }
                // Diagnose opposite collinear overlaps; no geometry mutation.
                if unmatched.len() <= 4096 {
                    let mut pairs = 0usize;
                    for (i, &(a, b)) in unmatched.iter().enumerate() {
                        let a = a.map(f64::from_bits);
                        let b = b.map(f64::from_bits);
                        let e: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                        let len = e[0].hypot(e[1]).hypot(e[2]);
                        if len <= epsilon {
                            continue;
                        }
                        let u = e.map(|x| x / len);
                        let project = |p: [f64; 3]| {
                            let d: [f64; 3] = std::array::from_fn(|k| p[k] - a[k]);
                            let t = (0..3).map(|k| d[k] * u[k]).sum::<f64>();
                            let q: [f64; 3] = std::array::from_fn(|k| d[k] - t * u[k]);
                            (t, q[0].hypot(q[1]).hypot(q[2]))
                        };
                        for &(c, d) in &unmatched[i + 1..] {
                            let (tc, dc) = project(c.map(f64::from_bits));
                            let (td, dd) = project(d.map(f64::from_bits));
                            if dc > epsilon || dd > epsilon || tc <= td {
                                continue;
                            }
                            let overlap = tc.min(len) - td.max(0.);
                            if overlap <= epsilon {
                                continue;
                            }
                            pairs += 1;
                            if pairs <= 32 {
                                eprintln!(
                                    "rebuilt reverse overlap: {:?} -> {:?}, {:?} -> {:?}, overlap {overlap:e}, line gap {:e}",
                                    a,
                                    b,
                                    c.map(f64::from_bits),
                                    d.map(f64::from_bits),
                                    dc.max(dd)
                                );
                            }
                        }
                    }
                    eprintln!("rebuilt reverse overlap pairs: {pairs}");
                } else {
                    eprintln!("rebuilt reverse overlap skipped: too many unmatched edges");
                }
                // Distinguish repeated directions within one source face from cross-face conflicts.
                let mut same_face = 0usize;
                let mut same_brush = 0usize;
                let mut cross_brush = 0usize;
                for (&(a, b), v) in &edges {
                    if v.len() <= 1 {
                        continue;
                    }
                    let distinct: std::collections::BTreeSet<_> = v.iter().copied().collect();
                    let brushes: std::collections::BTreeSet<_> = v.iter().map(|x| x.0).collect();
                    if distinct.len() == 1 {
                        same_face += 1;
                    } else if brushes.len() == 1 {
                        same_brush += 1;
                    } else {
                        cross_brush += 1;
                    }
                    eprintln!(
                        "rebuilt repeated direction: {:?} -> {:?}, owners {:?}, reverse owners {:?}",
                        a.map(f64::from_bits),
                        b.map(f64::from_bits),
                        v,
                        edges.get(&(b, a))
                    );
                }
                eprintln!(
                    "rebuilt repeated classes: same face {same_face}, same brush {same_brush}, cross brush {cross_brush}"
                );
                for ns in adjacency.values_mut() {
                    ns.sort_unstable();
                    ns.dedup();
                }
                let mut visited = std::collections::BTreeSet::new();
                let mut components = Vec::new();
                for &start in adjacency.keys() {
                    if !visited.insert(start) {
                        continue;
                    }
                    let mut stack = vec![start];
                    let mut vertices = 0usize;
                    let mut branches = 0usize;
                    let mut lo = [f64::INFINITY; 3];
                    let mut hi = [f64::NEG_INFINITY; 3];
                    while let Some(v) = stack.pop() {
                        vertices += 1;
                        let ns = &adjacency[&v];
                        if ns.len() != 2 {
                            branches += 1;
                        }
                        for k in 0..3 {
                            let x = f64::from_bits(v[k]);
                            lo[k] = lo[k].min(x);
                            hi[k] = hi[k].max(x);
                        }
                        for &n in ns {
                            if visited.insert(n) {
                                stack.push(n);
                            }
                        }
                    }
                    components.push((vertices, branches, lo, hi));
                }
                components.sort_by_key(|c| std::cmp::Reverse(c.0));
                eprintln!("rebuilt defect components: {}", components.len());
                for (i, c) in components.iter().take(32).enumerate() {
                    eprintln!(
                        "rebuilt defect component {i}: vertices {}, non-degree-two {}, bounds {:?} .. {:?}",
                        c.0, c.1, c.2, c.3
                    );
                }
                let mut owners: Vec<_> = owners.into_iter().collect();
                owners.sort_by_key(|&(id, n)| (std::cmp::Reverse(n), id));
                eprintln!(
                    "rebuilt boundary: polygons {}, invalid {}, bad directions {}, missing reverse {}, repeated {}, top owners {:?}",
                    repaired.len(),
                    invalid,
                    bad,
                    missing,
                    repeated,
                    &owners[..owners.len().min(24)]
                );
                let four_face_edges = edges
                    .iter()
                    .filter(|&(&(a, b), forward)| {
                        a < b
                            && forward.len() >= 2
                            && edges.get(&(b, a)).is_some_and(|reverse| reverse.len() >= 2)
                    })
                    .count();
                eprintln!(
                    "rebuilt closed false, edges with at least two faces in each direction {four_face_edges}"
                );
                // Count undirected defects separately: balanced contacts are not holes.
                let mut open_edges = 0usize;
                let mut unbalanced_edges = 0usize;
                let mut balanced_contacts = 0usize;
                let mut unmatched_incidence = 0usize;
                for (&(a, b), forward) in &edges {
                    let reverse = edges.get(&(b, a)).map_or(0, Vec::len);
                    if a == b || (a > b && reverse != 0) {
                        continue;
                    }
                    let n = forward.len();
                    if reverse == 0 {
                        open_edges += 1;
                    }
                    if n != reverse {
                        unbalanced_edges += 1;
                        unmatched_incidence += n.abs_diff(reverse);
                    }
                    if n == reverse && n > 1 {
                        balanced_contacts += 1;
                    }
                }
                eprintln!(
                    "V21 topology: open edges {open_edges}, unbalanced edges {unbalanced_edges}, unmatched incidence {unmatched_incidence}, balanced contacts {balanced_contacts}"
                );

                if four_face_edges != 0 {
                    if !cfg!(target_arch = "wasm32") {
                        // Audit both sides of each repaired face against the ordered source operands.
                        let mut query_budget = repair_budget / 2;
                        let occupancy =
                            super::brush::Occupancy::new(&solids, epsilon, &mut query_budget)?;
                        let (mut verified, mut ambiguous, mut mismatched) =
                            (0usize, 0usize, 0usize);
                        for p in &repaired {
                            let center = std::array::from_fn::<_, 3, _>(|k| {
                                p.vertices.iter().map(|v| v[k]).sum::<f64>()
                                    / p.vertices.len() as f64
                            });
                            let mut n = [0.; 3];
                            for j in 0..p.vertices.len() {
                                let a = std::array::from_fn::<_, 3, _>(|k| {
                                    p.vertices[j][k] - center[k]
                                });
                                let b = std::array::from_fn::<_, 3, _>(|k| {
                                    p.vertices[(j + 1) % p.vertices.len()][k] - center[k]
                                });
                                n[0] += a[1] * b[2] - a[2] * b[1];
                                n[1] += a[2] * b[0] - a[0] * b[2];
                                n[2] += a[0] * b[1] - a[1] * b[0];
                            }
                            let length = n[0].hypot(n[1]).hypot(n[2]);
                            if !length.is_finite() || length == 0. {
                                ambiguous += 1;
                                continue;
                            }
                            let mut result = None;
                            for distance in [
                                epsilon * 0.25,
                                epsilon * 0.5,
                                epsilon,
                                epsilon * 2.,
                                epsilon * 4.,
                                epsilon * 16.,
                                epsilon * 64.,
                            ] {
                                let front =
                                    std::array::from_fn(|k| center[k] + n[k] / length * distance);
                                let back =
                                    std::array::from_fn(|k| center[k] - n[k] / length * distance);
                                let tolerance = epsilon.min(distance * 0.125);
                                let pair = (
                                    occupancy.query(front, tolerance, &mut query_budget)?,
                                    occupancy.query(back, tolerance, &mut query_budget)?,
                                );
                                if let (Some(f), Some(b)) = pair {
                                    if result.is_none() {
                                        result = Some((f, b));
                                    }
                                    if result != Some((f, b)) {
                                        eprintln!(
                                            "Occupancy scale disagreement: brush {}, face {}, distance {distance:e}, nearest {result:?}, current {:?}",
                                            p.surface.brush_ref,
                                            p.surface.polygon_index,
                                            (f, b)
                                        );
                                        break;
                                    }
                                }
                            }
                            match result {
                                Some((false, true)) => verified += 1,
                                Some(pair) => {
                                    mismatched += 1;
                                    eprintln!(
                                        "Source occupancy mismatch: brush {}, face {}, center {center:?}, sides {pair:?}",
                                        p.surface.brush_ref, p.surface.polygon_index
                                    );
                                }
                                None => ambiguous += 1,
                            }
                        }
                        eprintln!(
                            "Source occupancy face audit: verified {verified}, ambiguous {ambiguous}, mismatched {mismatched}; sampled centers only"
                        );
                        match contacts::build_with_occupancy(
                            &repaired,
                            epsilon,
                            repair_budget / 2,
                            Some(&occupancy),
                        ) {
                            Ok(topology) => {
                                let n = topology.contacts;
                                #[cfg(not(target_arch = "wasm32"))]
                                if let Some(dir) = std::env::var_os("L2_BSP_PREVIEW_DIRECTORY") {
                                    write_visual_preview(
                                        std::path::Path::new(&dir),
                                        &repaired,
                                        &surfaces,
                                        epsilon,
                                    )?;
                                }
                                let (positions, triangles) =
                                    contacts::triangulate(&topology, &repaired, epsilon)?;
                                eprintln!(
                                    "V40 collision candidate: {} vertices, {} triangles; strict export gate retained",
                                    positions.len(),
                                    triangles.len()
                                );
                                eprintln!(
                                    "V35 diagnostic sheet pairing succeeded: {n} contact edges; strict export gate retained"
                                );
                            }
                            Err(reason) => {
                                eprintln!("V35 diagnostic sheet pairing rejected: {reason}")
                            }
                        }
                    }
                    return Err("nonmanifold rebuilt boundary");
                }
            }
            return Err("open rebuilt boundary");
        }
        let volume = super::repair::signed_volume(&repaired)?;
        if volume <= 0. {
            return Err("nonpositive rebuilt volume");
        }
        if experimental {
            eprintln!(
                "rebuilt boundary: polygons {}, invalid 0, missing reverse 0, repeated 0, closed true, signed volume {volume}",
                repaired.len()
            );
            // Run the same indexed audit for a requested native preview even
            // when no repeated half-edges led through the contact branch.
            #[cfg(not(target_arch = "wasm32"))]
            if cap.is_some()
                && frame.is_some()
                && let Some(dir) = std::env::var_os("L2_BSP_PREVIEW_DIRECTORY")
            {
                let topology = contacts::build(&repaired, epsilon, repair_budget / 2)?;
                write_visual_preview(std::path::Path::new(&dir), &repaired, &surfaces, epsilon)?;
                contacts::triangulate(&topology, &repaired, epsilon)?;
            }
        }
        repaired
    };
    Ok(MixedMeshes {
        solids: super::mesh::solid_render_buffers(&solid, epsilon)?,
        surfaces: render_buffers(&surfaces, epsilon)?,
    })
}
#[cfg(test)]
#[test]
fn explicit_surface_is_not_a_solid() {
    use super::{brush::Brush, csg::Operation, polygon::Surface, transform::Affine};
    let mut b = Brush {
        source_ref: 1,
        order_index: 0,
        raw_operation: None,
        polygons: vec![Polygon {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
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
        }],
    };
    let a = Affine::scale([1.; 3]).unwrap();
    for flags in [0, 0x108, 0x00400108] {
        b.polygons[0].surface.flags = flags;
        let entries = [ResolvedBrush {
            brush: &b,
            transform: &a,
            operation: Operation::Union,
        }];
        assert!(compile(&entries, &[Role::Solid], 1e-8, 1000, 1000).is_err());
        let m = compile(&entries, &[Role::Surface], 1e-8, 1000, 1000).unwrap();
        assert!(m.solids.is_empty());
        assert!(!m.surfaces.is_empty());
        assert!(compile(&entries, &[], 1e-8, 1000, 1000).is_err());
        assert!(compile(&entries, &[Role::Surface], 1e-8, 2, 1000).is_err());
    }
}

#[cfg(test)]
#[test]
fn reviewed_cap_uv_survives_world_transform() {
    use super::{material::source_uv, polygon::Surface, transform::Affine};
    let surface = Surface {
        brush_ref: 78,
        polygon_index: 54,
        material_ref: -9,
        flags: 0,
        base: [10., 20., 30.],
        normal: [0.; 3],
        texture_u: [0.5, 0., 0.],
        texture_v: [0., 0.25, 0.],
    };
    let contour = [[10., 20., 30.], [14., 20., 30.], [10., 24., 30.]];
    let cap = super::repair::planar_cap(&contour, &surface, 1e-8, 1000).unwrap();
    let transform = Affine::scale([2., 3., 4.])
        .unwrap()
        .then(&Affine::ue_to_local([10., 20., 30.]).unwrap())
        .unwrap();
    for p in cap {
        let q = transform.polygon(&p).unwrap();
        assert!(q.validate_convex(1e-8));
        for v in p.vertices {
            let a = source_uv(&p.surface, v).unwrap();
            let b = source_uv(&q.surface, transform.point(v).unwrap()).unwrap();
            assert!((a[0] - b[0]).abs() < 1e-8);
            assert!((a[1] - b[1]).abs() < 1e-8);
        }
    }
}

fn deduplicate_identical(ps: &[Polygon]) -> Vec<Polygon> {
    use std::collections::BTreeMap;
    let mut groups = BTreeMap::<Vec<[u64; 3]>, Vec<usize>>::new();
    let mut out: Vec<Polygon> = Vec::new();
    for p in ps {
        if p.vertices.is_empty() {
            out.push(p.clone());
            continue;
        }
        let mut key: Vec<_> = p
            .vertices
            .iter()
            .map(|v| v.map(|x| if x == 0. { 0 } else { x.to_bits() }))
            .collect();
        let start = (0..key.len()).min_by_key(|&i| key[i]).unwrap();
        key.rotate_left(start);
        let ids = groups.entry(key).or_default();
        if ids.iter().any(|&i| out[i].surface == p.surface) {
            continue;
        }
        ids.push(out.len());
        out.push(p.clone());
    }
    out
}
#[cfg(test)]
#[test]
fn identical_fragment_dedup_preserves_orientation_and_provenance() {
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
        surface,
    };
    let mut b = a.clone();
    b.vertices.rotate_left(1);
    let mut c = a.clone();
    c.vertices.reverse();
    let mut d = a.clone();
    d.surface.brush_ref = 2;
    assert_eq!(
        deduplicate_identical(&[a.clone(), b, c.clone(), d.clone()]),
        vec![a, c, d]
    );
}

type VertexKey = [u64; 3];
fn vertex_key(v: [f64; 3]) -> VertexKey {
    v.map(|x| if x == 0. { 0 } else { x.to_bits() })
}
fn residual_edges(ps: &[Polygon]) -> std::collections::BTreeMap<(VertexKey, VertexKey), usize> {
    let mut m = std::collections::BTreeMap::new();
    for p in ps {
        for i in 0..p.vertices.len() {
            *m.entry((
                vertex_key(p.vertices[i]),
                vertex_key(p.vertices[(i + 1) % p.vertices.len()]),
            ))
            .or_insert(0) += 1;
        }
    }
    m
}
fn residual_score(ps: &[Polygon]) -> usize {
    let m = residual_edges(ps);
    m.iter()
        .map(|(&(a, b), &n)| n.abs_diff(m.get(&(b, a)).copied().unwrap_or(0)) + n.saturating_sub(1))
        .sum()
}
fn vertex_distance(a: VertexKey, b: VertexKey) -> f64 {
    let d: [f64; 3] = std::array::from_fn(|i| f64::from_bits(a[i]) - f64::from_bits(b[i]));
    d[0].hypot(d[1]).hypot(d[2])
}
// Transactional global replacement of one exact vertex key, including every incident face.
// Collapse only consecutive identical vertices; never delete a face or change its attributes.
fn residual_snap(
    ps: &[Polygon],
    from: VertexKey,
    to: VertexKey,
    epsilon: f64,
) -> Option<Vec<Polygon>> {
    let mut out = ps.to_vec();
    for p in &mut out {
        if !p.vertices.iter().any(|&v| vertex_key(v) == from) {
            continue;
        }
        for v in &mut p.vertices {
            if vertex_key(*v) == from {
                *v = to.map(f64::from_bits);
            }
        }
        p.vertices.dedup_by(|a, b| vertex_key(*a) == vertex_key(*b));
        if p.vertices.len() > 1
            && vertex_key(p.vertices[0]) == vertex_key(*p.vertices.last().unwrap())
        {
            p.vertices.pop();
        }
        if !p.validate_boundary(epsilon, true) {
            return None;
        }
    }
    Some(out)
}
// Native diagnostic only. Candidate proposals are restricted to residual endpoints.
// Strict score descent and full incident-face validation prevent arbitrary face deletion.
fn residual_repair(
    ps: &[Polygon],
    epsilon: f64,
    budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    let first = residual_strategy(ps, epsilon, budget, false)?;
    if super::csg::validate_closed_edges(&first, epsilon) || budget == 0 {
        return Ok(first);
    }
    let second = residual_strategy(ps, epsilon, budget, true)?;
    let best = best_residual(first, second, epsilon);
    let mut locked = std::collections::BTreeSet::new();
    // Independent group strategy starts from the original candidate, not an already displaced mesh.
    let grouped = grouped_residual(ps, epsilon, budget / 2, &mut locked);
    let best = best_residual(best, grouped, epsilon);
    let best = local_overlap_pass(&best, epsilon, budget / 2);
    let best = narrow_residual_loops(&best, epsilon, budget / 2);
    let refined = v14_refine(&best, epsilon, budget);
    Ok(seams::conform_straight_chains(&refined, epsilon, budget))
}
fn best_residual(a: Vec<Polygon>, b: Vec<Polygon>, epsilon: f64) -> Vec<Polygon> {
    if b.iter().all(|p| p.validate_boundary(epsilon, true))
        && (super::csg::validate_closed_edges(&b, epsilon)
            || residual_score(&b) < residual_score(&a))
    {
        b
    } else {
        a
    }
}
fn residual_strategy(
    ps: &[Polygon],
    epsilon: f64,
    mut budget: usize,
    pair_first: bool,
) -> Result<Vec<Polygon>, &'static str> {
    use std::collections::BTreeSet;
    let mut out = ps.to_vec();
    let mut score = residual_score(&out);
    // Lock accepted endpoints across tolerance stages to bound cumulative displacement.
    let mut locked = BTreeSet::new();
    let total_budget = budget;
    // Preserve the effective V10 first-pass allocation; later stages have independent budgets.
    for tolerance in [1e-7, 1e-6, 1e-5] {
        budget = if tolerance == 1e-7 {
            total_budget
        } else {
            total_budget / 4
        };
        eprintln!("V11 residual stage tolerance {tolerance:e}: allowance {budget}");
        if pair_first {
            let (q, n) =
                paired_residual_snap(&out, epsilon, tolerance, total_budget / 6, &mut locked);
            if n > 0 {
                out = q;
                score = residual_score(&out);
            }
        }
        let m = residual_edges(&out);
        let bad: Vec<_> = m
            .iter()
            .filter(|&(&(a, b), &n)| n != 1 || m.get(&(b, a)).copied() != Some(1))
            .map(|(&e, _)| e)
            .collect();
        let vertices: BTreeSet<_> = bad.iter().flat_map(|&(a, b)| [a, b]).collect();
        if vertices.len() > 2048 {
            return Ok(out);
        }
        let vertices: Vec<_> = vertices.into_iter().collect();
        let mut incoming = std::collections::BTreeMap::<VertexKey, Vec<VertexKey>>::new();
        let mut outgoing = std::collections::BTreeMap::<VertexKey, Vec<VertexKey>>::new();
        for &(a, b) in &bad {
            outgoing.entry(a).or_default().push(b);
            incoming.entry(b).or_default().push(a);
        }
        let mut proposals = Vec::new();
        'proposals: for (i, &a) in vertices.iter().enumerate() {
            for &b in &vertices[i + 1..] {
                if budget == 0 {
                    break 'proposals;
                }
                budget -= 1;
                if locked.contains(&a) || locked.contains(&b) {
                    continue;
                }
                let gap = vertex_distance(a, b);
                if gap > 0. && gap <= tolerance {
                    let empty = Vec::new();
                    let ao = outgoing.get(&a).unwrap_or(&empty);
                    let ai = incoming.get(&a).unwrap_or(&empty);
                    let bo = outgoing.get(&b).unwrap_or(&empty);
                    let bi = incoming.get(&b).unwrap_or(&empty);
                    let cost = ao
                        .len()
                        .saturating_mul(bi.len())
                        .saturating_add(bo.len().saturating_mul(ai.len()))
                        .saturating_add(ao.len())
                        .saturating_add(bo.len())
                        .saturating_add(1);
                    if budget < cost {
                        break 'proposals;
                    }
                    budget -= cost;
                    let supported = ao.contains(&b)
                        || bo.contains(&a)
                        || ao
                            .iter()
                            .any(|&x| bi.iter().any(|&y| vertex_distance(x, y) <= tolerance))
                        || bo
                            .iter()
                            .any(|&x| ai.iter().any(|&y| vertex_distance(x, y) <= tolerance));
                    if supported {
                        proposals.push((gap, a, b));
                    }
                }
            }
        }
        proposals.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut used = BTreeSet::new();
        for (_, a, b) in proposals {
            if used.contains(&a) || used.contains(&b) {
                continue;
            }
            let cost = out
                .iter()
                .map(|p| p.vertices.len())
                .sum::<usize>()
                .saturating_mul(8);
            if budget < cost {
                break;
            }
            budget -= cost;
            for (from, to) in [(a, b), (b, a)] {
                if let Some(q) = residual_snap(&out, from, to, epsilon) {
                    let next = residual_score(&q);
                    if next < score {
                        out = q;
                        score = next;
                        used.insert(a);
                        used.insert(b);
                        locked.insert(a);
                        locked.insert(b);
                        break;
                    }
                }
            }
            if score == 0 {
                return Ok(out);
            }
        }
        // Atomic reverse-edge reconciliation, with a separate bounded stage allowance.
        let allowance = total_budget / 12;
        let (q, n) = paired_residual_snap(&out, epsilon, tolerance, allowance, &mut locked);
        if n > 0 {
            out = q;
            score = residual_score(&out);
        }
        eprintln!("V11 paired seam tolerance {tolerance:e}: accepted {n}, score {score}");
        eprintln!("V10 residual snap tolerance {tolerance:e}: score {score}");
        // Exact/near collinear boundary reconciliation retains original surface attributes.
        let allowance = budget.min(5_000_000);
        if allowance > 0 {
            budget -= allowance;
            if let Ok(q) = super::repair::subdivide_edges_near(&out, allowance, epsilon) {
                let next = residual_score(&q);
                if next < score && q.iter().all(|p| p.validate_boundary(epsilon, true)) {
                    out = q;
                    score = next;
                }
            }
        }
        if score == 0 {
            break;
        }
    }
    Ok(out)
}
#[cfg(test)]
#[test]
fn residual_snap_preserves_surface_and_rejects_face_loss() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [1e-6, 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        surface: Surface {
            brush_ref: 7,
            polygon_index: 2,
            material_ref: -62,
            flags: 8,
            base: [1., 2., 0.],
            normal: [0., 0., 1.],
            texture_u: [0.5, 0., 0.],
            texture_v: [0., 0.25, 0.],
        },
    };
    let q = residual_snap(
        &[p.clone()],
        vertex_key([1e-6, 0., 0.]),
        vertex_key([0., 0., 0.]),
        1e-8,
    )
    .unwrap();
    assert_eq!(q[0].vertices.len(), 3);
    assert_eq!(q[0].surface, p.surface);
    for &v in &q[0].vertices {
        assert_eq!(
            super::material::source_uv(&q[0].surface, v),
            super::material::source_uv(&p.surface, v)
        );
    }
    assert!(residual_snap(&q, vertex_key([2., 0., 0.]), vertex_key([0., 0., 0.]), 1e-8).is_none());
    assert_eq!(p.vertices.len(), 4);
}
#[cfg(test)]
#[test]
fn residual_repair_zero_budget_is_nonmutating() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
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
    };
    assert_eq!(residual_repair(&[p.clone()], 1e-8, 0).unwrap(), vec![p]);
}

#[cfg(test)]
#[test]
fn residual_cross_brush_seam_preserves_distinct_materials() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 369,
        polygon_index: 1,
        material_ref: -62,
        flags: 8,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        surface: surface.clone(),
    };
    let mut b = Polygon {
        vertices: vec![[2., 0., 0.], [2.28529224e-7, 0., 0.], [2., -2., 0.]],
        surface,
    };
    b.surface.brush_ref = 377;
    b.surface.material_ref = -63;
    let input = vec![a, b];
    let q = residual_repair(&input, 1e-8, 100_000).unwrap();
    assert!(residual_score(&q) < residual_score(&input));
    assert_eq!(q.len(), input.len());
    for (p, r) in input.iter().zip(&q) {
        assert_eq!(p.surface, r.surface);
    }
    assert_eq!(residual_repair(&input, 1e-8, 100_000).unwrap(), q);
    assert!(!super::csg::validate_closed_edges(&q, 1e-8));
}

fn paired_residual_snap(
    ps: &[Polygon],
    epsilon: f64,
    tolerance: f64,
    mut budget: usize,
    locked: &mut std::collections::BTreeSet<VertexKey>,
) -> (Vec<Polygon>, usize) {
    let mut out = ps.to_vec();
    let mut score = residual_score(ps);
    let mut accepted = 0;
    let m = residual_edges(ps);
    let bad: Vec<_> = m
        .keys()
        .filter(|&&(a, b)| !m.contains_key(&(b, a)))
        .copied()
        .collect();
    if bad.len() > 2048 {
        return (out, 0);
    }
    let mut pairs = Vec::new();
    'search: for (i, &(a, b)) in bad.iter().enumerate() {
        for &(c, d) in &bad[i + 1..] {
            if budget == 0 {
                break 'search;
            }
            budget -= 1;
            if a == b || c == d || a == c || b == d {
                continue;
            }
            let gap = vertex_distance(a, d).max(vertex_distance(b, c));
            if gap > 0.
                && gap <= tolerance
                && vertex_distance(a, b) > 2. * tolerance
                && vertex_distance(c, d) > 2. * tolerance
            {
                pairs.push((gap, a, b, c, d));
            }
        }
    }
    pairs.sort_by(|x, y| {
        x.0.total_cmp(&y.0)
            .then(x.1.cmp(&y.1))
            .then(x.2.cmp(&y.2))
            .then(x.3.cmp(&y.3))
            .then(x.4.cmp(&y.4))
    });
    for (_, a, b, c, d) in pairs {
        if [a, b, c, d].iter().any(|k| locked.contains(k)) {
            continue;
        }
        let cost = out
            .iter()
            .map(|p| p.vertices.len())
            .sum::<usize>()
            .saturating_mul(16);
        if budget < cost {
            break;
        }
        budget -= cost;
        for mapping in [[(a, d), (b, c)], [(d, a), (c, b)]] {
            let mut q = out.clone();
            let mut valid = true;
            for p in &mut q {
                for v in &mut p.vertices {
                    let k = vertex_key(*v);
                    if let Some(&(_, to)) = mapping.iter().find(|&&(from, _)| from == k) {
                        *v = to.map(f64::from_bits);
                    }
                }
                p.vertices.dedup_by(|a, b| vertex_key(*a) == vertex_key(*b));
                if p.vertices.len() > 1
                    && vertex_key(p.vertices[0]) == vertex_key(*p.vertices.last().unwrap())
                {
                    p.vertices.pop();
                }
                if !p.validate_boundary(epsilon, true) {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let next = residual_score(&q);
            if next < score {
                out = q;
                score = next;
                accepted += 1;
                locked.extend([a, b, c, d]);
                break;
            }
        }
    }
    (out, accepted)
}
#[cfg(test)]
#[test]
fn paired_seam_requires_atomic_endpoints() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 369,
        polygon_index: 1,
        material_ref: -62,
        flags: 8,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        surface: surface.clone(),
    };
    let mut b = Polygon {
        vertices: vec![[2. + 4e-7, 0., 0.], [3e-7, 0., 0.], [2., -2., 0.]],
        surface,
    };
    b.surface.brush_ref = 377;
    b.surface.material_ref = -63;
    let input = vec![a, b];
    let mut locked = std::collections::BTreeSet::new();
    let (q, n) = paired_residual_snap(&input, 1e-8, 1e-6, 10000, &mut locked);
    assert_eq!(n, 1);
    assert!(residual_score(&q) < residual_score(&input));
    assert_eq!(q[0].surface, input[0].surface);
    assert_eq!(q[1].surface, input[1].surface);
    assert_eq!(locked.len(), 4);
    assert!(!super::csg::validate_closed_edges(&q, 1e-8));
}

// Only exact oriented duplicates with identical rendering attributes qualify.
// Different source ownership is retained unless removing duplicates closes the entire mesh.
fn closed_duplicate_resolution(ps: &[Polygon], epsilon: f64, budget: usize) -> Vec<Polygon> {
    use std::collections::BTreeMap;
    let mut remaining = budget;
    let mut groups = BTreeMap::<Vec<VertexKey>, Vec<usize>>::new();
    let mut out: Vec<Polygon> = Vec::new();
    for p in ps {
        if p.vertices.is_empty() {
            return ps.to_vec();
        }
        let Some(next) = remaining.checked_sub(p.vertices.len()) else {
            return ps.to_vec();
        };
        remaining = next;
        let mut key: Vec<_> = p.vertices.iter().copied().map(vertex_key).collect();
        let start = (0..key.len()).min_by_key(|&i| key[i]).unwrap();
        key.rotate_left(start);
        let ids = groups.entry(key).or_default();
        let Some(next) = remaining.checked_sub(ids.len()) else {
            return ps.to_vec();
        };
        remaining = next;
        if ids.iter().any(|&i| {
            let a = &out[i].surface;
            let b = &p.surface;
            a.material_ref == b.material_ref
                && a.flags == b.flags
                && a.base == b.base
                && a.normal == b.normal
                && a.texture_u == b.texture_u
                && a.texture_v == b.texture_v
        }) {
            continue;
        }
        ids.push(out.len());
        out.push(p.clone());
    }
    if out.len() < ps.len()
        && super::csg::validate_closed_edges(&out, epsilon)
        && super::repair::signed_volume(&out).is_ok_and(|v| v > 0.)
    {
        out
    } else {
        ps.to_vec()
    }
}
#[cfg(test)]
#[test]
fn cross_brush_duplicate_resolution_requires_closed_positive_volume() {
    use super::polygon::Surface;
    let points: [[f64; 3]; 4] = [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [0., 0., 2.]];
    let mut ps = Vec::new();
    for (i, ids) in [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]]
        .into_iter()
        .enumerate()
    {
        let v = ids.map(|j| points[j]);
        let a: [f64; 3] = std::array::from_fn(|j| v[1][j] - v[0][j]);
        let b: [f64; 3] = std::array::from_fn(|j| v[2][j] - v[0][j]);
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let len = n[0].hypot(n[1]).hypot(n[2]);
        ps.push(Polygon {
            vertices: v.to_vec(),
            surface: Surface {
                brush_ref: 1,
                polygon_index: i as u32,
                material_ref: -1,
                flags: 0,
                base: [0.; 3],
                normal: n.map(|x| x / len),
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        });
    }
    let mut dup = ps[0].clone();
    dup.surface.brush_ref = 2;
    let mut input = ps.clone();
    input.push(dup);
    assert_eq!(closed_duplicate_resolution(&input, 1e-8, 1000), ps);
    assert_eq!(closed_duplicate_resolution(&input, 1e-8, 0), input);
    input.last_mut().unwrap().surface.material_ref = -2;
    assert_eq!(closed_duplicate_resolution(&input, 1e-8, 1000), input);
    let open = vec![ps[0].clone(), ps[0].clone()];
    assert_eq!(closed_duplicate_resolution(&open, 1e-8, 1000), open);
}

// Group reverse seam endpoints and short boundary edges into bounded components.
// Each component is tried atomically; every displacement is measured from the input.
fn grouped_residual(
    ps: &[Polygon],
    epsilon: f64,
    mut budget: usize,
    locked: &mut std::collections::BTreeSet<VertexKey>,
) -> Vec<Polygon> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut out = ps.to_vec();
    let m = residual_edges(ps);
    let bad: Vec<_> = m
        .keys()
        .filter(|&&(a, b)| !m.contains_key(&(b, a)))
        .copied()
        .collect();
    if bad.len() > 2048 {
        return out;
    }
    let mut graph = BTreeMap::<VertexKey, BTreeSet<VertexKey>>::new();
    let tolerance = 1e-5;
    let mut link = |a: VertexKey, b: VertexKey| {
        if a != b && vertex_distance(a, b) <= tolerance {
            graph.entry(a).or_default().insert(b);
            graph.entry(b).or_default().insert(a);
        }
    };
    'scan: for (i, &(a, b)) in bad.iter().enumerate() {
        link(a, b);
        for &(c, d) in &bad[i + 1..] {
            if budget == 0 {
                break 'scan;
            }
            budget -= 1;
            if vertex_distance(a, d) <= tolerance && vertex_distance(b, c) <= tolerance {
                link(a, d);
                link(b, c);
            }
        }
    }
    let mut visited = BTreeSet::new();
    let mut components = Vec::new();
    for &root in graph.keys() {
        if !visited.insert(root) {
            continue;
        }
        let mut stack = vec![root];
        let mut component = Vec::new();
        while let Some(k) = stack.pop() {
            component.push(k);
            for &n in &graph[&k] {
                if visited.insert(n) {
                    stack.push(n);
                }
            }
        }
        component.sort_unstable();
        components.push(component);
    }
    let split_budget = budget / 4;
    let allowance = (budget - split_budget) / components.len().max(1);
    let mut index = BTreeMap::<VertexKey, BTreeSet<usize>>::new();
    for (i, p) in out.iter().enumerate() {
        for &v in &p.vertices {
            index.entry(vertex_key(v)).or_default().insert(i);
        }
    }
    let mut edges = residual_edges(&out);
    let mut accepted = 0;
    for component in &components {
        if component.len() > 16 || component.iter().any(|k| locked.contains(k)) {
            continue;
        }
        let ids: BTreeSet<_> = component
            .iter()
            .filter_map(|k| index.get(k))
            .flatten()
            .copied()
            .collect();
        let mut local = allowance;
        for &target in component {
            if component
                .iter()
                .any(|&k| vertex_distance(k, target) > tolerance)
            {
                continue;
            }
            let cost = ids
                .iter()
                .map(|&i| out[i].vertices.len())
                .sum::<usize>()
                .saturating_mul(32);
            if local < cost {
                break;
            }
            local -= cost;
            let mut changes = Vec::new();
            for &i in &ids {
                let mut p = out[i].clone();
                for v in &mut p.vertices {
                    if component.binary_search(&vertex_key(*v)).is_ok() {
                        *v = target.map(f64::from_bits);
                    }
                }
                p.vertices.dedup_by(|a, b| vertex_key(*a) == vertex_key(*b));
                if p.vertices.len() > 1
                    && vertex_key(p.vertices[0]) == vertex_key(*p.vertices.last().unwrap())
                {
                    p.vertices.pop();
                }
                changes.push((i, p));
            }
            if apply_local_residual(&mut out, &mut edges, changes, epsilon) {
                locked.extend(component.iter().copied());
                accepted += 1;
                break;
            }
        }
    }
    eprintln!(
        "V13 grouped components {}, accepted {accepted}, score {}",
        components.len(),
        residual_score(&out)
    );
    if split_budget > 0 {
        if let Ok(q) = super::repair::subdivide_edges_near(&out, split_budget, epsilon) {
            out = best_residual(out, q, epsilon);
        }
    }
    eprintln!("V13 grouped residual score {}", residual_score(&out));
    out
}
type ResidualEdgeMap = std::collections::BTreeMap<(VertexKey, VertexKey), usize>;
fn apply_local_residual(
    ps: &mut [Polygon],
    edges: &mut ResidualEdgeMap,
    changes: Vec<(usize, Polygon)>,
    epsilon: f64,
) -> bool {
    use std::collections::{BTreeMap, BTreeSet};
    let mut delta = BTreeMap::<(VertexKey, VertexKey), isize>::new();
    let mut ids = BTreeSet::new();
    for (i, p) in &changes {
        if *i >= ps.len()
            || !ids.insert(*i)
            || p.surface != ps[*i].surface
            || !p.validate_boundary(epsilon, true)
        {
            return false;
        }
        for (poly, sign) in [(&ps[*i], -1isize), (p, 1isize)] {
            for j in 0..poly.vertices.len() {
                let a = vertex_key(poly.vertices[j]);
                let b = vertex_key(poly.vertices[(j + 1) % poly.vertices.len()]);
                *delta.entry((a, b)).or_default() += sign;
            }
        }
    }
    let affected: BTreeSet<_> = delta.keys().flat_map(|&(a, b)| [(a, b), (b, a)]).collect();
    let mut before = 0usize;
    let mut after = 0usize;
    let count = |e| edges.get(&e).copied().unwrap_or(0);
    let next = |e| count(e).checked_add_signed(delta.get(&e).copied().unwrap_or(0));
    for &(a, b) in &affected {
        let n = count((a, b));
        let r = count((b, a));
        let (Some(nn), Some(rr)) = (next((a, b)), next((b, a))) else {
            return false;
        };
        before += n.abs_diff(r) + n.saturating_sub(1);
        after += nn.abs_diff(rr) + nn.saturating_sub(1);
    }
    if after >= before {
        return false;
    }
    for (e, d) in delta {
        let n = edges
            .get(&e)
            .copied()
            .unwrap_or(0)
            .checked_add_signed(d)
            .unwrap();
        if n == 0 {
            edges.remove(&e);
        } else {
            edges.insert(e, n);
        }
    }
    for (i, p) in changes {
        ps[i] = p;
    }
    true
}

#[cfg(test)]
#[test]
fn v12_best_candidate_never_regresses() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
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
    };
    let a = vec![p.clone()];
    let b = vec![p.clone(), p.clone()];
    assert_eq!(best_residual(a.clone(), b.clone(), 1e-8), a);
    assert_eq!(best_residual(b, a.clone(), 1e-8), a);
    let mut invalid = p.clone();
    invalid.vertices[1] = invalid.vertices[0];
    assert_eq!(best_residual(a.clone(), vec![invalid], 1e-8), a);
}

#[cfg(test)]
#[test]
fn v13_local_delta_matches_full_score_and_rolls_back() {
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
        vertices: vec![[2., 0., 0.], [1e-6, 0., 0.], [2., -2., 0.]],
        surface,
    };
    let mut ps = vec![a, b];
    let mut edges = residual_edges(&ps);
    let before = residual_score(&ps);
    let mut q = ps[1].clone();
    q.vertices[1] = [0., 0., 0.];
    assert!(apply_local_residual(
        &mut ps,
        &mut edges,
        vec![(1, q.clone())],
        1e-8
    ));
    assert_eq!(edges, residual_edges(&ps));
    assert!(residual_score(&ps) < before);
    let saved = ps.clone();
    q.vertices[1] = q.vertices[0];
    assert!(!apply_local_residual(
        &mut ps,
        &mut edges,
        vec![(1, q)],
        1e-8
    ));
    assert_eq!(ps, saved);
    assert_eq!(edges, residual_edges(&ps));
}

// Split residual edges at existing collinear endpoints. All incident changes
// are committed together only when the exact directed-edge score improves.
fn local_overlap_pass(ps: &[Polygon], epsilon: f64, mut budget: usize) -> Vec<Polygon> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut out = ps.to_vec();
    let mut edges = residual_edges(ps);
    let bad: BTreeSet<_> = edges
        .iter()
        .filter(|&(&(a, b), &n)| n != 1 || edges.get(&(b, a)).copied() != Some(1))
        .map(|(&e, _)| e)
        .collect();
    let points: BTreeSet<_> = bad.iter().flat_map(|&(a, b)| [a, b]).collect();
    if points.len() > 2048 {
        return out;
    }
    let mut changes = Vec::new();
    let mut owners = BTreeMap::<(VertexKey, VertexKey), BTreeSet<i32>>::new();
    for (i, p) in ps.iter().enumerate() {
        let mut q = p.clone();
        q.vertices.clear();
        for j in 0..p.vertices.len() {
            let a = p.vertices[j];
            let b = p.vertices[(j + 1) % p.vertices.len()];
            let key = (vertex_key(a), vertex_key(b));
            q.vertices.push(a);
            if !bad.contains(&key) {
                continue;
            }
            owners.entry(key).or_default().insert(p.surface.brush_ref);
            let d: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let len2 = d.iter().map(|x| x * x).sum::<f64>();
            if len2 <= epsilon * epsilon {
                continue;
            }
            let mut inserts = Vec::new();
            for &k in &points {
                if budget == 0 {
                    break;
                }
                budget -= 1;
                let v = k.map(f64::from_bits);
                let t = (0..3).map(|k| (v[k] - a[k]) * d[k]).sum::<f64>() / len2;
                if t <= 0. || t >= 1. {
                    continue;
                }
                let gap = (0..3)
                    .map(|k| (v[k] - a[k] - t * d[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                if gap <= epsilon
                    && vertex_distance(key.0, k) > epsilon
                    && vertex_distance(key.1, k) > epsilon
                {
                    inserts.push((t, k));
                }
            }
            inserts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (_, k) in inserts {
                if vertex_distance(vertex_key(*q.vertices.last().unwrap()), k) > epsilon {
                    q.vertices.push(k.map(f64::from_bits));
                }
            }
        }
        if q.vertices != p.vertices && q.validate_boundary(epsilon, true) {
            changes.push((i, q));
        }
    }
    let conflicts = owners.values().filter(|v| v.len() > 1).count();
    let proposed = changes.len();
    let accepted = apply_local_residual(&mut out, &mut edges, changes, epsilon);
    eprintln!(
        "V13 local overlap: proposed {proposed}, accepted {accepted}, cross-brush directions {conflicts}, score {}",
        residual_score(&out)
    );
    out
}
#[cfg(test)]
#[test]
fn v13_partial_overlap_splits_without_surface_changes() {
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
        vertices: vec![[1., 0., 0.], [0., 0., 0.], [0., -1., 0.]],
        surface,
    };
    let ps = vec![a, b];
    let q = local_overlap_pass(&ps, 1e-8, 10000);
    assert!(residual_score(&q) < residual_score(&ps));
    assert_eq!(q[0].vertices.len(), 4);
    assert_eq!(q[0].surface, ps[0].surface);
    assert_eq!(local_overlap_pass(&ps, 1e-8, 0), ps);
}

// Only collapse narrow loops onto existing vertices; never invent a cap.
fn narrow_residual_loops(ps: &[Polygon], epsilon: f64, mut budget: usize) -> Vec<Polygon> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut out = ps.to_vec();
    let mut edges = residual_edges(ps);
    let mut next = BTreeMap::<VertexKey, Vec<VertexKey>>::new();
    let mut incoming = BTreeMap::<VertexKey, usize>::new();
    for (&(a, b), &n) in &edges {
        if n == 1 && !edges.contains_key(&(b, a)) {
            next.entry(a).or_default().push(b);
            *incoming.entry(b).or_default() += 1;
        }
    }
    let mut index = BTreeMap::<VertexKey, BTreeSet<usize>>::new();
    for (i, p) in ps.iter().enumerate() {
        for &v in &p.vertices {
            index.entry(vertex_key(v)).or_default().insert(i);
        }
    }
    let mut seen = BTreeSet::new();
    let mut accepted = 0;
    let mut loops = 0;
    for &root in next.keys() {
        if seen.contains(&root) {
            continue;
        }
        let mut ring = Vec::new();
        let mut k = root;
        loop {
            if !seen.insert(k) {
                break;
            }
            ring.push(k);
            if ring.len() > 32 || incoming.get(&k) != Some(&1) {
                break;
            }
            let Some(ns) = next.get(&k) else {
                break;
            };
            if ns.len() != 1 {
                break;
            }
            k = ns[0];
        }
        if k != root || ring.len() < 3 || ring.len() > 32 {
            continue;
        }
        loops += 1;
        // Conservative diameter bound: only numerical pinholes, not long cracks.
        if ring
            .iter()
            .any(|&a| ring.iter().any(|&b| vertex_distance(a, b) > 1e-5))
        {
            continue;
        }
        let keys: BTreeSet<_> = ring.iter().copied().collect();
        let ids: BTreeSet<_> = ring
            .iter()
            .filter_map(|k| index.get(k))
            .flatten()
            .copied()
            .collect();
        for &target in &ring {
            let cost = ids
                .iter()
                .map(|&i| out[i].vertices.len())
                .sum::<usize>()
                .saturating_mul(32);
            if cost > budget {
                break;
            }
            budget -= cost;
            let mut changes = Vec::new();
            for &i in &ids {
                let mut p = out[i].clone();
                for v in &mut p.vertices {
                    if keys.contains(&vertex_key(*v)) {
                        *v = target.map(f64::from_bits);
                    }
                }
                p.vertices.dedup_by(|a, b| vertex_key(*a) == vertex_key(*b));
                if p.vertices.len() > 1
                    && vertex_key(p.vertices[0]) == vertex_key(*p.vertices.last().unwrap())
                {
                    p.vertices.pop();
                }
                changes.push((i, p));
            }
            if apply_local_residual(&mut out, &mut edges, changes, epsilon) {
                accepted += 1;
                break;
            }
        }
    }
    eprintln!(
        "V13 narrow loops: inspected {loops}, accepted {accepted}, score {}",
        residual_score(&out)
    );
    out
}
#[cfg(test)]
#[test]
fn v13_narrow_loop_does_not_fill_real_hole() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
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
    };
    let ps = vec![p];
    assert_eq!(narrow_residual_loops(&ps, 1e-8, 10000), ps);
}

fn v14_metrics(ps: &[Polygon]) -> (usize, usize) {
    let m = residual_edges(ps);
    (
        m.values().map(|&n| n.saturating_sub(1)).sum(),
        m.iter()
            .map(|(&(a, b), &n)| n.abs_diff(m.get(&(b, a)).copied().unwrap_or(0)))
            .sum(),
    )
}
fn v14_accept(old: &[Polygon], new: &[Polygon], epsilon: f64) -> bool {
    let a = v14_metrics(old);
    let b = v14_metrics(new);
    new.len() == old.len()
        && b.0 <= a.0
        && b.1 <= a.1
        && b != a
        && old.iter().zip(new).all(|(p, q)| {
            p.surface == q.surface
                && q.validate_boundary(epsilon, true)
                && q.vertices.iter().all(|v| {
                    let n = p.surface.normal;
                    let o = p.vertices[0];
                    (0..3).map(|k| (v[k] - o[k]) * n[k]).sum::<f64>().abs() <= epsilon
                })
        })
}
fn v14_refine(ps: &[Polygon], epsilon: f64, budget: usize) -> Vec<Polygon> {
    let mut out = ps.to_vec();
    for iteration in 0..3 {
        let before = v14_metrics(&out);
        let mut locked = std::collections::BTreeSet::new();
        let q = grouped_residual(&out, epsilon, budget / 12, &mut locked);
        if v14_accept(&out, &q, epsilon) {
            out = q;
        }
        let q = v14_atomic_seams(&out, epsilon, budget / 12);
        if v14_accept(&out, &q, epsilon) {
            out = q;
        }
        let q = v14_chain_seams(&out, epsilon, budget / 12);
        if v14_accept(&out, &q, epsilon) {
            out = q;
        }
        let q = v14_conflicts(&out, epsilon, budget / 12);
        if v14_accept(&out, &q, epsilon) {
            out = q;
        }
        let q = v14_overlap(&out, epsilon, budget / 12);
        if v14_accept(&out, &q, epsilon) {
            out = q;
        }
        eprintln!(
            "V14 iteration {iteration}: {:?} -> {:?}",
            before,
            v14_metrics(&out)
        );
        if before == v14_metrics(&out) {
            break;
        }
    }
    out
}
// Match opposite boundary segments, including a shared endpoint. Try both
// directions atomically, retaining original surface planes and attributes.
fn v14_atomic_seams(ps: &[Polygon], epsilon: f64, mut budget: usize) -> Vec<Polygon> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut out = ps.to_vec();
    let mut edges = residual_edges(ps);
    let bad: Vec<_> = edges
        .iter()
        .filter(|&(&(a, b), &n)| n == 1 && !edges.contains_key(&(b, a)))
        .map(|(&e, _)| e)
        .collect();
    if bad.len() > 2048 {
        return out;
    }
    let mut index = BTreeMap::<VertexKey, BTreeSet<usize>>::new();
    for (i, p) in ps.iter().enumerate() {
        for &v in &p.vertices {
            index.entry(vertex_key(v)).or_default().insert(i);
        }
    }
    let mut locked = BTreeSet::new();
    let mut accepted = 0;
    'scan: for (i, &(a, b)) in bad.iter().enumerate() {
        for &(c, d) in &bad[i + 1..] {
            if budget == 0 {
                break 'scan;
            }
            budget -= 1;
            if [a, b, c, d].iter().any(|k| locked.contains(k)) {
                continue;
            }
            let gap = vertex_distance(a, d).max(vertex_distance(b, c));
            if gap == 0.
                || gap > 1e-5
                || vertex_distance(a, b) <= 2. * gap
                || vertex_distance(c, d) <= 2. * gap
            {
                continue;
            }
            for mapping in [[(a, d), (b, c)], [(d, a), (c, b)]] {
                let ids: BTreeSet<_> = mapping
                    .iter()
                    .filter_map(|(k, _)| index.get(k))
                    .flatten()
                    .copied()
                    .collect();
                let cost = ids
                    .iter()
                    .map(|&i| out[i].vertices.len())
                    .sum::<usize>()
                    .saturating_mul(32);
                if cost > budget {
                    break 'scan;
                }
                budget -= cost;
                let mut changes = Vec::new();
                for &i in &ids {
                    let mut p = out[i].clone();
                    for v in &mut p.vertices {
                        if let Some(&(_, to)) =
                            mapping.iter().find(|&&(from, _)| from == vertex_key(*v))
                        {
                            *v = to.map(f64::from_bits);
                        }
                    }
                    p.vertices.dedup_by(|a, b| vertex_key(*a) == vertex_key(*b));
                    if p.vertices.len() > 1
                        && vertex_key(p.vertices[0]) == vertex_key(*p.vertices.last().unwrap())
                    {
                        p.vertices.pop();
                    }
                    changes.push((i, p));
                }
                let mut candidate = out.clone();
                let mut candidate_edges = edges.clone();
                if apply_local_residual(&mut candidate, &mut candidate_edges, changes, epsilon)
                    && v14_accept(&out, &candidate, epsilon)
                {
                    out = candidate;
                    edges = candidate_edges;
                    locked.extend([a, b, c, d]);
                    accepted += 1;
                    break;
                }
            }
        }
    }
    eprintln!(
        "V14 atomic seams accepted {accepted}, metrics {:?}",
        v14_metrics(&out)
    );
    out
}
#[cfg(test)]
#[test]
fn v14_rejects_duplicate_growth_and_plane_shift() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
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
    };
    let mut q = p.clone();
    for v in &mut q.vertices {
        v[2] = 1e-6;
    }
    assert!(!v14_accept(&[p.clone()], &[q], 1e-8));
    assert!(!v14_accept(&[p.clone()], &[p.clone(), p], 1e-8));
}

// Near-collinear subdivision uses existing endpoints only, and the original
// face plane is checked by the caller before accepting the entire candidate.
fn v14_overlap(ps: &[Polygon], epsilon: f64, mut budget: usize) -> Vec<Polygon> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut out = ps.to_vec();
    let mut edges = residual_edges(ps);
    let bad: Vec<_> = edges
        .iter()
        .filter(|&(&(a, b), &n)| n != 1 || edges.get(&(b, a)).copied() != Some(1))
        .map(|(&e, _)| e)
        .collect();
    if bad.len() > 2048 {
        return out;
    }
    let mut owners = BTreeMap::<(VertexKey, VertexKey), Vec<usize>>::new();
    for (i, p) in ps.iter().enumerate() {
        for j in 0..p.vertices.len() {
            owners
                .entry((
                    vertex_key(p.vertices[j]),
                    vertex_key(p.vertices[(j + 1) % p.vertices.len()]),
                ))
                .or_default()
                .push(i);
        }
    }
    let mut accepted = 0;
    let mut balanced = 0;
    let mut same_face = 0;
    for &(a, b) in &bad {
        let n = edges.get(&(a, b)).copied().unwrap_or(0);
        let r = edges.get(&(b, a)).copied().unwrap_or(0);
        if n > 1 && n == r {
            balanced += 1;
        }
        if let Some(ids) = owners.get(&(a, b)) {
            let unique: BTreeSet<_> = ids
                .iter()
                .map(|&i| (ps[i].surface.brush_ref, ps[i].surface.polygon_index))
                .collect();
            if unique.len() < ids.len() {
                same_face += 1;
            }
        }
    }
    for &(a, b) in &bad {
        if budget == 0 {
            break;
        }
        if edges.get(&(a, b)).copied() != Some(1) || edges.contains_key(&(b, a)) {
            continue;
        }
        let Some(ids) = owners.get(&(a, b)) else {
            continue;
        };
        if ids.len() != 1 {
            continue;
        }
        let i = ids[0];
        let p = &out[i];
        let x = a.map(f64::from_bits);
        let y = b.map(f64::from_bits);
        let d: [f64; 3] = std::array::from_fn(|k| y[k] - x[k]);
        let len2 = d.iter().map(|v| v * v).sum::<f64>();
        if len2 <= epsilon * epsilon {
            continue;
        }
        let mut points = BTreeSet::new();
        for &(c, e) in &bad {
            if budget == 0 {
                break;
            }
            budget -= 1;
            let u = c.map(f64::from_bits);
            let v = e.map(f64::from_bits);
            if (0..3).map(|k| (v[k] - u[k]) * d[k]).sum::<f64>() >= 0. {
                continue;
            }
            for k in [c, e] {
                let z = k.map(f64::from_bits);
                let t = (0..3).map(|j| (z[j] - x[j]) * d[j]).sum::<f64>() / len2;
                if t <= 0. || t >= 1. {
                    continue;
                }
                let gap = (0..3)
                    .map(|j| (z[j] - x[j] - t * d[j]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                let plane = (0..3)
                    .map(|j| (z[j] - p.vertices[0][j]) * p.surface.normal[j])
                    .sum::<f64>()
                    .abs();
                if gap <= 1e-5
                    && plane <= epsilon
                    && vertex_distance(a, k) > epsilon
                    && vertex_distance(b, k) > epsilon
                {
                    points.insert(k);
                }
            }
        }
        let mut points: Vec<_> = points.into_iter().collect();
        points.sort_by(|a, b| {
            let t = |k: &VertexKey| {
                (0..3)
                    .map(|j| (f64::from_bits(k[j]) - x[j]) * d[j])
                    .sum::<f64>()
            };
            t(a).total_cmp(&t(b)).then(a.cmp(b))
        });
        if points.is_empty() {
            continue;
        }
        let mut q = p.clone();
        q.vertices.clear();
        for j in 0..p.vertices.len() {
            q.vertices.push(p.vertices[j]);
            if vertex_key(p.vertices[j]) == a
                && vertex_key(p.vertices[(j + 1) % p.vertices.len()]) == b
            {
                for &k in &points {
                    if vertex_distance(vertex_key(*q.vertices.last().unwrap()), k) > epsilon {
                        q.vertices.push(k.map(f64::from_bits));
                    }
                }
            }
        }
        let mut trial = out.clone();
        let mut trial_edges = edges.clone();
        if apply_local_residual(&mut trial, &mut trial_edges, vec![(i, q)], epsilon)
            && v14_accept(&out, &trial, epsilon)
        {
            out = trial;
            edges = trial_edges;
            accepted += 1;
        }
    }
    eprintln!(
        "V14 overlap accepted {accepted}, balanced repeated directions {balanced}, same-face conflicts {same_face}"
    );
    out
}

// Remove a redundant collinear subdivision only if the complete edge
// transaction improves both topology metrics. No faces are deleted.
fn v14_conflicts(ps: &[Polygon], epsilon: f64, mut budget: usize) -> Vec<Polygon> {
    let mut out = ps.to_vec();
    let mut edges = residual_edges(ps);
    let mut accepted = 0;
    for i in 0..out.len() {
        let mut j = 0;
        while j < out[i].vertices.len() && out[i].vertices.len() > 3 {
            if budget == 0 {
                return out;
            }
            budget -= 1;
            let p = &out[i];
            let n = p.vertices.len();
            let a = p.vertices[(j + n - 1) % n];
            let b = p.vertices[j];
            let c = p.vertices[(j + 1) % n];
            let ab = (vertex_key(a), vertex_key(b));
            let bc = (vertex_key(b), vertex_key(c));
            if ![ab, bc].iter().any(|&(u, v)| {
                edges.get(&(u, v)).copied().unwrap_or(0) > 1
                    || edges.get(&(v, u)).copied() != Some(1)
            }) {
                j += 1;
                continue;
            }
            let d: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
            let l = d.iter().map(|x| x * x).sum::<f64>();
            if l <= epsilon * epsilon {
                j += 1;
                continue;
            }
            let t = (0..3).map(|k| (b[k] - a[k]) * d[k]).sum::<f64>() / l;
            let gap = (0..3)
                .map(|k| (b[k] - a[k] - t * d[k]).powi(2))
                .sum::<f64>()
                .sqrt();
            if t <= 0. || t >= 1. || gap > epsilon {
                j += 1;
                continue;
            }
            let cost = out.iter().map(|p| p.vertices.len()).sum::<usize>();
            if cost > budget {
                return out;
            }
            budget -= cost;
            let mut q = p.clone();
            q.vertices.remove(j);
            let mut trial = out.clone();
            let mut te = edges.clone();
            if apply_local_residual(&mut trial, &mut te, vec![(i, q)], epsilon)
                && v14_accept(&out, &trial, epsilon)
            {
                out = trial;
                edges = te;
                accepted += 1;
            } else {
                j += 1;
            }
        }
    }
    eprintln!("V14 redundant boundary subdivisions removed {accepted}");
    out
}

// Try an entire connected set of near-reversed seam endpoints together.
fn v14_chain_seams(ps: &[Polygon], epsilon: f64, mut budget: usize) -> Vec<Polygon> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut out = ps.to_vec();
    let mut edges = residual_edges(ps);
    let bad: Vec<_> = edges
        .iter()
        .filter(|&(&(a, b), &n)| n == 1 && !edges.contains_key(&(b, a)))
        .map(|(&e, _)| e)
        .collect();
    if bad.len() > 2048 {
        return out;
    }
    let mut graph = BTreeMap::<VertexKey, BTreeSet<VertexKey>>::new();
    'scan: for (i, &(a, b)) in bad.iter().enumerate() {
        for &(c, d) in &bad[i + 1..] {
            if budget == 0 {
                break 'scan;
            }
            budget -= 1;
            if vertex_distance(a, d) > 1e-5 || vertex_distance(b, c) > 1e-5 {
                continue;
            }
            for (u, v) in [(a, d), (b, c)] {
                if u != v {
                    graph.entry(u).or_default().insert(v);
                    graph.entry(v).or_default().insert(u);
                }
            }
        }
    }
    let mut mapping = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for &root in graph.keys() {
        if !seen.insert(root) {
            continue;
        }
        let mut stack = vec![root];
        let mut group = Vec::new();
        while let Some(k) = stack.pop() {
            group.push(k);
            for &v in &graph[&k] {
                if seen.insert(v) {
                    stack.push(v);
                }
            }
        }
        if group.len() > 16 {
            continue;
        }
        if let Some(&target) = group
            .iter()
            .find(|&&k| group.iter().all(|&v| vertex_distance(k, v) <= 1e-5))
        {
            for k in group {
                if k != target {
                    mapping.insert(k, target);
                }
            }
        }
    }
    if mapping.is_empty() {
        return out;
    }
    let mut changes = Vec::new();
    for (i, p) in ps.iter().enumerate() {
        if !p
            .vertices
            .iter()
            .any(|&v| mapping.contains_key(&vertex_key(v)))
        {
            continue;
        }
        let cost = p.vertices.len().saturating_mul(32);
        if cost > budget {
            return out;
        }
        budget -= cost;
        let mut q = p.clone();
        for v in &mut q.vertices {
            if let Some(k) = mapping.get(&vertex_key(*v)) {
                *v = k.map(f64::from_bits);
            }
        }
        q.vertices.dedup_by(|a, b| vertex_key(*a) == vertex_key(*b));
        if q.vertices.len() > 1
            && vertex_key(q.vertices[0]) == vertex_key(*q.vertices.last().unwrap())
        {
            q.vertices.pop();
        }
        changes.push((i, q));
    }
    let accepted = apply_local_residual(&mut out, &mut edges, changes, epsilon)
        && v14_accept(ps, &out, epsilon);
    eprintln!(
        "V14 chain seam mappings {}, accepted {accepted}",
        mapping.len()
    );
    if accepted { out } else { ps.to_vec() }
}

#[cfg(test)]
#[test]
fn v14_atomic_seam_preserves_planes_and_provenance() {
    use super::polygon::Surface;
    let surface = Surface {
        brush_ref: 1,
        polygon_index: 0,
        material_ref: -1,
        flags: 8,
        base: [0.; 3],
        normal: [0., 0., 1.],
        texture_u: [1., 0., 0.],
        texture_v: [0., 1., 0.],
    };
    let a = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        surface: surface.clone(),
    };
    let mut b = Polygon {
        vertices: vec![[2. + 4e-7, 0., 0.], [3e-7, 0., 0.], [2., -2., 0.]],
        surface,
    };
    b.surface.brush_ref = 2;
    b.surface.material_ref = -2;
    let ps = vec![a, b];
    let q = v14_atomic_seams(&ps, 1e-8, 10000);
    assert!(v14_accept(&ps, &q, 1e-8));
    assert_eq!(q, v14_atomic_seams(&ps, 1e-8, 10000));
    assert_eq!(ps, v14_atomic_seams(&ps, 1e-8, 0));
    assert!(!super::csg::validate_closed_edges(&q, 1e-8));
    let q = v14_chain_seams(&ps, 1e-8, 10000);
    assert!(v14_accept(&ps, &q, 1e-8));
    assert_eq!(ps, v14_chain_seams(&ps, 1e-8, 0));
}
#[cfg(test)]
#[test]
fn v14_balanced_nonmanifold_is_not_closed() {
    use super::polygon::Surface;
    let p = Polygon {
        vertices: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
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
    };
    let mut q = p.clone();
    q.vertices.reverse();
    q.surface.normal = [0., 0., -1.];
    let ps = vec![p.clone(), q.clone(), p, q];
    assert_eq!(v14_metrics(&ps), (6, 0));
    assert!(!super::csg::validate_closed_edges(&ps, 1e-8));
    assert_eq!(v14_refine(&ps, 1e-8, 10000), ps);
}

// Explicit offline visual preview only. Never return these buffers as accepted
// mixed meshes, and never write the normal completion marker.
#[cfg(not(target_arch = "wasm32"))]
fn write_visual_preview(
    dir: &std::path::Path,
    solid: &[Polygon],
    surface: &[Polygon],
    epsilon: f64,
) -> Result<(), &'static str> {
    use std::{fs, io::Write};
    let mut meshes = render_buffers(solid, epsilon)?;
    let mut removed = 0usize;
    let mut kept = 0usize;
    for b in meshes.values_mut() {
        let mut indices = Vec::with_capacity(b.indices.len());
        for tri in b.indices.chunks_exact(3) {
            let [a, c, d] =
                [tri[0], tri[1], tri[2]].map(|i| b.positions[i as usize].map(f64::from));
            let u = std::array::from_fn::<_, 3, _>(|k| c[k] - a[k]);
            let v = std::array::from_fn::<_, 3, _>(|k| d[k] - a[k]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            if n.iter().all(|x| x.is_finite()) && n.iter().any(|&x| x != 0.) {
                indices.extend_from_slice(tri);
                kept += 1;
            } else {
                removed += 1;
            }
        }
        b.indices = indices;
    }
    meshes.retain(|_, b| !b.indices.is_empty());
    let a = super::mesh_wire::encode(&meshes)?;
    let b = super::mesh_wire::encode(&render_buffers(surface, epsilon)?)?;
    fs::create_dir(dir).map_err(|_| "preview directory must be new")?;
    for (name, bytes) in [("visual-solids.bsm1", a), ("visual-surfaces.bsm1", b)] {
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(dir.join(name))
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|_| "preview write failed")?;
    }
    // Preserve source identity and flags before material batching loses them.
    let mut audit = String::from("brush_ref,polygon_index,material_ref,flags_hex,vertices\n");
    let mut counts = std::collections::BTreeMap::new();
    for p in surface {
        use std::fmt::Write as _;
        writeln!(
            &mut audit,
            "{},{},{},{:08x},{}",
            p.surface.brush_ref,
            p.surface.polygon_index,
            p.surface.material_ref,
            p.surface.flags,
            p.vertices.len()
        )
        .map_err(|_| "surface audit formatting")?;
        *counts.entry(p.surface.flags).or_insert(0usize) += 1;
    }
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join("surface-flags.csv"))
        .and_then(|mut f| f.write_all(audit.as_bytes()))
        .map_err(|_| "surface audit write failed")?;
    // Export open surface triangles independently of material batching, retaining provenance.
    let mut triangles =
        String::from("brush_ref,polygon_index,material_ref,flags_hex,ax,ay,az,bx,by,bz,cx,cy,cz\n");
    for p in surface {
        use std::fmt::Write as _;
        let (positions, indices) =
            super::triangulation::boundary_fan(p, epsilon).ok_or("invalid surface triangle fan")?;
        for ids in indices {
            let [a, b, c] = ids.map(|id| positions[id as usize]);
            writeln!(
                &mut triangles,
                "{},{},{},{:08x},{},{},{},{},{},{},{},{},{}",
                p.surface.brush_ref,
                p.surface.polygon_index,
                p.surface.material_ref,
                p.surface.flags,
                a[0],
                a[1],
                a[2],
                b[0],
                b[1],
                b[2],
                c[0],
                c[1],
                c[2]
            )
            .map_err(|_| "surface triangle formatting")?;
        }
    }
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join("surface-triangles.csv"))
        .and_then(|mut f| f.write_all(triangles.as_bytes()))
        .map_err(|_| "surface triangle export failed")?;
    eprintln!(
        "V142 surface flag histogram (derived polygons): {counts:?}; collision policy unassigned"
    );
    let report = format!(
        "VISUAL ONLY - NOT FOR COLLISION OR PRODUCTION\nretained triangles: {kept}\nremoved degenerate triangles: {removed}\nOpen seams and orientation errors may remain.\n"
    );
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join("VISUAL_ONLY.txt"))
        .and_then(|mut f| f.write_all(report.as_bytes()))
        .map_err(|_| "preview report failed")?;
    eprintln!("V125 visual preview: kept {kept}, removed {removed}; strict gate unchanged");
    Ok(())
}
