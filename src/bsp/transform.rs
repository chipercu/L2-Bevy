use super::vertex::Vertex;
/// Explicit affine transform; legacy Unreal brush composition is not assumed.
#[derive(Clone, Copy)]
pub struct Affine {
    pub linear: [[f64; 3]; 3],
    pub translation: Vertex,
}
impl Affine {
    pub fn point(&self, p: Vertex) -> Option<Vertex> {
        let v = std::array::from_fn(|i| {
            self.translation[i] + (0..3).map(|j| self.linear[i][j] * p[j]).sum::<f64>()
        });
        v.iter().all(|x| x.is_finite()).then_some(v)
    }
}

impl Affine {
    pub fn determinant(&self) -> f64 {
        let [a, b, c] = self.linear;
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    }
    /// Transform a covector (normal or texture gradient), without normalization.
    pub fn covector(&self, v: Vertex) -> Option<Vertex> {
        let [a, b, c] = self.linear;
        let cross = |u: Vertex, w: Vertex| {
            [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ]
        };
        let d = self.determinant();
        if !d.is_finite() || d == 0.0 {
            return None;
        }
        let rows = [cross(b, c), cross(c, a), cross(a, b)];
        let out = rows.map(|r| (0..3).map(|i| r[i] * v[i]).sum::<f64>() / d);
        out.iter().all(|x| x.is_finite()).then_some(out)
    }
    /// Preserve source UV values under affine transformation, including reflection.
    pub fn polygon(&self, p: &super::polygon::Polygon) -> Option<super::polygon::Polygon> {
        let mut q = p.clone();
        q.vertices = p
            .vertices
            .iter()
            .map(|&v| self.point(v))
            .collect::<Option<_>>()?;
        q.surface.base = self.point(p.surface.base)?;
        let n = self.covector(p.surface.normal)?;
        let len = n[0].hypot(n[1]).hypot(n[2]);
        if !len.is_finite() || len == 0.0 {
            return None;
        }
        q.surface.normal = n.map(|x| x / len);
        q.surface.texture_u = self.covector(p.surface.texture_u)?;
        q.surface.texture_v = self.covector(p.surface.texture_v)?;
        if self.determinant() < 0.0 {
            q.vertices.reverse();
        }
        Some(q)
    }
}
#[cfg(test)]
mod tests {
    use super::super::{
        material::source_uv,
        polygon::{Polygon, Surface},
    };
    use super::*;
    #[test]
    fn reflected_nonuniform_transform_preserves_uv() {
        let p = Polygon {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            surface: Surface {
                brush_ref: 1,
                polygon_index: 0,
                material_ref: -1,
                flags: 0,
                base: [0.; 3],
                normal: [0., 0., 1.],
                texture_u: [1., 0., 0.],
                texture_v: [0., 1., 0.],
            },
        };
        let a = Affine {
            linear: [[-2., 0., 0.], [0., 3., 0.], [0., 0., 4.]],
            translation: [5., 6., 7.],
        };
        let q = a.polygon(&p).unwrap();
        assert_eq!(q.vertices[0], a.point(p.vertices[2]).unwrap());
        assert_eq!(q.surface.normal, [0., 0., 1.]);
        for v in p.vertices {
            assert_eq!(
                source_uv(&p.surface, v),
                source_uv(&q.surface, a.point(v).unwrap())
            );
        }
        assert!(q.validate_convex(1e-8));
        let singular = Affine {
            linear: [[0.; 3]; 3],
            translation: [0.; 3],
        };
        assert!(singular.covector([1., 0., 0.]).is_none());
    }
}

impl Affine {
    /// Apply self first, then next.
    pub fn then(&self, next: &Self) -> Option<Self> {
        let linear: [[f64; 3]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|j| (0..3).map(|k| next.linear[i][k] * self.linear[k][j]).sum())
        });
        let translation = next.point(self.translation)?;
        if !linear.iter().flatten().all(|x| x.is_finite()) {
            return None;
        }
        Some(Self {
            linear,
            translation,
        })
    }
    /// Existing terrain convention: UE X,Y,Z -> local X,Z,Y, centimeters to meters.
    pub fn ue_to_local(origin: Vertex) -> Option<Self> {
        if !origin.iter().all(|x| x.is_finite()) {
            return None;
        }
        Some(Self {
            linear: [[0.01, 0., 0.], [0., 0., 0.01], [0., 0.01, 0.]],
            translation: [-origin[0] / 100., -origin[2] / 100., -origin[1] / 100.],
        })
    }
}
#[cfg(test)]
mod composition_tests {
    use super::*;
    #[test]
    fn composition_and_world_axes() {
        let a = Affine {
            linear: [[2., 0., 0.], [0., 3., 0.], [0., 0., 4.]],
            translation: [10., 20., 30.],
        };
        let b = Affine::ue_to_local([10., 20., 30.]).unwrap();
        let p = [100., 200., 300.];
        let q = a.then(&b).unwrap().point(p).unwrap();
        let expected = b.point(a.point(p).unwrap()).unwrap();
        for i in 0..3 {
            assert!((q[i] - expected[i]).abs() < 1e-10);
        }
        for (actual, want) in q.into_iter().zip([2., 12., 6.]) {
            assert!((actual - want).abs() < 1e-10);
        }
        assert!(b.determinant() < 0.);
    }
}

