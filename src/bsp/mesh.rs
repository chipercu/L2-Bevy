use super::{material::source_uv, polygon::Polygon, triangulation::boundary_fan};
/// CPU mesh in source coordinates, not yet a Bevy render asset.
pub struct MeshData {
    pub positions: Vec<[f64; 3]>,
    pub uv: Vec<[f64; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub material_ref: i32,
}
pub fn convex_mesh(p: &Polygon) -> Option<MeshData> {
    boundary_mesh(p, 1e-8)
}
pub fn boundary_mesh(p: &Polygon, epsilon: f64) -> Option<MeshData> {
    let (positions, triangles) = boundary_fan(p, epsilon)?;
    let uv = positions
        .iter()
        .map(|&v| source_uv(&p.surface, v))
        .collect::<Option<_>>()?;
    Some(MeshData {
        positions,
        uv,
        triangles,
        material_ref: p.surface.material_ref,
    })
}

/// Prepare derived meshes without mutating source polygons.
/// Welding is opt-in. Empty boolean results are valid.
pub fn prepare_solid_meshes(
    polygons: &[Polygon],
    epsilon: f64,
    weld: Option<f64>,
    budget: usize,
) -> Result<Vec<MeshData>, &'static str> {
    if !epsilon.is_finite() || epsilon <= 0.0 {
        return Err("invalid epsilon");
    }
    if polygons.is_empty() {
        return Ok(Vec::new());
    }
    let welded = match weld {
        Some(t) => super::repair::weld_vertices(polygons, t, epsilon, budget / 2)?,
        None => polygons.to_vec(),
    };
    let repaired = super::repair::subdivide_edges(
        &welded,
        if weld.is_some() {
            budget - budget / 2
        } else {
            budget
        },
    )?;
    if !super::csg::validate_closed_edges(&repaired, epsilon) {
        return Err("open or invalid boundary");
    }
    repaired
        .iter()
        .map(|p| boundary_mesh(p, epsilon).ok_or("mesh conversion failed"))
        .collect()
}

/// Renderer-neutral buffers; UVs still use source texture units.
#[derive(Default)]
pub struct RenderBuffers {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}
pub fn render_buffers(
    polygons: &[Polygon],
    epsilon: f64,
) -> Result<std::collections::BTreeMap<i32, RenderBuffers>, &'static str> {
    build_buffers(polygons, epsilon, false)
}

/// A closed boundary in f64 can still lose triangles when serialized as BSM1.
/// Keep the diagnostic preview separate so rejected geometry remains inspectable.
pub(super) fn solid_render_buffers(
    polygons: &[Polygon],
    epsilon: f64,
) -> Result<std::collections::BTreeMap<i32, RenderBuffers>, &'static str> {
    build_buffers(polygons, epsilon, true)
}

