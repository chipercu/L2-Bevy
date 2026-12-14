use super::{
    plane::Plane,
    polygon::{Polygon, PolygonSplit},
};
pub struct Node {
    pub plane: Plane,
    pub coplanar: Vec<Polygon>,
    pub front: Option<Box<Node>>,
    pub back: Option<Box<Node>>,
}
// A material/shading normal can be rounded independently of its vertices.
// Anchor splitting to the geometry when it yields a better support plane.
fn support_plane(p: &Polygon) -> Option<Plane> {
    let origin = *p.vertices.first()?;
    let supplied = Plane::from_point_normal(origin, p.surface.normal)?;
    let relative = |v: &[f64; 3]| std::array::from_fn::<_, 3, _>(|i| v[i] - origin[i]);
    let length2 = |v: &[f64; 3]| v.iter().map(|x| x * x).sum::<f64>();
    let a = p
        .vertices
        .iter()
        .map(relative)
        .max_by(|a, b| length2(a).total_cmp(&length2(b)))?;
    let normal = p
        .vertices
        .iter()
        .map(relative)
        .map(|b| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        })
        .max_by(|a, b| length2(a).total_cmp(&length2(b)))?;
    let Some(mut geometric) = Plane::from_point_normal(origin, normal) else {
        return Some(supplied);
    };
    if (0..3)
        .map(|i| geometric.normal()[i] * supplied.normal()[i])
        .sum::<f64>()
        < 0.
    {
        geometric = geometric.flipped();
    }
    let residual = |plane: Plane| {
        p.vertices
            .iter()
            .map(|&v| plane.signed_distance(v).unwrap_or(f64::INFINITY).abs())
            .fold(0., f64::max)
    };
    Some(if residual(geometric) < residual(supplied) {
        geometric
    } else {
        supplied
    })
}
/// Bounded partition tree; input must be validated convex polygons.
pub fn build(
    mut polygons: Vec<Polygon>,
    epsilon: f64,
    depth: usize,
    budget: &mut usize,
) -> Result<Option<Box<Node>>, &'static str> {
    if polygons.is_empty() {
        return Ok(None);
    }
    if depth == 0 || depth > 128 {
        return Err("BSP tree depth limit exceeded");
    }
    if *budget < polygons.len() {
        return Err("BSP build polygon budget exceeded");
    }
    *budget -= polygons.len();
    // Bounded deterministic sampling: prefer fewer splits, then balanced sides.
    let n = polygons.len();
    let mut best = n - 1;
    let mut best_score = usize::MAX;
    if n >= 8 && *budget > 4096 {
        let mut sampling_left = (*budget / 32).min(8192);
        let samples = n.min(8);
        'candidates: for i in 0..samples {
            let idx = i * (n - 1) / (samples - 1);
            let candidate = &polygons[idx];
            let Some(plane) = support_plane(candidate) else {
                continue;
            };
            let (mut front, mut back, mut split) = (0usize, 0usize, 0usize);
            // Sample at most 64 polygons; charge classification work to shared budget.
            let count = n.min(64);
            for j in 0..count {
                let p = &polygons[j * (n - 1) / (count - 1)];
                let (mut f, mut b) = (false, false);
                for &v in &p.vertices {
                    if sampling_left == 0 {
                        break 'candidates;
                    }
                    sampling_left -= 1;
                    *budget -= 1;
                    match plane
                        .classify(v, epsilon)
                        .ok_or("invalid splitter sample")?
                    {
                        super::plane::Side::Front => f = true,
                        super::plane::Side::Back => b = true,
                        _ => {}
                    }
                    if f && b {
                        break;
                    }
                }
                match (f, b) {
                    (true, true) => split += 1,
                    (true, false) => front += 1,
                    (false, true) => back += 1,
                    _ => {}
                }
            }
            let score = split * 8 + front.abs_diff(back);
            if score < best_score {
                best_score = score;
                best = idx;
            }
        }
    }
    let first = polygons.swap_remove(best);
    let plane = support_plane(&first).ok_or("invalid plane")?;
    if !first
        .vertices
        .iter()
        .all(|&v| plane.classify(v, epsilon) == Some(super::plane::Side::Coplanar))
    {
        return Err("invalid splitter polygon");
    }
    let (mut coplanar, mut front, mut back) = (vec![first], Vec::new(), Vec::new());
    for p in polygons {
        match p.split(&plane, epsilon).ok_or("invalid split")? {
            PolygonSplit::Front => front.push(p),
            PolygonSplit::Back => back.push(p),
            PolygonSplit::Coplanar => coplanar.push(p),
            PolygonSplit::Spanning { front: f, back: b } => {
                front.push(f);
                back.push(b);
            }
        }
    }
    Ok(Some(Box::new(Node {
        plane,
        coplanar,
        front: build(front, epsilon, depth - 1, budget)?,
        back: build(back, epsilon, depth - 1, budget)?,
    })))
}

impl Node {
    pub fn invert(&mut self) {
        self.plane = self.plane.flipped();
        for p in &mut self.coplanar {
            p.flip();
        }
        if let Some(n) = &mut self.front {
            n.invert();
        }
        if let Some(n) = &mut self.back {
            n.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }
}

impl Node {
    /// Keep polygons outside an oriented solid. Back leaves represent interior.
    /// Requires a valid closed, outward-oriented solid tree.
    pub fn clip_polygons(
        &self,
        polygons: Vec<Polygon>,
        epsilon: f64,
        budget: &mut usize,
    ) -> Result<Vec<Polygon>, &'static str> {
        let mut out = Vec::new();
        for p in polygons {
            self.clip_fragment(p, epsilon, budget, 128, false, false, &mut out)?;
        }
        Ok(out)
    }

