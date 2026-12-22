//! Local editor playtest. Input and locomotion stay independent of the display rig.
use super::{
    REFERENCE_ORIGIN, TerrainState, bsp_viewport::CanonicalLayer, editor, reference, seam,
};
use bevy::{camera_controller::free_camera::FreeCameraState, prelude::*};
use l2_bevy::bsp::{
    collision::CollisionMesh,
    collision_world::{CapsuleQuery, CollisionWorld, Walker},
};
#[cfg(feature = "editor-character")]
#[path = "character_fighter.rs"]
mod fighter;
#[path = "character_rig.rs"]
mod rig;
#[path = "character_stairs.rs"]
mod stairs;
pub(crate) use stairs::Treads;

// Salvation HumanFighter.xml, collisionMale. UE2 height is the centre-to-floor distance.
const FOOT: f64 = 23. / reference::UNITS_PER_METER;
const RADIUS: f64 = 9. / reference::UNITS_PER_METER;
const HALF: f64 = FOOT - RADIUS;
const WALK: f32 = 82. / reference::UNITS_PER_METER as f32;
const RUN: f32 = 132. / reference::UNITS_PER_METER as f32;
const STANDING_HEIGHT: f32 = (2. * FOOT) as f32;
const BUDGET: usize = 100_000;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function character_input(){return globalThis.l2CharacterInput?.()}"
)]
extern "C" {
    fn character_input() -> Option<Vec<f32>>;
}
#[cfg(not(target_arch = "wasm32"))]
fn character_input() -> Option<Vec<f32>> {
    None
}

fn height(t: &TerrainState, x: f64, z: f64) -> Option<f64> {
    t.fields
        .iter()
        .find_map(|h| reference::height_at_with(h, REFERENCE_ORIGIN, x, z, t.options))
        .or_else(|| t.seam_data.as_ref().and_then(|m| seam::height_at(m, x, z)))
}

// The reference height query respects holes and EdgeTurn. Refine the first
// sampled crossing, never interpolate between two disjoint terrain patches.
fn terrain_hit(
    o: Vec3,
    d: Vec3,
    max: f32,
    ground: impl Fn(f64, f64) -> Option<f64>,
) -> Option<f32> {
    let gap = |t: f32| {
        let p = o + t * d;
        ground(p.x.into(), p.z.into()).map(|h| p.y as f64 - h)
    };
    let mut lo = 0.;
    let mut above = gap(lo).is_some_and(|v| v >= 0.);
    while lo < max {
        let mut hi = (lo + 0.25).min(max);
        let Some(h) = gap(hi) else {
            above = false;
            lo = hi;
            continue;
        };
        if above && h <= 0. {
            for _ in 0..12 {
                let mid = (lo + hi) * 0.5;
                if gap(mid)? > 0. { lo = mid } else { hi = mid }
            }
            return Some(hi);
        }
        above = h > 0.;
        lo = hi;
    }
    None
}

pub(crate) fn trace(
    mesh: &CollisionMesh,
    t: &TerrainState,
    o: Vec3,
    d: Vec3,
    max: f32,
) -> Result<Option<f32>, &'static str> {
    let bsp = mesh
        .raycast(
            o.to_array().map(f64::from),
            d.to_array().map(f64::from),
            max.into(),
            BUDGET,
        )?
        .map(|h| h.distance as f32);
    Ok(terrain_hit(o, d, bsp.unwrap_or(max), |x, z| height(t, x, z)).or(bsp))
}

fn pick(
    camera: &Camera,
    pose: &Transform,
    ndc: Vec2,
    t: &TerrainState,
    mesh: &CollisionMesh,
    treads: &Query<(&GlobalTransform, &Treads)>,
) -> Option<Vec3> {
    if ndc.abs().max_element() > 1. {
        return None;
    }
    let ray = camera
        .clip_from_view()
        .inverse()
        .project_point3(ndc.extend(1.));
    let dir = (pose.rotation * ray).try_normalize()?;
    let dist = trace(mesh, t, pose.translation, dir, 1200.).ok()??;
    if let Some(p) = stairs::pick(treads, pose.translation, dir, dist) {
        return Some(p);
    }
    let p = pose.translation + dir * dist;
    // Validate upward support close to the hit. A wall isn't a destination.
    let o = p + Vec3::Y * 0.04;
    if let Some((hit, n)) = mesh
        .ground(o.to_array().map(f64::from), 0.08, BUDGET)
        .ok()?
        && n[1] >= 0.707
    {
        return Some(Vec3::from_array(hit.position.map(|x| x as f32)));
    }
    let h = height(t, p.x.into(), p.z.into())? as f32;
    if (p.y - h).abs() > 0.03 {
        return None;
    }
    for a in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let q = p + a * RADIUS as f32;
        if (height(t, q.x.into(), q.z.into())? as f32 - h).abs() > 0.1 {
            return None;
        }
    }
    Some(Vec3::new(p.x, h, p.z))
}

