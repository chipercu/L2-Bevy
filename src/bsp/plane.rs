//! Geometry in source units, independent of Bevy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    normal: [f64; 3],
    origin: [f64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Front,
    Back,
    Coplanar,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Plane {
    pub fn flipped(self) -> Self {
        Self {
            normal: self.normal.map(|x| -x),
            origin: self.origin,
        }
    }
    pub fn normal(&self) -> [f64; 3] {
        self.normal
    }

    pub fn from_point_normal(point: [f64; 3], normal: [f64; 3]) -> Option<Self> {
        if !point.iter().chain(normal.iter()).all(|v| v.is_finite()) {
            return None;
        }
        let length = normal[0].hypot(normal[1]).hypot(normal[2]);
        if length == 0.0 || !length.is_finite() {
            return None;
        }
        let normal = normal.map(|v| v / length);
        Some(Self {
            normal,
            origin: point,
        })
    }

    pub fn signed_distance(&self, point: [f64; 3]) -> Option<f64> {
        let d = dot(
            self.normal,
            std::array::from_fn(|k| point[k] - self.origin[k]),
        );
        d.is_finite().then_some(d)
    }

    pub fn classify(&self, point: [f64; 3], epsilon: f64) -> Option<Side> {
        if !epsilon.is_finite() || epsilon < 0.0 {
            return None;
        }
        let d = self.signed_distance(point)?;
        Some(if d > epsilon {
            Side::Front
        } else if d < -epsilon {
            Side::Back
        } else {
            Side::Coplanar
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_plane_and_tolerance() {
        let p = Plane::from_point_normal([2., 0., 0.], [4., 0., 0.]).unwrap();
        assert_eq!(p.classify([3., 0., 0.], 0.01), Some(Side::Front));
        assert_eq!(p.classify([1., 0., 0.], 0.01), Some(Side::Back));
        assert_eq!(p.classify([2.005, 0., 0.], 0.01), Some(Side::Coplanar));
    }
    #[test]
    fn rejects_invalid_geometry() {
        assert!(Plane::from_point_normal([0.; 3], [0.; 3]).is_none());
        let p = Plane::from_point_normal([0.; 3], [1., 0., 0.]).unwrap();
        assert_eq!(p.classify([f64::NAN, 0., 0.], 0.), None);
        assert_eq!(p.classify([0.; 3], -1.), None);
    }
}
