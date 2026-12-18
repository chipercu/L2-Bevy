use super::{polygon::Polygon, triangulation::boundary_fan};
#[cfg(test)]
mod precision_tests;

/// Caller selects solid surfaces; legacy collision flags are not interpreted here.
pub fn convex_triangles(p: &Polygon) -> Option<Vec<[[f64; 3]; 3]>> {
    let (vertices, triangles) = boundary_fan(p, 1e-8)?;
    Some(
        triangles
            .into_iter()
            .map(|t| t.map(|i| vertices[i as usize]))
            .collect(),
    )
}

/// Derived static triangle queries. Inclusion is explicit, never inferred from material flags.
#[derive(Clone, Copy, Debug)]
pub struct Triangle {
    pub vertices: [[f64; 3]; 3],
    pub material: i32,
}
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub distance: f64,
    pub triangle: usize,
    pub material: i32,
    pub position: [f64; 3],
}
#[derive(Debug)]
struct Node {
    bounds: [[f64; 3]; 2],
    range: std::ops::Range<usize>,
    children: Option<[usize; 2]>,
}
pub struct CollisionMesh {
    triangles: Vec<Triangle>,
    order: Vec<usize>,
    nodes: Vec<Node>,
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
impl CollisionMesh {
    pub fn from_meshes(
        meshes: &super::edit::RebuiltMeshes,
        include: impl Fn(i32) -> bool,
        limit: usize,
    ) -> Result<Self, &'static str> {
        let mut triangles = Vec::new();
        for (&material, m) in meshes {
            if !include(material) {
                continue;
            }
            if m.indices.len() % 3 != 0 {
                return Err("invalid indices");
            }
            for t in m.indices.chunks_exact(3) {
                if triangles.len() >= limit.min(1_000_000) {
                    return Err("collision triangle limit");
                }
                let mut vertices = [[0.; 3]; 3];
                for (v, &i) in vertices.iter_mut().zip(t) {
                    *v = m
                        .positions
                        .get(i as usize)
                        .ok_or("invalid index")?
                        .map(f64::from);
                }
                if !vertices.iter().flatten().all(|v| v.is_finite()) {
                    return Err("invalid vertex");
                }
                let n = cross(sub(vertices[1], vertices[0]), sub(vertices[2], vertices[0]));
                if dot(n, n) == 0. {
                    return Err("degenerate collision triangle");
                }
                triangles.push(Triangle { vertices, material });
            }
        }
        let mut out = Self {
            order: (0..triangles.len()).collect(),
            triangles,
            nodes: Vec::new(),
        };
        if !out.order.is_empty() {
            out.build(0, out.order.len());
        }
        Ok(out)
    }
    pub fn len(&self) -> usize {
        self.triangles.len()
    }
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }
    fn build(&mut self, start: usize, end: usize) -> usize {
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for &id in &self.order[start..end] {
            for p in self.triangles[id].vertices {
                for a in 0..3 {
                    bounds[0][a] = bounds[0][a].min(p[a]);
                    bounds[1][a] = bounds[1][a].max(p[a]);
                }
            }
        }
        let id = self.nodes.len();
        self.nodes.push(Node {
            bounds,
            range: start..end,
            children: None,
        });
        if end - start > 8 {
            let axis = (0..3)
                .max_by(|&a, &b| {
                    (bounds[1][a] - bounds[0][a]).total_cmp(&(bounds[1][b] - bounds[0][b]))
                })
                .unwrap();
            let triangles = &self.triangles;
            self.order[start..end].sort_unstable_by(|&a, &b| {
                let center = |i: usize| triangles[i].vertices.iter().map(|p| p[axis]).sum::<f64>();
                center(a).total_cmp(&center(b)).then(a.cmp(&b))
            });
            let mid = start + (end - start) / 2;
            let left = self.build(start, mid);
            let right = self.build(mid, end);
            self.nodes[id].children = Some([left, right]);
        }
        id
    }
    /// Two-sided nearest ray hit, normalized direction, bounded traversal. Budget exhaustion is an error, not a miss.
    pub fn raycast(
        &self,
        origin: [f64; 3],
        direction: [f64; 3],
        max: f64,
        mut budget: usize,
    ) -> Result<Option<Hit>, &'static str> {
        let len = direction[0].hypot(direction[1]).hypot(direction[2]);
        if !origin.iter().all(|v| v.is_finite())
            || !len.is_finite()
            || len == 0.
            || !max.is_finite()
            || max < 0.
        {
            return Err("invalid ray");
        }
        let d = direction.map(|v| v / len);
        let mut best: Option<Hit> = None;
        let mut stack = Vec::new();
        if !self.nodes.is_empty() {
            stack.push(0);
        }
        while let Some(id) = stack.pop() {
            budget = budget.checked_sub(1).ok_or("collision query budget")?;
            let node = &self.nodes[id];
            let cap = best.map_or(max, |h| h.distance);
            if !slab(node.bounds, origin, d, cap) {
                continue;
            }
            if let Some([a, b]) = node.children {
                stack.push(b);
                stack.push(a);
                continue;
            }
            for &i in &self.order[node.range.clone()] {
                budget = budget.checked_sub(1).ok_or("collision query budget")?;
                let t = &self.triangles[i];
                let [a, b, c] = t.vertices;
                let basis = |a, b, c| {
                    let e = sub(b, a);
                    let f = sub(c, a);
                    let p = cross(d, f);
                    let det = dot(e, p);
                    (det.abs() > 1e-12 * dot(e, e).sqrt() * dot(f, f).sqrt())
                        .then_some((a, e, f, p, det))
                };
                // At the sharp tip of a sliver even a perpendicular ray
                // can fail the relative test. Retry opposite the longest
                // edge to minimize the product of the two basis lengths.
                let Some((a, e, f, p, det)) = basis(a, b, c).or_else(|| {
                    let squared = |x, y| {
                        let v = sub(x, y);
                        dot(v, v)
                    };
                    let ab = squared(a, b);
                    let ac = squared(a, c);
                    if squared(b, c) >= ab.max(ac) {
                        None
                    } else if ab >= ac {
                        basis(c, a, b)
                    } else {
                        basis(b, c, a)
                    }
                }) else {
                    continue;
                };
                let s = sub(origin, a);
                let u = dot(s, p) / det;
                if !(0. ..=1.).contains(&u) {
                    continue;
                }
                let q = cross(s, e);
                let v = dot(d, q) / det;
                if v < 0. || u + v > 1. {
                    continue;
                }
                let distance = dot(f, q) / det;
                if !distance.is_finite()
                    || distance < 0.
                    || distance > max
                    || best.is_some_and(|h| {
                        distance > h.distance || (distance == h.distance && i >= h.triangle)
                    })
                {
                    continue;
                }
                best = Some(Hit {
                    distance,
                    triangle: i,
                    material: t.material,
                    position: std::array::from_fn(|a| origin[a] + d[a] * distance),
                });
            }
        }
        Ok(best)
    }
}
fn slab(bounds: [[f64; 3]; 2], o: [f64; 3], d: [f64; 3], max: f64) -> bool {
    let (mut lo, mut hi) = (0f64, max);
    for a in 0..3 {
        if d[a] == 0. {
            if o[a] < bounds[0][a] || o[a] > bounds[1][a] {
                return false;
            }
            continue;
        }
        let x = (bounds[0][a] - o[a]) / d[a];
        let y = (bounds[1][a] - o[a]) / d[a];
        lo = lo.max(x.min(y));
        hi = hi.min(x.max(y));
        if lo > hi {
            return false;
        }
    }
    true
}
#[cfg(test)]
#[test]
fn nearest_and_budget() {
    use super::{edit::RebuiltMeshes, mesh::RenderBuffers};
    let mut meshes = RebuiltMeshes::new();
    let mut m = RenderBuffers::default();
    for y in 0..20 {
        let i = m.positions.len() as u32;
        m.positions
            .extend([[0., y as f32, 0.], [1., y as f32, 0.], [0., y as f32, 1.]]);
        m.indices.extend([i, i + 1, i + 2]);
    }
    meshes.insert(-7, m);
    let c = CollisionMesh::from_meshes(&meshes, |_| true, 20).unwrap();
    let h = c
        .raycast([0.2, 25., 0.2], [0., -2., 0.], 30., 100)
        .unwrap()
        .unwrap();
    assert_eq!(h.distance, 6.);
    assert_eq!(h.material, -7);
    assert!(
        c.raycast([2., 25., 2.], [0., -1., 0.], 30., 100)
            .unwrap()
            .is_none()
    );
    assert!(c.raycast([0.2, 25., 0.2], [0., -1., 0.], 30., 0).is_err());
    assert!(
        CollisionMesh::from_meshes(&meshes, |_| false, 0)
            .unwrap()
            .is_empty()
    );
}

