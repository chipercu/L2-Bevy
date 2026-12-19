//! M1.5 placement primitives and the editor orientation preview.
use crate::terrain::reference::ue_to_local;

use bevy::prelude::{Quat, Transform, Vec3};

/// Source fields are optional. Keep omitted values distinct from explicit zeros.
#[derive(Clone, Copy, Debug, Default)]
pub struct ActorPlacement {
    pub rotation: Option<[i32; 3]>,
    pub draw_scale: Option<f32>,
    pub draw_scale_3d: Option<[f32; 3]>,
    pub pre_pivot: Option<[f32; 3]>,
}

impl ActorPlacement {
    /// Editor preview convention, ADR 093. The mesh is already in metres and
    /// X,Z,Y order. Conjugating the UE axes by that reflection changes signs.
    pub fn preview_transform(&self, position: Vec3) -> Result<Transform, &'static str> {
        if self.pre_pivot.is_some_and(|p| p != [0.; 3]) {
            return Err("Ненулевой PrePivot ещё не проверен");
        }
        let [x, y, z] = self.draw_scale_3d.unwrap_or([1.; 3]);
        let scale = Vec3::new(x, z, y) * self.draw_scale.unwrap_or(1.);
        let determinant = scale.x * scale.y * scale.z;
        if !position.is_finite() || !scale.is_finite() || !determinant.is_normal() {
            return Err("Нулевой или недопустимый масштаб либо позиция");
        }
        let [pitch, yaw, roll] = self.rotation.unwrap_or_default().map(|v| {
            // Reduce in integer space before conversion, including negative turns.
            f32::from(v as i16) * (std::f32::consts::TAU / 65536.)
        });
        let rotation = Quat::from_rotation_y(-yaw)
            * Quat::from_rotation_z(pitch)
            * Quat::from_rotation_x(roll);
        Ok(Transform {
            translation: position,
            rotation: rotation.normalize(),
            scale,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlacementCell(pub i32, pub i32);

/// Convert source coordinates using the same origin and axes as terrain.
pub fn local_position(source: [f64; 3], origin: [f64; 3]) -> Option<[f32; 3]> {
    let local = ue_to_local(source, origin).map(|v| v as f32);
    local.iter().all(|v| v.is_finite()).then_some(local)
}

/// Half-open XZ cells; negative coordinates use floor, not truncation.
pub fn placement_cell(local: [f32; 3], size_m: f32) -> Option<PlacementCell> {
    if !size_m.is_finite() || size_m <= 0.0 || !local.iter().all(|v| v.is_finite()) {
        return None;
    }
    let index = |v: f32| {
        let n = (f64::from(v) / f64::from(size_m)).floor();
        (n >= f64::from(i32::MIN) && n <= f64::from(i32::MAX)).then_some(n as i32)
    };
    Some(PlacementCell(index(local[0])?, index(local[2])?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actor_axes_and_turns() {
        let check = |r, axis: Vec3, expected: Vec3| {
            let placement = ActorPlacement {
                rotation: Some(r),
                ..Default::default()
            };
            let t = placement.preview_transform(Vec3::ZERO).unwrap();
            assert!(t.transform_point(axis).abs_diff_eq(expected, 1e-6));
        };
        check([0, 16384, 0], Vec3::X, Vec3::Z);
        check([16384, 0, 0], Vec3::X, Vec3::Y);
        check([0, 0, 16384], Vec3::Z, Vec3::NEG_Y);
        check([0, -32768, 0], Vec3::X, Vec3::NEG_X);
        check([0, -65536 - 16384, 0], Vec3::X, Vec3::NEG_Z);
        check(
            [i32::MIN, i32::MAX, 0],
            Vec3::X,
            Vec3::new(1., 0., -0.000095874),
        );
    }

    #[test]
    fn rotation_matches_source_basis_after_signed_local_scale() {
        // Independent source-space forward/right/up basis, before Y/Z exchange.
        for angles in [
            [-392, 4152, 248],
            [2448, -21856, -2872],
            [12345, -65552, 35678],
        ] {
            let [(sp, cp), (sy, cy), (sr, cr)] =
                angles.map(|v| (f64::from(v) * std::f64::consts::TAU / 65536.).sin_cos());
            let forward = [cp * cy, cp * sy, sp];
            let right = [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp];
            let up = [-cr * sp * cy - sr * sy, -cr * sp * sy + sr * cy, cr * cp];
            let actor = ActorPlacement {
                rotation: Some(angles),
                draw_scale: Some(1.5),
                draw_scale_3d: Some([-1., 2., 3.]),
                pre_pivot: None,
            };
            let origin = Vec3::new(7., -8., 5.);
            let t = actor.preview_transform(origin).unwrap();
            for (local, basis, k) in [
                (Vec3::X, forward, -1.5),
                (Vec3::Z, right, 3.),
                (Vec3::Y, up, 4.5),
            ] {
                let [x, y, z] = basis.map(|v| (v * k) as f32);
                assert!(
                    t.transform_point(local)
                        .abs_diff_eq(origin + Vec3::new(x, z, y), 2e-6)
                );
            }
        }
    }

    #[test]
    fn absent_fields_are_neutral_but_invalid_transforms_never_become_identity() {
        let mut actor = ActorPlacement::default();
        assert_eq!(
            actor.preview_transform(Vec3::ZERO).unwrap(),
            Transform::IDENTITY
        );
        for factor in [0., f32::NAN, f32::INFINITY] {
            actor.draw_scale = Some(factor);
            assert!(actor.preview_transform(Vec3::ZERO).is_err());
        }
        actor.draw_scale = None;
        actor.draw_scale_3d = Some([1., 0., 1.]);
        assert!(actor.preview_transform(Vec3::ZERO).is_err());
        actor.draw_scale_3d = None;
        actor.pre_pivot = Some([0., 1., 0.]);
        assert!(actor.preview_transform(Vec3::ZERO).is_err());
    }

    #[test]
    fn terrain_axes_and_origin() {
        let origin = [-81920.0, 147456.0, 0.0];
        assert_eq!(
            local_position([-81820.0, 147656.0, 300.0], origin),
            Some([1.0, 3.0, 2.0])
        );
        assert_eq!(local_position([f64::NAN, 0.0, 0.0], origin), None);
    }
    #[test]
    fn fence_ends_reach_independently_placed_posts() {
        // Horizontal offsets in metres from three 17_22 actors to the separate
        // posts at either end. The unscaled post bounds extend over 0.24 m on each side.
        let cases = [
            (-16384, 1.2, [[0.00078, 7.97297], [0.00078, -7.86703]]),
            (-30720, 1., [[6.48406, 1.29063], [-6.535, -1.29953]]),
            (-30720, 1., [[6.37406, 1.27063], [-6.43594, -1.24938]]),
        ];
        for (yaw, scale, posts) in cases {
            let actor = ActorPlacement {
                rotation: Some([0, yaw, 0]),
                draw_scale_3d: (scale != 1.).then_some([scale, 1., 1.]),
                ..Default::default()
            };
            let t = actor.preview_transform(Vec3::ZERO).unwrap();
            for (x, [px, pz]) in [-6.588954, 6.588954].into_iter().zip(posts) {
                let end = t.transform_point(Vec3::X * x);
                assert!((end.x - px).hypot(end.z - pz) < 0.10);
            }
        }
    }

    #[test]
    fn half_open_cells_and_invalid_inputs() {
        assert_eq!(
            placement_cell([-0.1, 100.0, 64.0], 64.0),
            Some(PlacementCell(-1, 1))
        );
        assert_eq!(
            placement_cell([-64.0, 0.0, 63.9], 64.0),
            Some(PlacementCell(-1, 0))
        );
        assert_eq!(placement_cell([0.0; 3], 0.0), None);
        assert_eq!(placement_cell([f32::MAX, 0.0, 0.0], 1.0), None);
    }
}
