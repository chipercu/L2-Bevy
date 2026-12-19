//! Diagnostic topology: pair directed half-edges without moving geometry.
use super::{Polygon, VertexKey, vertex_key};
use std::collections::{BTreeMap, BTreeSet};
type Edge = (VertexKey, VertexKey);
type Half = (usize, usize);
pub(super) struct ContactTopology {
    pub contacts: usize,
    pub positions: Vec<[f64; 3]>,
    pub faces: Vec<Vec<usize>>,
}
pub(super) fn audit(ps: &[Polygon], epsilon: f64, budget: usize) -> Result<usize, &'static str> {
    Ok(build(ps, epsilon, budget)?.contacts)
}
pub(super) fn build(
    ps: &[Polygon],
    epsilon: f64,
    budget: usize,
) -> Result<ContactTopology, &'static str> {
    build_with_occupancy(ps, epsilon, budget, None)
}
pub(super) fn build_with_occupancy(
    ps: &[Polygon],
    epsilon: f64,
    budget: usize,
    occupancy: Option<&super::super::brush::Occupancy>,
) -> Result<ContactTopology, &'static str> {
    let mut query_budget = budget / 2;
    let mut edges = BTreeMap::<Edge, Vec<Half>>::new();
    let mut count = 0usize;
    for (i, p) in ps.iter().enumerate() {
        count = count
            .checked_add(p.vertices.len())
            .ok_or("contact budget")?;
        if count > budget / 16 {
            return Err("contact budget");
        }
        if !p.validate_boundary(epsilon, true) {
            return Err("invalid contact polygon");
        }
        for j in 0..p.vertices.len() {
            let a = vertex_key(p.vertices[j]);
            let b = vertex_key(p.vertices[(j + 1) % p.vertices.len()]);
            if a == b {
                return Err("collapsed contact edge");
            }
            edges.entry((a, b)).or_default().push((i, j));
        }
    }
    let mut twins = BTreeMap::<Half, Half>::new();
    let mut contacts = 0;
    for (&(a, b), f) in &edges {
        let r = edges.get(&(b, a)).ok_or("open contact edge")?;
        if f.len() != r.len() {
            return Err("unbalanced contact edge");
        }
        if a > b {
            continue;
        }
        if f.len() > 2 {
            return Err("unsupported contact multiplicity");
        }
        if f.len() == 2 {
            contacts += 1;
        }
        let mut geometric_pairs = BTreeMap::<Half, Half>::new();
        if f.len() == 2 {
            // Inspect the oriented incident rays in a cross-section perpendicular to
            // the edge. Alternation is necessary for a regular solid/void boundary.
            let start = a.map(f64::from_bits);
            let end = b.map(f64::from_bits);
            let axis = std::array::from_fn::<_, 3, _>(|k| end[k] - start[k]);
            let len = axis[0].hypot(axis[1]).hypot(axis[2]);
            let u = axis.map(|x| x / len);
            let seed = if u[0].abs() < 0.8 {
                [1., 0., 0.]
            } else {
                [0., 1., 0.]
            };
            let cross = |a: [f64; 3], b: [f64; 3]| {
                [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ]
            };
            let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
            let v = cross(u, seed);
            let vlen = dot(v, v).sqrt();
            let v = v.map(|x| x / vlen);
            let w = cross(u, v);
            let mut rays = Vec::new();
            for (&h, forward) in f
                .iter()
                .map(|h| (h, true))
                .chain(r.iter().map(|h| (h, false)))
            {
                let p = &ps[h.0];
                let mut best = [0.; 3];
                let mut magnitude = 0.;
                for &point in &p.vertices {
                    let d = std::array::from_fn::<_, 3, _>(|k| point[k] - start[k]);
                    let x = dot(d, v);
                    let y = dot(d, w);
                    if x.hypot(y) > magnitude {
                        magnitude = x.hypot(y);
                        best = [x, y, 0.];
                    }
                }
                if magnitude <= epsilon || !magnitude.is_finite() {
                    return Err("ambiguous contact ray");
                }
                rays.push((
                    best[1].atan2(best[0]),
                    forward,
                    p.surface.brush_ref,
                    h,
                    magnitude,
                ));
            }
            rays.sort_by(|a, b| a.0.total_cmp(&b.0));
            let alternating = (0..4).all(|j| rays[j].1 != rays[(j + 1) % 4].1);
            let min_angle = (0..4)
                .map(|j| (rays[(j + 1) % 4].0 - rays[j].0).rem_euclid(std::f64::consts::TAU))
                .fold(f64::INFINITY, f64::min);
            if let Some(occupancy) = occupancy {
                if !alternating || min_angle <= 0. {
                    return Err("ambiguous contact sectors");
                }
                let mid = std::array::from_fn::<_, 3, _>(|k| start[k] + axis[k] * 0.5);
                let radius = len.min(rays.iter().map(|r| r.4).fold(f64::INFINITY, f64::min)) * 0.01;
                let mut states = [false; 4];
                for j in 0..4 {
                    let angle = rays[j].0
                        + (rays[(j + 1) % 4].0 - rays[j].0).rem_euclid(std::f64::consts::TAU) * 0.5;
                    let mut state = None;
                    for scale in [1., 0.25, 0.0625] {
                        let p = std::array::from_fn(|k| {
                            mid[k] + radius * scale * (v[k] * angle.cos() + w[k] * angle.sin())
                        });
                        let clearance = radius
                            * scale
                            * ((rays[(j + 1) % 4].0 - rays[j].0).rem_euclid(std::f64::consts::TAU)
                                * 0.5)
                                .sin()
                                .abs();
                        let tolerance = epsilon.min(clearance * 0.125);
                        let q = occupancy.query(p, tolerance, &mut query_budget)?;
                        eprintln!(
                            "V121 contact probe: edge {start:?} .. {end:?}, sector {j}, radius {:e}, clearance {clearance:e}, tolerance {tolerance:e}, state {q:?}",
                            radius * scale
                        );
                        if let Some(q) = q {
                            if state.is_some_and(|prior| prior != q) {
                                return Err("unstable contact occupancy");
                            }
                            state = Some(q);
                        }
                    }
                    states[j] = state.ok_or("ambiguous contact occupancy")?;
                }
                if !(0..4).all(|j| states[j] != states[(j + 1) % 4]) {
                    return Err("nonalternating contact occupancy");
                }
                for j in 0..4 {
                    if states[j] {
                        let a = rays[j].3;
                        let b = rays[(j + 1) % 4].3;
                        geometric_pairs.insert(a, b);
                        geometric_pairs.insert(b, a);
                    }
                }
                eprintln!(
                    "Source contact occupancy: sectors {states:?}, solid-sector pairs {geometric_pairs:?}"
                );
            }
            eprintln!(
                "V107–108 contact sectors: alternating {alternating}, min angle {min_angle:e}, rays {rays:?}; occupancy unverified"
            );
        }
        let mut used = BTreeSet::new();
        for &h in f {
            let candidates: Vec<_> = r
                .iter()
                .copied()
                .filter(|&k| {
                    h.0 != k.0
                        && (f.len() == 1
                            || if occupancy.is_some() {
                                geometric_pairs.get(&h) == Some(&k)
                            } else {
                                ps[h.0].surface.brush_ref == ps[k.0].surface.brush_ref
                            })
                })
                .collect();
            if candidates.len() != 1 {
                return Err("ambiguous contact pairing");
            }
            let k = candidates[0];
            if !used.insert(k) {
                return Err("duplicate contact pairing");
            }
            twins.insert(h, k);
            twins.insert(k, h);
            if f.len() == 2 {
                eprintln!(
                    "V32 contact {:?} -> {:?}: source faces ({}, {}) / ({}, {})",
                    a.map(f64::from_bits),
                    b.map(f64::from_bits),
                    ps[h.0].surface.brush_ref,
                    ps[h.0].surface.polygon_index,
                    ps[k.0].surface.brush_ref,
                    ps[k.0].surface.polygon_index
                );
            }
        }
    }
    // The successor around a corner crosses its outgoing edge, then advances
    // to the corresponding corner of the opposite face. Every orbit is a sheet vertex.
    let mut visited = BTreeSet::new();
    let mut corner_ids = BTreeMap::<Half, usize>::new();
    let mut next_id = 0usize;
    let mut two_corner_fans = 0usize;
    let mut fans = BTreeMap::<VertexKey, usize>::new();
    for &root in twins.keys() {
        if visited.contains(&root) {
            continue;
        }
        let key = vertex_key(ps[root.0].vertices[root.1]);
        let mut h = root;
        let mut size = 0;
        loop {
            if !visited.insert(h) {
                if h != root {
                    return Err("invalid corner orbit");
                }
                break;
            }
            if vertex_key(ps[h.0].vertices[h.1]) != key {
                return Err("corner coordinate mismatch");
            }
            corner_ids.insert(h, next_id);
            size += 1;
            let k = *twins.get(&h).ok_or("missing twin")?;
            h = (k.0, (k.1 + 1) % ps[k.0].vertices.len());
        }
        if size < 2 {
            return Err("degenerate corner orbit");
        }
        if size == 2 {
            let p = &ps[root.0];
            let n = p.vertices.len();
            let v = p.vertices[root.1];
            let a: [f64; 3] = std::array::from_fn(|i| p.vertices[(root.1 + n - 1) % n][i] - v[i]);
            let b: [f64; 3] = std::array::from_fn(|i| p.vertices[(root.1 + 1) % n][i] - v[i]);
            let la = a[0].hypot(a[1]).hypot(a[2]);
            let lb = b[0].hypot(b[1]).hypot(b[2]);
            let cross = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let gap = cross[0].hypot(cross[1]).hypot(cross[2]) / la.max(lb);
            let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
            if !gap.is_finite() || gap > epsilon || dot >= 0. {
                eprintln!("V36 nonstraight two-corner fan at {v:?}: gap {gap}, dot {dot}");
                return Err("nonstraight two-corner orbit");
            }
            two_corner_fans += 1;
        }
        *fans.entry(key).or_default() += 1;
        next_id += 1;
    }
    eprintln!("V36 straight two-corner fans: {two_corner_fans}");
    let split = fans.values().filter(|&&n| n > 1).count();
    // Validate the indexed topology independently of coordinate equality.
    let mut indexed = BTreeMap::<(usize, usize), usize>::new();
    for (&h, &a) in &corner_ids {
        let b = corner_ids[&(h.0, (h.1 + 1) % ps[h.0].vertices.len())];
        if a == b {
            return Err("collapsed indexed edge");
        }
        *indexed.entry((a, b)).or_default() += 1;
    }
    for (&(a, b), &n) in &indexed {
        if n != 1 || indexed.get(&(b, a)) != Some(&1) {
            return Err("nonmanifold indexed edge");
        }
    }
    eprintln!(
        "V37 indexed topology: vertices {next_id}, directed edges {}",
        indexed.len()
    );
    let volume = super::super::repair::signed_volume(ps)?;
    if !volume.is_finite() || volume <= 0. {
        return Err("invalid contact volume");
    }
    // Exercise the existing triangulation and attribute conversion without exporting.
    for p in ps {
        super::super::mesh::boundary_mesh(p, epsilon).ok_or("contact mesh conversion")?;
    }
    eprintln!(
        "V35 contact audit: paired half edges {}, contact edges {contacts}, split coordinate fans {split}, signed volume {volume}",
        twins.len()
    );
    let mut positions = vec![[0.; 3]; next_id];
    let mut faces = Vec::with_capacity(ps.len());
    for (i, p) in ps.iter().enumerate() {
        let mut face = Vec::with_capacity(p.vertices.len());
        for (j, &v) in p.vertices.iter().enumerate() {
            let id = corner_ids[&(i, j)];
            positions[id] = v;
            face.push(id);
        }
        faces.push(face);
    }
    Ok(ContactTopology {
        contacts,
        positions,
        faces,
    })
}