/// Conservative broad-phase candidates for a vertical capsule, in local meters.
/// This is NOT a narrow-phase overlap or continuous sweep.
impl CollisionMesh {
    pub fn capsule_candidates(
        &self,
        center: [f64; 3],
        half_segment: f64,
        radius: f64,
        mut budget: usize,
    ) -> Result<Vec<usize>, &'static str> {
        if !center.iter().all(|v| v.is_finite())
            || !half_segment.is_finite()
            || half_segment < 0.
            || !radius.is_finite()
            || radius <= 0.
        {
            return Err("invalid capsule");
        }
        let extent = [radius, half_segment + radius, radius];
        let bounds: [[f64; 3]; 2] = [
            std::array::from_fn(|i| center[i] - extent[i]),
            std::array::from_fn(|i| center[i] + extent[i]),
        ];
        if !bounds.iter().flatten().all(|v| v.is_finite()) {
            return Err("capsule overflow");
        }
        let overlap =
            |b: [[f64; 3]; 2]| (0..3).all(|i| b[0][i] <= bounds[1][i] && b[1][i] >= bounds[0][i]);
        let mut stack = Vec::new();
        let mut result = Vec::new();
        if !self.nodes.is_empty() {
            stack.push(0);
        }
        while let Some(id) = stack.pop() {
            budget = budget.checked_sub(1).ok_or("collision query budget")?;
            let node = &self.nodes[id];
            if !overlap(node.bounds) {
                continue;
            }
            if let Some([a, b]) = node.children {
                stack.extend([b, a]);
                continue;
            }
            for &i in &self.order[node.range.clone()] {
                budget = budget.checked_sub(1).ok_or("collision query budget")?;
                let v = self.triangles[i].vertices;
                let b = [
                    std::array::from_fn(|a| v[0][a].min(v[1][a]).min(v[2][a])),
                    std::array::from_fn(|a| v[0][a].max(v[1][a]).max(v[2][a])),
                ];
                if overlap(b) {
                    result.push(i);
                }
            }
        }
        result.sort_unstable();
        Ok(result)
    }
    pub fn triangle(&self, id: usize) -> Option<&Triangle> {
        self.triangles.get(id)
    }
    /// Downward diagnostic surface query. Winding is preserved; no walkability inference.
    pub fn ground(
        &self,
        origin: [f64; 3],
        distance: f64,
        budget: usize,
    ) -> Result<Option<(Hit, [f64; 3])>, &'static str> {
        let Some(hit) = self.raycast(origin, [0., -1., 0.], distance, budget)? else {
            return Ok(None);
        };
        let [a, b, c] = self.triangles[hit.triangle].vertices;
        let n = cross(sub(b, a), sub(c, a));
        let len = n[0].hypot(n[1]).hypot(n[2]);
        Ok(Some((hit, n.map(|v| v / len))))
    }
}
#[cfg(test)]
#[test]
fn capsule_broad_phase_and_ground() {
    use super::{edit::RebuiltMeshes, mesh::RenderBuffers};
    let mut m = RebuiltMeshes::new();
    m.insert(
        1,
        RenderBuffers {
            positions: vec![[0., 0., 0.], [0., 0., 2.], [2., 0., 0.]],
            indices: vec![0, 1, 2],
            ..Default::default()
        },
    );
    let c = CollisionMesh::from_meshes(&m, |_| true, 1).unwrap();
    assert_eq!(
        c.capsule_candidates([0.5, 1., 0.5], 0.5, 0.5, 10).unwrap(),
        vec![0]
    );
    assert!(
        c.capsule_candidates([5., 1., 5.], 0.5, 0.5, 10)
            .unwrap()
            .is_empty()
    );
    assert!(c.capsule_candidates([0.; 3], 1., 1., 0).is_err());
    let (h, n) = c.ground([0.5, 2., 0.5], 3., 10).unwrap().unwrap();
    assert_eq!(h.distance, 2.);
    assert_eq!(n, [0., 1., 0.]);
}

