//! M1.2.6 diagnostic viewer; source heightfields remain unchanged.
use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, RenderAssetUsages, io::Reader},
    camera_controller::free_camera::{FreeCamera, FreeCameraPlugin},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
mod benchmark;
mod editor;
mod terrain_material;
use l2_bevy::terrain::{
    format::Heightfield,
    patch,
    reference::{self, GeometryOptions, REFERENCE_ORIGIN},
    seam, surface,
};
use terrain_material::TerrainMaterial;
#[derive(Asset, TypePath)]
struct HeightAsset(Heightfield);
#[derive(Default, TypePath)]
struct HeightLoader;
impl AssetLoader for HeightLoader {
    type Asset = HeightAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<HeightAsset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Heightfield::decode(&bytes)
            .map(HeightAsset)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
    fn extensions(&self) -> &[&str] {
        &["bin"]
    }
}
#[derive(Resource)]
struct Pending([Handle<HeightAsset>; 2]);
#[derive(Component)]
struct LoadingLabel;
#[derive(Resource)]
struct TerrainState {
    fields: [Heightfield; 2],
    options: GeometryOptions,
    colors: bool,
    ordered: bool,
    visible: bool,
    borders: bool,
    stitch: bool,
    seam_data: Option<reference::ReferenceMesh>,
    distance_culling: bool,
}
#[derive(Component)]
struct Region(usize);
const PATCH_CELLS: usize = 64;
#[derive(Component)]
struct PatchBounds {
    min: Vec2,
    max: Vec2,
}
impl PatchBounds {
    fn from_mesh(mesh: &reference::ReferenceMesh) -> Self {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for p in &mesh.positions {
            let v = Vec2::new(p[0], p[2]);
            min = min.min(v);
            max = max.max(v);
        }
        Self { min, max }
    }
}
#[derive(Resource)]
struct PatchMaterials(Vec<Handle<TerrainMaterial>>, Handle<TerrainMaterial>);
#[derive(Component)]
struct Hud;
#[derive(Component)]
struct Seam;
fn camera_start() -> Transform {
    Transform::from_xyz(260., 240., -220.).looking_at(Vec3::new(0., 0., 150.), Vec3::Y)
}
fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "l2-bevy M1.3 patches".into(),
                    canvas: Some("#scene-canvas".into()),
                    fit_canvas_to_parent: true,
                    prevent_default_event_handling: true,
                    ..default()
                }),
                ..default()
            }),
            FreeCameraPlugin,
            MaterialPlugin::<TerrainMaterial>::default(),
        ))
        .init_resource::<benchmark::Benchmark>()
        .init_asset::<HeightAsset>()
        .init_asset_loader::<HeightLoader>()
        .add_systems(Startup, request_heightfields)
        .add_systems(Update, setup.run_if(resource_exists::<Pending>))
        .add_systems(
            Update,
            (
                editor_input,
                benchmark::update,
                controls.run_if(benchmark::idle),
                patch_visibility,
                seam_visibility,
                hud,
                borders,
            )
                .chain()
                .run_if(resource_exists::<TerrainState>),
        )
        .run();
}
fn geometry(
    fields: &[Heightfield],
    options: GeometryOptions,
    stitch: bool,
) -> (
    Vec<reference::ReferenceMesh>,
    Option<reference::ReferenceMesh>,
) {
    let mut parts: Vec<_> = fields
        .iter()
        .map(|h| reference::build_with(h, REFERENCE_ORIGIN, options).expect("reference grid"))
        .collect();
    let has_seam = if stitch {
        if let Some(m) = seam::build_all(fields, REFERENCE_ORIGIN, options) {
            parts.push(m);
            true
        } else {
            false
        }
    } else {
        false
    };
    surface::unify(&mut parts);
    let seam = if has_seam { parts.pop() } else { None };
    (parts, seam)
}
fn render_mesh(d: reference::ReferenceMesh) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, d.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, d.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, d.uv)
    .with_inserted_indices(Indices::U32(d.indices))
}
fn request_heightfields(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Pending([
        server.load("world/regions/17_22/height.bin"),
        server.load("world/regions/17_23/height.bin"),
    ]));
    commands.spawn((Camera2d, LoadingLabel));
    commands.spawn((
        LoadingLabel,
        Text::new("Loading terrain assets..."),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.),
            left: Val::Px(12.),
            ..default()
        },
    ));
}
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    pending: Res<Pending>,
    assets: Res<Assets<HeightAsset>>,
    server: Res<AssetServer>,
    mut labels: Query<&mut Text, With<LoadingLabel>>,
    loading: Query<Entity, With<LoadingLabel>>,
) {
    for handle in &pending.0 {
        if let Some(LoadState::Failed(e)) = server.get_load_state(handle.id()) {
            for mut text in &mut labels {
                **text = format!("Terrain load failed: {e}");
            }
            return;
        }
    }
    let (Some(a), Some(b)) = (assets.get(&pending.0[0]), assets.get(&pending.0[1])) else {
        return;
    };
    let fields = [a.0.clone(), b.0.clone()];
    for entity in &loading {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<Pending>();
    let options = GeometryOptions {
        apply_yaw: false,
        show_hidden: false,
    };
    let (parts, seam_data) = geometry(&fields, options, true);
    let patch_materials = PatchMaterials(
        (0..fields.len())
            .map(|i| materials.add(terrain_material::make(&server, i)))
            .collect(),
        materials.add(terrain_material::make(&server, 2)),
    );
    spawn_patches(&mut commands, &mut meshes, &fields, parts, &patch_materials);
    spawn_seams(
        &mut commands,
        &mut meshes,
        seam_data.as_ref(),
        &patch_materials,
    );
    commands.insert_resource(patch_materials);
    commands.insert_resource(TerrainState {
        fields,
        options,
        colors: false,
        ordered: false,
        visible: !cfg!(target_arch = "wasm32"),
        borders: false,
        stitch: true,
        seam_data,
        distance_culling: false,
    });
    for (pos, lux) in [
        (Vec3::new(12., 28., -8.), 10000.),
        (Vec3::new(-15., 20., 12.), 2000.),
    ] {
        commands.spawn((
            DirectionalLight {
                illuminance: lux,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(pos).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }
    commands.spawn((Camera3d::default(), camera_start(), FreeCamera::default()));
    commands.spawn((
        Hud,
        Text::new("Terrain diagnostics"),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.),
            left: Val::Px(12.),
            ..default()
        },
        TextFont {
            font_size: FontSize::Px(14.),
            ..default()
        },
        TextColor(Color::WHITE),
    ));
}
fn spawn_patches(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    fields: &[Heightfield],
    parts: Vec<reference::ReferenceMesh>,
    materials: &PatchMaterials,
) {
    for (i, part) in parts.into_iter().enumerate() {
        let patches = patch::partition(&part, fields[i].width(), fields[i].height(), PATCH_CELLS)
            .expect("reference patch grid");
        for p in patches {
            let bounds = PatchBounds::from_mesh(&p.mesh);
            commands.spawn((
                Region(i),
                bounds,
                Mesh3d(meshes.add(render_mesh(p.mesh))),
                MeshMaterial3d(materials.0[i].clone()),
                Transform::default(),
            ));
        }
    }
}
fn patch_visibility(
    state: Res<TerrainState>,
    cameras: Query<&Transform, With<Camera3d>>,
    mut patches: Query<(&PatchBounds, &mut Visibility), With<Region>>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let p = Vec2::new(camera.translation.x, camera.translation.z);
    for (bounds, mut visibility) in &mut patches {
        let distance = p.distance(p.clamp(bounds.min, bounds.max));
        let next = if !state.distance_culling
            || distance <= 300.
            || (*visibility != Visibility::Hidden && distance <= 380.)
        {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != next {
            *visibility = next;
        }
    }
}
// The current viewer has two axis-aligned regions adjoining along Z.
fn spawn_seams(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    data: Option<&reference::ReferenceMesh>,
    materials: &PatchMaterials,
) {
    let Some(data) = data else {
        return;
    };
    let mut groups = std::collections::BTreeMap::new();
    for tri in data.indices.chunks_exact(3) {
        let x = tri
            .iter()
            .map(|&i| data.positions[i as usize][0])
            .fold(f32::INFINITY, f32::min);
        let key = ((x + 163.84 + 0.001) / 81.92).floor() as i32;
        let part = groups
            .entry(key)
            .or_insert_with(|| reference::ReferenceMesh {
                positions: vec![],
                normals: vec![],
                uv: vec![],
                indices: vec![],
            });
        for &i in tri {
            let i = i as usize;
            part.indices.push(part.positions.len() as u32);
            part.positions.push(data.positions[i]);
            part.normals.push(data.normals[i]);
            part.uv.push(data.uv[i]);
        }
    }
    for (_, part) in groups {
        let bounds = PatchBounds::from_mesh(&part);
        commands.spawn((
            Seam,
            bounds,
            Mesh3d(meshes.add(render_mesh(part))),
            MeshMaterial3d(materials.1.clone()),
            Transform::default(),
        ));
    }
}
fn seam_visibility(
    state: Res<TerrainState>,
    regions: Query<(&Region, &PatchBounds, &Visibility), Without<Seam>>,
    mut seams: Query<(&PatchBounds, &mut Visibility), (With<Seam>, Without<Region>)>,
) {
    for (bounds, mut visibility) in &mut seams {
        let mut adjacent = [false; 2];
        for (region, patch, vis) in &regions {
            if *vis != Visibility::Hidden
                && patch.min.x < bounds.max.x
                && patch.max.x > bounds.min.x
                && patch.min.y <= bounds.max.y + 0.01
                && patch.max.y >= bounds.min.y - 0.01
            {
                adjacent[region.0] = true;
            }
        }
        let next = if !state.distance_culling || adjacent.iter().all(|&v| v) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != next {
            *visibility = next;
        }
    }
}
fn editor_input(mut keys: ResMut<ButtonInput<KeyCode>>, mut previous: Local<Option<KeyCode>>) {
    if let Some(key) = previous.take() {
        keys.release(key);
    }
    let key = match editor::command().as_str() {
        "overview" => KeyCode::KeyB,
        "seam" => KeyCode::KeyN,
        "cancel" => KeyCode::Escape,
        "colors" => KeyCode::F3,
        "yaw" => KeyCode::F4,
        "holes" => KeyCode::F5,
        "borders" => KeyCode::F6,
        "stitch" => KeyCode::F7,
        "reset" => KeyCode::F8,
        "masks" => KeyCode::F9,
        "culling" => KeyCode::F10,
        "blend" => KeyCode::KeyO,
        _ => return,
    };
    keys.press(key);
    *previous = Some(key);
}
fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<TerrainState>,
    mut commands: Commands,
    regions: Query<Entity, With<Region>>,
    patch_materials: Res<PatchMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    seams: Query<Entity, With<Seam>>,
) {
    if keys.just_pressed(KeyCode::KeyO) {
        state.ordered = !state.ordered;
        for (_, mat) in materials.iter_mut() {
            mat.params.debug.w = if state.ordered { 1. } else { 0. };
        }
    }
    if keys.just_pressed(KeyCode::F1) {
        state.visible = !state.visible;
    }
    if keys.just_pressed(KeyCode::F3) {
        state.colors = !state.colors;
        for m in &patch_materials.0 {
            if let Some(mut mat) = materials.get_mut(m) {
                mat.params.debug.x = if state.colors { 1. } else { 0. };
            }
        }
    }
    let rebuild = keys.just_pressed(KeyCode::F4) || keys.just_pressed(KeyCode::F5);
    if keys.just_pressed(KeyCode::F4) {
        state.options.apply_yaw = !state.options.apply_yaw;
    }
    if keys.just_pressed(KeyCode::F5) {
        state.options.show_hidden = !state.options.show_hidden;
    }
    let toggle = keys.just_pressed(KeyCode::F7);
    if toggle {
        state.stitch = !state.stitch;
    }
    if rebuild || toggle {
        let (parts, seam_data) = geometry(&state.fields, state.options, state.stitch);
        state.seam_data = seam_data;
        for entity in &regions {
            commands.entity(entity).despawn();
        }
        spawn_patches(
            &mut commands,
            &mut meshes,
            &state.fields,
            parts,
            &patch_materials,
        );
        for entity in &seams {
            commands.entity(entity).despawn();
        }
        spawn_seams(
            &mut commands,
            &mut meshes,
            state.seam_data.as_ref(),
            &patch_materials,
        );
    }
    if keys.just_pressed(KeyCode::F3) {
        if let Some(mut mat) = materials.get_mut(&patch_materials.1) {
            mat.params.debug.x = if state.colors { 1. } else { 0. };
        }
    }
    if keys.just_pressed(KeyCode::F9) {
        for m in &patch_materials.0 {
            if let Some(mut mat) = materials.get_mut(m) {
                mat.params.debug.y = (mat.params.debug.y + 1.) % 10.;
            }
        }
        if let Some(mut mat) = materials.get_mut(&patch_materials.1) {
            mat.params.debug.y = (mat.params.debug.y + 1.) % 10.;
        }
    }
    if keys.just_pressed(KeyCode::F10) {
        state.distance_culling = !state.distance_culling;
    }
    if keys.just_pressed(KeyCode::F6) {
        state.borders = !state.borders;
    }
    if keys.just_pressed(KeyCode::F8) {
        for mut t in &mut cameras {
            *t = camera_start();
        }
    }
}
fn hud(
    bench: Res<benchmark::Benchmark>,
    state: Res<TerrainState>,
    time: Res<Time>,
    cameras: Query<&Transform, With<Camera3d>>,
    mut labels: Query<(&mut Text, &mut Visibility), (With<Hud>, Without<Region>)>,
    mut elapsed: Local<f32>,
    patches: Query<&Visibility, (With<Region>, Without<Hud>)>,
) {
    *elapsed += time.delta_secs();
    if *elapsed < 0.25 && !state.is_changed() {
        return;
    }
    *elapsed = 0.;
    let Some(t) = cameras.iter().next() else {
        return;
    };
    let p = t.translation;
    let height = state
        .fields
        .iter()
        .enumerate()
        .find_map(|(i, h)| {
            reference::height_at_with(h, REFERENCE_ORIGIN, p.x as f64, p.z as f64, state.options)
                .map(|v| format!("17_{}: {:.2} m", 22 + i, v))
        })
        .or_else(|| {
            state
                .seam_data
                .as_ref()
                .and_then(|m| seam::height_at(m, p.x as f64, p.z as f64))
                .map(|v| format!("seam: {:.2} m", v))
        })
        .unwrap_or_else(|| "outside / hole".into());
    let (a, b) = (&state.fields[0], &state.fields[1]);
    let mut gap = 0f64;
    let mut dz = 0f64;
    let n = a.width().min(b.width());
    for x in 0..n {
        let p = reference::vertex_with(a, x, a.height() - 1, REFERENCE_ORIGIN, state.options);
        let q = reference::vertex_with(b, x, 0, REFERENCE_ORIGIN, state.options);
        gap = gap.max((p[0] - q[0]).hypot(p[2] - q[2]));
        dz += (p[1] - q[1]).abs();
    }
    editor::publish("status", &bench.status());
    editor::publish("report", &bench.report);
    editor::publish(
        "metrics",
        &format!(
            "{:.1}|{:.2}|{}|{}|{}|{:.1}, {:.1}, {:.1}|{}|{}|{}|{}|{}|{}",
            1. / time.delta_secs().max(0.000001),
            time.delta_secs() * 1000.,
            patches.iter().filter(|v| **v != Visibility::Hidden).count(),
            patches.iter().count(),
            state.distance_culling,
            p.x,
            p.y,
            p.z,
            height,
            state.colors,
            state.options.apply_yaw,
            state.options.show_hidden,
            state.borders,
            state.stitch
        ),
    );
    for (mut text, mut vis) in &mut labels {
        *vis = if state.visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        **text = format!(
            "M1.3 patches | F10 distance culling | F1 HUD | F3 colors | F4 yaw | F5 holes | F6 borders | F7 stitch | F8 reset | F9 masks/count | B/N bench overview/seam\nO blend: {} | RMB/M mouse | WASD | Q/E | Shift | wheel\nYaw applied: {} | Show hidden: {} | source yaw: -2704 / 0\nFrame: {:.1} ms | Camera: {:.1}, {:.1}, {:.1} m\nL2: {:.0}, {:.0}, {:.0} | Ground: {}\nPatches enabled: {}/{} | distance culling: {}\nSeam triangles: {} | Source border max XZ gap: {:.2} m | mean height delta: {:.2} m\n{}",
            if state.ordered {
                "ordered (hypothesis)"
            } else {
                "normalized"
            },
            state.options.apply_yaw,
            state.options.show_hidden,
            time.delta_secs() * 1000.,
            p.x,
            p.y,
            p.z,
            p.x as f64 * 100. + REFERENCE_ORIGIN[0],
            p.z as f64 * 100. + REFERENCE_ORIGIN[1],
            p.y as f64 * 100.,
            height,
            patches.iter().filter(|v| **v != Visibility::Hidden).count(),
            patches.iter().count(),
            state.distance_culling,
            state.seam_data.as_ref().map_or(0, |m| m.indices.len() / 3),
            gap,
            dz / n as f64,
            format_args!("{}\n{}", bench.status(), bench.report)
        );
    }
}
fn borders(state: Res<TerrainState>, mut gizmos: Gizmos) {
    if !state.borders {
        return;
    }
    for (i, h) in state.fields.iter().enumerate() {
        let w = h.width() - 1;
        let n = h.height() - 1;
        let c = if i == 0 {
            Color::srgb(1., 0.7, 0.1)
        } else {
            Color::srgb(0.1, 0.8, 1.)
        };
        let point = |x, y| {
            let p = reference::vertex_with(h, x, y, REFERENCE_ORIGIN, state.options);
            Vec3::new(p[0] as f32, p[1] as f32 + 0.15, p[2] as f32)
        };
        for x in 0..w {
            gizmos.line(point(x, 0), point(x + 1, 0), c);
            gizmos.line(point(x, n), point(x + 1, n), c);
        }
        for y in 0..n {
            gizmos.line(point(0, y), point(0, y + 1), c);
            gizmos.line(point(w, y), point(w, y + 1), c);
        }
    }
}
