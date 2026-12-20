//! Offline WebGPU diagnostic. Input arrays and timing come from the local browser runner.
#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("Use the V218 browser runner with the wasm32 webgpu build");
}

#[cfg(target_arch = "wasm32")]
fn main() {
    browser::run();
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use bevy::{
        asset::{AssetMetaCheck, RenderAssetUsages},
        core_pipeline::tonemapping::Tonemapping,
        mesh::{PrimitiveTopology, VertexAttributeValues},
        prelude::*,
        render::{
            renderer::{RenderAdapterInfo, RenderDevice},
            view::screenshot::{Screenshot, ScreenshotCaptured},
        },
        window::WindowResolution,
    };
    use l2_bevy::bsp_render::precision::{SplitMaterial, split_mesh};
    use std::collections::BTreeMap;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        fn v218_zones() -> Vec<f32>;
        fn v218_solid() -> Vec<u8>;
        fn v218_camera(index: u32) -> Vec<f32>;
        fn v218_frame(index: u32, rgba: &[u8]);
        fn v219_samples() -> u32;
        fn v219_tick(index: u32);
        fn v219_device(name: &str, backend: &str, features: &str, limits: &str);
    }

    #[derive(Component)]
    enum Layer {
        Zone(u32, bool),
        Solid(bool),
    }

    #[derive(Resource, Default)]
    struct Capture {
        index: u32,
        wait: u32,
        samples: u32,
        pending: bool,
    }

    fn setup(
        mut commands: Commands,
        mut meshes: ResMut<Assets<Mesh>>,
        mut materials: ResMut<Assets<StandardMaterial>>,
        mut split: ResMut<Assets<SplitMaterial>>,
        adapter: Res<RenderAdapterInfo>,
        device: Res<RenderDevice>,
        mut state: ResMut<Capture>,
    ) {
        state.samples = v219_samples();
        assert!(state.samples <= 10_000);
        v219_device(
            &adapter.name,
            &format!("{:?}", adapter.backend),
            &format!("{:?}", device.features()),
            &format!("{:?}", device.limits()),
        );
        commands.spawn((Camera3d::default(), Msaa::Off, Tonemapping::None));
        let mut batches = BTreeMap::new();
        let input = v218_zones();
        assert_eq!(input.len() % 11, 0);
        for row in input.chunks_exact(11) {
            let batch = batches
                .entry((row[0] as u32, row[1] != 0.))
                .or_insert_with(Vec::new);
            for p in row[2..].chunks_exact(3) {
                batch.push([p[0], p[1], p[2]]);
            }
        }
        for ((mask, portal), points) in batches {
            let mut mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            );
            let mut shades = Vec::new();
            for t in points.chunks_exact(3) {
                let a = Vec3::from(t[0]);
                let n = (Vec3::from(t[1]) - a)
                    .cross(Vec3::from(t[2]) - a)
                    .normalize_or_zero();
                let v = 0.36 + 0.64 * n.dot(Vec3::new(0.35, 0.9, 0.21)).abs();
                shades.extend([[v, v, v, 1.]; 3]);
            }
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, points);
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, shades);
            let color = if portal {
                Color::srgb_u8(255, 195, 32)
            } else if mask == 0 {
                Color::srgb(0.45, 0.45, 0.45)
            } else {
                Color::hsl((mask.trailing_zeros() as f32 * 137.5) % 360., 0.7, 0.53)
            };
            let mat = materials.add(StandardMaterial {
                base_color: color,
                unlit: true,
                cull_mode: None,
                ..default()
            });
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(mat),
                Layer::Zone(mask, portal),
            ));
        }
        let bytes = v218_solid();
        for use_low in [false, true] {
            let mut mesh = split_mesh(&bytes).unwrap();
            if !use_low {
                let mut cleared = 0;
                for (attr, values) in mesh.attributes_mut() {
                    if attr.name == "BspPositionLow" {
                        let VertexAttributeValues::Float32x3(v) = values else {
                            panic!("unexpected attribute")
                        };
                        v.fill([0.; 3]);
                        cleared += 1;
                    }
                }
                assert_eq!(cleared, 1);
            }
            let mat = split.add(SplitMaterial {
                texture: None,
                color: LinearRgba::new(0.18, 0.8, 0.4, 1.),
                ..default()
            });
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(mat),
                Layer::Solid(use_low),
            ));
        }
    }

    fn step(
        mut commands: Commands,
        mut state: ResMut<Capture>,
        mut cameras: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
        mut parts: Query<(&Layer, &mut Visibility)>,
    ) {
        if state.pending {
            return;
        }
        if state.wait == 0 {
            let values = v218_camera(state.index);
            if values.is_empty() {
                state.pending = true;
                return;
            }
            let [x, y, z, u, v, w, near, mode, mask] = values[..] else {
                panic!("invalid camera")
            };
            let (mut pose, mut projection) = cameras.single_mut().unwrap();
            *pose = Transform::from_xyz(x, y, z).looking_at(Vec3::new(u, v, w), Vec3::Y);
            *projection = Projection::Perspective(PerspectiveProjection {
                near,
                fov: std::f32::consts::FRAC_PI_3,
                ..default()
            });
            for (part, mut visibility) in &mut parts {
                let show = match part {
                    Layer::Zone(bits, portal) => {
                        mode < 4.
                            && (!portal || mode == 2.)
                            && (mask == 0. || bits & mask as u32 != 0)
                    }
                    Layer::Solid(low) => mode == if *low { 5. } else { 4. },
                };
                *visibility = if show {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                };
            }
            state.wait = if state.samples > 0 {
                // 60 warmup updates, N+1 timestamps, then a separate capture.
                60 + state.samples + 2
            } else if state.index == 0 {
                60
            } else {
                5
            };
        } else {
            state.wait -= 1;
            if state.samples > 0 && (1..=state.samples + 1).contains(&state.wait) {
                v219_tick(state.index);
            }
            if state.wait == 0 {
                state.pending = true;
                commands.spawn(Screenshot::primary_window()).observe(
                    |shot: On<ScreenshotCaptured>, mut state: ResMut<Capture>| {
                        let rgba = shot.image.clone().try_into_dynamic().unwrap().to_rgba8();
                        v218_frame(state.index, rgba.as_raw());
                        state.index += 1;
                        state.pending = false;
                    },
                );
            }
        }
    }

    pub fn run() {
        App::new()
            .add_plugins((
                DefaultPlugins
                    .set(AssetPlugin {
                        meta_check: AssetMetaCheck::Never,
                        ..default()
                    })
                    .set(WindowPlugin {
                        primary_window: Some(Window {
                            canvas: Some("#scene".into()),
                            resolution: WindowResolution::new(512, 384)
                                .with_scale_factor_override(1.),
                            ..default()
                        }),
                        ..default()
                    }),
                MaterialPlugin::<SplitMaterial>::default(),
            ))
            .insert_resource(ClearColor(Color::BLACK))
            .init_resource::<Capture>()
            .add_systems(Startup, setup)
            .add_systems(Update, step)
            .run();
    }
}
