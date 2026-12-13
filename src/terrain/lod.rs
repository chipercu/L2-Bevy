//! One quadtree per region. Its leaves keep the actual (possibly ragged)
//! reference extents and its ancestors enclose every descendant sample.
use super::{chunk::Window, format::Heightfield, reference::ReferenceMesh};
use crate::streaming::ChunkId;

pub struct Node {
    pub min: [f32; 3],
    pub max: [f32; 3],
    leaf: Option<ChunkId>,
    children: Vec<Node>,
}

impl Node {
    pub fn build(items: &[(ChunkId, Window)]) -> Option<Self> {
        let (first, _) = *items.first()?;
        let (mut x, mut y) = (first.x, first.y);
        let (mut xmax, mut ymax) = (x, y);
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for (id, tile) in items {
            x = x.min(id.x);
            y = y.min(id.y);
            xmax = xmax.max(id.x);
            ymax = ymax.max(id.y);
            for k in 0..3 {
                min[k] = min[k].min(tile.min[k]);
                max[k] = max[k].max(tile.max[k]);
            }
        }
        let mut children = vec![];
        if items.len() > 1 {
            if x == xmax && y == ymax {
                return None;
            }
            let mut groups: [Vec<_>; 4] = Default::default();
            for &(id, tile) in items {
                let col = usize::from(id.x > x + (xmax - x) / 2);
                let row = usize::from(id.y > y + (ymax - y) / 2);
                groups[2 * row + col].push((id, tile));
            }
            for group in groups.iter().filter(|g| !g.is_empty()) {
                children.push(Self::build(group)?);
            }
        }
        Some(Self {
            min,
            max,
            leaf: (items.len() == 1).then_some(first),
            children,
        })
    }

    pub fn search(&self, p: [f32; 2], radius: f32, out: &mut Vec<(ChunkId, f32)>) {
        let dx = p[0] - p[0].clamp(self.min[0], self.max[0]);
        let dz = p[1] - p[1].clamp(self.min[2], self.max[2]);
        let d2 = dx * dx + dz * dz;
        if d2 > radius * radius {
            return;
        }
        if let Some(id) = self.leaf {
            out.push((id, d2.sqrt()));
        }
        for child in &self.children {
            child.search(p, radius, out);
        }
    }
}

pub fn select(tile: Window, distance: f32, previous: Option<u8>) -> u8 {
    if tile.holes || tile.w < 2 || tile.h < 2 {
        return 0;
    }
    let thresholds = [100., 200., 300.];
    let mut level = previous.unwrap_or(0).min(3);
    let margin = if previous.is_some() { 12. } else { 0. };
    while level < 3 && distance > thresholds[level as usize] + margin {
        level += 1
    }
    while level > 0 && distance < thresholds[level as usize - 1] - margin {
        level -= 1
    }
    level
}

// Leave at least two cells in the final interval so each boundary fan
// has a strictly interior source vertex, including on 63-cell patches.
fn axis(n: usize, step: usize) -> Vec<usize> {
    (0..n - 1).step_by(step).chain([n]).collect()
}

/// Preserve every outside edge segment. A boundary block fans into a source
/// sample. Its inner sides use the same endpoints as adjacent coarse blocks.
pub fn simplify(m: ReferenceMesh, tile: Window, field: &Heightfield, lod: u8) -> ReferenceMesh {
    if lod == 0 || tile.holes || tile.w < 2 || tile.h < 2 {
        return m;
    }
    let step = 1usize << lod.min(3);
    let (w, h) = (tile.w, tile.h);
    let xs = axis(w, step);
    let ys = axis(h, step);
    let mut remap = vec![u32::MAX; m.positions.len()];
    let mut out = ReferenceMesh {
        positions: vec![],
        normals: vec![],
        uv: vec![],
        indices: vec![],
    };
    let reverse = (field.header().scale[0].is_sign_negative()
        != field.header().scale[1].is_sign_negative())
        != field.inverted();
    let mut tri = |a, b, c| {
        let mut t = [a, b, c];
        if !reverse {
            t.swap(1, 2);
        }
        for (x, y) in t {
            let i: usize = y * (w + 1) + x;
            if remap[i] == u32::MAX {
                remap[i] = out.positions.len() as u32;
                out.positions.push(m.positions[i]);
                out.normals.push(m.normals[i]);
                out.uv.push(m.uv[i]);
            }
            out.indices.push(remap[i]);
        }
    };
    for rows in ys.windows(2) {
        let (y, b) = (rows[0], rows[1]);
        for cols in xs.windows(2) {
            let (x, r) = (cols[0], cols[1]);
            if x != 0 && r != w && y != 0 && b != h {
                tri((x, y), (r, y), (r, b));
                tri((x, y), (r, b), (x, b));
                continue;
            }
            let center = ((x + r) / 2, (y + b) / 2);
            let top = if y == 0 { 1 } else { r - x };
            let bottom = if b == h { 1 } else { r - x };
            let left = if x == 0 { 1 } else { b - y };
            let right = if r == w { 1 } else { b - y };
            for i in (x..r).step_by(top) {
                tri(center, (i, y), (i + top, y))
            }
            for i in (x..r).step_by(bottom) {
                tri(center, (i + bottom, b), (i, b))
            }
            for j in (y..b).step_by(left) {
                tri(center, (x, j + left), (x, j))
            }
            for j in (y..b).step_by(right) {
                tri(center, (r, j), (r, j + right))
            }
        }
    }
    out
}