/// Closest points on two closed segments, including degenerate segments.
fn segment_pair(p: [f64; 3], q: [f64; 3], a: [f64; 3], b: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let u = sub(q, p);
    let v = sub(b, a);
    let w = sub(p, a);
    let aa = dot(u, u);
    let bb = dot(u, v);
    let cc = dot(v, v);
    let dd = dot(u, w);
    let ee = dot(v, w);
    let det = aa * cc - bb * bb;
    let mut s = if det > 1e-14 * aa * cc {
        ((bb * ee - cc * dd) / det).clamp(0., 1.)
    } else {
        0.
    };
    let t = if cc > 0. {
        ((bb * s + ee) / cc).clamp(0., 1.)
    } else {
        0.
    };
    if aa > 0. {
        s = ((bb * t - dd) / aa).clamp(0., 1.);
    }
    (
        std::array::from_fn(|i| p[i] + s * u[i]),
        std::array::from_fn(|i| a[i] + t * v[i]),
    )
}
fn closest_triangle(p: [f64; 3], v: [[f64; 3]; 3]) -> [f64; 3] {
    let [a, b, c] = v;
    let e = sub(b, a);
    let f = sub(c, a);
    let n = cross(e, f);
    let nn = dot(n, n);
    let d = dot(sub(p, a), n) / nn;
    let projected = std::array::from_fn(|i| p[i] - d * n[i]);
    if inside(projected, v, n) {
        return projected;
    }
    let mut best = a;
    let mut dist = f64::INFINITY;
    for (a, b) in [(a, b), (b, c), (c, a)] {
        let (_, q) = segment_pair(p, p, a, b);
        let delta = sub(p, q);
        let ds = dot(delta, delta);
        if ds < dist {
            dist = ds;
            best = q;
        }
    }
    best
}
fn inside(p: [f64; 3], v: [[f64; 3]; 3], n: [f64; 3]) -> bool {
    (0..3).all(|i| dot(cross(sub(v[(i + 1) % 3], v[i]), sub(p, v[i])), n) >= 0.)
}
fn segment_triangle(p: [f64; 3], q: [f64; 3], v: [[f64; 3]; 3]) -> ([f64; 3], [f64; 3]) {
    let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
    let d = sub(q, p);
    let den = dot(n, d);
    if den != 0. {
        let t = dot(n, sub(v[0], p)) / den;
        if (0. ..=1.).contains(&t) {
            let x = std::array::from_fn(|i| p[i] + t * d[i]);
            if inside(x, v, n) {
                return (x, x);
            }
        }
    }
    let mut best = (p, closest_triangle(p, v));
    let mut dist = dot(sub(best.0, best.1), sub(best.0, best.1));
    for pair in std::iter::once((q, closest_triangle(q, v)))
        .chain((0..3).map(|i| segment_pair(p, q, v[i], v[(i + 1) % 3])))
    {
        let delta = sub(pair.0, pair.1);
        let ds = dot(delta, delta);
        if ds < dist {
            best = pair;
            dist = ds;
        }
    }
    best
}
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub triangle: usize,
    pub material: i32,
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub penetration: f64,
}
impl CollisionMesh {
    /// Static vertical capsule overlap; not a continuous sweep.
    pub fn capsule_contacts(
        &self,
        center: [f64; 3],
        half: f64,
        radius: f64,
        budget: usize,
    ) -> Result<Vec<Contact>, &'static str> {
        let candidates = self.capsule_candidates(center, half, radius, budget)?;
        let mut p = center;
        let mut q = center;
        p[1] -= half;
        q[1] += half;
        let mut out = Vec::new();
        for id in candidates {
            let t = self.triangles[id];
            let (a, b) = segment_triangle(p, q, t.vertices);
            let delta = sub(a, b);
            let distance = delta[0].hypot(delta[1]).hypot(delta[2]);
            if distance > radius {
                continue;
            }
            let normal = if distance > 0. {
                delta.map(|v| v / distance)
            } else {
                let n = cross(
                    sub(t.vertices[1], t.vertices[0]),
                    sub(t.vertices[2], t.vertices[0]),
                );
                let len = n[0].hypot(n[1]).hypot(n[2]);
                let sign = if dot(sub(center, b), n) < 0. { -1. } else { 1. };
                n.map(|v| sign * v / len)
            };
            out.push(Contact {
                triangle: id,
                material: t.material,
                point: b,
                normal,
                penetration: radius - distance,
            });
        }
        Ok(out)
    }
}
/// Remove motion directed into a contact plane. Caller must perform a sweep before moving.
pub fn slide_delta(delta: [f64; 3], normal: [f64; 3]) -> Result<[f64; 3], &'static str> {
    let len = normal[0].hypot(normal[1]).hypot(normal[2]);
    if !delta.iter().all(|v| v.is_finite()) || !len.is_finite() || len == 0. {
        return Err("invalid contact");
    }
    let n = normal.map(|v| v / len);
    let into = dot(delta, n).min(0.);
    let result = std::array::from_fn(|i| delta[i] - into * n[i]);
    if !result.iter().all(|v| v.is_finite()) {
        return Err("motion overflow");
    }
    Ok(result)
}
#[cfg(test)]
#[test]
fn narrow_phase_and_slide() {
    use super::{edit::RebuiltMeshes, mesh::RenderBuffers};
    let mut m = RebuiltMeshes::new();
    m.insert(
        1,
        RenderBuffers {
            positions: vec![[0., 0., 0.], [0., 0., 2.], [2., 0., 0.]],
            indices: vec![0, 1, 2],
            ..Default::default()
        },
    );
    let c = CollisionMesh::from_meshes(&m, |_| true, 1).unwrap();
    let contacts = c.capsule_contacts([0.5, 0.75, 0.5], 0.5, 0.5, 10).unwrap();
    assert_eq!(contacts.len(), 1);
    assert!((contacts[0].penetration - 0.25).abs() < 1e-10);
    assert_eq!(contacts[0].normal, [0., 1., 0.]);
    assert!(
        c.capsule_contacts([1.9, 0.2, 1.9], 0., 0.3, 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        slide_delta([2., -3., 1.], [0., 1., 0.]).unwrap(),
        [2., 0., 1.]
    );
}

/// Conservative advancement against static triangles. Fraction is a safe lower
/// bound, not an exact time of impact. Exhaustion never reports clear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sweep {
    Clear,
    Blocked { fraction: f64, triangle: usize },
    Unresolved { fraction: f64 },
}
impl CollisionMesh {
    pub fn sweep_capsule(
        &self,
        center: [f64; 3],
        half: f64,
        radius: f64,
        delta: [f64; 3],
        mut budget: usize,
    ) -> Result<Sweep, &'static str> {
        if !center.iter().chain(&delta).all(|v| v.is_finite())
            || !half.is_finite()
            || half < 0.
            || !radius.is_finite()
            || radius <= 0.
        {
            return Err("invalid sweep");
        }
        let speed = delta[0].hypot(delta[1]).hypot(delta[2]);
        if !speed.is_finite() {
            return Err("sweep overflow");
        }
        let end: [f64; 3] = std::array::from_fn(|i| center[i] + delta[i]);
        let extent = [radius, half + radius, radius];
        let bounds: [[f64; 3]; 2] = [
            std::array::from_fn(|i| center[i].min(end[i]) - extent[i]),
            std::array::from_fn(|i| center[i].max(end[i]) + extent[i]),
        ];
        if !bounds.iter().flatten().all(|v| v.is_finite()) {
            return Err("sweep overflow");
        }
        let mut stack = Vec::new();
        let mut candidates = Vec::new();
        if !self.nodes.is_empty() {
            stack.push(0);
        }
        while let Some(id) = stack.pop() {
            budget = budget.checked_sub(1).ok_or("sweep budget")?;
            let n = &self.nodes[id];
            if !(0..3).all(|i| n.bounds[0][i] <= bounds[1][i] && n.bounds[1][i] >= bounds[0][i]) {
                continue;
            }
            if let Some([a, b]) = n.children {
                stack.extend([b, a]);
            } else {
                candidates.extend_from_slice(&self.order[n.range.clone()]);
            }
        }
        let mut fraction = 0.;
        for _ in 0..128 {
            let mut advance = f64::INFINITY;
            let mut p = std::array::from_fn(|i| center[i] + fraction * delta[i]);
            let mut q = p;
            p[1] -= half;
            q[1] += half;
            for &id in &candidates {
                if budget == 0 {
                    return Ok(Sweep::Unresolved { fraction });
                }
                budget -= 1;
                let vertices = self.triangles[id].vertices;
                // A triangle is contained in its supporting plane. If the entire
                // swept capsule stays outside that plane (including exact tangency),
                // no edge or vertex of this triangle can obstruct the motion.
                let n = cross(sub(vertices[1], vertices[0]), sub(vertices[2], vertices[0]));
                let norm = n[0].hypot(n[1]).hypot(n[2]);
                if norm > 0. && norm.is_finite() {
                    let unit = n.map(|v| v / norm);
                    let a = dot(sub(p, vertices[0]), unit);
                    let b = dot(sub(q, vertices[0]), unit);
                    let shift = dot(delta, unit) * (1. - fraction);
                    let lo = a.min(b) + shift.min(0.);
                    let hi = a.max(b) + shift.max(0.);
                    if lo >= radius - 1e-12 || hi <= -radius + 1e-12 {
                        continue;
                    }
                }
                let (a, b) = segment_triangle(p, q, vertices);
                let d = sub(a, b);
                let distance = d[0].hypot(d[1]).hypot(d[2]);
                let gap = distance - radius;
                // Distance between convex sets under translation is convex. The current
                // separating direction bounds future closure, including tangent motion.
                if distance == 0. || gap < -1e-7 {
                    return Ok(Sweep::Blocked {
                        fraction,
                        triangle: id,
                    });
                }
                let closing = -dot(d, delta) / distance;
                if closing <= 0. {
                    continue;
                }
                if gap <= 1e-7 {
                    return Ok(Sweep::Blocked {
                        fraction,
                        triangle: id,
                    });
                }
                advance = advance.min(gap / closing);
            }
            if speed == 0. || advance > 1. - fraction {
                return Ok(Sweep::Clear);
            }
            let next = fraction + 0.9 * advance;
            if next <= fraction {
                return Ok(Sweep::Unresolved { fraction });
            }
            fraction = next.min(1.);
        }
        Ok(Sweep::Unresolved { fraction })
    }
}
#[cfg(test)]
#[test]
fn sweep_thin_wall() {
    use super::{edit::RebuiltMeshes, mesh::RenderBuffers};
    let mut m = RebuiltMeshes::new();
    m.insert(
        1,
        RenderBuffers {
            positions: vec![[0., -10., -10.], [0., 10., -10.], [0., 0., 10.]],
            indices: vec![0, 1, 2],
            ..Default::default()
        },
    );
    let c = CollisionMesh::from_meshes(&m, |_| true, 1).unwrap();
    assert!(
        matches!(c.sweep_capsule([-5.,0.,0.],0.5,0.5,[10.,0.,0.],1000).unwrap(),Sweep::Blocked{fraction,..} if (fraction-0.45).abs()<1e-6)
    );
    assert_eq!(
        c.sweep_capsule([-5., 0., 0.], 0.5, 0.5, [-10., 0., 0.], 1000)
            .unwrap(),
        Sweep::Clear
    );
    assert!(
        c.sweep_capsule([-5., 0., 0.], 0.5, 0.5, [10., 0., 0.], 0)
            .is_err()
    );
}