// Diagnostic only: a common origin for every corner of a face, not per triangle.
fn local_normal(points: [[f64; 3]; 3], origin: [f64; 3]) -> [f64; 3] {
    let [a, b, c] =
        points.map(|p| std::array::from_fn::<_, 3, _>(|k| (p[k] - origin[k]) as f32 as f64));
    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}
// Select one shared frame per polygon, maximizing the worst triangle's
// orientation agreement. Boundary positions and indices remain immutable.
fn precision_score(points: [[f64; 3]; 3], origin: [f64; 3]) -> f64 {
    let n = local_normal(points, origin);
    let exact = local_normal64(points);
    let len = |v: [f64; 3]| v[0].hypot(v[1]).hypot(v[2]);
    let denom = len(n) * len(exact);
    if denom == 0. || !denom.is_finite() {
        return -2.;
    }
    n.iter().zip(exact).map(|(a, b)| a * b).sum::<f64>() / denom
}
fn local_normal64([a, b, c]: [[f64; 3]; 3]) -> [f64; 3] {
    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}
fn choose_origin(points: &[[[f64; 3]; 3]], center: [f64; 3], corners: &[[f64; 3]]) -> [f64; 3] {
    let score = |o| {
        points
            .iter()
            .map(|&p| precision_score(p, o))
            .fold(1.0_f64, f64::min)
    };
    let mut best = center;
    let mut quality = score(center);
    if quality > 0. {
        return best;
    }
    for &o in corners {
        let q = score(o);
        if q > quality {
            best = o;
            quality = q;
        }
    }
    best
}
/// Collision candidate uses topological indices, never coordinate welding.
pub(super) fn triangulate(
    t: &ContactTopology,
    ps: &[Polygon],
    epsilon: f64,
) -> Result<(Vec<[f64; 3]>, Vec<[usize; 3]>), &'static str> {
    if t.faces.len() != ps.len() {
        return Err("contact face count");
    }
    let mut vertices = t.positions.clone();
    let mut triangles = Vec::new();
    let mut owners = Vec::new();
    let mut face_origins = Vec::new();
    let mut reframed = 0usize;
    let mut reconstructed = BTreeMap::<usize, [f64; 3]>::new();
    let mut max_seam_gap = 0.0_f64;
    let mut max_position_error = 0.0_f64;
    let mut edges = BTreeMap::<(usize, usize), usize>::new();
    for (face, p) in t.faces.iter().zip(ps) {
        let (v, ts) =
            super::super::triangulation::boundary_fan(p, epsilon).ok_or("contact triangulation")?;
        if face.len() != p.vertices.len() {
            return Err("contact contour count");
        }
        for (&id, &point) in face.iter().zip(&p.vertices) {
            if vertices.get(id) != Some(&point) {
                return Err("contact contour mismatch");
            }
        }
        let center = vertices.len();
        vertices.push(v[face.len()]);
        let points: Vec<_> = ts.iter().map(|tri| tri.map(|i| v[i as usize])).collect();
        let origin = choose_origin(&points, vertices[center], &p.vertices);
        if origin != vertices[center] {
            reframed += 1;
        }
        for &id in face {
            let p = vertices[id];
            let q: [f64; 3] =
                std::array::from_fn(|k| origin[k] + ((p[k] - origin[k]) as f32 as f64));
            let distance =
                |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]);
            max_position_error = max_position_error.max(distance(p, q));
            if let Some(&prior) = reconstructed.get(&id) {
                max_seam_gap = max_seam_gap.max(distance(prior, q));
            } else {
                reconstructed.insert(id, q);
            }
        }
        for tri in ts {
            let ids = tri.map(|i| {
                if i as usize == face.len() {
                    center
                } else {
                    face[i as usize]
                }
            });
            let [a, b, c] = ids.map(|i| vertices[i]);
            let u: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
            let w: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
            let n = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            let area = n[0].hypot(n[1]).hypot(n[2]);
            if !area.is_finite() || area == 0. {
                return Err("degenerate contact triangle");
            }
            for j in 0..3 {
                *edges.entry((ids[j], ids[(j + 1) % 3])).or_default() += 1;
            }
            triangles.push(ids);
            owners.push((p.surface.brush_ref, p.surface.polygon_index));
            face_origins.push(origin);
        }
    }
    for (&(a, b), &n) in &edges {
        if n != 1 || edges.get(&(b, a)) != Some(&1) {
            return Err("open contact triangles");
        }
    }
    // Canonical collision queries must not depend on renderer precision.
    let payload = encode_indexed(&vertices, &triangles)?;
    let (cv, ct) = decode_indexed(&payload, vertices.len(), triangles.len())?;
    if cv != vertices || ct != triangles {
        return Err("canonical collision roundtrip");
    }
    let mut bounds = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &cv {
        for k in 0..3 {
            bounds.0[k] = bounds.0[k].min(p[k]);
            bounds.1[k] = bounds.1[k].max(p[k]);
        }
    }
    eprintln!(
        "V122 canonical collision candidate: vertices {}, triangles {}, bounds {bounds:?}; independent of f32 render gate",
        cv.len(),
        ct.len()
    );
    let index = CollisionIndex::new(&cv, &ct)?;
    let mut hits = 0usize;
    for (id, tri) in ct.iter().enumerate() {
        let p = tri.map(|j| cv[j]);
        let center =
            std::array::from_fn(|k| p[0][k] + ((p[1][k] - p[0][k]) + (p[2][k] - p[0][k])) / 3.);
        let candidates = index.candidates(center, epsilon);
        if !candidates.contains(&id) {
            return Err("collision index missed triangle");
        }
        hits += candidates.len();
    }
    let mut ray_checks = 0usize;
    for axis in 0..3 {
        for j in 0..16 {
            let mut origin = std::array::from_fn(|k| {
                bounds.0[k] + (bounds.1[k] - bounds.0[k]) * (j as f64 + 0.5) / 16.
            });
            origin[axis] = bounds.0[axis] - 1.;
            let mut direction = [0.; 3];
            direction[axis] = 1.;
            let accelerated = index.ray_candidates(origin, direction);
            let mut expected = Vec::new();
            for (id, tri) in ct.iter().enumerate() {
                if ray_triangle(origin, direction, tri.map(|k| cv[k])).is_some() {
                    expected.push(id);
                }
            }
            let mut actual: Vec<_> = accelerated
                .into_iter()
                .filter(|&id| ray_triangle(origin, direction, ct[id].map(|k| cv[k])).is_some())
                .collect();
            actual.sort_unstable();
            if actual != expected {
                return Err("collision BVH ray mismatch");
            }
            ray_checks += 1;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = std::env::var_os("L2_BSP_PREVIEW_DIRECTORY") {
        use std::io::Write;
        let path = std::path::Path::new(&dir).join("diagnostic-collision.bci1");
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .and_then(|mut f| f.write_all(&payload))
            .map_err(|_| "diagnostic collision write failed")?;
        // Same order as the indexed payload. Keep BSPIDX01 unchanged.
        let mut csv = String::from("triangle,brush_ref,polygon_index\n");
        for (id, (brush, face)) in owners.iter().enumerate() {
            csv.push_str(&format!("{id},{brush},{face}\n"));
        }
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(std::path::Path::new(&dir).join("solid-owners.csv"))
            .and_then(|mut f| f.write_all(csv.as_bytes()))
            .map_err(|_| "diagnostic owners write failed")?;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = std::env::var_os("L2_BSP_PREVIEW_DIRECTORY") {
        use super::super::{
            collision::{CollisionMesh, SurfaceCollisionPolicy, bake_chunk_package},
            mesh_wire,
        };
        use std::{fs, io::Write};
        let root = std::path::Path::new(&dir);
        let solid =
            fs::read(root.join("visual-solids.bsm1")).map_err(|_| "chunk preview read failed")?;
        let surface =
            fs::read(root.join("visual-surfaces.bsm1")).map_err(|_| "chunk preview read failed")?;
        let mut render = mesh_wire::decode(&solid)?;
        for (material, mesh) in mesh_wire::decode(&surface)? {
            let dst = render.entry(material).or_default();
            let offset = u32::try_from(dst.positions.len()).map_err(|_| "chunk vertex overflow")?;
            for id in mesh.indices {
                dst.indices
                    .push(id.checked_add(offset).ok_or("chunk index overflow")?);
            }
            dst.positions.extend(mesh.positions);
            dst.normals.extend(mesh.normals);
            dst.uv.extend(mesh.uv);
        }
        let solid_collision = CollisionMesh::from_canonical_bytes(&payload, 250_000)?;
        let policy_text = match std::env::var_os("L2_BSP_SURFACE_POLICY") {
            Some(path) => fs::read_to_string(path).map_err(|_| "surface policy read failed")?,
            None => String::new(),
        };
        let policy = SurfaceCollisionPolicy::parse(&policy_text)?;
        let csv = fs::read_to_string(root.join("surface-triangles.csv"))
            .map_err(|_| "surface CSV read failed")?;
        let surface_collision =
            CollisionMesh::from_surface_csv(&csv, |flags| policy.blocks(flags), 250_000)?;
        let surface_count = surface_collision.len();
        let mut triangles = Vec::new();
        for mesh in [&solid_collision, &surface_collision] {
            for id in 0..mesh.len() {
                triangles.push(
                    mesh.triangle(id)
                        .ok_or("missing collision triangle")?
                        .clone(),
                );
            }
        }
        let collision = CollisionMesh::from_open_triangles(triangles, 250_000)?;
        let files = bake_chunk_package(&render, &collision, 128., 250_000)?;
        let output = root.join("diagnostic-chunks");
        fs::create_dir(&output).map_err(|_| "diagnostic chunk directory must be new")?;
        for (name, bytes) in files {
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(output.join(name))
                .and_then(|mut f| f.write_all(&bytes))
                .map_err(|_| "diagnostic chunk write failed")?;
        }
        fs::write(output.join("surface-policy.txt"), policy_text)
            .map_err(|_| "policy snapshot write failed")?;
        fs::write(
            output.join("DIAGNOSTIC_ONLY.txt"),
            "Explicit surface policy; visual preview; not production accepted.",
        )
        .map_err(|_| "chunk marker write failed")?;
        eprintln!(
            "V176 diagnostic chunk package written; cell size 128m; selected surface triangles {surface_count}"
        );
    }
    eprintln!(
        "V124 collision ray queries: {ray_checks} accelerated/brute-force comparisons; boundary ties and runtime integration unverified"
    );
    eprintln!(
        "V123 collision BVH: nodes {}, triangle center queries {}, total candidates {hits}",
        index.nodes.len(),
        ct.len()
    );
    // A shared high/low representation keeps each indexed position identical
    // across faces. Reconstruct in f64 before subtraction; not a native f32 collider.
    let split: Vec<_> = vertices
        .iter()
        .map(|p| {
            let hi = p.map(|x| x as f32);
            let lo = std::array::from_fn::<_, 3, _>(|k| (p[k] - hi[k] as f64) as f32);
            (hi, lo)
        })
        .collect();
    let decoded: Vec<[f64; 3]> = split
        .iter()
        .map(|(hi, lo)| std::array::from_fn(|k| hi[k] as f64 + lo[k] as f64))
        .collect();
    let mut split_error = 0.0_f64;
    let mut split_bad = 0usize;
    for (p, q) in vertices.iter().zip(&decoded) {
        split_error = split_error.max((p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2]));
    }
    for &tri in &triangles {
        let a = local_normal64(tri.map(|i| vertices[i]));
        let b = local_normal64(tri.map(|i| decoded[i]));
        let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        if !dot.is_finite() || dot <= 0. {
            split_bad += 1;
        }
    }
    // Verify that the shared encoding does not identify distinct geometric points.
    let mut encoded = BTreeMap::new();
    let mut aliases = 0usize;
    for (p, q) in vertices.iter().zip(&decoded) {
        let key = vertex_key(*q);
        if let Some(prior) = encoded.insert(key, vertex_key(*p)) {
            if prior != vertex_key(*p) {
                aliases += 1;
            }
        }
    }
    let mut max_edge_error = 0.0_f64;
    for &(a, b) in edges.keys() {
        let delta = |ps: &[[f64; 3]]| std::array::from_fn::<_, 3, _>(|k| ps[b][k] - ps[a][k]);
        let u = delta(&vertices);
        let v = delta(&decoded);
        let length = u[0].hypot(u[1]).hypot(u[2]);
        let error = (u[0] - v[0]).hypot(u[1] - v[1]).hypot(u[2] - v[2]);
        if length > 0. {
            max_edge_error = max_edge_error.max(error / length);
        }
    }
    eprintln!(
        "V48 shared encoding: distinct point aliases {aliases}, max relative edge error {max_edge_error:e}"
    );
    eprintln!(
        "V47 shared high-low candidate: vertices {}, max error {split_error:e}, collapsed or flipped {split_bad}",
        decoded.len()
    );
    // V79: material batches with paired f32 attributes and canonical indices.
    // CPU diagnostic layout only; shader reconstruction is not yet implemented.
    let mut gpu = BTreeMap::<
        i32,
        (
            Vec<[f32; 3]>,
            Vec<[f32; 3]>,
            Vec<[f32; 3]>,
            Vec<[f32; 2]>,
            Vec<u32>,
        ),
    >::new();
    let mut gpu_error = 0.0_f64;
    let mut gpu_bad = 0usize;
    let mut cursor = 0usize;
    for (face, p) in t.faces.iter().zip(ps) {
        let g = gpu.entry(p.surface.material_ref).or_default();
        let n = p.surface.normal;
        let len = n[0].hypot(n[1]).hypot(n[2]);
        if !len.is_finite() || len == 0. {
            return Err("high-low normal");
        }
        let mut ids = BTreeMap::<usize, u32>::new();
        for &tri in triangles
            .get(cursor..cursor + face.len())
            .ok_or("high-low face range")?
        {
            let mut local = [0u32; 3];
            for (j, id) in tri.into_iter().enumerate() {
                local[j] = if let Some(&v) = ids.get(&id) {
                    v
                } else {
                    let v = u32::try_from(g.0.len()).map_err(|_| "high-low index overflow")?;
                    let (hi, lo) = split[id];
                    let uv = super::super::material::source_uv(&p.surface, vertices[id])
                        .ok_or("high-low UV")?
                        .map(|x| x as f32);
                    let normal = n.map(|x| (x / len) as f32);
                    if !hi
                        .iter()
                        .chain(&lo)
                        .chain(&normal)
                        .chain(&uv)
                        .all(|x| x.is_finite())
                    {
                        return Err("high-low attribute overflow");
                    }
                    g.0.push(hi);
                    g.1.push(lo);
                    g.2.push(normal);
                    g.3.push(uv);
                    ids.insert(id, v);
                    v
                };
            }
            let q = local.map(|id| {
                std::array::from_fn::<_, 3, _>(|k| {
                    g.0[id as usize][k] as f64 + g.1[id as usize][k] as f64
                })
            });
            for (a, b) in tri.map(|id| vertices[id]).iter().zip(&q) {
                gpu_error = gpu_error.max((a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]));
            }
            let a = local_normal64(tri.map(|id| vertices[id]));
            let b = local_normal64(q);
            let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
            if !dot.is_finite() || dot <= 0. {
                gpu_bad += 1;
            }
            g.4.extend(local);
        }
        cursor += face.len();
    }
    if cursor != triangles.len() {
        return Err("high-low triangle count");
    }
    // V87: emulate camera-relative f32 arithmetic, not a GPU execution.
    let mut camera_bad = 0usize;
    let mut camera_error = 0.0_f64;
    for &origin in &[[0.; 3], [32., 32., 32.], [-64., 16., 64.]] {
        for &tri in &triangles {
            let exact =
                tri.map(|id| std::array::from_fn::<_, 3, _>(|k| vertices[id][k] - origin[k]));
            let q = tri.map(|id| {
                std::array::from_fn::<_, 3, _>(|k| {
                    let (hi, lo) = split[id];
                    let oh = origin[k] as f32;
                    let ol = (origin[k] - oh as f64) as f32;
                    ((hi[k] - oh) + (lo[k] - ol)) as f64
                })
            });
            for (a, b) in exact.iter().zip(&q) {
                camera_error =
                    camera_error.max((a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]));
            }
            let a = local_normal64(exact);
            let b = local_normal64(q);
            let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
            if !dot.is_finite() || dot <= 0. {
                camera_bad += 1;
            }
        }
    }
    // V89: evaluate shared spatial frames without modifying canonical vertices.
    for size in [0.125_f64, 0.5, 2., 8., 32.] {
        let mut bad = 0usize;
        let mut error = 0.0_f64;
        let mut cross_cell = 0usize;
        for &tri in &triangles {
            let origin = vertices[tri[0]].map(|x| (x / size).floor() * size);
            if tri
                .iter()
                .any(|&id| (0..3).any(|k| (vertices[id][k] / size).floor() * size != origin[k]))
            {
                cross_cell += 1;
            }
            let exact =
                tri.map(|id| std::array::from_fn::<_, 3, _>(|k| vertices[id][k] - origin[k]));
            let q = exact.map(|v| v.map(|x| x as f32 as f64));
            for (a, b) in exact.iter().zip(&q) {
                error = error.max((a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]));
            }
            let a = local_normal64(exact);
            let b = local_normal64(q);
            let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
            if !dot.is_finite() || dot <= 0. {
                bad += 1;
            }
        }
        eprintln!(
            "V89 spatial frame trial: cell {size}, defects {bad}, cross-cell triangles {cross_cell}, max local error {error:e}; independent triangle frames, seams unverified"
        );
    }
    // V90–V93: adaptive triangle frames, retaining canonical vertex IDs.
    let mut local_positions = Vec::<[f32; 3]>::new();
    let mut local_origins = Vec::<[f64; 3]>::new();
    let mut shared = BTreeMap::<usize, [f64; 3]>::new();
    let mut seam = 0.0_f64;
    let mut error = 0.0_f64;
    let mut defects = 0usize;
    let mut incidence = BTreeMap::<(usize, usize), usize>::new();
    for &tri in &triangles {
        let points = tri.map(|id| vertices[id]);
        let origin = choose_origin(&[points], points[0], &points[1..]);
        let q = points.map(|v| std::array::from_fn::<_, 3, _>(|k| (v[k] - origin[k]) as f32));
        let a = local_normal64(points);
        let b = local_normal64(q.map(|v| v.map(|x| x as f64)));
        let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        if !dot.is_finite() || dot <= 0. {
            defects += 1;
        }
        local_origins.push(origin);
        local_positions.extend(q);
        for j in 0..3 {
            let v = std::array::from_fn::<_, 3, _>(|k| origin[k] + q[j][k] as f64);
            let dist =
                |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]);
            error = error.max(dist(v, points[j]));
            let first = shared.entry(tri[j]).or_insert(v);
            seam = seam.max(dist(v, *first));
            *incidence.entry((tri[j], tri[(j + 1) % 3])).or_default() += 1;
        }
    }
    // V95: bound all pairwise reconstruction gaps per canonical vertex.
    let mut bounds = BTreeMap::<usize, ([f64; 3], [f64; 3])>::new();
    for (ti, tri) in triangles.iter().enumerate() {
        for j in 0..3 {
            let v = std::array::from_fn::<_, 3, _>(|k| {
                local_origins[ti][k] + local_positions[ti * 3 + j][k] as f64
            });
            let (lo, hi) = bounds.entry(tri[j]).or_insert((v, v));
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
    }
    let pair_bound = bounds
        .values()
        .map(|(lo, hi)| (hi[0] - lo[0]).hypot(hi[1] - lo[1]).hypot(hi[2] - lo[2]))
        .fold(0.0_f64, f64::max);
    eprintln!(
        "V95 shared reconstruction: pairwise gap upper bound {pair_bound:e}, canonical IDs {}",
        bounds.len()
    );
    // V96–V99: shared canonical high-low encoding, with local differences
    // evaluated before rounding. This is a CPU reference, not a GPU mesh.
    let mut shared_bad = 0usize;
    let mut shared_error = 0.0_f64;
    let mut shared_indices = Vec::<u32>::new();
    for &tri in &triangles {
        let origin = tri[0];
        let (oh, ol) = split[origin];
        let q = tri.map(|id| {
            std::array::from_fn::<_, 3, _>(|k| {
                let (h, l) = split[id];
                ((h[k] as f64 - oh[k] as f64) + (l[k] as f64 - ol[k] as f64)) as f32 as f64
            })
        });
        let exact =
            tri.map(|id| std::array::from_fn::<_, 3, _>(|k| vertices[id][k] - vertices[origin][k]));
        for (a, b) in exact.iter().zip(&q) {
            shared_error = shared_error.max((a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]));
        }
        let a = local_normal64(exact);
        let b = local_normal64(q);
        let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        if !dot.is_finite() || dot <= 0. {
            shared_bad += 1;
        }
        for id in tri {
            shared_indices.push(u32::try_from(id).map_err(|_| "shared index overflow")?);
        }
    }
    // V101: select a shared encoded anchor per triangle using f32 differences.
    let mut anchor_failures = 0usize;
    let mut anchor_changes = 0usize;
    let mut anchor_ids = Vec::<u32>::new();
    for &tri in &triangles {
        let reference = local_normal64(tri.map(|id| vertices[id]));
        let mut selected = None;
        for origin in tri {
            let (oh, ol) = split[origin];
            let q = tri.map(|id| {
                std::array::from_fn::<_, 3, _>(|k| {
                    let (h, l) = split[id];
                    ((h[k] - oh[k]) + (l[k] - ol[k])) as f64
                })
            });
            let n = local_normal64(q);
            let dot = n.iter().zip(reference).map(|(a, b)| a * b).sum::<f64>();
            if dot.is_finite() && dot > 0. {
                selected = Some(origin);
                break;
            }
        }
        if selected.is_none() {
            anchor_failures += 1;
        }
        let origin = selected.unwrap_or(tri[0]);
        if origin != tri[0] {
            anchor_changes += 1;
        }
        anchor_ids.push(u32::try_from(origin).map_err(|_| "anchor index overflow")?);
    }
    // V102–103: compare reconstructed shared edges and translated frames.
    let mut edge_refs = BTreeMap::<(usize, usize), [f64; 3]>::new();
    let mut edge_gap = 0.0_f64;
    let mut translated_bad = 0usize;
    for (&tri, &anchor) in triangles.iter().zip(&anchor_ids) {
        let (oh, ol) = split[anchor as usize];
        let q = tri.map(|id| {
            std::array::from_fn::<_, 3, _>(|k| {
                let (h, l) = split[id];
                ((h[k] - oh[k]) + (l[k] - ol[k])) as f64
            })
        });
        for j in 0..3 {
            let k = (j + 1) % 3;
            let (a, b) = if tri[j] < tri[k] { (j, k) } else { (k, j) };
            let v = std::array::from_fn::<_, 3, _>(|d| q[b][d] - q[a][d]);
            let first = edge_refs.entry((tri[a], tri[b])).or_insert(v);
            edge_gap = edge_gap.max(
                (v[0] - first[0])
                    .hypot(v[1] - first[1])
                    .hypot(v[2] - first[2]),
            );
        }
        let reference = local_normal64(tri.map(|id| vertices[id]));
        for offset in [[0.125_f32, 0., 0.], [1., 1., 1.], [32., 32., 32.]] {
            let shifted =
                q.map(|v| std::array::from_fn::<_, 3, _>(|k| (v[k] as f32 + offset[k]) as f64));
            let n = local_normal64(shifted);
            let dot = n.iter().zip(reference).map(|(a, b)| a * b).sum::<f64>();
            if !dot.is_finite() || dot <= 0. {
                translated_bad += 1;
            }
        }
    }
    eprintln!(
        "V102 shared edge vector discrepancy {edge_gap:e}, edges {}",
        edge_refs.len()
    );
    eprintln!(
        "V103 translated f32 frames: defects {translated_bad}; three synthetic offsets, not GPU execution"
    );
    eprintln!(
        "V101 shared adaptive f32 anchors: failures {anchor_failures}, changed {anchor_changes}, anchor bytes {}; CPU emulation only",
        anchor_ids.len() * 4
    );
    eprintln!(
        "V96 shared encoding: vertices {}, indices {}, one encoding per canonical ID",
        split.len(),
        shared_indices.len()
    );
    eprintln!(
        "V97 shared local difference reference: defects {shared_bad}, max error {shared_error:e}"
    );
    eprintln!(
        "V98 indexed high-low diagnostic payload: {} bytes",
        split.len() * 24 + shared_indices.len() * 4
    );
    eprintln!(
        "V99 collision gate: canonical encoding only; occupancy and runtime collision unverified"
    );
    let edge_errors = incidence
        .iter()
        .filter(|&(&(a, b), &n)| n != 1 || incidence.get(&(b, a)) != Some(&1))
        .count();
    eprintln!(
        "V90 adaptive triangle frames: defects {defects}, local reconstruction error {error:e}"
    );
    eprintln!("V91 shared corner reference gap {seam:e}; CPU reconstruction only");
    eprintln!("V92 canonical incidence defects {edge_errors}");
    eprintln!(
        "V93 local diagnostic buffers: origins {}, positions {}, canonical triangles {}; publication disabled",
        local_origins.len(),
        local_positions.len(),
        triangles.len()
    );
    eprintln!(
        "V87 camera-relative f32 emulation: defects {camera_bad}, max error {camera_error:e}; three synthetic origins, GPU unverified"
    );
    eprintln!(
        "V79 high-low attribute batches: {}, triangles {}, V80 CPU decoded error {gpu_error:e}, collapsed or flipped {gpu_bad}; shader unverified",
        gpu.len(),
        gpu.values().map(|g| g.4.len() / 3).sum::<usize>()
    );
    // V49/V50: deterministic diagnostic binary round trip, independent of renderer.
    let bytes = encode_indexed(&vertices, &triangles)?;
    let (round_positions, round_triangles) =
        decode_indexed(&bytes, vertices.len(), triangles.len())?;
    if round_positions != vertices || round_triangles != triangles {
        return Err("indexed round trip mismatch");
    }
    eprintln!(
        "V50 indexed f64 round trip: bytes {}, vertices {}, triangles {}",
        bytes.len(),
        round_positions.len(),
        round_triangles.len()
    );
    // V51: exercise the existing renderer's actual attribute conversion,
    // separately from the canonical indexed collision candidate.
    let batches = super::super::mesh::render_buffers(ps, epsilon)?;
    let mut render_triangles = 0usize;
    let mut render_degenerate = 0usize;
    for batch in batches.values() {
        for tri in batch.indices.chunks_exact(3) {
            let points =
                std::array::from_fn(|k| batch.positions[tri[k] as usize].map(|x| x as f64));
            let n = local_normal64(points);
            if !n.iter().all(|x| x.is_finite()) || n.iter().all(|&x| x == 0.) {
                render_degenerate += 1;
            }
            render_triangles += 1;
        }
    }
    if render_triangles != triangles.len() {
        return Err("render triangle count mismatch");
    }
    eprintln!(
        "V51 native render candidate: batches {}, triangles {render_triangles}, degenerate {render_degenerate}",
        batches.len()
    );
    // V52: validate canonical collision candidate independently of render attributes.
    // This is a geometric audit, not a physics engine or a collision export.
    let mut adjacency = vec![Vec::<usize>::new(); triangles.len()];
    let mut half_edges = BTreeMap::<(usize, usize), usize>::new();
    for (i, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            if half_edges.insert((t[k], t[(k + 1) % 3]), i).is_some() {
                return Err("duplicate collision half edge");
            }
        }
    }
    for (&(a, b), &i) in &half_edges {
        let j = *half_edges.get(&(b, a)).ok_or("open collision candidate")?;
        adjacency[i].push(j);
    }
    let mut seen = vec![false; triangles.len()];
    let mut volumes = Vec::new();
    for root in 0..triangles.len() {
        if seen[root] {
            continue;
        }
        let origin = vertices[triangles[root][0]];
        let mut stack = vec![root];
        seen[root] = true;
        let mut volume = 0.0_f64;
        while let Some(i) = stack.pop() {
            let [a, b, c] = triangles[i]
                .map(|j| std::array::from_fn::<_, 3, _>(|k| vertices[j][k] - origin[k]));
            let n = [
                b[1] * c[2] - b[2] * c[1],
                b[2] * c[0] - b[0] * c[2],
                b[0] * c[1] - b[1] * c[0],
            ];
            volume += a.iter().zip(n).map(|(x, y)| x * y).sum::<f64>() / 6.;
            for &j in &adjacency[i] {
                if !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        if !volume.is_finite() || volume == 0. {
            return Err("invalid collision shell volume");
        }
        volumes.push(volume);
    }
    // V109: compare independent signed-volume accumulation with the CSG boundary.
    let positive = volumes.iter().filter(|&&v| v > 0.).count();
    let negative = volumes.len() - positive;
    let total = volumes.iter().sum::<f64>();
    let boundary = super::super::repair::signed_volume(ps)?;
    eprintln!(
        "V109 shell orientation: positive {positive}, negative {negative}, total {total:e}, boundary delta {:e}; nesting unverified",
        (total - boundary).abs()
    );
    // V110–111: canonical payload remains independent of f32 rendering.
    // A volume match alone does not establish source occupancy or collision validity.
    eprintln!(
        "V110 CSG boundary conservation: vertices {}, triangles {}, volume delta {:e}",
        round_positions.len(),
        round_triangles.len(),
        (total - boundary).abs()
    );
    eprintln!(
        "V111 canonical collision payload: {} bytes, diagnostic only; source occupancy and runtime queries pending",
        bytes.len()
    );
    eprintln!(
        "V52 canonical collision shells: count {}, signed volumes {:?}",
        volumes.len(),
        volumes
    );
    // V54–V57: conservative derived contour candidate. Only remove consecutive
    // corners that round to identical positions; retain canonical sheet IDs.
    let mut parent: Vec<usize> = (0..t.positions.len()).collect();
    fn root(parent: &[usize], mut i: usize) -> usize {
        while parent[i] != i {
            i = parent[i];
        }
        i
    }
    let mut merged = 0usize;
    for face in &t.faces {
        for j in 0..face.len() {
            let a = face[j];
            let b = face[(j + 1) % face.len()];
            if t.positions[a].map(|x| x as f32) != t.positions[b].map(|x| x as f32) {
                continue;
            }
            let x = root(&parent, a);
            let y = root(&parent, b);
            if x != y {
                parent[x.max(y)] = x.min(y);
                merged += 1;
            }
        }
    }
    let mut contours = Vec::new();
    let mut contour_edges = BTreeMap::<(usize, usize), usize>::new();
    let mut invalid = 0usize;
    let mut vanished = 0usize;
    let mut omitted = 0usize;
    let mut source_ids = Vec::new();
    let mut pinched = 0usize;
    for (source, (face, p)) in t.faces.iter().zip(ps).enumerate() {
        let mut f: Vec<_> = face.iter().map(|&i| root(&parent, i)).collect();
        f.dedup();
        if f.len() > 1 && f.first() == f.last() {
            f.pop();
        }
        // Cancel immediate backtracking A-B-A, preserving the directed boundary sum.
        // More complex pinches remain rejected rather than inventing a surface.
        loop {
            if f.len() < 3 {
                break;
            }
            let n = f.len();
            let Some(j) = (0..n).find(|&j| f[j] == f[(j + 2) % n]) else {
                break;
            };
            f.rotate_left(j);
            f.drain(1..3);
        }
        // A contour with at most two distinct rounded points has no representable
        // area. Omit only in the derived trial, subject to global edge validation.
        if f.iter().copied().collect::<BTreeSet<_>>().len() < 3 {
            omitted += 1;
            continue;
        }
        if f.len() < 3 || f.iter().copied().collect::<BTreeSet<_>>().len() != f.len() {
            invalid += 1;
            if f.len() < 3 {
                vanished += 1;
            } else {
                pinched += 1;
            }
            let area = p
                .vertices
                .iter()
                .enumerate()
                .map(|(j, &v)| {
                    let n =
                        local_normal64([p.vertices[0], v, p.vertices[(j + 1) % p.vertices.len()]]);
                    n[0].hypot(n[1]).hypot(n[2]) * 0.5
                })
                .sum::<f64>();
            eprintln!(
                "V61 rejected contour: owner ({}, {}), original corners {}, remaining {}, original area {area:e}",
                p.surface.brush_ref,
                p.surface.polygon_index,
                face.len(),
                f.len()
            );
            continue;
        }
        for j in 0..f.len() {
            *contour_edges
                .entry((f[j], f[(j + 1) % f.len()]))
                .or_default() += 1;
        }
        contours.push(f);
        source_ids.push(source);
    }
    let bad_edges = contour_edges
        .iter()
        .filter(|&(&(a, b), &n)| n != 1 || contour_edges.get(&(b, a)) != Some(&1))
        .count();
    eprintln!(
        "V54 derived contour collapse: merged {merged}, invalid faces {invalid}, bad directed edges {bad_edges}"
    );
    if invalid == 0 && bad_edges == 0 {
        let mut derived = Vec::with_capacity(ps.len());
        let mut rejected = 0usize;
        let mut rounded_only = 0usize;
        let mut max_rounding = 0.0_f64;
        let mut contracted_invalid = 0usize;
        let mut relaxed_valid = 0usize;
        for (f, &source) in contours.iter().zip(&source_ids) {
            let p = &ps[source];
            let mut q = p.clone();
            q.vertices = f
                .iter()
                .map(|&i| t.positions[i].map(|x| x as f32 as f64))
                .collect();
            // Measure rounding displacement independently of the CSG tolerance.
            for &i in f {
                let p = t.positions[i];
                let q = p.map(|x| x as f32 as f64);
                max_rounding =
                    max_rounding.max((p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2]));
            }
            if !q.validate_boundary(epsilon, true) {
                rejected += 1;
                let mut exact = q.clone();
                exact.vertices = f.iter().map(|&i| t.positions[i]).collect();
                if exact.validate_boundary(epsilon, true) {
                    rounded_only += 1;
                } else {
                    contracted_invalid += 1;
                }
                // Diagnostic only: quantify sensitivity to the measured displacement.
                // Never use this relaxed result as an acceptance gate.
                let displacement = f
                    .iter()
                    .map(|&i| {
                        let p = t.positions[i];
                        let q = p.map(|x| x as f32 as f64);
                        (p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2])
                    })
                    .fold(0.0_f64, f64::max);
                if q.validate_boundary(epsilon + displacement * 2., true) {
                    relaxed_valid += 1;
                }
            }
            derived.push(q);
        }
        // V70: triangulate the contracted contour directly, independently of
        // strict planar polygon validation. Rounded contours need not be planar.
        let mut trial_edges = BTreeMap::<(usize, usize), usize>::new();
        let mut links = BTreeMap::<usize, BTreeMap<usize, usize>>::new();
        let mut link_duplicates = 0usize;
        let mut trial_bad = 0usize;
        let mut bad_faces = 0usize;
        let mut anchor_recovered = 0usize;
        let mut dp_recovered = 0usize;
        let mut projected_conflicts = 0usize;
        let mut max_plane_offset = 0.0_f64;
        let mut max_area_delta = 0.0_f64;
        let mut boundary_only_bad = 0usize;
        let mut trial_count = 0usize;
        let mut trial_buffers = BTreeMap::<i32, super::super::mesh::RenderBuffers>::new();
        let mut attribute_errors = 0usize;
        let mut adaptive = 0usize;
        let mut max_displacement = 0.0_f64;
        for (fi, (f, &source)) in contours.iter().zip(&source_ids).enumerate() {
            let p = &ps[source];
            let points: Vec<_> = f
                .iter()
                .map(|&i| t.positions[i].map(|x| x as f32 as f64))
                .collect();
            let center = std::array::from_fn::<_, 3, _>(|k| {
                (points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64) as f32 as f64
            });
            let mut reference = [0.; 3];
            for j in 1..p.vertices.len() - 1 {
                let n = local_normal64([p.vertices[0], p.vertices[j], p.vertices[j + 1]]);
                for k in 0..3 {
                    reference[k] += n[k];
                }
            }
            let score = |c: [f64; 3]| -> usize {
                (0..points.len())
                    .filter(|&j| {
                        let n = local_normal64([c, points[j], points[(j + 1) % points.len()]]);
                        let d = n.iter().zip(reference).map(|(a, b)| a * b).sum::<f64>();
                        !d.is_finite() || d <= 0.
                    })
                    .count()
            };
            let mut chosen = center;
            let mut best = score(center);
            if best > 0 {
                for &p in &points {
                    let c = std::array::from_fn(|k| ((center[k] + p[k]) * 0.5) as f32 as f64);
                    let n = score(c);
                    if n < best {
                        chosen = c;
                        best = n;
                    }
                    if best == 0 {
                        break;
                    }
                }
            }
            if chosen != center {
                adaptive += 1;
            }
            let mut anchor_choice = None;
            if best > 0 {
                bad_faces += 1;
                let mut best_anchor = usize::MAX;
                for anchor in 0..points.len() {
                    let mut bad = 0usize;
                    for j in 1..points.len() - 1 {
                        let n = local_normal64([
                            points[anchor],
                            points[(anchor + j) % points.len()],
                            points[(anchor + j + 1) % points.len()],
                        ]);
                        let d = n.iter().zip(reference).map(|(a, b)| a * b).sum::<f64>();
                        if !d.is_finite() || d <= 0. {
                            bad += 1;
                        }
                    }
                    best_anchor = best_anchor.min(bad);
                    if bad == 0 {
                        anchor_choice = Some(anchor);
                        break;
                    }
                }
                if best_anchor != 0 {
                    boundary_only_bad += 1;
                }
            }
            // Interval triangulation preserves every contour edge and rejects
            // triangles with nonpositive orientation. Bound cubic diagnostic work.
            let mut alternative = None;
            if best > 0 && anchor_choice.is_none() && points.len() <= 128 {
                let n = points.len();
                let mut dp = vec![vec![None::<usize>; n]; n];
                for span in 2..n {
                    for i in 0..n - span {
                        let j = i + span;
                        for k in i + 1..j {
                            if k > i + 1 && dp[i][k].is_none() {
                                continue;
                            }
                            if j > k + 1 && dp[k][j].is_none() {
                                continue;
                            }
                            let normal = local_normal64([points[i], points[k], points[j]]);
                            let d = normal
                                .iter()
                                .zip(reference)
                                .map(|(a, b)| a * b)
                                .sum::<f64>();
                            if d.is_finite() && d > 0. {
                                dp[i][j] = Some(k);
                                break;
                            }
                        }
                    }
                }
                if dp[0][n - 1].is_some() {
                    let mut stack = vec![(0, n - 1)];
                    let mut ts = Vec::new();
                    while let Some((i, j)) = stack.pop() {
                        if j <= i + 1 {
                            continue;
                        }
                        let k = dp[i][j].ok_or("derived triangulation interval")?;
                        ts.push([i + 1, k + 1, j + 1]);
                        stack.push((i, k));
                        stack.push((k, j));
                    }
                    if ts.len() == n - 2 {
                        alternative = Some(ts);
                        dp_recovered += 1;
                    }
                }
            }
            let local_tris: Vec<[usize; 3]> = if let Some(ts) = alternative {
                ts
            } else if let Some(anchor) = anchor_choice {
                anchor_recovered += 1;
                (1..points.len() - 1)
                    .map(|j| {
                        [
                            1 + anchor,
                            1 + (anchor + j) % points.len(),
                            1 + (anchor + j + 1) % points.len(),
                        ]
                    })
                    .collect()
            } else {
                (0..points.len())
                    .map(|j| [0, 1 + j, 1 + (j + 1) % points.len()])
                    .collect()
            };
            let local_points: Vec<_> = std::iter::once(chosen)
                .chain(points.iter().copied())
                .collect();
            if !projected_mesh_clear(&local_points, &local_tris, reference) {
                projected_conflicts += 1;
            }
            let norm = reference[0].hypot(reference[1]).hypot(reference[2]);
            if norm > 0. && norm.is_finite() {
                let mut area = 0.;
                for tri in &local_tris {
                    let pts = tri.map(|i| local_points[i]);
                    let n = local_normal64(pts);
                    area += n.iter().zip(reference).map(|(a, b)| a * b).sum::<f64>() / norm;
                    for v in pts {
                        let d = (0..3)
                            .map(|k| (v[k] - p.vertices[0][k]) * reference[k] / norm)
                            .sum::<f64>()
                            .abs();
                        max_plane_offset = max_plane_offset.max(d);
                    }
                }
                max_area_delta = max_area_delta.max((area - norm).abs() * 0.5);
            }
            let g = trial_buffers.entry(p.surface.material_ref).or_default();
            let base = u32::try_from(g.positions.len()).map_err(|_| "derived index overflow")?;
            let count = u32::try_from(points.len() + 1).map_err(|_| "derived index overflow")?;
            base.checked_add(count).ok_or("derived index overflow")?;
            let n = p.surface.normal;
            let len = n[0].hypot(n[1]).hypot(n[2]);
            if !len.is_finite() || len == 0. {
                attribute_errors += 1;
            }
            for v in std::iter::once(chosen).chain(points.iter().copied()) {
                let uv = super::super::material::source_uv(&p.surface, v);
                let uv = match uv {
                    Some(uv) => uv.map(|x| x as f32),
                    None => {
                        attribute_errors += 1;
                        [0.; 2]
                    }
                };
                let normal = n.map(|x| (x / len) as f32);
                let position = v.map(|x| x as f32);
                if !position
                    .iter()
                    .chain(&normal)
                    .chain(&uv)
                    .all(|x| x.is_finite())
                {
                    attribute_errors += 1;
                }
                g.positions.push(position);
                g.normals.push(normal);
                g.uv.push(uv);
            }
            for tri in &local_tris {
                g.indices.extend(tri.map(|i| base + i as u32));
            }

            for &i in f {
                let p = t.positions[i];
                let q = p.map(|x| x as f32 as f64);
                max_displacement =
                    max_displacement.max((p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2]));
            }
            for tri in local_tris {
                let n = local_normal64(tri.map(|i| local_points[i]));
                let dot = n.iter().zip(reference).map(|(a, b)| a * b).sum::<f64>();
                if !dot.is_finite() || dot <= 0. {
                    trial_bad += 1;
                }
                let ids = tri.map(|i| {
                    if i == 0 {
                        t.positions.len() + fi
                    } else {
                        f[i - 1]
                    }
                });
                for k in 0..3 {
                    *trial_edges.entry((ids[k], ids[(k + 1) % 3])).or_default() += 1;
                    if links
                        .entry(ids[k])
                        .or_default()
                        .insert(ids[(k + 1) % 3], ids[(k + 2) % 3])
                        .is_some()
                    {
                        link_duplicates += 1;
                    }
                }
                trial_count += 1;
            }
        }
        let trial_open = trial_edges
            .iter()
            .filter(|&(&(a, b), &n)| a == b || n != 1 || trial_edges.get(&(b, a)) != Some(&1))
            .count();
        let mut bad_links = 0usize;
        for link in links.values() {
            let Some(&start) = link.keys().next() else {
                continue;
            };
            let mut seen = BTreeSet::new();
            let mut current = start;
            while seen.insert(current) {
                let Some(&next) = link.get(&current) else {
                    break;
                };
                current = next;
            }
            if current != start || seen.len() != link.len() || link.len() < 3 {
                bad_links += 1;
            }
        }
        let mut buffer_triangles = 0usize;
        for g in trial_buffers.values() {
            if g.positions.len() != g.normals.len()
                || g.positions.len() != g.uv.len()
                || g.indices.len() % 3 != 0
                || g.indices.iter().any(|&i| i as usize >= g.positions.len())
            {
                attribute_errors += 1;
            }
            buffer_triangles += g.indices.len() / 3;
        }
        eprintln!(
            "V74 direct buffers: batches {}, triangles {buffer_triangles}, attribute errors {attribute_errors}, topology and orientation valid {}, publication disabled",
            trial_buffers.len(),
            projected_conflicts == 0
                && trial_bad == 0
                && trial_open == 0
                && bad_links == 0
                && link_duplicates == 0
                && attribute_errors == 0
                && buffer_triangles == trial_count
        );
        eprintln!(
            "V81 comparison: native f32 defects {render_degenerate}, derived f32 defects {trial_bad}, high-low CPU defects {gpu_bad}; high-low triangles {}, derived triangles {trial_count}; no GPU acceptance",
            triangles.len()
        );
        eprintln!(
            "V72 derived vertex links: invalid {bad_links}, duplicate arcs {link_duplicates}"
        );
        eprintln!(
            "V71 adaptive fan centers: {adaptive}; V73 retained corner displacement {max_displacement:e}"
        );
        eprintln!(
            "V86 derived surface audit: maximum source plane offset {max_plane_offset:e}, maximum projected area delta {max_area_delta:e}; not a Hausdorff bound"
        );
        eprintln!("V84 projected edge conflicts: faces {projected_conflicts}");
        eprintln!("V83 interval triangulation recovered faces {dp_recovered}; diagnostic only");
        eprintln!("V77 boundary anchor recovered faces {anchor_recovered}");
        eprintln!(
            "V76 failed fan faces {bad_faces}, also rejected by every boundary anchor {boundary_only_bad}"
        );
        eprintln!(
            "V70 direct rounded fan trial: triangles {trial_count}, collapsed or flipped {trial_bad}, edge defects {trial_open}"
        );
        eprintln!("V56 derived polygon validation: rejected {rejected}");
        eprintln!(
            "V69 displacement-scaled validation trial: recovered {relaxed_valid} of {rejected}; diagnostic only"
        );
        eprintln!("V68 maximum derived corner rounding displacement: {max_rounding:e}");
        eprintln!(
            "V67 rejection classification: rounding only {rounded_only}, contracted invalid {contracted_invalid}"
        );
        if rejected == 0 {
            let mut count = 0usize;
            let mut bad = 0usize;
            let mut failed = 0usize;
            let mut derived_edges = BTreeMap::<(usize, usize), usize>::new();
            for (face_index, (q, &source)) in derived.iter().zip(&source_ids).enumerate() {
                let p = &ps[source];
                if let Some(m) = super::super::mesh::boundary_mesh(q, epsilon) {
                    let reference = local_normal64([
                        p.vertices[0],
                        p.vertices[1],
                        p.vertices.iter().copied().fold([0.; 3], |a, b| {
                            std::array::from_fn(|k| a[k] + b[k] / p.vertices.len() as f64)
                        }),
                    ]);
                    for tri in m.triangles {
                        let ids = tri.map(|i| {
                            if (i as usize) == contours[face_index].len() {
                                t.positions.len() + face_index
                            } else {
                                contours[face_index][i as usize]
                            }
                        });
                        for j in 0..3 {
                            *derived_edges.entry((ids[j], ids[(j + 1) % 3])).or_default() += 1;
                        }
                        let n = local_normal64(
                            tri.map(|i| m.positions[i as usize].map(|x| x as f32 as f64)),
                        );
                        let dot = n.iter().zip(reference).map(|(a, b)| a * b).sum::<f64>();
                        if !dot.is_finite() || dot <= 0. {
                            bad += 1;
                        }
                        count += 1;
                    }
                } else {
                    failed += 1;
                }
            }
            let triangle_defects = derived_edges
                .iter()
                .filter(|&(&(a, b), &n)| a == b || n != 1 || derived_edges.get(&(b, a)) != Some(&1))
                .count();
            eprintln!("V64 derived triangle edge defects: {triangle_defects}");
            // Preserve original surface descriptors and evaluate UVs at rounded positions.
            if bad == 0 && failed == 0 && triangle_defects == 0 {
                let batches = super::super::mesh::render_buffers(&derived, epsilon)?;
                let mut valid = true;
                let mut exported = 0usize;
                for m in batches.values() {
                    valid &= m.positions.len() == m.normals.len()
                        && m.positions.len() == m.uv.len()
                        && m.indices.len() % 3 == 0;
                    valid &= m.indices.iter().all(|&i| (i as usize) < m.positions.len());
                    valid &= m
                        .positions
                        .iter()
                        .flatten()
                        .chain(m.normals.iter().flatten())
                        .chain(m.uv.iter().flatten())
                        .all(|x| x.is_finite());
                    exported += m.indices.len() / 3;
                }
                valid &= derived
                    .iter()
                    .zip(&source_ids)
                    .all(|(q, &source)| q.surface == ps[source].surface);
                eprintln!(
                    "V58 derived attributes: valid {valid}, batches {}, triangles {exported}",
                    batches.len()
                );
                eprintln!(
                    "V59 render buffer candidate: valid {}, publication disabled",
                    valid && exported == count
                );
            }
            eprintln!(
                "V57 derived triangulation: triangles {count}, invalid orientation or area {bad}, failed faces {failed}"
            );
        }
    }
    eprintln!("V62 derived zero-area omissions: {omitted}");
    eprintln!("V61 contour classification: vanished {vanished}, pinched {pinched}");
    // Do not discard invalid faces or publish this candidate.
    // Check the precision used by the renderer and typical collision backends.
    let mut collapsed = 0usize;
    let mut reversed = 0usize;
    let mut by_owner = BTreeMap::new();
    let mut coincident = 0usize;
    let mut local_collapsed = 0usize;
    let mut face_collapsed = 0usize;
    let mut face_flipped = 0usize;
    for (i, &tri) in triangles.iter().enumerate() {
        let points = tri.map(|j| vertices[j]);
        let nlocal = local_normal(points, face_origins[i]);
        let [pa, pb, pc] = points;
        let u: [f64; 3] = std::array::from_fn(|k| pb[k] - pa[k]);
        let v: [f64; 3] = std::array::from_fn(|k| pc[k] - pa[k]);
        let exact = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let bad = nlocal.iter().all(|&x| x == 0.) || !nlocal.iter().all(|x| x.is_finite());
        let flipped = !bad && nlocal.iter().zip(exact).map(|(a, b)| a * b).sum::<f64>() <= 0.;
        if bad {
            face_collapsed += 1;
        }
        if flipped {
            face_flipped += 1;
        }
        if bad || flipped {
            eprintln!(
                "V44 precision defect: owner {:?}, triangle {:?}, points {:?}, origin {:?}, exact normal {:?}, local normal {:?}",
                owners[i], tri, points, face_origins[i], exact, nlocal
            );
        }
        let [a, b, c] = tri.map(|i| vertices[i].map(|x| x as f32 as f64));
        let u: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let v: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let area = n[0].hypot(n[1]).hypot(n[2]);
        if !area.is_finite() || area == 0. {
            collapsed += 1;
            *by_owner.entry(owners[i]).or_insert(0usize) += 1;
            if a == b || b == c || a == c {
                coincident += 1;
            }
            let [origin, b64, c64] = tri.map(|j| vertices[j]);
            let u: [f64; 3] = std::array::from_fn(|k| (b64[k] - origin[k]) as f32 as f64);
            let v: [f64; 3] = std::array::from_fn(|k| (c64[k] - origin[k]) as f32 as f64);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            if n.iter().all(|&x| x == 0.) || !n.iter().all(|x| x.is_finite()) {
                local_collapsed += 1;
            }
        } else if !preserves_orientation(exact, n) {
            reversed += 1;
            *by_owner.entry(owners[i]).or_insert(0usize) += 1;
        }
    }
    eprintln!(
        "V46 shared corner reconstruction: max reference seam gap {max_seam_gap:e}, max position error {max_position_error:e}"
    );
    eprintln!(
        "V45 adaptive face frames: reframed {reframed}, collapsed {face_collapsed}, flipped {face_flipped}"
    );
    eprintln!(
        "V43 face-local precision: collapsed {face_collapsed}, flipped {face_flipped}, triangles {}",
        triangles.len()
    );
    eprintln!("V41 f32 collision precision: collapsed triangles {collapsed}");
    eprintln!("V190 f32 orientation: reversed or orthogonal triangles {reversed}");
    if collapsed != 0 || reversed != 0 {
        eprintln!(
            "V42 precision audit: coincident corners {coincident}, triangle-local collapse {local_collapsed}, owners {by_owner:?}"
        );
        return Err("contact collision precision loss");
    }
    eprintln!(
        "V39 indexed triangles: vertices {}, triangles {}",
        vertices.len(),
        triangles.len()
    );
    Ok((vertices, triangles))
}

