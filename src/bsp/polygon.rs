use super::{plane::Plane, split::{split_convex, Split}};

#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub brush_ref: i32,
    pub polygon_index: u32,
    pub material_ref: i32,
    pub flags: u32,
    pub base: [f64; 3],
    pub normal: [f64; 3],
    pub texture_u: [f64; 3],
    pub texture_v: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Polygon {
    pub vertices: Vec<[f64; 3]>,
    pub surface: Surface,
}

#[derive(Debug, PartialEq)]
pub enum PolygonSplit {
    Front, Back, Coplanar,
    Spanning { front: Polygon, back: Polygon },
}

impl Polygon {
    /// Input must be ordered, planar and convex. Metadata remains in source space.
    pub fn split(&self, plane: &Plane, epsilon: f64) -> Option<PolygonSplit> {
        Some(match split_convex(&self.vertices, plane, epsilon)? {
            Split::Front => PolygonSplit::Front,
            Split::Back => PolygonSplit::Back,
            Split::Coplanar => PolygonSplit::Coplanar,
            Split::Spanning { front, back } => PolygonSplit::Spanning {
                front: Polygon { vertices: front, surface: self.surface.clone() },
                back: Polygon { vertices: back, surface: self.surface.clone() },
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_preserves_surface_identity() {
        let p = Polygon {
            vertices: vec![[-1.,-1.,0.],[1.,-1.,0.],[1.,1.,0.],[-1.,1.,0.]],
            surface: Surface { brush_ref: 42, polygon_index: 3, material_ref: -7,
                flags: 16, base: [0.;3], normal: [0.,0.,1.],
                texture_u: [1.,0.,0.], texture_v: [0.,1.,0.] },
        };
        let plane = Plane::from_point_normal([0.;3],[1.,0.,0.]).unwrap();
        let PolygonSplit::Spanning { front, back } = p.split(&plane,1e-8).unwrap() else { panic!("expected split") };
        assert_eq!(front.surface,p.surface);
        assert_eq!(back.surface,p.surface);
        assert_eq!(front.vertices.len(),4);
        assert_eq!(back.vertices.len(),4);
    }
}