fn clear(world: &CollisionWorld, center: [f64; 3]) -> bool {
    matches!(world.capsule(center,HALF,RADIUS,BUDGET),Ok(CapsuleQuery::Known(c)) if c.is_empty())
}

fn step(
    w: &mut Walker,
    world: &CollisionWorld,
    v: Vec2,
    dt: f32,
    ground: impl Fn(f64, f64) -> Option<f64>,
    treads: &[[Vec3; 3]],
) -> bool {
    let mut next = *w;
    let feet = (w.center[1] - FOOT) as f32;
    let path = Vec2::new(w.center[0] as f32, w.center[2] as f32) + v * dt;
    if w.grounded
        && let Some(h) = stairs::support(treads, path, feet)
        && h > feet
    {
        next.center[1] = h as f64 + FOOT + Walker::SKIN;
        if !clear(world, next.center) {
            return false;
        }
    }
    if next
        .step_capsule(world, v.to_array().map(f64::from), dt as f64, HALF, RADIUS)
        .is_err()
    {
        return false;
    }
    let [x, y, z] = next.center;
    let old = ground(w.center[0], w.center[2]);
    if let Some(h) = ground(x, z) {
        if y - FOOT < h + Walker::SKIN {
            let run = (x - w.center[0]).hypot(z - w.center[2]);
            if h - (w.center[1] - FOOT) > run + 0.02 || old.is_some_and(|o| h - o > run + 0.02) {
                return false;
            }
            next.center[1] = h + FOOT + Walker::SKIN;
            if !clear(world, next.center) {
                return false;
            }
            next.grounded = true;
            next.vertical_speed = 0.;
        }
    } else if old.is_some_and(|h| w.center[1] - FOOT - h < 0.04) && !next.grounded {
        return false;
    }
    if let Some(h) = stairs::support(treads, Vec2::new(x as f32, z as f32), feet) {
        let level = h as f64 + FOOT + Walker::SKIN;
        if (next.center[1] <= level || w.grounded && !next.grounded) && next.vertical_speed <= 0. {
            let center = [x, level, z];
            if clear(world, center) {
                next.center = center;
                next.grounded = true;
                next.vertical_speed = 0.;
            }
        }
    }
    *w = next;
    true
}

fn velocity(keys: Vec2, yaw: f32, goal: Option<Vec2>, speed: f32, dt: f32) -> Vec2 {
    if keys != Vec2::ZERO {
        return Vec2::from_angle(-yaw).rotate(keys.normalize()) * speed;
    }
    let Some(delta) = goal else { return Vec2::ZERO };
    delta.clamp_length_max(speed * dt) / dt
}

#[derive(Clone, Copy)]
struct Gesture {
    casting: bool,
    start: f64,
    duration: f64,
}

fn gesture_at(
    active: &mut Option<Gesture>,
    now: f64,
    request: f32,
    millis: f32,
    still: bool,
) -> (f32, f32) {
    if !still || active.is_some_and(|g| now - g.start >= g.duration) {
        *active = None;
    }
    if still
        && active.is_none()
        && matches!(request, 1.0 | 2.0)
        && (50.0..=4000.0).contains(&millis)
    {
        *active = Some(Gesture {
            casting: request == 2.,
            start: now,
            duration: f64::from(millis) / 1000.,
        });
    }
    active.map_or((0., 0.), |g| {
        let progress = ((now - g.start) / g.duration) as f32;
        if g.casting {
            (0., progress)
        } else {
            (progress, 0.)
        }
    })
}