// Conservative projected contour audit. Touching nonincident edges are rejected.
fn projected_mesh_clear(points: &[[f64; 3]], tris: &[[usize; 3]], normal: [f64; 3]) -> bool {
    let axis = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let p: Vec<_> = points
        .iter()
        .map(|v| [v[(axis + 1) % 3], v[(axis + 2) % 3]])
        .collect();
    fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    }
    let mut edges = BTreeSet::new();
    for t in tris {
        for j in 0..3 {
            let a = t[j];
            let b = t[(j + 1) % 3];
            edges.insert((a.min(b), a.max(b)));
        }
    }
    if edges.len() > 4096 {
        return false;
    }
    let edges: Vec<_> = edges.into_iter().collect();
    for (i, &(a, b)) in edges.iter().enumerate() {
        for &(c, d) in &edges[i + 1..] {
            if a == c || a == d || b == c || b == d {
                continue;
            }
            let (a, b, c, d) = (p[a], p[b], p[c], p[d]);
            if (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k])) {
                continue;
            }
            let (u, v, w, z) = (
                orient(a, b, c),
                orient(a, b, d),
                orient(c, d, a),
                orient(c, d, b),
            );
            if ![u, v, w, z].iter().all(|x| x.is_finite()) {
                return false;
            }
            if ((u <= 0. && v >= 0.) || (v <= 0. && u >= 0.))
                && ((w <= 0. && z >= 0.) || (z <= 0. && w >= 0.))
            {
                return false;
            }
        }
    }
    true
}

