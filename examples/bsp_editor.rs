//! Native diagnostic editor. No original assets or legacy enum assumptions.
#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use bevy::prelude::*;
    use l2_bevy::{
        bsp::{
            brush::Brush,
            csg::Operation,
            edit::{Editor, native::Worker},
            placement::Placement,
            polygon::{Polygon, Surface},
            preview::pick_surface,
            transform::Affine,
        },
        bsp_render::RebuiltBspScene,
    };
    #[derive(Resource)]
    struct State {
        editor: Editor,
        worker: std::sync::Mutex<Worker>,
        scene: RebuiltBspScene,
        selected: i32,
        show_bounds: bool,
        drag: Option<(i32, Vec3, Vec3, f32)>,
        drag_delta: Vec3,
        mode: u8,
    }
    fn cuboid(lo: [f64; 3], hi: [f64; 3], id: i32) -> Brush {
        let [x, y, z] = lo;
        let [a, b, c] = hi;
        let v = [
            [x, y, z],
            [a, y, z],
            [a, b, z],
            [x, b, z],
            [x, y, c],
            [a, y, c],
            [a, b, c],
            [x, b, c],
        ];
        let faces = [
            ([0, 3, 2, 1], [0., 0., -1.]),
            ([4, 5, 6, 7], [0., 0., 1.]),
            ([0, 1, 5, 4], [0., -1., 0.]),
            ([3, 7, 6, 2], [0., 1., 0.]),
            ([0, 4, 7, 3], [-1., 0., 0.]),
            ([1, 2, 6, 5], [1., 0., 0.]),
        ];
        Brush {
            source_ref: id,
            order_index: id as usize,
            raw_operation: None,
            polygons: faces
                .into_iter()
                .enumerate()
                .map(|(i, (ids, normal))| Polygon {
                    vertices: ids.map(|j| v[j]).to_vec(),
                    surface: Surface {
                        brush_ref: id,
                        polygon_index: i as u32,
                        material_ref: -id,
                        flags: 0,
                        base: [0.; 3],
                        normal,
                        texture_u: [1., 0., 0.],
                        texture_v: [0., 1., 0.],
                    },
                })
                .collect(),
        }
    }
    fn submit(state: &mut State) -> Result<(), &'static str> {
        let snapshot = state.editor.snapshot(
            vec![(1, Operation::Union), (2, Operation::Subtract)],
            100000,
        )?;
        state
            .worker
            .get_mut()
            .map_err(|_| "worker lock poisoned")?
            .submit(snapshot, 100000)?;
        Ok(())
    }
    fn setup(mut commands: Commands) {
        let brushes = vec![
            cuboid([-400., -50., 0.], [400., 50., 400.], 1),
            cuboid([-100., -100., -100.], [100., 100., 250.], 2),
        ];
        let placements = (1..=2)
            .map(|source_ref| Placement {
                source_ref,
                world: Affine::scale([1.; 3]).unwrap(),
            })
            .collect();
        let mut state = State {
            editor: Editor::new(brushes, placements, [0.; 3], 1e-8).expect("fixture"),
            worker: Default::default(),
            scene: Default::default(),
            selected: 2,
            show_bounds: true,
            drag: None,
            drag_delta: Vec3::ZERO,
            mode: 0,
        };
        submit(&mut state).expect("initial rebuild");
        commands.insert_resource(state);
        commands.spawn((
            Camera3d::default(),
            Transform::from_xyz(8., 6., 12.).looking_at(Vec3::new(0., 2., 0.), Vec3::Y),
        ));
        commands.spawn((
            DirectionalLight {
                illuminance: 12000.,
                ..default()
            },
            Transform::from_xyz(4., 8., 6.).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }
    fn edit(
        keys: Res<ButtonInput<KeyCode>>,
        mouse: Res<ButtonInput<MouseButton>>,
        windows: Query<&Window>,
        cameras: Query<(&Camera, &GlobalTransform)>,
        mut state: ResMut<State>,
    ) {
        if keys.just_pressed(KeyCode::Digit1) {
            state.selected = 1;
        }
        if keys.just_pressed(KeyCode::Digit2) {
            state.selected = 2;
        }
        // Shift+left drag: constrain to the nearest projected axis; commit once on release.
        if keys.just_pressed(KeyCode::Escape) {
            state.drag = None;
            state.drag_delta = Vec3::ZERO;
            return;
        }
        if state.drag.is_none() {
            if keys.just_pressed(KeyCode::KeyT) {
                state.mode = 0;
            }
            if keys.just_pressed(KeyCode::KeyE) {
                state.mode = 1;
            }
            if keys.just_pressed(KeyCode::KeyS) {
                state.mode = 2;
            }
        }
        if let Some((id, center, axis, start)) = state.drag {
            if let (Ok(window), Ok((camera, transform))) = (windows.single(), cameras.single()) {
                if let Some(cursor) = window.cursor_position() {
                    if let Ok(ray) = camera.viewport_to_world(transform, cursor) {
                        if let Some(end) =
                            axis_parameter(center, axis, ray.origin, ray.direction.as_vec3())
                        {
                            state.drag_delta = axis * (end - start);
                        }
                    }
                }
            }
            if mouse.just_released(MouseButton::Left) {
                state.drag = None;
                state.drag_delta = Vec3::ZERO;
                if let (Ok(window), Ok((camera, transform))) = (windows.single(), cameras.single())
                {
                    if let Some(cursor) = window.cursor_position() {
                        if let Ok(ray) = camera.viewport_to_world(transform, cursor) {
                            if let Some(end) =
                                axis_parameter(center, axis, ray.origin, ray.direction.as_vec3())
                            {
                                let delta = axis * (end - start);
                                let ue_axis = if axis.x != 0. {
                                    0
                                } else if axis.y != 0. {
                                    2
                                } else {
                                    1
                                };
                                let mode = state.mode;
                                let result = match mode {
                                    1 => state.editor.rotate_brush(
                                        id,
                                        ue_axis,
                                        f64::from(end - start) * 0.5,
                                    ),
                                    2 => {
                                        let mut factors = [1.; 3];
                                        factors[ue_axis] =
                                            f64::from(end - start).clamp(-3., 3.).exp();
                                        state.editor.scale_brush(id, factors)
                                    }
                                    _ => {
                                        state.editor.translate(id, delta.to_array().map(f64::from))
                                    }
                                };
                                if let Ok(true) = result {
                                    if let Err(e) = submit(&mut state) {
                                        warn!("Submit: {e}");
                                    }
                                }
                            }
                        }
                    }
                }
            }
            return;
        }
        if mouse.just_pressed(MouseButton::Left) && keys.pressed(KeyCode::ShiftLeft) {
            if let (Ok(window), Ok((camera, transform))) = (windows.single(), cameras.single()) {
                if let (Some(cursor), Some(p)) = (
                    window.cursor_position(),
                    state
                        .editor
                        .previews()
                        .iter()
                        .find(|p| p.source_ref == state.selected),
                ) {
                    let center =
                        (Vec3::from_array(p.bounds[0]) + Vec3::from_array(p.bounds[1])) * 0.5;
                    if let (Ok(a), Ok(ray)) = (
                        camera.world_to_viewport(transform, center),
                        camera.viewport_to_world(transform, cursor),
                    ) {
                        let mut best = None;
                        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                            if let Ok(b) = camera.world_to_viewport(transform, center + axis * 1.5)
                            {
                                let v = b - a;
                                let len = v.length_squared();
                                if len < 16. {
                                    continue;
                                }
                                let t = ((cursor - a).dot(v) / len).clamp(0.15, 1.);
                                let distance = (cursor - a - v * t).length();
                                if distance < 12.
                                    && best.as_ref().is_none_or(|(old, _)| distance < *old)
                                {
                                    best = Some((distance, axis));
                                }
                            }
                        }
                        if let Some((_, axis)) = best {
                            if let Some(start) =
                                axis_parameter(center, axis, ray.origin, ray.direction.as_vec3())
                            {
                                state.drag = Some((state.selected, center, axis, start));
                            }
                        }
                    }
                }
            }
            return;
        }
        if mouse.just_pressed(MouseButton::Left) {
            if let (Ok(window), Ok((camera, transform))) = (windows.single(), cameras.single()) {
                if let Some(cursor) = window.cursor_position() {
                    if let Ok(ray) = camera.viewport_to_world(transform, cursor) {
                        let origin = ray.origin.to_array().map(f64::from);
                        let direction = ray.direction.as_vec3().to_array().map(f64::from);
                        if let Ok(Some(hit)) =
                            pick_surface(state.editor.previews(), origin, direction, 1000., 100000)
                        {
                            state.selected = hit.source_ref;
                            info!("Selected brush {}", hit.source_ref);
                        }
                    }
                }
            }
        }
        if keys.just_pressed(KeyCode::KeyB) {
            state.show_bounds = !state.show_bounds;
        }
        let id = state.selected;
        let result = if keys.just_pressed(KeyCode::KeyZ) {
            state.editor.undo()
        } else if keys.just_pressed(KeyCode::KeyY) {
            state.editor.redo()
        } else if keys.just_pressed(KeyCode::KeyR) {
            state.editor.rotate_brush(id, 2, std::f64::consts::PI / 12.)
        } else if keys.just_pressed(KeyCode::KeyF) {
            state.editor.scale_brush(id, [1.1; 3])
        } else if keys.just_pressed(KeyCode::KeyG) {
            state.editor.scale_brush(id, [1. / 1.1; 3])
        } else {
            let x = if keys.just_pressed(KeyCode::ArrowLeft) {
                -0.5
            } else if keys.just_pressed(KeyCode::ArrowRight) {
                0.5
            } else {
                0.
            };
            let y = if keys.just_pressed(KeyCode::ArrowUp) {
                0.5
            } else if keys.just_pressed(KeyCode::ArrowDown) {
                -0.5
            } else {
                0.
            };
            state.editor.translate(id, [x, y, 0.])
        };
        match result {
            Ok(true) => {
                if let Err(e) = submit(&mut state) {
                    warn!("Submit: {e}");
                }
            }
            Err(e) => warn!("Edit: {e}"),
            _ => {}
        }
    }
    fn axis_parameter(center: Vec3, axis: Vec3, origin: Vec3, direction: Vec3) -> Option<f32> {
        let dot = axis.dot(direction);
        let denom = 1. - dot * dot;
        if denom < 1e-4 {
            return None;
        }
        let w = origin - center;
        let t = (axis.dot(w) - dot * direction.dot(w)) / denom;
        t.is_finite().then_some(t)
    }
    fn inspect(state: Res<State>, mut gizmos: Gizmos, mut windows: Query<&mut Window>) {
        let Some(p) = state
            .editor
            .previews()
            .iter()
            .find(|p| p.source_ref == state.selected)
        else {
            return;
        };
        let offset = if state.mode == 0 {
            state.drag_delta
        } else {
            Vec3::ZERO
        };
        let min = Vec3::from_array(p.bounds[0]) + offset;
        let max = Vec3::from_array(p.bounds[1]) + offset;
        let center = (min + max) * 0.5;
        if state.show_bounds {
            for axis in 0..3 {
                for a in [false, true] {
                    for b in [false, true] {
                        let mut start = min;
                        let mut end = min;
                        let j = (axis + 1) % 3;
                        let k = (axis + 2) % 3;
                        start[j] = if a { max[j] } else { min[j] };
                        start[k] = if b { max[k] } else { min[k] };
                        end = start;
                        end[axis] = max[axis];
                        gizmos.line(start, end, Color::srgb(1., 0.7, 0.1));
                    }
                }
            }
            for (axis, color) in [
                (Vec3::X, Color::srgb(1., 0., 0.)),
                (Vec3::Y, Color::srgb(0., 1., 0.)),
                (Vec3::Z, Color::srgb(0., 0.4, 1.)),
            ] {
                gizmos.line(center, center + axis * 1.5, color);
            }
        }
        if let Ok(mut window) = windows.single_mut() {
            let status = state
                .worker
                .lock()
                .map(|w| {
                    if w.busy() {
                        "building"
                    } else if w.last_error.is_some() {
                        "failed"
                    } else {
                        "idle"
                    }
                })
                .unwrap_or("lock error");
            window.title = format!(
                "BSP Brush {} | {:?} m | {} | T/E/S mode Shift drag Z/Y history B bounds",
                state.selected,
                max - min,
                status
            );
            window.title.push_str(match state.mode {
                1 => " | Rotate",
                2 => " | Scale",
                _ => " | Move",
            });
        }
    }
    fn poll(
        mut commands: Commands,
        mut state: ResMut<State>,
        mut meshes: ResMut<Assets<Mesh>>,
        mut materials: ResMut<Assets<StandardMaterial>>,
    ) {
        let State { worker, scene, .. } = &mut *state;
        let Ok(worker) = worker.get_mut() else {
            return;
        };
        if let Some(event) = worker.poll() {
            if let Some(error) = worker.last_error {
                warn!("BSP worker {event:?}: {error}");
            }
        }
        if let Some((revision, buffers)) = worker.committed() {
            if let Err(e) = scene.apply(
                revision,
                buffers,
                &mut commands,
                &mut meshes,
                &mut materials,
            ) {
                warn!("BSP render: {e}");
            }
        }
    }
    pub fn run() {
        App::new()
            .add_plugins(DefaultPlugins)
            .add_systems(Startup, setup)
            .add_systems(Update, (edit, poll, inspect).chain())
            .run();
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn main() {
    desktop::run();
}
#[cfg(target_arch = "wasm32")]
fn main() {}