/// Project against multiple contact planes without reintroducing inward motion.
/// Conservative fallback to zero when the iteration cap is reached.
pub fn constrain_motion(
    mut delta: [f64; 3],
    normals: &[[f64; 3]],
    iterations: usize,
) -> Result<[f64; 3], &'static str> {
    if !delta.iter().all(|v| v.is_finite()) || normals.len() > 256 {
        return Err("invalid motion");
    }
    let mut unit = Vec::new();
    for &n in normals {
        let len = n[0].hypot(n[1]).hypot(n[2]);
        if !len.is_finite() || len == 0. {
            return Err("invalid normal");
        }
        unit.push(n.map(|v| v / len));
    }
    for _ in 0..iterations.min(64) {
        for &n in &unit {
            delta = slide_delta(delta, n)?;
        }
        if unit.iter().all(|&n| dot(delta, n) >= -1e-10) {
            return Ok(delta);
        }
    }
    if unit.iter().all(|&n| dot(delta, n) >= -1e-10) {
        Ok(delta)
    } else {
        Ok([0.; 3])
    }
}
pub fn walkable(normal: [f64; 3], max_slope_radians: f64) -> Result<bool, &'static str> {
    let len = normal[0].hypot(normal[1]).hypot(normal[2]);
    if !len.is_finite()
        || len == 0.
        || !(0. ..=std::f64::consts::FRAC_PI_2).contains(&max_slope_radians)
    {
        return Err("invalid slope");
    }
    Ok(normal[1] / len >= max_slope_radians.cos())
}
impl CollisionMesh {
    pub fn estimated_bytes(&self) -> u64 {
        (self.triangles.capacity() * std::mem::size_of::<Triangle>()
            + self.order.capacity() * std::mem::size_of::<usize>()
            + self.nodes.capacity() * std::mem::size_of::<Node>()) as u64
    }
}
#[cfg(test)]
#[test]
fn contact_constraints() {
    assert_eq!(
        constrain_motion([-1., -2., 3.], &[[1., 0., 0.], [0., 1., 0.]], 8).unwrap(),
        [0., 0., 3.]
    );
    assert!(walkable([0., 1., 0.], 0.7).unwrap());
    assert!(!walkable([1., 0., 0.], 0.7).unwrap());
    assert!(constrain_motion([1.; 3], &[[0.; 3]], 8).is_err());
}