// Internal diagnostic format: magic, counts, little-endian f64 positions and u32 indices.
pub(crate) fn encode_indexed(v: &[[f64; 3]], t: &[[usize; 3]]) -> Result<Vec<u8>, &'static str> {
    let mut b = b"BSPIDX01".to_vec();
    for n in [v.len(), t.len()] {
        b.extend(
            u32::try_from(n)
                .map_err(|_| "indexed count overflow")?
                .to_le_bytes(),
        );
    }
    for p in v {
        for x in p {
            if !x.is_finite() {
                return Err("nonfinite indexed position");
            }
            b.extend(x.to_le_bytes());
        }
    }
    for tri in t {
        for &i in tri {
            if i >= v.len() {
                return Err("indexed range");
            }
            b.extend(
                u32::try_from(i)
                    .map_err(|_| "indexed index overflow")?
                    .to_le_bytes(),
            );
        }
    }
    Ok(b)
}
pub(crate) fn decode_indexed(
    b: &[u8],
    max_v: usize,
    max_t: usize,
) -> Result<(Vec<[f64; 3]>, Vec<[usize; 3]>), &'static str> {
    if b.len() < 16 || &b[..8] != b"BSPIDX01" {
        return Err("indexed header");
    }
    let nv = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let nt = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    if nv > max_v || nt > max_t {
        return Err("indexed budget");
    }
    let end = nv
        .checked_mul(24)
        .and_then(|n| n.checked_add(16))
        .ok_or("indexed size")?;
    let size = nt
        .checked_mul(12)
        .and_then(|n| n.checked_add(end))
        .ok_or("indexed size")?;
    if size != b.len() {
        return Err("indexed length");
    }
    let mut v = Vec::with_capacity(nv);
    for p in b[16..end].chunks_exact(24) {
        let a = std::array::from_fn::<_, 3, _>(|k| {
            f64::from_le_bytes(p[k * 8..k * 8 + 8].try_into().unwrap())
        });
        if !a.iter().all(|x| x.is_finite()) {
            return Err("nonfinite indexed position");
        }
        v.push(a);
    }
    let mut t = Vec::with_capacity(nt);
    for p in b[end..].chunks_exact(12) {
        let a = std::array::from_fn::<_, 3, _>(|k| {
            u32::from_le_bytes(p[k * 4..k * 4 + 4].try_into().unwrap()) as usize
        });
        if a.iter().any(|&i| i >= nv) || a[0] == a[1] || a[1] == a[2] || a[2] == a[0] {
            return Err("indexed triangle");
        }
        t.push(a);
    }
    Ok((v, t))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_crossing_rejected() {
        let p = [[0., 0., 0.], [1., 1., 0.], [0., 1., 0.], [1., 0., 0.]];
        assert!(!projected_mesh_clear(
            &p,
            &[[0, 1, 2], [0, 2, 3]],
            [0., 0., 1.]
        ));
        assert!(projected_mesh_clear(
            &p,
            &[[0, 3, 1], [0, 1, 2]],
            [0., 0., 1.]
        ));
    }
    #[test]
    fn indexed_roundtrip_rejects_truncation() {
        let v = [[0., 0., 0.], [1e-12, 0., 0.], [0., 1., 0.]];
        let t = [[0, 1, 2]];
        let b = encode_indexed(&v, &t).unwrap();
        assert_eq!(decode_indexed(&b, 3, 1).unwrap(), (v.to_vec(), t.to_vec()));
        assert!(decode_indexed(&b[..b.len() - 1], 3, 1).is_err());
        assert!(decode_indexed(&b, 2, 1).is_err());
    }
    use super::super::super::polygon::Surface;
    fn tetra(v: [[f64; 3]; 4], brush: i32) -> Vec<Polygon> {
        [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]]
            .into_iter()
            .enumerate()
            .map(|(i, f)| {
                let vertices = f.map(|j| v[j]).to_vec();
                let a: [f64; 3] = std::array::from_fn(|k| vertices[1][k] - vertices[0][k]);
                let b: [f64; 3] = std::array::from_fn(|k| vertices[2][k] - vertices[0][k]);
                let n = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let l = n[0].hypot(n[1]).hypot(n[2]);
                Polygon {
                    vertices,
                    surface: Surface {
                        brush_ref: brush,
                        polygon_index: i as u32,
                        material_ref: -1,
                        flags: 0,
                        base: [0.; 3],
                        normal: n.map(|x| x / l),
                        texture_u: [1., 0., 0.],
                        texture_v: [0., 1., 0.],
                    },
                }
            })
            .collect()
    }
    #[test]
    fn adaptive_origin_recovers_v44_short_edge() {
        let p = [
            [-22.33674366404024, -30.273466796874995, 79.61231033364645],
            [-20.840076844692238, -30.273466796875, 82.13999992370606],
            [-20.84007684469223, -30.273466796875, 82.14],
        ];
        assert!(precision_score(p, p[0]) < 0.);
        let origin = choose_origin(&[p], p[0], &p[1..]);
        assert!(precision_score(p, origin) > 0.);
    }
    #[test]
    fn face_origin_preserves_small_triangle() {
        let p = [
            [80., 30., 20.],
            [80. + 1e-8, 30., 20.],
            [80., 30. + 1e-8, 20.],
        ];
        assert_eq!(local_normal(p, [0.; 3]), [0.; 3]);
        assert!(local_normal(p, p[0])[2] > 0.);
    }
    #[test]
    fn edge_contact_and_open_boundary() {
        let mut p = tetra([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], 1);
        p.extend(tetra(
            [[0., 0., 0.], [1., 0., 0.], [0., -1., 0.], [0., 0., -1.]],
            2,
        ));
        for face in &mut p {
            let n = face.vertices.len();
            for j in 0..n {
                let a = face.vertices[j];
                let b = face.vertices[(j + 1) % n];
                if (a == [0., 0., 0.] && b == [1., 0., 0.])
                    || (b == [0., 0., 0.] && a == [1., 0., 0.])
                {
                    face.vertices.insert(j + 1, [0.5, 0., 0.]);
                    break;
                }
            }
        }
        let original = p.clone();
        assert_eq!(audit(&p, 1e-8, 10000), Ok(2));
        let topology = build(&p, 1e-8, 10000).unwrap();
        assert_eq!(topology.positions.len(), 10);
        assert_eq!(topology.faces.len(), p.len());
        for (face, polygon) in topology.faces.iter().zip(&p) {
            assert_eq!(
                face.iter()
                    .map(|&i| topology.positions[i])
                    .collect::<Vec<_>>(),
                polygon.vertices
            );
        }
        let (v, tris) = triangulate(&topology, &p, 1e-8).unwrap();
        assert_eq!(v.len(), 18);
        assert_eq!(tris.len(), 28);
        assert_eq!(p, original);
        assert!(audit(&p, 1e-8, 0).is_err());
        p.pop();
        assert!(audit(&p, 1e-8, 10000).is_err());
    }
}

