use bevy::prelude::*;
use l2_bevy::{
    bsp::{
        csg::{Operation, boolean},
        mesh::render_buffers,
        polygon::{Polygon, Surface},
        repair::subdivide_edges,
    },
    bsp_render::to_bevy_mesh,
};
fn cuboid(lo: [f64; 3], hi: [f64; 3], id: i32) -> Vec<Polygon> {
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
    faces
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
        .collect()
}
#[derive(Default)]
struct History {
    past: Vec<f64>,
    future: Vec<f64>,
}
impl History {
    fn record(&mut self, old: f64) {
        self.past.push(old);
        self.future.clear();
    }
    fn undo(&mut self, current: f64) -> Option<f64> {
        let target = self.past.pop()?;
        self.future.push(current);
        Some(target)
    }
    fn redo(&mut self, current: f64) -> Option<f64> {
        let target = self.future.pop()?;
        self.past.push(current);
        Some(target)
    }
}
#[derive(Resource)]
struct Preview {
    offset: f64,
    requested: f64,
    history: History,
    pending: Option<(
        f64,
        std::sync::Mutex<std::sync::mpsc::Receiver<Result<Vec<(i32, Mesh)>, &'static str>>>,
    )>,
}
#[derive(Component)]
struct PreviewMesh;
fn build(offset: f64) -> Result<Vec<(i32, Mesh)>, &'static str> {
    let wall = cuboid([-4., 0., -0.5], [4., 4., 0.5], 1);
    let door = cuboid([-1. + offset, -1., -1.], [1. + offset, 2.5, 1.], 2);
    let cut = boolean(wall, door, Operation::Subtract, 1e-8, 100000)?;
    let repaired = subdivide_edges(&cut, 100000)?;
    if !l2_bevy::bsp::csg::validate_closed_edges(&repaired, 1e-8) {
        return Err("open boundary");
    }
    render_buffers(&repaired, 1e-8)?
        .into_iter()
        .map(|(id, b)| Ok((id, to_bevy_mesh(b, [1., 1.])?)))
        .collect()
}
fn spawn_meshes(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    built: Vec<(i32, Mesh)>,
) {
    for (id, m) in built {
        let color = if id == -1 {
            Color::srgb(0.65, 0.68, 0.72)
        } else {
            Color::srgb(0.85, 0.48, 0.2)
        };
        commands.spawn((
            PreviewMesh,
            Mesh3d(meshes.add(m)),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                ..default()
            })),
        ));
    }
}
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    spawn_meshes(
        &mut commands,
        &mut meshes,
        &mut materials,
        build(0.).expect("initial BSP"),
    );
    commands.insert_resource(Preview {
        offset: 0.,
        requested: 0.,
        history: History::default(),
        pending: None,
    });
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
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<Preview>,
    old: Query<(Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>), With<PreviewMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let delta = if keys.just_pressed(KeyCode::ArrowLeft) {
        -0.5
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        0.5
    } else {
        0.
    };
    let previous = state.requested;
    let next = if keys.just_pressed(KeyCode::KeyZ) {
        state.history.undo(previous)
    } else if keys.just_pressed(KeyCode::KeyY) {
        state.history.redo(previous)
    } else {
        let target = (previous + delta).clamp(-2.5, 2.5);
        if target != previous {
            state.history.record(previous);
            Some(target)
        } else {
            None
        }
    };
    if let Some(target) = next {
        state.requested = target;
    }
    let completed =
        state
            .pending
            .as_mut()
            .and_then(|(target, rx)| match rx.get_mut().unwrap().try_recv() {
                Ok(result) => Some((*target, result)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some((*target, Err("worker disconnected")))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            });
    if let Some((next, result)) = completed {
        state.pending = None;
        if next == state.requested {
            match result {
                Ok(built) => {
                    // Preview owns these assets exclusively; never remove shared scene assets.
                    for (entity, mesh, material) in &old {
                        commands.entity(entity).despawn();
                        meshes.remove(mesh.0.id());
                        materials.remove(material.0.id());
                    }
                    spawn_meshes(&mut commands, &mut meshes, &mut materials, built);
                    state.offset = next;
                }
                Err(e) => {
                    warn!("BSP rebuild rejected: {e}");
                    state.requested = state.offset;
                    state.history = History::default();
                }
            }
        }
    }
    if state.pending.is_none() && state.requested != state.offset {
        let target = state.requested;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            match std::thread::Builder::new()
                .name("bsp-preview".into())
                .spawn(move || {
                    let _ = tx.send(build(target));
                }) {
                Ok(_) => state.pending = Some((target, std::sync::Mutex::new(rx))),
                Err(e) => {
                    warn!("BSP worker start failed: {e}");
                    state.requested = state.offset;
                    state.history = History::default();
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            warn!("Native preview worker unavailable on WASM");
            state.requested = state.offset;
            state.history = History::default();
        }
    }
}
fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_systems(Startup, setup)
        .add_systems(Update, edit)
        .run();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_roundtrip() {
        let mut h = History::default();
        h.record(0.);
        h.record(0.5);
        assert_eq!(h.undo(1.), Some(0.5));
        assert_eq!(h.undo(0.5), Some(0.));
        assert_eq!(h.redo(0.), Some(0.5));
        h.record(0.5);
        assert_eq!(h.redo(1.), None);
    }
    #[test]
    fn doorway_positions() {
        for i in -5..=5 {
            assert!(build(i as f64 * 0.5).is_ok(), "offset {i}");
        }
    }
}