impl CollisionMesh {
    /// Diagnostic canonical solid geometry, not a production collision policy.
    /// Material provenance is unavailable in BSPIDX01; use sentinel -1.
    pub fn from_canonical_bytes(bytes: &[u8], limit: usize) -> Result<Self, &'static str> {
        let (v, t) =
            super::mixed::contacts::decode_indexed(bytes, 1_000_000, limit.min(1_000_000))?;
        if t.is_empty() {
            return Err("empty canonical collision");
        }
        let mut triangles = Vec::with_capacity(t.len());
        let mut edges = std::collections::BTreeMap::new();
        for ids in t {
            let vertices = ids.map(|i| v[i]);
            let n = cross(sub(vertices[1], vertices[0]), sub(vertices[2], vertices[0]));
            let area = n[0].hypot(n[1]).hypot(n[2]);
            if !area.is_finite() || area == 0. {
                return Err("invalid canonical triangle");
            }
            for j in 0..3 {
                if edges.insert((ids[j], ids[(j + 1) % 3]), ()).is_some() {
                    return Err("duplicate canonical edge");
                }
            }
            triangles.push(Triangle {
                vertices,
                material: -1,
            });
        }
        if edges.keys().any(|&(a, b)| !edges.contains_key(&(b, a))) {
            return Err("open canonical collision");
        }
        let mut out = Self {
            order: (0..triangles.len()).collect(),
            triangles,
            nodes: Vec::new(),
        };
        out.build(0, out.order.len());
        Ok(out)
    }
}
#[cfg(test)]
#[test]
fn canonical_collision_preserves_f64() {
    let v = [
        [100., 0., 0.],
        [100. + 1e-10, 0., 0.],
        [100., 1., 0.],
        [100., 0., 1.],
    ];
    let mut b = b"BSPIDX01".to_vec();
    b.extend(4u32.to_le_bytes());
    b.extend(4u32.to_le_bytes());
    for p in v {
        for x in p {
            b.extend(f64::to_le_bytes(x));
        }
    }
    for t in [[0u32, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]] {
        for i in t {
            b.extend(i.to_le_bytes());
        }
    }
    let c = CollisionMesh::from_canonical_bytes(&b, 4).unwrap();
    assert_eq!(c.len(), 4);
    assert_eq!(c.triangle(0).unwrap().vertices[2], v[1]);
    assert!(CollisionMesh::from_canonical_bytes(&b, 3).is_err());
    assert!(CollisionMesh::from_canonical_bytes(&b[..b.len() - 1], 4).is_err());
}

