use super::{
    plane::Plane,
    split::{Split, split_convex},
};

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
    Front,
    Back,
    Coplanar,
    Spanning { front: Polygon, back: Polygon },
}

impl Polygon {
    /// Reverse solid orientation without changing the source texture basis.
    pub fn flip(&mut self) {
        self.vertices.reverse();
        self.surface.normal = self.surface.normal.map(|x| -x);
    }

    /// Conservative validation of a strictly convex, ordered planar polygon.
    pub fn validate_convex(&self, epsilon: f64) -> bool {
        self.validate_boundary(epsilon, false)
    }

    pub fn validate_boundary(&self, epsilon: f64, allow_collinear: bool) -> bool {
        self.boundary_error(epsilon, allow_collinear).is_none()
    }
    pub fn boundary_error(&self, epsilon: f64, allow_collinear: bool) -> Option<&'static str> {
        let v = &self.vertices;
        if v.len() < 3 || !epsilon.is_finite() || epsilon <= 0.0 {
            return Some("invalid boundary limits");
        }
        let Some(plane) = Plane::from_point_normal(v[0], self.surface.normal) else {
            return Some("invalid normal");
        };
        if !v
            .iter()
            .all(|&p| plane.classify(p, epsilon) == Some(super::plane::Side::Coplanar))
        {
            return Some("nonplanar face");
        }
        let n = self.surface.normal;
        let len = n[0].hypot(n[1]).hypot(n[2]);
        let n = n.map(|x| x / len);
        let mut sign = 0.0_f64;
        for i in 0..v.len() {
            let a = v[i];
            let b = v[(i + 1) % v.len()];
            let e: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let length = e[0].hypot(e[1]).hypot(e[2]);
            if !length.is_finite() || length <= epsilon {
                return Some("short edge");
            }
            let e = e.map(|x| x / length);
            for j in 0..v.len() {
                if j == i || j == (i + 1) % v.len() {
                    continue;
                }
                let d: [f64; 3] = std::array::from_fn(|k| v[j][k] - a[k]);
                let c = [
                    e[1] * d[2] - e[2] * d[1],
                    e[2] * d[0] - e[0] * d[2],
                    e[0] * d[1] - e[1] * d[0],
                ];
                let side = (0..3).map(|k| c[k] * n[k]).sum::<f64>();
                if !side.is_finite() {
                    return Some("nonfinite side");
                }
                if side.abs() <= epsilon {
                    if allow_collinear {
                        continue;
                    } else {
                        return Some("collinear vertex");
                    }
                }
                if sign == 0.0 {
                    sign = side.signum();
                }
                if side.signum() != sign {
                    return Some("nonconvex face");
                }
            }
        }
        if sign == 0.0 { Some("zero area") } else { None }
    }

    /// Input must be ordered, planar and convex. Metadata remains in source space.
    pub fn split(&self, plane: &Plane, epsilon: f64) -> Option<PolygonSplit> {
        Some(match split_convex(&self.vertices, plane, epsilon)? {
            Split::Front => PolygonSplit::Front,
            Split::Back => PolygonSplit::Back,
            Split::Coplanar => PolygonSplit::Coplanar,
            Split::Spanning { front, back } => PolygonSplit::Spanning {
                front: Polygon {
                    vertices: front,
                    surface: self.surface.clone(),
                },
                back: Polygon {
                    vertices: back,
                    surface: self.surface.clone(),
                },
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
            vertices: vec![[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]],
            surface: Surface {
                brush_ref: 42,
                polygon_index: 3,
                material_ref: -7,
                flags: 16,
                base: [0.; 3],
                normal: [0., 0., 1.],
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        };
        assert!(p.validate_convex(1e-8));
        let mut invalid = p.clone();
        invalid.vertices.swap(1, 2);
        assert!(!invalid.validate_convex(1e-8));
        invalid = p.clone();
        invalid.vertices[1][2] = 1.;
        assert!(!invalid.validate_convex(1e-8));
        let plane = Plane::from_point_normal([0.; 3], [1., 0., 0.]).unwrap();
        let PolygonSplit::Spanning { front, back } = p.split(&plane, 1e-8).unwrap() else {
            panic!("expected split")
        };
        assert_eq!(front.surface, p.surface);
        assert_eq!(back.surface, p.surface);
        assert_eq!(front.vertices.len(), 4);
        assert_eq!(back.vertices.len(), 4);
    }
}
