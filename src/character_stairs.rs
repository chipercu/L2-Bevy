//! Editor-only walking aid. Recognise repeated horizontal treads from
//! resident geometry. This does not infer server flags or change BSP.
use bevy::{mesh::Indices, prelude::*};
use std::sync::Arc;

#[derive(Clone, Component)]
pub(crate) struct Treads(Arc<[[Vec3; 3]]>);

fn repeated(heights: &mut Vec<f32>) -> bool {
    heights.sort_unstable_by(f32::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < 0.004);
    heights.windows(4).any(|w| {
        let rise = (w[3] - w[0]) / 3.;
        (0.04..=0.18).contains(&rise) && w.windows(2).all(|s| (s[1] - s[0] - rise).abs() < 0.006)
    })
}

impl Treads {
    pub(crate) fn detect<'a>(meshes: impl Iterator<Item = &'a Mesh>) -> Option<Self> {
        let mut faces = Vec::new();
        for mesh in meshes {
            let Some(Indices::U16(ids)) = mesh.indices() else {
                continue;
            };
            if !(12..=6144).contains(&ids.len()) {
                continue;
            }
            let pts = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
            let mut levels = Vec::new();
            let start = faces.len();
            for tri in ids.chunks_exact(3) {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| Vec3::from(pts[i as usize]));
                if (a.y - b.y).abs() > 0.002 || (a.y - c.y).abs() > 0.002 {
                    continue;
                }
                if (b - a).cross(c - a).y.abs() < 0.035 {
                    continue;
                }
                faces.push([a, b, c]);
                levels.push(a.y);
            }
            if !repeated(&mut levels) {
                faces.truncate(start)
            }
        }
        (!faces.is_empty()).then(|| Self(faces.into()))
    }
}

pub(super) fn nearby(query: &Query<(&GlobalTransform, &Treads)>, p: Vec3) -> Vec<[Vec3; 3]> {
    let mut result = Vec::new();
    for (pose, steps) in query {
        for tri in steps.0.iter() {
            let [a, b, c] = tri.map(|v| pose.transform_point(v));
            if (a.y - b.y).abs() > 0.004
                || (a.y - c.y).abs() > 0.004
                || (b - a).cross(c - a).y <= 0.
            {
                continue;
            }
            if (p - a.min(b).min(c)).min_element() >= -1.5
                && (a.max(b).max(c) - p).min_element() >= -1.5
            {
                result.push([a, b, c])
            }
        }
    }
    result
}

pub(super) fn pick(
    query: &Query<(&GlobalTransform, &Treads)>,
    o: Vec3,
    d: Vec3,
    mut max: f32,
) -> Option<Vec3> {
    if d.y >= -0.0001 {
        return None;
    }
    let mut best = None;
    for (pose, steps) in query {
        for tri in steps.0.iter() {
            let [a, b, c] = tri.map(|v| pose.transform_point(v));
            if (a.y - b.y).abs() > 0.004
                || (a.y - c.y).abs() > 0.004
                || (b - a).cross(c - a).y <= 0.
            {
                continue;
            }
            let t = (a.y - o.y) / d.y;
            if !(0.0..max).contains(&t) {
                continue;
            }
            let hit = o + d * t;
            let [u, v, w, p] = [a.xz(), b.xz(), c.xz(), hit.xz()];
            if (v - u).perp_dot(p - u) <= 0.
                && (w - v).perp_dot(p - v) <= 0.
                && (u - w).perp_dot(p - w) <= 0.
            {
                max = t;
                best = Some(hit);
            }
        }
    }
    best
}

// A small footprint lets the toes reach the next tread before the capsule
// touches the vertical BSP at the upper landing.
pub(super) fn support(faces: &[[Vec3; 3]], xz: Vec2, foot: f32) -> Option<f32> {
    let mut top = None;
    for &[a, b, c] in faces {
        if a.y - foot > 0.19 || foot - a.y > 0.20 {
            continue;
        }
        let [u, v, w] = [a.xz(), b.xz(), c.xz()];
        if [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
            .iter()
            .any(|offset| {
                let p = xz + *offset * super::RADIUS as f32;
                (v - u).perp_dot(p - u) <= 1e-5
                    && (w - v).perp_dot(p - v) <= 1e-5
                    && (u - w).perp_dot(p - w) <= 1e-5
            })
        {
            top = Some(top.map_or(a.y, |h: f32| h.max(a.y)))
        }
    }
    top.map(|y| y + 0.015)
}

#[test]
fn finite_flight_requires_repeated_rises_and_real_support() {
    assert!(repeated(&mut vec![0.24, 0.16, 0., 0.08, 0.08]));
    assert!(!repeated(&mut vec![0., 0., 0.07, 0.11, 0.35]));
    let steps = [[Vec3::ZERO, Vec3::Z, Vec3::X]];
    assert!(support(&steps, Vec2::splat(0.3), 0.1).is_some());
    assert!(support(&steps, Vec2::splat(0.3), -0.4).is_none());
    assert!(support(&steps, Vec2::ONE, 0.).is_none());
}
