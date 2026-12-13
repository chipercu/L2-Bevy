//! Reference-only reconstruction of the missing positive-Y border interval.
//! Not a recovered implementation of the original native AdjustTerrain.
use super::{
    format::Heightfield,
    reference::{self, GeometryOptions, ReferenceMesh},
};

pub fn build(
    a: &Heightfield,
    b: &Heightfield,
    origin: [f64; 3],
    options: GeometryOptions,
) -> Option<ReferenceMesh> {
    build_axis(a, b, origin, options, false).or_else(|| build_axis(a, b, origin, options, true))
}
fn build_axis(
    a: &Heightfield,
    b: &Heightfield,
    origin: [f64; 3],
    options: GeometryOptions,
    x_axis: bool,
) -> Option<ReferenceMesh> {
    if options.apply_yaw
        || a.width() != b.width()
        || a.height() != b.height()
        || a.inverted()
        || b.inverted()
    {
        return None;
    }
    let (w, h) = (a.width(), a.height());
    let sa = a.header().scale;
    let sb = b.header().scale;
    if sa[..2] != sb[..2] || sa[0] <= 0. || sa[1] <= 0. {
        return None;
    }
    let count = if x_axis { h } else { w };
    let step = f64::from(sa[if x_axis { 0 } else { 1 }]) / reference::UNITS_PER_METER;
    let mut m = empty();
    for i in 0..count {
        let (ax, ay, bx, by) = if x_axis {
            (w - 1, i, 0, i)
        } else {
            (i, h - 1, i, 0)
        };
        let p = reference::vertex_with(a, ax, ay, origin, options);
        let q = reference::vertex_with(b, bx, by, origin, options);
        let (along, across) = if x_axis {
            (q[0] - p[0], q[2] - p[2])
        } else {
            (q[2] - p[2], q[0] - p[0])
        };
        if (along - step).abs() > 1e-6 || across.abs() > 1e-6 {
            return None;
        }
        for v in [p, q] {
            push(&mut m, v);
        }
    }
    for i in 0..count - 1 {
        let (av, bv) = if x_axis {
            (a.quad_visible(w - 2, i)?, b.quad_visible(0, i)?)
        } else {
            (a.quad_visible(i, h - 2)?, b.quad_visible(i, 0)?)
        };
        if !options.show_hidden && !(av && bv) {
            continue;
        }
        let j = (2 * i) as u32;
        if x_axis {
            m.indices.extend([j, j + 3, j + 1, j, j + 2, j + 3]);
        } else {
            m.indices.extend([j, j + 3, j + 2, j, j + 1, j + 3]);
        }
    }
    super::surface::unify(std::slice::from_mut(&mut m));
    Some(m)
}
fn empty() -> ReferenceMesh {
    ReferenceMesh {
        positions: vec![],
        normals: vec![],
        uv: vec![],
        indices: vec![],
    }
}
fn push(m: &mut ReferenceMesh, p: [f64; 3]) {
    m.positions.push(p.map(|x| x as f32));
    m.normals.push([0.; 3]);
    m.uv.push([0.; 2]);
}
fn append(m: &mut ReferenceMesh, n: ReferenceMesh) {
    let base = m.positions.len() as u32;
    m.positions.extend(n.positions);
    m.normals.extend(n.normals);
    m.uv.extend(n.uv);
    m.indices.extend(n.indices.into_iter().map(|i| i + base));
}
/// All directed positive-axis neighbors, plus a corner only when all four compatible tiles exist.
pub fn build_all(
    fields: &[Heightfield],
    origin: [f64; 3],
    options: GeometryOptions,
) -> Option<ReferenceMesh> {
    if options.apply_yaw {
        return None;
    }
    let mut out = empty();
    let mut xs = vec![None; fields.len()];
    let mut ys = xs.clone();
    for (i, a) in fields.iter().enumerate() {
        for (j, b) in fields.iter().enumerate() {
            if i == j {
                continue;
            }
            if let Some(m) = build_axis(a, b, origin, options, true) {
                xs[i] = Some(j);
                append(&mut out, m);
            }
            if let Some(m) = build_axis(a, b, origin, options, false) {
                ys[i] = Some(j);
                append(&mut out, m);
            }
        }
    }
    for (i, a) in fields.iter().enumerate() {
        let (Some(bi), Some(ci)) = (xs[i], ys[i]) else {
            continue;
        };
        let Some(di) = ys[bi] else {
            continue;
        };
        if xs[ci] != Some(di) {
            continue;
        }
        let (b, c, d) = (&fields[bi], &fields[ci], &fields[di]);
        let (w, h) = (a.width(), a.height());
        if !options.show_hidden
            && !(a.quad_visible(w - 2, h - 2)?
                && b.quad_visible(0, h - 2)?
                && c.quad_visible(w - 2, 0)?
                && d.quad_visible(0, 0)?)
        {
            continue;
        }
        let mut m = empty();
        for (f, x, y) in [(a, w - 1, h - 1), (b, 0, h - 1), (c, w - 1, 0), (d, 0, 0)] {
            push(&mut m, reference::vertex_with(f, x, y, origin, options));
        }
        m.indices.extend([0, 3, 1, 0, 2, 3]);
        append(&mut out, m);
    }
    if out.indices.is_empty() {
        None
    } else {
        super::surface::unify(std::slice::from_mut(&mut out));
        Some(out)
    }
}

/// Query exactly the rendered seam triangles, including visibility.
pub fn height_at(m: &ReferenceMesh, x: f64, z: f64) -> Option<f64> {
    for t in m.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize].map(f64::from));
        let (ux, uz, vx, vz) = (b[0] - a[0], b[2] - a[2], c[0] - a[0], c[2] - a[2]);
        let det = ux * vz - uz * vx;
        if det.abs() < 1e-12 {
            continue;
        }
        let (dx, dz) = (x - a[0], z - a[2]);
        let u = (dx * vz - dz * vx) / det;
        let v = (ux * dz - uz * dx) / det;
        if u >= -1e-9 && v >= -1e-9 && u + v <= 1. + 1e-9 {
            return Some(a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]));
        }
    }
    None
}

/// Split a single two-row strip generated by build_axis. Source indices
/// retain the original column number even where quads have been omitted.
pub fn segments(strip: &ReferenceMesh, cells: usize) -> Vec<(usize, ReferenceMesh)> {
    let mut groups = Vec::new();
    if cells == 0 {
        return groups;
    }
    let mut active = None;
    let mut remap = vec![u32::MAX; strip.positions.len()];
    for tri in strip.indices.chunks_exact(3) {
        let start = *tri.iter().min().unwrap() as usize / 2;
        let column = start / cells;
        if active != Some(column) {
            active = Some(column);
            groups.push((column, empty()));
            // The new strip owns the common pair of endpoints too.
            remap[start * 2..start * 2 + 2].fill(u32::MAX);
        }
        let m = &mut groups.last_mut().unwrap().1;
        for &idx in tri {
            let i = idx as usize;
            if remap[i] == u32::MAX {
                remap[i] = m.positions.len() as u32;
                m.positions.push(strip.positions[i]);
                m.normals.push(strip.normals[i]);
                m.uv.push(strip.uv[i]);
            }
            m.indices.push(remap[i]);
        }
    }
    groups
}