fn area_vector([a, b, c]: [[f64; 3]; 3]) -> [f64; 3] {
    let u = std::array::from_fn::<_, 3, _>(|i| b[i] - a[i]);
    let v = std::array::from_fn::<_, 3, _>(|i| c[i] - a[i]);
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

fn build_buffers(
    polygons: &[Polygon],
    epsilon: f64,
    check_orientation: bool,
) -> Result<std::collections::BTreeMap<i32, RenderBuffers>, &'static str> {
    let mut groups = std::collections::BTreeMap::<i32, RenderBuffers>::new();
    for p in polygons {
        let m = boundary_mesh(p, epsilon).ok_or("invalid mesh")?;
        let n = p.surface.normal;
        let len = n[0].hypot(n[1]).hypot(n[2]);
        if !len.is_finite() || len == 0. {
            return Err("invalid normal");
        }
        let normal = n.map(|x| (x / len) as f32);
        let g = groups.entry(m.material_ref).or_default();
        let base = u32::try_from(g.positions.len()).map_err(|_| "index overflow")?;
        let count = u32::try_from(m.positions.len()).map_err(|_| "index overflow")?;
        base.checked_add(count).ok_or("index overflow")?;
        for (v, uv) in m.positions.iter().zip(m.uv) {
            let v = v.map(|x| x as f32);
            let uv = uv.map(|x| x as f32);
            if !v.iter().chain(&uv).all(|x| x.is_finite()) {
                return Err("render attribute overflow");
            }
            g.positions.push(v);
            g.normals.push(normal);
            g.uv.push(uv);
        }
        for t in m.triangles {
            if check_orientation {
                let before = area_vector(t.map(|i| m.positions[i as usize]));
                let after = area_vector(t.map(|i| g.positions[(base + i) as usize].map(f64::from)));
                let dot: f64 = before.iter().zip(after).map(|(a, b)| a * b).sum();
                if !dot.is_finite() || dot <= 0. {
                    return Err("solid render precision loss");
                }
            }
            g.indices.extend(t.map(|i| base + i));
        }
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::super::polygon::Surface;
    use super::*;
    fn triangle(material_ref: i32) -> Polygon {
        Polygon {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            surface: Surface {
                brush_ref: 1,
                polygon_index: 0,
                material_ref,
                flags: 0,
                base: [0.; 3],
                normal: [0., 0., 1.],
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        }
    }
    #[test]
    fn solid_export_rejects_collapsed_and_reversed_fans_after_rounding() {
        let mut p = triangle(-1);
        assert!(solid_render_buffers(&[p.clone()], 1e-8).is_ok());
        let h = 16_777_216.;
        let cases = [
            [[0., h, 0.], [1., h, 0.], [0., h + 1., 0.]],
            [[8., h + 2.9, 0.], [0., h, 0.], [4., h + 1.01, 0.]],
        ];
        for (i, points) in cases.into_iter().enumerate() {
            p.vertices = points.to_vec();
            let preview = render_buffers(&[p.clone()], 1e-8).unwrap();
            let g = &preview[&-1];
            let tri = [0, 1, 2].map(|j| g.positions[g.indices[j] as usize].map(f64::from));
            assert_eq!(area_vector(tri)[2], [0., -8.][i]);
            assert_eq!(
                solid_render_buffers(&[p.clone()], 1e-8).err(),
                Some("solid render precision loss")
            );
        }
    }
    #[test]
    fn material_batches_and_offsets() {
        let groups = render_buffers(&[triangle(-1), triangle(-2), triangle(-1)], 1e-8).unwrap();
        assert_eq!(groups.len(), 2);
        let g = &groups[&-1];
        assert_eq!(g.positions.len(), 8);
        assert_eq!(g.normals.len(), 8);
        assert_eq!(g.uv.len(), 8);
        assert_eq!(g.indices.len(), 18);
        assert!(g.indices[..9].iter().all(|&i| i < 4));
        assert!(g.indices[9..].iter().all(|&i| (4..8).contains(&i)));
        assert_eq!(g.normals[0], [0., 0., 1.]);
        assert_eq!(g.uv[1], [1., 0.]);
    }
}

/// Exact attribute deduplication: preserve hard normals, UV seams and triangle order.
pub fn compact(m: &RenderBuffers) -> Result<RenderBuffers, &'static str> {
    if m.positions.len() != m.normals.len()
        || m.positions.len() != m.uv.len()
        || m.indices.len() % 3 != 0
    {
        return Err("invalid buffers");
    }
    let mut out = RenderBuffers::default();
    let mut map = std::collections::BTreeMap::<[u32; 8], u32>::new();
    for &i in &m.indices {
        let i = i as usize;
        let p = *m.positions.get(i).ok_or("invalid index")?;
        let n = m.normals[i];
        let uv = m.uv[i];
        let a = [p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1]];
        if !a.iter().all(|v| v.is_finite()) {
            return Err("invalid attribute");
        }
        let key = a.map(|v| if v == 0. { 0 } else { v.to_bits() });
        let id = if let Some(&id) = map.get(&key) {
            id
        } else {
            let id = u32::try_from(out.positions.len()).map_err(|_| "vertex overflow")?;
            map.insert(key, id);
            out.positions.push(p);
            out.normals.push(n);
            out.uv.push(uv);
            id
        };
        out.indices.push(id);
    }
    Ok(out)
}
#[cfg(test)]
#[test]
fn compact_preserves_seams() {
    let m = RenderBuffers {
        positions: vec![[0.; 3]; 4],
        normals: vec![[0., 1., 0.]; 4],
        uv: vec![[0., 0.], [0., 0.], [1., 0.], [0., 0.]],
        indices: vec![0, 1, 2, 1, 3, 2],
    };
    let c = compact(&m).unwrap();
    assert_eq!(c.positions.len(), 2);
    assert_eq!(c.indices, vec![0, 0, 1, 0, 0, 1]);
}