pub(super) struct Session {
    saved: (Transform, FreeCameraState),
    walker: Walker,
    root: Entity,
    #[cfg(feature = "editor-character")]
    model: fighter::Fighter,
    yaw: f32,
    pitch: f32,
    distance: f32,
    facing: Quat,
    goal: Option<Vec2>,
    phase: f32,
    blend: f32,
    gesture: Option<Gesture>,
    status: &'static str,
}
impl Session {
    fn report(&mut self, s: &'static str) {
        if self.status != s {
            self.status = s;
            editor::publish("character", s)
        }
    }
    fn position(&self) -> Vec3 {
        Vec3::from_array(self.walker.center.map(|v| v as f32)) - Vec3::Y * FOOT as f32
    }
}

pub(super) fn update(
    mut session: Local<Option<Session>>,
    mut commands: Commands,
    mut assets: rig::RigAssets,
    #[cfg(feature = "editor-character")] mut models: fighter::Models,
    mut bones: Query<(&rig::Bone, &mut Transform), Without<Camera3d>>,
    mut camera: Query<(&Camera, &mut Transform, &mut FreeCameraState), With<Camera3d>>,
    stairs_query: Query<(&GlobalTransform, &Treads)>,
    layer: Res<CanonicalLayer>,
    terrain: Res<TerrainState>,
    time: Res<Time>,
) {
    let input = character_input();
    if input.is_none() && session.is_none() {
        return;
    }
    let Ok((camera, mut eye, mut controller)) = camera.single_mut() else {
        return;
    };
    let request = input
        .as_deref()
        .filter(|a| a.len() == 12 && a.iter().all(|x| x.is_finite()));
    let (Some(input), Some((world, mesh))) = (request, layer.play_space()) else {
        if let Some(s) = session.take() {
            commands.entity(s.root).despawn();
            (*eye, *controller) = s.saved;
        }
        if request.is_some() {
            editor::publish("character", "loading")
        }
        return;
    };
    if input[6] > 0. {
        let Some(point) = pick(
            camera,
            &eye,
            Vec2::new(input[7], input[8]),
            &terrain,
            mesh,
            &stairs_query,
        ) else {
            if let Some(s) = session.as_mut() {
                s.status = "";
                s.goal = None
            }
            editor::publish("character", "miss");
            return;
        };
        if let Some(s) = session.as_mut() {
            s.goal = Some(point.xz());
            s.status = "";
        } else {
            let mut center = point.to_array().map(f64::from);
            center[1] += FOOT + Walker::SKIN;
            if !clear(world, center) {
                editor::publish("character", "blocked");
                return;
            }
            let yaw = eye.rotation.to_euler(EulerRot::YXZ).0;
            let facing = Quat::from_rotation_y(yaw);
            let saved = (*eye, std::mem::take(&mut *controller));
            controller.enabled = false;
            let root = assets.spawn(&mut commands, point, facing);
            #[cfg(feature = "editor-character")]
            let (root, model) = {
                let anchor = commands
                    .spawn((Transform::default(), Visibility::default()))
                    .add_child(root)
                    .id();
                (anchor, models.load(root))
            };
            *session = Some(Session {
                saved,
                walker: Walker {
                    center,
                    grounded: true,
                    vertical_speed: 0.,
                },
                root,
                #[cfg(feature = "editor-character")]
                model,
                yaw,
                pitch: 0.26,
                distance: 2.1 * STANDING_HEIGHT,
                facing,
                goal: None,
                phase: 0.,
                blend: 0.,
                gesture: None,
                status: "",
            });
        }
    }
    let Some(s) = session.as_mut() else { return };
    s.yaw -= input[3] * 0.005;
    s.pitch = (s.pitch + input[4] * 0.005).clamp(-0.15, 1.28);
    s.distance = (s.distance * (input[5] * 0.001).exp()).clamp(0.85 * STANDING_HEIGHT, 10.);
    let keys = Vec2::new(input[0], input[1]);
    let running = input[2] > 0.;
    let speed = if running {
        RUN * input[9].clamp(0.5, 2.)
    } else {
        WALK
    };
    let before = s.position();
    if keys != Vec2::ZERO || s.goal.is_some_and(|p| p.distance(before.xz()) < 0.035) {
        s.goal = None
    }
    let dt = time.delta_secs().clamp(0.0001, 0.1);
    let v = velocity(keys, s.yaw, s.goal.map(|p| p - before.xz()), speed, dt);
    let steps = (dt * 30.).ceil() as usize;
    let treads = stairs::nearby(&stairs_query, before);
    for _ in 0..steps {
        if !step(
            &mut s.walker,
            world,
            v,
            dt / steps as f32,
            |x, z| height(&terrain, x, z),
            &treads,
        ) {
            break;
        }
    }
    let p = s.position();
    let motion = (p - before).xz();
    let moved = motion.length();
    let moving = moved > dt * 0.04;
    if moving {
        let look = Quat::from_rotation_y((-motion.x).atan2(-motion.y));
        s.facing = s.facing.slerp(look, 1. - (-18. * dt).exp());
        // Distance per loop at the template speed and the Hand clip's native rate.
        let stride = if running {
            RUN * 13. / 15.
        } else {
            WALK * 12. / 15.
        };
        s.phase = (s.phase + moved * std::f32::consts::TAU / stride) % std::f32::consts::TAU;
    } else if v != Vec2::ZERO {
        s.goal = None
    }
    let target = if moving && s.walker.grounded {
        (moved / dt / speed).min(1.) * if running { 1. } else { WALK / RUN }
    } else {
        0.
    };
    s.blend += (target - s.blend) * (1. - (-14. * dt).exp());
    let gesture = gesture_at(
        &mut s.gesture,
        time.elapsed_secs_f64(),
        input[10],
        input[11],
        !moving && s.walker.grounded && keys == Vec2::ZERO && s.goal.is_none(),
    );
    let status = if !s.walker.grounded {
        "air"
    } else if moving {
        if running { "run" } else { "walk" }
    } else if let Some(g) = s.gesture {
        if g.casting { "cast" } else { "attack" }
    } else {
        "idle"
    };
    s.report(status);
    #[cfg(feature = "editor-character")]
    models.update(&mut commands, &mut assets.materials, s, p, gesture);
    for (joint, mut pose) in &mut bones {
        *pose = joint.pose(
            p,
            s.facing,
            s.phase,
            s.blend,
            time.elapsed_secs(),
            s.walker.grounded,
            gesture,
        );
    }
    let focus = p + Vec3::Y * (0.61 * STANDING_HEIGHT);
    let offset = Quat::from_rotation_y(s.yaw) * Vec3::new(0., s.pitch.sin(), s.pitch.cos());
    let limit = trace(mesh, &terrain, focus, offset, s.distance).unwrap_or(Some(0.1));
    let distance = limit.map_or(s.distance, |d| (d - 0.12).max(0.05));
    *eye = Transform::from_translation(focus + offset * distance).looking_at(focus, Vec3::Y);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gesture_time_is_latched_and_movement_cancels() {
        let mut active = None;
        gesture_at(&mut active, 0., 1., 500., true);
        assert_eq!(gesture_at(&mut active, 0.25, 2., 2000., true), (0.5, 0.));
        assert_eq!(gesture_at(&mut active, 0.5, 0., 0., true), (0., 0.));
        assert!(active.is_none());
        gesture_at(&mut active, 1., 2., 2000., true);
        assert_eq!(gesture_at(&mut active, 2., 0., 0., true), (0., 0.5));
        gesture_at(&mut active, 2.1, 1., 500., false);
        assert!(active.is_none());
    }
    #[test]
    fn camera_relative_and_target_limited() {
        assert!(
            (velocity(-Vec2::Y, std::f32::consts::FRAC_PI_2, None, 1., 0.02) + Vec2::X).length()
                < 1e-5
        );
        assert!((velocity(Vec2::ONE, 0., None, 3., 0.02).length() - 3.).abs() < 1e-5);
        assert_eq!(
            velocity(Vec2::ZERO, 0., Some(Vec2::X * 0.01), 3., 0.02),
            Vec2::X * 0.5
        )
    }
    #[test]
    fn terrain_ray_does_not_land_on_a_hole() {
        let o = Vec3::Y * 2.12;
        let hit = terrain_hit(o, -Vec3::Y, 3., |_, _| Some(0.)).unwrap();
        assert!((hit - 2.12).abs() < 0.0001);
        assert_eq!(terrain_hit(o, -Vec3::Y, 3., |_, _| None), None);
        assert_eq!(terrain_hit(o, -Vec3::Y, 1., |_, _| Some(0.)), None);
    }
}