#[cfg(test)]
mod shared_frame_regression {
    use super::*;
    #[test]
    fn shared_anchor_preserves_short_edge_at_large_offset() {
        let p = [[1024., 0., 0.], [1024. + 1e-7, 0., 0.], [1024., 1., 0.]];
        let enc = p.map(|v| {
            let h = v.map(|x| x as f32);
            let l = std::array::from_fn::<_, 3, _>(|k| (v[k] - h[k] as f64) as f32);
            (h, l)
        });
        let (oh, ol) = enc[0];
        let q = enc.map(|(h, l)| {
            std::array::from_fn::<_, 3, _>(|k| ((h[k] - oh[k]) + (l[k] - ol[k])) as f64)
        });
        assert_eq!(p[0][0] as f32, p[1][0] as f32);
        assert!(local_normal64(q)[2] > 0.);
    }
}

#[derive(Clone, Copy)]
struct CollisionNode {
    lo: [f64; 3],
    hi: [f64; 3],
    children: Option<[usize; 2]>,
    start: usize,
    end: usize,
}
struct CollisionIndex {
    nodes: Vec<CollisionNode>,
    ids: Vec<usize>,
}
impl CollisionIndex {
    fn new(v: &[[f64; 3]], t: &[[usize; 3]]) -> Result<Self, &'static str> {
        if t.is_empty() {
            return Err("empty collision index");
        }
        if t.iter().flatten().any(|&i| i >= v.len()) || v.iter().flatten().any(|x| !x.is_finite()) {
            return Err("invalid collision index input");
        }
        let boxes: Vec<_> = t
            .iter()
            .map(|tri| {
                let p = tri.map(|i| v[i]);
                (
                    std::array::from_fn::<_, 3, _>(|k| p[0][k].min(p[1][k]).min(p[2][k])),
                    std::array::from_fn::<_, 3, _>(|k| p[0][k].max(p[1][k]).max(p[2][k])),
                )
            })
            .collect();
        let mut out = Self {
            nodes: Vec::new(),
            ids: (0..t.len()).collect(),
        };
        out.build_node(&boxes, 0, t.len());
        Ok(out)
    }
    fn build_node(&mut self, boxes: &[([f64; 3], [f64; 3])], start: usize, end: usize) -> usize {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &id in &self.ids[start..end] {
            for k in 0..3 {
                lo[k] = lo[k].min(boxes[id].0[k]);
                hi[k] = hi[k].max(boxes[id].1[k]);
            }
        }
        let node = self.nodes.len();
        self.nodes.push(CollisionNode {
            lo,
            hi,
            children: None,
            start,
            end,
        });
        if end - start > 8 {
            let axis = (0..3)
                .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
                .unwrap();
            self.ids[start..end].sort_unstable_by(|&a, &b| {
                let center = |i: usize| boxes[i].0[axis] * 0.5 + boxes[i].1[axis] * 0.5;
                center(a).total_cmp(&center(b)).then(a.cmp(&b))
            });
            let mid = start + (end - start) / 2;
            let a = self.build_node(boxes, start, mid);
            let b = self.build_node(boxes, mid, end);
            self.nodes[node].children = Some([a, b]);
        }
        node
    }
    fn candidates(&self, p: [f64; 3], margin: f64) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            let n = self.nodes[i];
            if (0..3).any(|k| p[k] < n.lo[k] - margin || p[k] > n.hi[k] + margin) {
                continue;
            }
            if let Some(children) = n.children {
                stack.extend(children);
            } else {
                out.extend_from_slice(&self.ids[n.start..n.end]);
            }
        }
        out
    }
}
#[cfg(test)]
#[test]
fn collision_index_preserves_sub_f32_triangles() {
    let v = [[80., 0., 0.], [80. + 1e-8, 0., 0.], [80., 1e-8, 0.]];
    let t = vec![[0, 1, 2]; 17];
    let index = CollisionIndex::new(&v, &t).unwrap();
    assert_eq!(index.candidates(v[0], 0.).len(), 17);
    assert!(index.candidates([81., 0., 0.], 0.).is_empty());
}

