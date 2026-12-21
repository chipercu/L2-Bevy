//! CPU reference geometry. Axis, yaw and diagonal conventions are provisional.
use super::format::Heightfield;

pub const CHUNK_CELLS: usize = 64;
pub const UNITS_PER_METER: f64 = 100.0;
pub const REFERENCE_ORIGIN: [f64; 3] = [-81920.0, 147456.0, 0.0];

pub fn ue_to_local(p: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    [
        (p[0] - origin[0]) / UNITS_PER_METER,
        (p[2] - origin[2]) / UNITS_PER_METER,
        (p[1] - origin[1]) / UNITS_PER_METER,
    ]
}

pub fn local_to_ue(p: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    [
        p[0] * UNITS_PER_METER + origin[0],
        p[2] * UNITS_PER_METER + origin[1],
        p[1] * UNITS_PER_METER + origin[2],
    ]
}

#[derive(Clone, Copy)]
pub struct GeometryOptions {
    pub apply_yaw: bool,
    pub show_hidden: bool,
}
impl GeometryOptions {
    /// The editor and placement compiler must partition the same terrain.
    pub const STARTUP: Self = Self {
        apply_yaw: false,
        show_hidden: false,
    };
}

impl Default for GeometryOptions {
    fn default() -> Self {
        Self {
            apply_yaw: true,
            show_hidden: false,
        }
    }
}
pub fn vertex(h: &Heightfield, x: usize, y: usize, origin: [f64; 3]) -> [f64; 3] {
    vertex_with(h, x, y, origin, GeometryOptions::default())
}
pub fn vertex_with(
    h: &Heightfield,
    x: usize,
    y: usize,
    origin: [f64; 3],
    options: GeometryOptions,
) -> [f64; 3] {
    let p = h.header();
    let dx = (x as f64 - h.width() as f64 / 2.0) * f64::from(p.scale[0]);
    let dy = (y as f64 - h.height() as f64 / 2.0) * f64::from(p.scale[1]);
    let (s, c) = (f64::from(if options.apply_yaw { p.yaw } else { 0 }) * std::f64::consts::TAU
        / 65536.0)
        .sin_cos();
    ue_to_local(
        [
            f64::from(p.origin[0]) + c * dx - s * dy,
            f64::from(p.origin[1]) + s * dx + c * dy,
            h.height_ue(x, y).expect("valid grid vertex"),
        ],
        origin,
    )
}

fn triangles(turned: bool) -> [[usize; 3]; 2] {
    // Corners: 0=(0,0), 1=(1,0), 2=(0,1), 3=(1,1).
    if turned {
        [[0, 1, 2], [1, 3, 2]]
    } else {
        [[0, 1, 3], [0, 3, 2]]
    }
}

pub(super) fn append_cell(
    indices: &mut Vec<u32>,
    h: &Heightfield,
    x: usize,
    y: usize,
    a: usize,
    w: usize,
) {
    let reverse = (h.header().scale[0].is_sign_negative()
        != h.header().scale[1].is_sign_negative())
        != h.inverted();
    let corners = [a, a + 1, a + w, a + w + 1];
    for mut t in triangles(h.quad_edge_turned(x, y).unwrap()) {
        if !reverse {
            t.swap(1, 2);
        }
        indices.extend(t.map(|i| corners[i] as u32));
    }
}

#[derive(Clone)]
pub struct ReferenceMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