impl CollisionMesh {
    pub fn bounds(&self) -> Option<[[f64; 3]; 2]> {
        self.nodes.first().map(|n| n.bounds)
    }
}

impl CollisionMesh {
    /// Explicitly selected open surfaces; never implies solid occupancy.
    /// The caller must establish collision policy before supplying triangles.
    pub fn from_open_triangles(
        triangles: Vec<Triangle>,
        limit: usize,
    ) -> Result<Self, &'static str> {
        if triangles.len() > limit.min(1_000_000) {
            return Err("collision triangle limit");
        }
        for t in &triangles {
            if !t.vertices.iter().flatten().all(|v| v.is_finite()) {
                return Err("invalid vertex");
            }
            let [a, b, c] = t.vertices;
            let n = cross(sub(b, a), sub(c, a));
            let area = n[0].hypot(n[1]).hypot(n[2]);
            if !area.is_finite() || area == 0. {
                return Err("invalid open triangle");
            }
        }
        let mut out = Self {
            order: (0..triangles.len()).collect(),
            triangles,
            nodes: Vec::new(),
        };
        if !out.order.is_empty() {
            out.build(0, out.order.len());
        }
        Ok(out)
    }
}

#[cfg(test)]
#[test]
fn explicit_open_surface_collision() {
    let t = Triangle {
        vertices: [[0., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        material: 7,
    };
    let mesh = CollisionMesh::from_open_triangles(vec![t], 1).unwrap();
    for (origin, direction) in [
        ([-1., 0.2, 0.2], [1., 0., 0.]),
        ([1., 0.2, 0.2], [-1., 0., 0.]),
    ] {
        let hit = mesh.raycast(origin, direction, 2., 100).unwrap().unwrap();
        assert!((hit.distance - 1.).abs() < 1e-10);
    }
    assert!(
        CollisionMesh::from_open_triangles(
            vec![Triangle {
                vertices: [[0.; 3]; 3],
                material: 7
            }],
            1
        )
        .is_err()
    );
}

impl CollisionMesh {
    /// Diagnostic CSV selection by exact original flags. Empty selection blocks nothing.
    pub fn from_surface_csv(
        csv: &str,
        include: impl Fn(u32) -> bool,
        limit: usize,
    ) -> Result<Self, &'static str> {
        let mut lines = csv.lines();
        if lines.next()
            != Some("brush_ref,polygon_index,material_ref,flags_hex,ax,ay,az,bx,by,bz,cx,cy,cz")
        {
            return Err("invalid surface header");
        }
        let mut triangles = Vec::new();
        for (row, line) in lines.enumerate() {
            if row >= limit.min(1_000_000) {
                return Err("surface row limit");
            }
            let fields: Vec<_> = line.split(',').collect();
            if fields.len() != 13 {
                return Err("invalid surface row");
            }
            let flags = u32::from_str_radix(fields[3], 16).map_err(|_| "invalid surface flags")?;
            let material = fields[2]
                .parse::<i32>()
                .map_err(|_| "invalid surface material")?;
            let mut vertices = [[0.; 3]; 3];
            for i in 0..9 {
                vertices[i / 3][i % 3] = fields[4 + i]
                    .parse::<f64>()
                    .map_err(|_| "invalid surface coordinate")?;
            }
            if include(flags) {
                triangles.push(Triangle { vertices, material });
            }
        }
        Self::from_open_triangles(triangles, limit)
    }
}
#[cfg(test)]
#[test]
fn surface_csv_explicit_selection() {
    let csv = "brush_ref,polygon_index,material_ref,flags_hex,ax,ay,az,bx,by,bz,cx,cy,cz\n1,0,7,08000109,0,0,0,0,1,0,0,0,1\n";
    assert_eq!(
        CollisionMesh::from_surface_csv(csv, |_| false, 1)
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        CollisionMesh::from_surface_csv(csv, |f| f == 0x08000109, 1)
            .unwrap()
            .len(),
        1
    );
    assert!(CollisionMesh::from_surface_csv(csv, |_| true, 0).is_err());
}

#[cfg(test)]
#[test]
fn tangent_floor_sweep_preserves_speed() {
    let mesh = CollisionMesh::from_open_triangles(
        vec![
            Triangle {
                vertices: [[-10., 0., -10.], [-10., 0., 10.], [10., 0., 10.]],
                material: 1,
            },
            Triangle {
                vertices: [[-10., 0., -10.], [10., 0., 10.], [10., 0., -10.]],
                material: 1,
            },
        ],
        2,
    )
    .unwrap();
    assert_eq!(
        mesh.sweep_capsule([-1., 0.85, 0.], 0.55, 0.30, [3., 0., 0.], 1000)
            .unwrap(),
        Sweep::Clear
    );
    assert!(matches!(
        mesh.sweep_capsule([-1., 0.85, 0.], 0.55, 0.30, [3., -0.1, 0.], 1000)
            .unwrap(),
        Sweep::Blocked { .. }
    ));
}

/// Enumerate exact flag groups from a validated diagnostic surface CSV.
pub fn surface_flag_groups(csv: &str, limit: usize) -> Result<Vec<u32>, &'static str> {
    let mut groups = std::collections::BTreeSet::new();
    CollisionMesh::from_surface_csv(csv, |_| false, limit)?;
    for line in csv.lines().skip(1) {
        let flags = line.split(',').nth(3).ok_or("missing flags")?;
        groups.insert(u32::from_str_radix(flags, 16).map_err(|_| "invalid flags")?);
    }
    Ok(groups.into_iter().collect())
}