impl CollisionIndex {
    fn ray_candidates(&self, o: [f64; 3], d: [f64; 3]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            let n = self.nodes[i];
            let mut near = 0.0_f64;
            let mut far = f64::INFINITY;
            let mut hit = true;
            for k in 0..3 {
                if d[k] == 0. {
                    if o[k] < n.lo[k] || o[k] > n.hi[k] {
                        hit = false;
                        break;
                    }
                } else {
                    let a = (n.lo[k] - o[k]) / d[k];
                    let b = (n.hi[k] - o[k]) / d[k];
                    near = near.max(a.min(b));
                    far = far.min(a.max(b));
                }
            }
            if !hit || near > far {
                continue;
            }
            if let Some(children) = n.children {
                stack.extend(children);
            } else {
                out.extend_from_slice(&self.ids[n.start..n.end]);
            }
        }
        out
    }
}
fn ray_triangle(o: [f64; 3], d: [f64; 3], p: [[f64; 3]; 3]) -> Option<f64> {
    let sub = |a: [f64; 3], b: [f64; 3]| std::array::from_fn::<_, 3, _>(|k| a[k] - b[k]);
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let e = sub(p[1], p[0]);
    let f = sub(p[2], p[0]);
    let h = cross(d, f);
    let det = dot(e, h);
    if det == 0. || !det.is_finite() {
        return None;
    }
    let s = sub(o, p[0]);
    let u = dot(s, h) / det;
    let q = cross(s, e);
    let v = dot(d, q) / det;
    let t = dot(f, q) / det;
    if u >= 0. && v >= 0. && u + v <= 1. && t >= 0. && t.is_finite() {
        Some(t)
    } else {
        None
    }
}
#[cfg(test)]
#[test]
fn collision_ray_hits_tiny_triangle() {
    let p = [[80., 0., 0.], [80. + 1e-8, 0., 0.], [80., 1e-8, 0.]];
    assert_eq!(
        ray_triangle([80. + 2e-9, 2e-9, 1.], [0., 0., -1.], p),
        Some(1.)
    );
    assert_eq!(ray_triangle([81., 0., 1.], [0., 0., -1.], p), None);
}

// A nonzero rounded triangle may still face away from the original surface.
fn preserves_orientation(before: [f64; 3], after: [f64; 3]) -> bool {
    let alignment: f64 = before.iter().zip(after).map(|(a, b)| a * b).sum();
    alignment.is_finite() && alignment > 0.
}

#[cfg(test)]
#[test]
fn rounding_can_reverse_a_triangle_without_collapsing_it() {
    // At 2^24, f32 rounds consecutive odd offsets to the nearest even mantissa.
    let x = 16_777_216_f64;
    let points = [[x, x], [x + 3., x + 2.], [x + 5., x + 3.]];
    let normal = |[a, b, c]: [[f64; 2]; 3]| {
        [
            0.,
            0.,
            (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]),
        ]
    };
    let original = normal(points);
    let rounded = normal(points.map(|v| v.map(|coordinate| coordinate as f32 as f64)));
    assert_eq!(original[2], -1.);
    assert_eq!(rounded[2], 8.);
    assert!(!preserves_orientation(original, rounded));
    assert!(preserves_orientation(original, original));
    assert!(!preserves_orientation(original, [1., 0., 0.]));
}
