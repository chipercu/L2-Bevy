//! Row-major windows of the canonical reference surface. Each cell belongs to
//! exactly one chunk. Adjacent windows duplicate their shared vertex row.
use super::{
    format::Heightfield,
    reference::{self, GeometryOptions, REFERENCE_ORIGIN, ReferenceMesh},
};

pub use super::reference::CHUNK_CELLS as CELLS;

#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub holes: bool,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Window {
    pub fn catalog(field: &Heightfield, options: GeometryOptions) -> Vec<Self> {
        let mut out = vec![];
        for y in (0..field.quads_y()).step_by(CELLS) {
            for x in (0..field.quads_x()).step_by(CELLS) {
                let w = CELLS.min(field.quads_x() - x);
                let h = CELLS.min(field.quads_y() - y);
                let mut visible = 0;
                let mut min = [f32::INFINITY; 3];
                let mut max = [f32::NEG_INFINITY; 3];
                for j in y..=y + h {
                    for i in x..=x + w {
                        let p = reference::vertex_with(field, i, j, REFERENCE_ORIGIN, options);
                        for k in 0..3 {
                            min[k] = min[k].min(p[k] as f32);
                            max[k] = max[k].max(p[k] as f32);
                        }
                        if i < x + w
                            && j < y + h
                            && (options.show_hidden || field.quad_visible(i, j) == Some(true))
                        {
                            visible += 1;
                        }
                    }
                }
                if visible > 0 {
                    out.push(Self {
                        x,
                        y,
                        w,
                        h,
                        holes: visible != w * h,
                        min,
                        max,
                    });
                }
            }
        }
        out
    }

    pub fn mesh(
        self,
        field: &Heightfield,
        normals: &[[f32; 3]],
        options: GeometryOptions,
    ) -> ReferenceMesh {
        let stride = self.w + 1;
        let size = stride * (self.h + 1);
        let mut m = ReferenceMesh {
            positions: Vec::with_capacity(size),
            normals: Vec::with_capacity(size),
            uv: Vec::with_capacity(size),
            indices: Vec::with_capacity(6 * self.w * self.h),
        };
        for j in 0..=self.h {
            for i in 0..=self.w {
                let (x, y) = (self.x + i, self.y + j);
                let p = reference::vertex_with(field, x, y, REFERENCE_ORIGIN, options)
                    .map(|v| v as f32);
                m.positions.push(p);
                m.normals.push(normals[y * field.width() + x]);
                m.uv.push([p[0] / 327.68, p[2] / 327.68]);
                if i < self.w
                    && j < self.h
                    && (options.show_hidden || field.quad_visible(x, y) == Some(true))
                {
                    reference::append_cell(&mut m.indices, field, x, y, j * stride + i, stride);
                }
            }
        }
        m
    }
}

pub fn bytes(m: &ReferenceMesh) -> u64 {
    (m.positions.len() * 32 + m.indices.len() * 4) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::surface;

    #[test]
    fn windowed_reference_matches_every_visible_triangle() {
        for data in [
            include_bytes!("../../../../assets/world/regions/17_22/terrain/height.bin").as_slice(),
            include_bytes!("../../../../assets/world/regions/17_23/terrain/height.bin").as_slice(),
        ] {
            let field = Heightfield::decode(data).unwrap();
            let opts = GeometryOptions {
                apply_yaw: false,
                show_hidden: false,
            };
            let mut r = reference::build_with(&field, REFERENCE_ORIGIN, opts).unwrap();
            surface::unify(std::slice::from_mut(&mut r));
            let mut split = vec![];
            for win in Window::catalog(&field, opts) {
                let m = win.mesh(&field, &r.normals, opts);
                for t in m.indices.chunks_exact(3) {
                    split.push([t[0], t[1], t[2]].map(|i| {
                        let i = i as usize;
                        let k = (win.y + i / (win.w + 1)) * field.width() + win.x + i % (win.w + 1);
                        assert_eq!(m.positions[i], r.positions[k]);
                        assert_eq!(m.normals[i], r.normals[k]);
                        assert_eq!(m.uv[i], r.uv[k]);
                        k as u32
                    }));
                }
            }
            split.sort_unstable();
            let mut expected: Vec<_> = r
                .indices
                .chunks_exact(3)
                .map(|t| [t[0], t[1], t[2]])
                .collect();
            expected.sort_unstable();
            assert_eq!(expected, split);
        }
    }
}