/// Explicit reviewed allowlist. Unknown flag combinations remain nonblocking.
#[derive(Debug, Default, Clone)]
pub struct SurfaceCollisionPolicy {
    blocking: std::collections::BTreeSet<u32>,
}
impl SurfaceCollisionPolicy {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let mut policy = Self::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let flag = line
                .strip_prefix("block ")
                .ok_or("invalid surface policy directive")?;
            if flag.len() != 8 {
                return Err("invalid surface policy flag width");
            }
            let flag = u32::from_str_radix(flag, 16).map_err(|_| "invalid surface policy flag")?;
            if !policy.blocking.insert(flag) {
                return Err("duplicate surface policy flag");
            }
        }
        Ok(policy)
    }
    pub fn blocks(&self, flags: u32) -> bool {
        self.blocking.contains(&flags)
    }
    pub fn build(&self, csv: &str, limit: usize) -> Result<CollisionMesh, &'static str> {
        CollisionMesh::from_surface_csv(csv, |flags| self.blocks(flags), limit)
    }
}
#[cfg(test)]
#[test]
fn surface_policy_defaults_to_nonblocking() {
    assert!(!SurfaceCollisionPolicy::default().blocks(0x08000109));
    let p = SurfaceCollisionPolicy::parse("# reviewed\nblock 08000109\n").unwrap();
    assert!(p.blocks(0x08000109));
    assert!(!p.blocks(0x08000108));
    assert!(SurfaceCollisionPolicy::parse("block 08000109\nblock 08000109").is_err());
    assert!(SurfaceCollisionPolicy::parse("block all").is_err());
}

impl CollisionMesh {
    /// Versioned derived triangle stream; supports open surfaces, not solid occupancy.
    pub fn encode_collision(&self) -> Result<Vec<u8>, &'static str> {
        let count = u32::try_from(self.len()).map_err(|_| "collision count overflow")?;
        let mut bytes = b"BSPCOL01".to_vec();
        bytes.extend(count.to_le_bytes());
        for t in &self.triangles {
            bytes.extend(t.material.to_le_bytes());
            for v in t.vertices.iter().flatten() {
                bytes.extend(v.to_le_bytes());
            }
        }
        Ok(bytes)
    }
    pub fn decode_collision(bytes: &[u8], limit: usize) -> Result<Self, &'static str> {
        if bytes.len() < 12 || &bytes[..8] != b"BSPCOL01" {
            return Err("invalid collision header");
        }
        let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        if count > limit.min(1_000_000) {
            return Err("collision triangle limit");
        }
        if bytes.len() != 12 + count * 76 {
            return Err("invalid collision length");
        }
        let mut triangles = Vec::with_capacity(count);
        for row in bytes[12..].chunks_exact(76) {
            let material = i32::from_le_bytes(row[..4].try_into().unwrap());
            let mut vertices = [[0.; 3]; 3];
            for (v, b) in vertices.iter_mut().flatten().zip(row[4..].chunks_exact(8)) {
                *v = f64::from_le_bytes(b.try_into().unwrap());
            }
            triangles.push(Triangle { vertices, material });
        }
        Self::from_open_triangles(triangles, limit)
    }
}
#[cfg(test)]
#[test]
fn collision_wire_roundtrip() {
    let t = Triangle {
        vertices: [[100., 0., 0.], [100. + 1e-10, 0., 0.], [100., 1., 0.]],
        material: 17,
    };
    let mesh = CollisionMesh::from_open_triangles(vec![t], 1).unwrap();
    let bytes = mesh.encode_collision().unwrap();
    let decoded = CollisionMesh::decode_collision(&bytes, 1).unwrap();
    assert_eq!(decoded.triangle(0).unwrap().vertices, t.vertices);
    assert_eq!(decoded.triangle(0).unwrap().material, 17);
    assert!(CollisionMesh::decode_collision(&bytes, 0).is_err());
    assert!(CollisionMesh::decode_collision(&bytes[..bytes.len() - 1], 1).is_err());
}

impl SurfaceCollisionPolicy {
    /// Bake reviewed surface selection; verify exact geometry before returning bytes.
    pub fn bake(&self, csv: &str, limit: usize) -> Result<Vec<u8>, &'static str> {
        let mesh = self.build(csv, limit)?;
        let bytes = mesh.encode_collision()?;
        let decoded = CollisionMesh::decode_collision(&bytes, limit)?;
        if mesh.len() != decoded.len()
            || mesh
                .triangles
                .iter()
                .zip(&decoded.triangles)
                .any(|(a, b)| a.vertices != b.vertices || a.material != b.material)
        {
            return Err("collision roundtrip mismatch");
        }
        Ok(bytes)
    }
}
#[cfg(test)]
#[test]
fn bake_reviewed_surface_policy() {
    let csv = "brush_ref,polygon_index,material_ref,flags_hex,ax,ay,az,bx,by,bz,cx,cy,cz\n1,0,7,08000109,0,0,0,0,1,0,0,0,1\n";
    let empty = SurfaceCollisionPolicy::default().bake(csv, 1).unwrap();
    assert!(
        CollisionMesh::decode_collision(&empty, 1)
            .unwrap()
            .is_empty()
    );
    let bytes = SurfaceCollisionPolicy::parse("block 08000109")
        .unwrap()
        .bake(csv, 1)
        .unwrap();
    assert_eq!(CollisionMesh::decode_collision(&bytes, 1).unwrap().len(), 1);
}