pub fn build(h: &Heightfield, origin: [f64; 3]) -> Result<ReferenceMesh, &'static str> {
    build_with(h, origin, GeometryOptions::default())
}
pub fn build_with(
    h: &Heightfield,
    origin: [f64; 3],
    options: GeometryOptions,
) -> Result<ReferenceMesh, &'static str> {
    let (w, n) = (h.width(), h.height());
    if w * n > 1_048_576 || h.header().scale[..2].contains(&0.0) {
        return Err("unsupported reference grid");
    }
    let mut m = ReferenceMesh {
        positions: Vec::with_capacity(w * n),
        normals: vec![[0.0; 3]; w * n],
        uv: Vec::with_capacity(w * n),
        indices: Vec::new(),
    };
    for y in 0..n {
        for x in 0..w {
            m.positions
                .push(vertex_with(h, x, y, origin, options).map(|v| v as f32));
            m.uv.push([x as f32 / (w - 1) as f32, y as f32 / (n - 1) as f32]);
        }
    }
    for y in 0..n - 1 {
        for x in 0..w - 1 {
            if !options.show_hidden && !h.quad_visible(x, y).unwrap() {
                continue;
            }
            append_cell(&mut m.indices, h, x, y, y * w + x, w);
            for t in m.indices[m.indices.len() - 6..].chunks_exact(3) {
                let ids = [t[0], t[1], t[2]].map(|i| i as usize);
                let [a, b, c] = ids.map(|i| m.positions[i]);
                let u = std::array::from_fn::<_, 3, _>(|i| b[i] - a[i]);
                let v = std::array::from_fn::<_, 3, _>(|i| c[i] - a[i]);
                let normal = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                for id in ids {
                    for (i, value) in normal.iter().enumerate() {
                        m.normals[id][i] += value;
                    }
                }
            }
        }
    }
    for n in &mut m.normals {
        let len = n.iter().map(|v| v * v).sum::<f32>().sqrt();
        if len > 0.0 {
            for v in n {
                *v /= len;
            }
        } else {
            *n = [0.0, 1.0, 0.0];
        }
    }
    Ok(m)
}

/// Query the same triangles as the reference mesh; no extrapolation across holes.
pub fn height_at(h: &Heightfield, origin: [f64; 3], x: f64, z: f64) -> Option<f64> {
    height_at_with(h, origin, x, z, GeometryOptions::default())
}
/// Inverse of vertex_with in the horizontal plane, including the outer vertices.
pub fn grid_at_with(
    h: &Heightfield,
    origin: [f64; 3],
    x: f64,
    z: f64,
    options: GeometryOptions,
) -> Option<(f64, f64)> {
    let p = h.header();
    let dx = x * UNITS_PER_METER + origin[0] - f64::from(p.origin[0]);
    let dy = z * UNITS_PER_METER + origin[1] - f64::from(p.origin[1]);
    let (s, c) = (f64::from(if options.apply_yaw { p.yaw } else { 0 }) * std::f64::consts::TAU
        / 65536.0)
        .sin_cos();
    let gx = (c * dx + s * dy) / f64::from(p.scale[0]) + h.width() as f64 / 2.0;
    let gy = (-s * dx + c * dy) / f64::from(p.scale[1]) + h.height() as f64 / 2.0;
    if !gx.is_finite()
        || !gy.is_finite()
        || gx < 0.0
        || gy < 0.0
        || gx > (h.width() - 1) as f64
        || gy > (h.height() - 1) as f64
    {
        return None;
    }
    Some((gx, gy))
}

pub fn height_at_with(
    h: &Heightfield,
    origin: [f64; 3],
    x: f64,
    z: f64,
    options: GeometryOptions,
) -> Option<f64> {
    let (gx, gy) = grid_at_with(h, origin, x, z, options)?;
    let ix = (gx.floor() as usize).min(h.width() - 2);
    let iy = (gy.floor() as usize).min(h.height() - 2);
    if !options.show_hidden && !h.quad_visible(ix, iy)? {
        return None;
    }
    let (u, v) = (gx - ix as f64, gy - iy as f64);
    let [a, b, c, d] = [
        h.height_ue(ix, iy)?,
        h.height_ue(ix + 1, iy)?,
        h.height_ue(ix, iy + 1)?,
        h.height_ue(ix + 1, iy + 1)?,
    ];
    let y = if h.quad_edge_turned(ix, iy)? {
        if u + v <= 1.0 {
            a + (b - a) * u + (c - a) * v
        } else {
            d + (c - d) * (1.0 - u) + (b - d) * (1.0 - v)
        }
    } else if u >= v {
        a + (b - a) * u + (d - b) * v
    } else {
        a + (d - c) * u + (c - a) * v
    };
    Some((y - origin[2]) / UNITS_PER_METER)
}