    pub(super) fn select(
        &self,
        p: Polygon,
        epsilon: f64,
        budget: &mut usize,
        inside: bool,
        reverse_bias: bool,
        out: &mut Vec<Polygon>,
    ) -> Result<bool, &'static str> {
        self.clip_fragment(p, epsilon, budget, 128, inside, reverse_bias, out)
    }

    /// Return whether the entire fragment survived. Coalesce temporary
    /// splits on the way back up when both halves reached the desired class.
    fn clip_fragment(
        &self,
        p: Polygon,
        epsilon: f64,
        budget: &mut usize,
        depth: usize,
        inside: bool,
        reverse_bias: bool,
        out: &mut Vec<Polygon>,
    ) -> Result<bool, &'static str> {
        if depth == 0 {
            return Err("BSP clipping depth limit exceeded");
        }
        *budget = budget
            .checked_sub(1)
            .ok_or("BSP clipping polygon budget exceeded")?;
        let mut visit = |front, polygon, out: &mut Vec<Polygon>| {
            let child = if front { &self.front } else { &self.back };
            if let Some(node) = child {
                node.clip_fragment(
                    polygon,
                    epsilon,
                    budget,
                    depth - 1,
                    inside,
                    reverse_bias,
                    out,
                )
            } else {
                if front != inside {
                    out.push(polygon);
                }
                Ok(front != inside)
            }
        };
        let n = self.plane.normal();
        let normal = p.surface.normal;
        let dot: f64 = (0..3).map(|i| n[i] * normal[i]).sum();
        let cross = [
            n[1] * normal[2] - n[2] * normal[1],
            n[2] * normal[0] - n[0] * normal[2],
            n[0] * normal[1] - n[1] * normal[0],
        ];
        let sine =
            cross[0].hypot(cross[1]).hypot(cross[2]) / normal[0].hypot(normal[1]).hypot(normal[2]);
        // A transverse clipping plane cuts a real line in this face. The
        // coplanarity tolerance for validating a whole face does not bound
        // the location of that intersection, especially at shallow creases.
        let tolerance = if sine > f64::EPSILON.sqrt() {
            let scale = p
                .vertices
                .iter()
                .flatten()
                .map(|x| x.abs())
                .fold(1., f64::max);
            epsilon.min(32. * f64::EPSILON * scale)
        } else {
            epsilon
        };
        let mut split = p
            .split(&self.plane, tolerance)
            .ok_or("invalid clipping polygon")?;
        if matches!(split, PolygonSplit::Coplanar) && dot == 0. {
            split = p.split(&self.plane, 0.).ok_or("invalid transverse split")?;
        }
        match split {
            PolygonSplit::Front => visit(true, p, out),
            PolygonSplit::Back => visit(false, p, out),
            PolygonSplit::Coplanar => {
                if !dot.is_finite() || dot == 0. {
                    eprintln!(
                        "ambiguous coplanar clipping: brush {} face {}, vertices {:?}, normals {:?} / {:?}",
                        p.surface.brush_ref,
                        p.surface.polygon_index,
                        p.vertices,
                        p.surface.normal,
                        n
                    );
                    return Err("invalid coplanar normal");
                }
                visit((dot > 0.) != reverse_bias, p, out)
            }
            PolygonSplit::Spanning { front, back } => {
                let start = out.len();
                let kept_front = visit(true, front, out)?;
                let kept_back = visit(false, back, out)?;
                if kept_front && kept_back {
                    out.truncate(start);
                    out.push(p);
                }
                Ok(kept_front && kept_back)
            }
        }
    }
    /// Return all boundary fragments, preserving their source attributes.
    pub fn into_polygons(self) -> Vec<Polygon> {
        let mut out = self.coplanar;
        if let Some(n) = self.front {
            out.extend(n.into_polygons());
        }
        if let Some(n) = self.back {
            out.extend(n.into_polygons());
        }
        out
    }
}

impl Node {
    pub fn clip_to(
        &mut self,
        other: &Node,
        epsilon: f64,
        budget: &mut usize,
    ) -> Result<(), &'static str> {
        self.coplanar = other.clip_polygons(std::mem::take(&mut self.coplanar), epsilon, budget)?;
        if let Some(n) = &mut self.front {
            n.clip_to(other, epsilon, budget)?;
        }
        if let Some(n) = &mut self.back {
            n.clip_to(other, epsilon, budget)?;
        }
        Ok(())
    }
}

impl Node {
    /// Classify a point without assigning ambiguous plane points to either solid or void.
    pub(super) fn contains_point(
        &self,
        p: [f64; 3],
        epsilon: f64,
        budget: &mut usize,
    ) -> Result<Option<bool>, &'static str> {
        *budget = budget.checked_sub(1).ok_or("point classification budget")?;
        let d = self
            .plane
            .signed_distance(p)
            .ok_or("invalid classification point")?;
        let mut visit = |front: bool| match if front { &self.front } else { &self.back } {
            Some(child) => child.contains_point(p, epsilon, budget),
            None => Ok(Some(!front)),
        };
        if d.abs() > epsilon {
            return visit(d > 0.);
        }
        // A partition plane extends beyond its actual boundary. If both
        // subtrees agree, the point is not ambiguous at this partition.
        let a = visit(true)?;
        let b = visit(false)?;
        Ok(if a == b { a } else { None })
    }
}