impl CollisionMesh {
    /// Assign each exact triangle to one XZ centroid cell without clipping.
    pub fn partition_collision(
        &self,
        size: f64,
        limit: usize,
    ) -> Result<std::collections::BTreeMap<super::spatial::Cell, CollisionMesh>, &'static str> {
        use super::spatial::Cell;
        if !size.is_finite() || size <= 0. {
            return Err("invalid cell size");
        }
        if self.len() > limit.min(1_000_000) {
            return Err("collision partition limit");
        }
        let mut groups = std::collections::BTreeMap::<Cell, Vec<Triangle>>::new();
        for t in &self.triangles {
            let coord = |axis: usize| -> Result<i32, &'static str> {
                let v = (t.vertices.iter().map(|p| p[axis] / 3.).sum::<f64>() / size).floor();
                if !v.is_finite() || v < i32::MIN as f64 || v > i32::MAX as f64 {
                    return Err("cell overflow");
                }
                Ok(v as i32)
            };
            groups
                .entry(Cell(coord(0)?, coord(2)?))
                .or_default()
                .push(*t);
        }
        groups
            .into_iter()
            .map(|(id, ts)| Ok((id, Self::from_open_triangles(ts, limit)?)))
            .collect()
    }
}
#[cfg(test)]
#[test]
fn collision_partition_crossing_triangle() {
    use super::spatial::Cell;
    let t = Triangle {
        vertices: [[-10., 0., 0.], [20., 0., 0.], [20., 0., 1.]],
        material: 7,
    };
    let mesh = CollisionMesh::from_open_triangles(vec![t], 1).unwrap();
    let chunks = mesh.partition_collision(5., 1).unwrap();
    assert_eq!(chunks.len(), 1);
    let chunk = &chunks[&Cell(2, 0)];
    assert_eq!(chunk.triangle(0).unwrap().vertices, t.vertices);
    assert_eq!(chunk.bounds().unwrap()[0][0], -10.);
}

impl CollisionMesh {
    /// Union of render and collision ownership cells; bounds conservatively enclose both.
    pub fn combined_chunk_index(
        render: &std::collections::BTreeMap<super::spatial::Cell, super::spatial::Chunk>,
        collision: &std::collections::BTreeMap<super::spatial::Cell, Self>,
    ) -> Result<super::chunk_index::Index, &'static str> {
        let mut index = super::chunk_index::Index::new();
        for (&id, chunk) in render {
            index.insert(id, chunk.bounds);
        }
        for (&id, mesh) in collision {
            let b = mesh.bounds().ok_or("empty collision chunk")?;
            let mut bounds = [[0f32; 3]; 2];
            for k in 0..3 {
                let lo = b[0][k] as f32;
                let hi = b[1][k] as f32;
                bounds[0][k] = if f64::from(lo) > b[0][k] {
                    lo.next_down()
                } else {
                    lo
                };
                bounds[1][k] = if f64::from(hi) < b[1][k] {
                    hi.next_up()
                } else {
                    hi
                };
            }
            if !bounds.iter().flatten().all(|v| v.is_finite()) {
                return Err("collision bounds overflow");
            }
            index
                .entry(id)
                .and_modify(|old| {
                    for k in 0..3 {
                        old[0][k] = old[0][k].min(bounds[0][k]);
                        old[1][k] = old[1][k].max(bounds[1][k]);
                    }
                })
                .or_insert(bounds);
        }
        if index.len() > 10000 {
            return Err("chunk index limit");
        }
        Ok(index)
    }
}
#[cfg(test)]
#[test]
fn combined_index_keeps_collision_only_cells() {
    let mesh = CollisionMesh::from_open_triangles(
        vec![Triangle {
            vertices: [[100. + 1e-10, 0., 0.], [101., 0., 0.], [100., 1., 0.]],
            material: 1,
        }],
        1,
    )
    .unwrap();
    let chunks = mesh.partition_collision(10., 1).unwrap();
    let index = CollisionMesh::combined_chunk_index(&Default::default(), &chunks).unwrap();
    assert_eq!(index.len(), 1);
    assert!(f64::from(index.values().next().unwrap()[0][0]) <= 100.);
}

/// Prepare a complete diagnostic chunk package in memory before publication.
/// Empty counterparts are explicit, not missing assets.
pub fn bake_chunk_package(
    render: &super::edit::RebuiltMeshes,
    collision: &CollisionMesh,
    size: f64,
    limit: usize,
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, &'static str> {
    use std::fmt::Write as _;
    let visual = super::spatial::partition(render, size, limit)?;
    let physical = collision.partition_collision(size, limit)?;
    let index = CollisionMesh::combined_chunk_index(&visual, &physical)?;
    let mut files = std::collections::BTreeMap::new();
    let mut listing = String::from("BSI1\n");
    let empty = super::edit::RebuiltMeshes::new();
    let empty_collision = CollisionMesh::from_open_triangles(Vec::new(), 0)?.encode_collision()?;
    for (id, b) in &index {
        writeln!(
            &mut listing,
            "{} {} {} {} {} {} {} {}",
            id.0, id.1, b[0][0], b[0][1], b[0][2], b[1][0], b[1][1], b[1][2]
        )
        .map_err(|_| "index formatting")?;
        let visual_bytes = super::mesh_wire::encode(visual.get(id).map_or(&empty, |c| &c.meshes))?;
        let physical_bytes = match physical.get(id) {
            Some(c) => c.encode_collision()?,
            None => empty_collision.clone(),
        };
        files.insert(format!("{}_{}.bsm1", id.0, id.1), visual_bytes);
        files.insert(format!("{}_{}.bcol", id.0, id.1), physical_bytes);
    }
    if super::chunk_index::decode(listing.as_bytes())? != index {
        return Err("index roundtrip mismatch");
    }
    files.insert("index.bsi1".to_string(), listing.into_bytes());
    Ok(files)
}