impl Affine {
    /// Explicit convention: location + linear * (point - pivot).
    /// Caller must establish the legacy scale, rotation and shear composition.
    pub fn around_pivot(linear: [[f64; 3]; 3], pivot: Vertex, location: Vertex) -> Option<Self> {
        let mut a = Self {
            linear,
            translation: [0.; 3],
        };
        let offset = a.point(pivot)?;
        a.translation = std::array::from_fn(|i| location[i] - offset[i]);
        if !a.translation.iter().all(|x| x.is_finite())
            || !a.determinant().is_finite()
            || a.determinant() == 0.0
        {
            return None;
        }
        Some(a)
    }
}
#[cfg(test)]
mod pivot_tests {
    use super::*;
    #[test]
    fn pivot_maps_to_location() {
        let a = Affine::around_pivot(
            [[2., 0., 0.], [0., 3., 0.], [0., 0., 4.]],
            [1., 2., 3.],
            [10., 20., 30.],
        )
        .unwrap();
        assert_eq!(a.point([1., 2., 3.]), Some([10., 20., 30.]));
        assert_eq!(a.point([2., 3., 4.]), Some([12., 23., 34.]));
    }
}

impl Affine {
    /// Candidate UE rotator convention, 65536 units per turn.
    /// Real legacy brush composition must be verified separately.
    pub fn ue_rotator(pitch: i32, yaw: i32, roll: i32) -> Self {
        let angle = |v: i32| (v.rem_euclid(65536) as f64) * std::f64::consts::TAU / 65536.;
        let (sp, cp) = angle(pitch).sin_cos();
        let (sy, cy) = angle(yaw).sin_cos();
        let (sr, cr) = angle(roll).sin_cos();
        Self {
            linear: [
                [cp * cy, sr * sp * cy - cr * sy, -(cr * sp * cy + sr * sy)],
                [cp * sy, sr * sp * sy + cr * cy, cy * sr - cr * sp * sy],
                [sp, -sr * cp, cr * cp],
            ],
            translation: [0.; 3],
        }
    }
    pub fn scale(s: Vertex) -> Option<Self> {
        if !s.iter().all(|x| x.is_finite() && *x != 0.) {
            return None;
        }
        Some(Self {
            linear: [[s[0], 0., 0.], [0., s[1], 0.], [0., 0., s[2]]],
            translation: [0.; 3],
        })
    }
}
#[cfg(test)]
mod rotator_tests {
    use super::*;
    #[test]
    fn candidate_quarter_turns() {
        for (r, want) in [
            (Affine::ue_rotator(0, 16384, 0), [0., 1., 0.]),
            (Affine::ue_rotator(16384, 0, 0), [0., 0., 1.]),
            (Affine::ue_rotator(0, 65536, 0), [1., 0., 0.]),
        ] {
            let v = r.point([1., 0., 0.]).unwrap();
            for i in 0..3 {
                assert!((v[i] - want[i]).abs() < 1e-10);
            }
            assert!((r.determinant() - 1.).abs() < 1e-10);
        }
        assert!(Affine::scale([1., 0., 1.]).is_none());
    }
}

impl Affine {
    /// Explicit shear: output[target] += rate * input[source].
    /// Does not interpret Unreal SheerAxis enum or legacy rate quantization.
    pub fn shear(target: usize, source: usize, rate: f64) -> Option<Self> {
        if target >= 3 || source >= 3 || target == source || !rate.is_finite() {
            return None;
        }
        let mut a = Self::scale([1.; 3])?;
        a.linear[target][source] = rate;
        Some(a)
    }
}
#[cfg(test)]
mod shear_tests {
    use super::*;
    #[test]
    fn explicit_shear_and_scale() {
        let s = Affine::shear(0, 1, 0.5).unwrap();
        assert_eq!(s.point([1., 2., 3.]), Some([2., 2., 3.]));
        assert_eq!(s.determinant(), 1.);
        assert_eq!(
            s.then(&Affine::scale([2., 3., 4.]).unwrap())
                .unwrap()
                .point([1., 2., 3.]),
            Some([4., 6., 12.])
        );
        assert!(Affine::shear(0, 0, 1.).is_none());
        assert!(Affine::shear(3, 0, 1.).is_none());
    }
}
