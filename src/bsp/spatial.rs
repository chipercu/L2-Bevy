//! Derived triangle ownership by XZ cell. No clipping or duplication.
use super::{edit::RebuiltMeshes, mesh::RenderBuffers};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cell(pub i32, pub i32);
pub struct Chunk {
    pub bounds: [[f32; 3]; 2],
    pub meshes: RebuiltMeshes,
}
pub fn partition(
    meshes: &RebuiltMeshes,
    size: f64,
    budget: usize,
) -> Result<BTreeMap<Cell, Chunk>, &'static str> {
    if !size.is_finite() || size <= 0. {
        return Err("invalid cell size");
    }
    let mut out = BTreeMap::<Cell, Chunk>::new();
    let mut remaining = budget;
    for (&material, m) in meshes {
        if m.positions.len() != m.normals.len()
            || m.positions.len() != m.uv.len()
            || m.indices.len() % 3 != 0
        {
            return Err("invalid mesh");
        }
        for tri in m.indices.chunks_exact(3) {
            remaining = remaining.checked_sub(1).ok_or("partition budget")?;
            let mut points = [[0.; 3]; 3];
            for (p, &i) in points.iter_mut().zip(tri) {
                *p = *m.positions.get(i as usize).ok_or("invalid index")?;
                if !p.iter().all(|v| v.is_finite()) {
                    return Err("invalid position");
                }
            }
            let coord = |axis: usize| -> Result<i32, &'static str> {
                let v =
                    (points.iter().map(|p| f64::from(p[axis])).sum::<f64>() / 3. / size).floor();
                if v < i32::MIN as f64 || v > i32::MAX as f64 {
                    return Err("cell overflow");
                }
                Ok(v as i32)
            };
            let cell = Cell(coord(0)?, coord(2)?);
            let chunk = out.entry(cell).or_insert_with(|| Chunk {
                bounds: [points[0]; 2],
                meshes: BTreeMap::new(),
            });
            let dst = chunk
                .meshes
                .entry(material)
                .or_insert_with(|| RenderBuffers {
                    positions: vec![],
                    normals: vec![],
                    uv: vec![],
                    indices: vec![],
                });
            for (&i, p) in tri.iter().zip(points) {
                let i = i as usize;
                let n = m.normals[i];
                let uv = m.uv[i];
                if !n.iter().chain(&uv).all(|v| v.is_finite()) {
                    return Err("invalid attribute");
                }
                for a in 0..3 {
                    chunk.bounds[0][a] = chunk.bounds[0][a].min(p[a]);
                    chunk.bounds[1][a] = chunk.bounds[1][a].max(p[a]);
                }
                dst.indices
                    .push(u32::try_from(dst.positions.len()).map_err(|_| "vertex overflow")?);
                dst.positions.push(p);
                dst.normals.push(n);
                dst.uv.push(uv);
            }
        }
    }
    for chunk in out.values_mut() {
        for mesh in chunk.meshes.values_mut() {
            *mesh = super::mesh::compact(mesh)?;
        }
    }
    Ok(out)
}
/// Select using actual geometry bounds, not owner cell bounds (cross-cell triangles).
pub fn nearby(
    chunks: &BTreeMap<Cell, Chunk>,
    camera: [f64; 3],
    radius: f64,
    limit: usize,
) -> Result<Vec<Cell>, &'static str> {
    if !camera.iter().all(|v| v.is_finite()) || !radius.is_finite() || radius < 0. {
        return Err("invalid residency query");
    }
    let mut candidates = Vec::new();
    for (&id, c) in chunks {
        let distance = [0, 2]
            .into_iter()
            .map(|a| {
                let v = camera[a];
                let lo = f64::from(c.bounds[0][a]);
                let hi = f64::from(c.bounds[1][a]);
                (lo - v).max(v - hi).max(0.)
            })
            .fold(0f64, |a, b| a.hypot(b));
        if distance <= radius {
            candidates.push((distance, id));
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    Ok(candidates
        .into_iter()
        .take(limit)
        .map(|(_, id)| id)
        .collect())
}
#[cfg(test)]
#[test]
fn crossing_triangle_retained() {
    let mut m = RebuiltMeshes::new();
    m.insert(
        -1,
        RenderBuffers {
            positions: vec![[-10., 0., 0.], [20., 0., 0.], [20., 0., 1.]],
            normals: vec![[0., 1., 0.]; 3],
            uv: vec![[0.; 2]; 3],
            indices: vec![0, 1, 2],
        },
    );
    let c = partition(&m, 5., 1).unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[&Cell(2, 0)].meshes[&-1].indices.len(), 3);
    assert_eq!(nearby(&c, [-10., 0., 0.], 0., 1).unwrap(), vec![Cell(2, 0)]);
    assert!(partition(&m, 5., 0).is_err());
    assert!(nearby(&c, [100., 0., 0.], 1., 1).unwrap().is_empty());
}
