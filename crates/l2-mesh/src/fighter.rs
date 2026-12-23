//! Fighter bind and motion conversion in the same basis as the editor preview.
use l2_ue2::fighter::{Bone, Header};
type Result<T> = std::result::Result<T, &'static str>;
type Q = [f64; 4];
type P = [f64; 3];
pub fn scale(h: &Header) -> Result<f64> {
    let x = h.scale[0];
    if x <= 0. || !x.is_finite() || h.scale != [x; 3] {
        return Err("unsupported master scale");
    }
    if h.origin[..2] != [0., 0.] || !h.origin[2].is_finite() || h.rotation != [0, 49152, 0] {
        return Err("unsupported master basis");
    }
    Ok(x / 100.)
}
pub fn translate([x, y, z]: P, s: f64, sole: f64) -> P {
    [-x, z - sole, -y].map(|v| v * s)
}
fn unit<const N: usize>(a: [f64; N]) -> Result<[f64; N]> {
    let norm = l2_ue2::fighter::norm(&a);
    if !norm.is_finite() || norm == 0. {
        return Err("invalid direction");
    }
    Ok(a.map(|x| x / norm))
}
pub fn normal([x, y, z]: P) -> Result<P> {
    unit([-x, z, -y])
}
pub fn orient([x, y, z, w]: Q, i: usize) -> Result<Q> {
    unit(if i == 0 {
        [x, -z, y, w]
    } else {
        [-x, z, -y, w]
    })
}
fn mul([x, y, z, w]: Q, [a, b, c, d]: Q) -> Q {
    [
        w * a + x * d + y * c - z * b,
        w * b + y * d + z * a - x * c,
        w * c + z * d + x * b - y * a,
        w * d - x * a - y * b - z * c,
    ]
}
fn inv([x, y, z, w]: Q) -> Q {
    [-x, -y, -z, w]
}
fn rotate(q: Q, [x, y, z]: P) -> P {
    mul(mul(q, [x, y, z, 0.]), inv(q))[..3].try_into().unwrap()
}
#[derive(Clone, Copy)]
pub struct Pose {
    pub p: P,
    pub q: Q,
}
impl Pose {
    pub fn child(self, c: Self) -> Result<Self> {
        let offset = rotate(self.q, c.p);
        Ok(Self {
            p: std::array::from_fn(|i| self.p[i] + offset[i]),
            q: unit(mul(self.q, c.q))?,
        })
    }
    pub fn inverse(self) -> [f64; 16] {
        let mut m = [0.; 16];
        let q = inv(self.q);
        for i in 0..3 {
            let mut v = [0.; 3];
            v[i] = 1.;
            m[i * 4..i * 4 + 3].copy_from_slice(&rotate(q, v))
        }
        m[12..15].copy_from_slice(&rotate(q, self.p.map(|x| -x)));
        m[15] = 1.;
        m
    }
}
fn paths(bones: &[Bone]) -> Vec<Vec<&str>> {
    let mut out: Vec<Vec<&str>> = vec![];
    for (i, b) in bones.iter().enumerate() {
        let mut p = if i == 0 {
            vec![]
        } else {
            out[b.parent].clone()
        };
        p.push(&b.name);
        out.push(p)
    }
    out
}
pub fn compare(bones: &[Bone], anim: &[Bone]) -> Vec<Option<usize>> {
    let a = paths(bones);
    let b = paths(anim);
    a.iter()
        .map(|p| {
            let mut iter = b.iter().enumerate().filter(|(_, v)| v == &p);
            let (i, _) = iter.next()?;
            (iter.next().is_none() && a.iter().filter(|v| *v == p).count() == 1).then_some(i)
        })
        .collect()
}
pub fn mapping(bones: &[Bone], anim: &[Bone], reference: &[Bone]) -> Result<Vec<usize>> {
    if bones.len() != anim.len()
        || reference.len() != anim.len()
        || compare(reference, anim)
            .iter()
            .enumerate()
            .any(|(i, v)| *v != Some(i))
    {
        return Err("reference hierarchy");
    }
    let mut map = vec![];
    for (i, j) in compare(bones, anim).into_iter().enumerate() {
        if j.is_none()
            && (!matches!(
                (i, bones[i].name.as_str()),
                (27, "Bip01_R_Finger01") | (28, "Bip01_R_Finger0Nub")
            ) || reference[i].parent != bones[i].parent
                || reference[i]
                    .pose
                    .iter()
                    .zip(bones[i].pose)
                    .any(|(x, y)| (x - y).abs() >= 1e-5))
        {
            return Err("unresolved joint");
        }
        map.push(j.unwrap_or(i));
    }
    let mut seen = std::collections::HashSet::new();
    for (i, &j) in map.iter().enumerate() {
        if !seen.insert(j) || anim[j].parent != map[bones[i].parent] {
            return Err("non-bijective skeleton");
        }
    }
    Ok(map)
}
#[test]
fn rotated_parent() {
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let pose = Pose {
        p: [3., 4., 0.],
        q: [0., 0., q, q],
    }
    .child(Pose {
        p: [2., 0., 0.],
        q: [0., 0., 0., 1.],
    })
    .unwrap();
    let m = pose.inverse();
    let p = pose.p;
    assert!((p[1] - 6.).abs() < 1e-6);
    for i in 0..3 {
        assert!((p[0] * m[i] + p[1] * m[i + 4] + p[2] * m[i + 8] + m[i + 12]).abs() < 1e-6)
    }
    let v = [q, 0., 0., q];
    assert_eq!(orient(v, 0).unwrap()[0], -orient(v, 1).unwrap()[0]);
}
#[test]
fn unique_siblings() {
    let b = |v: &str| Bone {
        name: v.into(),
        parent: 0,
        pose: [0.; 7],
    };
    let a = [b("root"), b("left"), b("right")];
    let t = [b("root"), b("right"), b("left")];
    assert_eq!(mapping(&a, &t, &t).unwrap(), [0, 2, 1]);
    assert!(mapping(&a, &t, &a).is_err());
    assert!(mapping(&[b("root"), b("left"), b("unknown")], &t, &t).is_err());
    assert_eq!(compare(&a, &[b("root"), b("right"), b("right")])[2], None);
}
#[test]
fn master_units() {
    let mut h = Header {
        scale: [1.03; 3],
        origin: [0., 0., 25.2],
        rotation: [0, 49152, 0],
        reference: 0,
        bones: vec![],
    };
    assert_eq!(scale(&h).unwrap(), 1.03 / 100.);
    h.scale[0] = 2.;
    assert!(scale(&h).is_err());
    h.scale = [2.; 3];
    h.rotation = [0; 3];
    assert!(scale(&h).is_err());
}
