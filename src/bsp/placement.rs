use super::{brush::Brush, polygon::Polygon, transform::Affine};
/// Caller-reviewed UE brush-local to UE world transform, not inferred from raw actor tags.
pub struct Placement {
    pub source_ref: i32,
    pub world: Affine,
}
/// Resolve all imported brushes transactionally for diagnostic rendering, without CSG.
pub fn placed_polygons(
    brushes: &[Brush],
    placements: &[Placement],
    origin: [f64; 3],
    epsilon: f64,
) -> Result<Vec<Vec<Polygon>>, &'static str> {
    if !epsilon.is_finite() || epsilon <= 0. || brushes.len() != placements.len() {
        return Err("invalid placement set");
    }
    let axes = Affine::ue_to_local(origin).ok_or("invalid origin")?;
    let mut map = std::collections::BTreeMap::new();
    for p in placements {
        if p.source_ref <= 0 || map.insert(p.source_ref, &p.world).is_some() {
            return Err("duplicate placement");
        }
    }
    let mut out = Vec::new();
    for b in brushes {
        let world = map.remove(&b.source_ref).ok_or("missing placement")?;
        let local = world.then(&axes).ok_or("invalid placement transform")?;
        out.push(b.transformed(&local, epsilon)?);
    }
    if !map.is_empty() {
        return Err("unused placement");
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::super::polygon::Surface;
    use super::*;
    #[test]
    fn explicit_placement() {
        let b = Brush {
            source_ref: 7,
            order_index: 0,
            raw_operation: None,
            polygons: vec![Polygon {
                vertices: vec![[0., 0., 0.], [100., 0., 0.], [0., 100., 0.]],
                surface: Surface {
                    brush_ref: 7,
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
        let brushes = [b];
        let p = Placement {
            source_ref: 7,
            world: Affine {
                linear: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                translation: [100., 200., 300.],
            },
        };
        let out = placed_polygons(&brushes, &[p], [100., 200., 300.], 1e-8).unwrap();
        assert_eq!(
            out[0][0].vertices,
            vec![[0., 0., 1.], [1., 0., 0.], [0., 0., 0.]]
        );
        assert_eq!(out[0][0].surface.normal, [0., 1., 0.]);
        assert!(placed_polygons(&brushes, &[], [0.; 3], 1e-8).is_err());
        assert_eq!(brushes[0].polygons[0].vertices[1], [100., 0., 0.]);
    }
}
