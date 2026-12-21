//! M1.3 terrain viewer; source heightfields remain unchanged.
use bevy::{
    asset::{
        AssetLoader, AssetMetaCheck, AssetPlugin, LoadContext, LoadState, RenderAssetUsages,
        io::Reader,
    },
    camera_controller::free_camera::{FreeCamera, FreeCameraPlugin},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
#[cfg(not(feature = "game-client"))]
mod benchmark;
#[cfg(not(feature = "game-client"))]
use bevy::{camera::visibility::RenderLayers, camera_controller::free_camera::FreeCameraState};
mod bsp_game;
#[cfg(not(feature = "game-client"))]
mod bsp_viewport;
mod bsp_zones;
#[cfg(not(feature = "game-client"))]
mod character;
#[cfg(not(feature = "game-client"))]
mod editor;
mod environment;
#[cfg(any(target_arch = "wasm32", test))]
mod gpu_memory;
mod gpu_terrain;
#[cfg_attr(feature = "game-client", allow(dead_code))]
mod lamp_depth;
mod residency;
mod static_preview;
mod static_world;
use residency::Residency;
use std::sync::Arc;
mod terrain_material;
use l2_bevy::terrain::{
    chunk::CELLS as PATCH_CELLS,
    format::Heightfield,
    layers::{START_REGIONS, directory},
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
        let h = Heightfield::decode(&bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        if h.width() * h.height() > 1_048_576 || h.header().scale[..2].contains(&0.) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Unsupported reference grid",
            ));
        }
        Ok(HeightAsset(h))
    }
    fn extensions(&self) -> &[&str] {
        &["bin"]
    }
}
#[derive(Asset, TypePath)]
struct PreparedChunk(reference::ReferenceMesh);

#[derive(Default, TypePath)]
struct PreparedChunkLoader;

impl AssetLoader for PreparedChunkLoader {
    type Asset = PreparedChunk;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<PreparedChunk, Self::Error> {
        // The largest legal L2C1 payload is 233356 bytes.
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        l2_bevy::terrain::chunk_asset::decode(&bytes)
            .map(PreparedChunk)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid L2C1 chunk")
            })
    }

    fn extensions(&self) -> &[&str] {
        &["l2c"]
    }
}

#[derive(Resource)]
struct Pending {
    heights: [Handle<HeightAsset>; 2],
    inputs: terrain_material::Inputs,
}
#[derive(Component)]
struct LoadingLabel;
#[derive(Resource)]
struct TerrainState {
    fields: Arc<[Heightfield; 2]>,
    options: GeometryOptions,
    colors: bool,
    ordered: bool,
    visible: bool,
    borders: bool,
    stitch: bool,
    seam_data: Option<reference::ReferenceMesh>,
    distance_culling: bool,
    adaptive_lod: bool,
    gpu: bool,
}
#[derive(Component)]
struct Region(usize);
impl TerrainState {
    fn gpu_active(&self) -> bool {
        self.gpu && !self.options.apply_yaw
    }
}
#[derive(Resource)]
struct PatchMaterials(Vec<Handle<TerrainMaterial>>, Handle<TerrainMaterial>);
#[cfg(not(feature = "game-client"))]
#[derive(Component)]
struct Hud;
#[derive(Component)]
struct Seam(usize);
fn camera_start() -> Transform {
    Transform::from_xyz(260., 240., -220.).looking_at(Vec3::new(0., 0., 150.), Vec3::Y)
}
fn main() {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(AssetPlugin {
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(WindowPlugin {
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
        #[cfg(not(feature = "game-client"))]
        bsp_viewport::BspViewportPlugin,
        MaterialPlugin::<TerrainMaterial>::default(),
        MaterialPlugin::<gpu_terrain::HeightMaterial>::default(),
    ));
    #[cfg(not(feature = "game-client"))]
    app.init_resource::<benchmark::Benchmark>().add_systems(
        Update,
        character::update
            .before(editor_input)
            .run_if(resource_exists::<TerrainState>),
    );
    #[cfg(feature = "game-client")]
    bsp_game::runtime::register(&mut app);
    #[cfg(feature = "game-client")]
    static_world::runtime::register(&mut app);
    app.add_plugins(MaterialPlugin::<l2_bevy::bsp_render::precision::MeshFx>::default());
    environment::register(&mut app);
    l2_bevy::bsp_render::precision::register_clip_clocks(&mut app);
    #[cfg(target_arch = "wasm32")]
    gpu_memory::register(&mut app);
    app.add_systems(
        PostUpdate,
        static_preview::orient_billboards.before(TransformSystems::Propagate),
    );
    let world = (
        residency::update,
        static_world::update,
        gpu_terrain::sync,
        seam_visibility,
    )
        .chain();
    #[cfg(not(feature = "game-client"))]
    let world = world.run_if(world_camera);
    app.init_asset::<HeightAsset>()
        .init_asset_loader::<HeightLoader>()
        .init_asset::<terrain_material::LayerAsset>()
        .init_asset_loader::<terrain_material::LayerLoader>()
        .init_asset::<PreparedChunk>()
        .init_asset_loader::<PreparedChunkLoader>()
        .add_systems(Startup, request_heightfields)
        .add_systems(Update, setup.run_if(resource_exists::<Pending>))
        .add_systems(
            Update,
            (
                #[cfg(not(feature = "game-client"))]
                editor_input,
                #[cfg(not(feature = "game-client"))]
                terrain_material::update_layers,
                #[cfg(not(feature = "game-client"))]
                benchmark::update,
                #[cfg(not(feature = "game-client"))]
                controls.run_if(benchmark::idle).run_if(world_camera),
                world,
                #[cfg(not(feature = "game-client"))]
                hud,
                #[cfg(not(feature = "game-client"))]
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
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, d.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, d.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, d.uv)
    .with_inserted_indices(Indices::U32(d.indices))
}
fn request_heightfields(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Pending {
        heights: START_REGIONS.map(|id| server.load(format!("{}/height.bin", directory(id)))),
        inputs: terrain_material::Inputs::load(&server, START_REGIONS),
    });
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
    sets: Res<Assets<terrain_material::LayerAsset>>,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
    mut labels: Query<&mut Text, With<LoadingLabel>>,
    loading: Query<Entity, With<LoadingLabel>>,
) {
    let inputs = &pending.inputs;
    let ids = pending
        .heights
        .iter()
        .map(|h| h.id().untyped())
        .chain(inputs.layers.iter().map(|h| h.id().untyped()))
        .chain(
            inputs
                .weights
                .iter()
                .chain([&inputs.diffuse])
                .map(|h| h.id().untyped()),
        );
    for id in ids {
        if let Some(LoadState::Failed(e)) = server.get_load_state(id) {
            for mut text in &mut labels {
                **text = format!("Terrain load failed: {e}");
            }
            return;
        }
    }
    let (Some(a), Some(b)) = (
        assets.get(&pending.heights[0]),
        assets.get(&pending.heights[1]),
    ) else {
        return;
    };
    let params = match inputs.params([&a.0, &b.0], &sets, &images) {
        Ok(Some(p)) => p,
        Ok(None) => return,
        Err(e) => {
            for mut text in &mut labels {
                **text = format!("Terrain load failed: {e}");
            }
            return;
        }
    };
    let fields = [a.0.clone(), b.0.clone()];
    for entity in &loading {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<Pending>();
    let options = GeometryOptions::STARTUP;
    let (parts, seam_data) = geometry(&fields, options, true);
    let patch_materials = PatchMaterials(
        (0..fields.len())
            .map(|i| materials.add(inputs.material(params, i)))
            .collect(),
        materials.add(inputs.material(params, 2)),
    );
    commands.insert_resource(Residency::new(&fields, options, parts));
    spawn_seams(
        &mut commands,
        &mut meshes,
        seam_data.as_ref(),
        &patch_materials,
    );
    commands.insert_resource(patch_materials);
    commands.insert_resource(TerrainState {
        fields: Arc::new(fields),
        options,
        colors: false,
        ordered: true,
        visible: !cfg!(target_arch = "wasm32"),
        borders: false,
        stitch: true,
        seam_data,
        distance_culling: false,
        adaptive_lod: false,
        gpu: false,
    });
    commands.spawn((
        Camera3d::default(),
        AmbientLight::default(),
        bevy::pbr::DistanceFog::default(),
        camera_start(),
        FreeCamera::default(),
        #[cfg(not(feature = "game-client"))]
        RenderLayers::default(),
    ));
    #[cfg(not(feature = "game-client"))]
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
    for (column, part) in seam::segments(data, PATCH_CELLS) {
        commands.spawn((
            Seam(column),
            Visibility::Hidden,
            Mesh3d(meshes.add(render_mesh(part))),
            MeshMaterial3d(materials.1.clone()),
            Transform::default(),
        ));
    }
}
fn seam_visibility(
    runtime: Res<Residency>,
    state: Res<TerrainState>,
    mut seams: Query<(&Seam, &mut Visibility)>,
) {
    let last_row = (state.fields[0].quads_y() - 1) / PATCH_CELLS;
    for (segment, mut visibility) in &mut seams {
        let next = if runtime.seam_ready(segment.0, last_row) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != next {
            *visibility = next;
        }
    }
}
#[cfg(not(feature = "game-client"))]
fn focus_editor(camera: &Camera, transform: &mut Transform, focus: Vec4) {
    let [x, y, z, r] = focus.to_array();
    let projection = camera.clip_from_view();
    let zoom = projection.x_axis.x.abs().max(projection.y_axis.y.abs());
    let distance = (r * (1. + zoom * 1.4)).max(1.);
    transform.translation = Vec3::new(x, y, z) - transform.forward() * distance;
}
#[cfg(not(feature = "game-client"))]
const MODEL_LAYER: usize = 1;
#[cfg(not(feature = "game-client"))]
fn model_layer() -> RenderLayers {
    RenderLayers::layer(MODEL_LAYER)
}
#[cfg(not(feature = "game-client"))]
fn world_camera(camera: Query<&RenderLayers, With<Camera3d>>) -> bool {
    camera
        .single()
        .is_ok_and(|layers| layers.intersects(&RenderLayers::default()))
}

#[cfg(not(feature = "game-client"))]
#[derive(Default)]
struct ModelView {
    saved: Option<(Transform, FreeCameraState)>,
    focus: Option<Vec4>,
}
#[cfg(not(feature = "game-client"))]
impl ModelView {
    fn enter(
        &mut self,
        pose: &mut Transform,
        state: &mut FreeCameraState,
        layers: &mut RenderLayers,
    ) {
        if self.saved.is_none() {
            self.saved = Some((*pose, std::mem::take(state)));
            *layers = model_layer();
            *pose = Transform::from_xyz(0.65, 0.35, -1.).looking_at(Vec3::ZERO, Vec3::Y);
            (state.yaw, state.pitch, _) = pose.rotation.to_euler(EulerRot::YXZ);
        }
        self.focus = None;
    }
    fn turn(&self, root: &mut Transform, eye: Quat, action: &str) {
        let Some(focus) = self.focus else { return };
        if action == "reset" {
            *root = Transform::IDENTITY;
            return;
        }
        let Some((x, y)) = action.split_once(',') else {
            return;
        };
        let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>()) else {
            return;
        };
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        // Rotate the isolated parent in screen axes. An off-centre source
        // pivot, per-section transforms and the placement in the map stay intact.
        let delta = eye * Quat::from_rotation_y(x) * Quat::from_rotation_x(y) * eye.inverse();
        root.rotation = (delta * root.rotation).normalize();
        let center = focus.truncate();
        root.translation = center - root.rotation * center;
    }
    fn leave(
        &mut self,
        pose: &mut Transform,
        state: &mut FreeCameraState,
        layers: &mut RenderLayers,
    ) {
        if let Some((previous, controller)) = self.saved.take() {
            *pose = previous;
            *state = controller;
            *layers = RenderLayers::default();
        }
        self.focus = None;
    }
}
#[cfg(all(test, not(feature = "game-client")))]
#[test]
fn model_drag_uses_camera_axes_and_keeps_off_center_geometry_in_place() {
    let center = Vec3::new(7., -2., 19.);
    let view = ModelView {
        focus: Some(center.extend(4.)),
        ..default()
    };
    let mut root = Transform::IDENTITY;
    let eye = camera_start().rotation;
    for (drag, direction) in [("1.5707963,0", Vec3::X), ("0,1.5707963", Vec3::NEG_Y)] {
        view.turn(&mut root, eye, drag);
        assert!(root.transform_point(center).distance(center) < 1e-5);
        assert!((root.rotation * (eye * Vec3::Z)).distance(eye * direction) < 1e-5);
        let last = root;
        view.turn(&mut root, eye, "NaN,12");
        assert_eq!(root, last);
        view.turn(&mut root, eye, "reset");
        assert_eq!(root, Transform::IDENTITY);
    }
}

#[cfg(all(test, not(feature = "game-client")))]
#[test]
fn model_view_restores_camera_after_multiple_selections() {
    let mut view = ModelView::default();
    let mut pose = camera_start();
    let mut state = FreeCameraState::default();
    state.speed_multiplier = 3.;
    let mut layers = RenderLayers::default();
    view.enter(&mut pose, &mut state, &mut layers);
    assert!(!layers.intersects(&RenderLayers::default()));
    assert!(layers.intersects(&model_layer()));
    pose.translation = Vec3::Y;
    state.speed_multiplier = 0.1;
    view.enter(&mut pose, &mut state, &mut layers);
    view.leave(&mut pose, &mut state, &mut layers);
    assert_eq!(pose, camera_start());
    assert_eq!(state.speed_multiplier, 3.);
    assert!(!layers.intersects(&model_layer()));
}

#[cfg(not(feature = "game-client"))]
fn editor_input(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut previous: Local<Option<KeyCode>>,
    mut marker_view: Local<Option<Mat4>>,
    mut preview: static_preview::Preview,
    mut model: Local<ModelView>,
    mut isolated: Query<&mut Transform, (With<static_preview::Isolated>, Without<Camera3d>)>,
    mut controller: Query<(&mut FreeCameraState, &mut RenderLayers), With<Camera3d>>,
    mut environment: ResMut<environment::Settings>,
    mut bsp: ResMut<bsp_viewport::CanonicalLayer>,
    mut cameras: Query<(&Camera, &mut Transform), With<Camera3d>>,
) {
    if let Some(key) = previous.take() {
        keys.release(key);
    }
    let command = editor::command();
    // Reproduce inspections from either side of a doorway. Unlike focus,
    // this editor-only command sets an exact world position and direction.
    if let Some(args) = command.strip_prefix("bsp-view:") {
        if model.saved.is_none()
            && let Ok((_, mut pose)) = cameras.single_mut()
            && let Ok((mut state, _)) = controller.single_mut()
            && let Some([x, y, z, dx, dy, dz]) = args
                .split(',')
                .map(str::parse::<f32>)
                .collect::<Result<Vec<_>, _>>()
                .ok()
                .and_then(|v| <[f32; 6]>::try_from(v).ok())
            && [x, y, z, dx, dy, dz]
                .iter()
                .all(|v| v.is_finite() && v.abs() < 100_000.)
            && dx.hypot(dz) > 0.0001
        {
            *pose = Transform::from_xyz(x, y, z).looking_to(Vec3::new(dx, dy, dz), Vec3::Y);
            (state.yaw, state.pitch, _) = pose.rotation.to_euler(EulerRot::YXZ);
            state.velocity = Vec3::ZERO;
        }
        return;
    }
    if let Some(change) = command.strip_prefix("environment:") {
        if let Some(value) = environment::Settings::parse(change) {
            *environment = value;
            editor::publish("environment", change);
        }
        return;
    }
    if let Some(action) = command.strip_prefix("model:") {
        let (Ok((camera, mut pose)), Ok((mut state, mut layers))) =
            (cameras.single_mut(), controller.single_mut())
        else {
            return;
        };
        if let Some(turn) = action.strip_prefix("turn:") {
            if let Ok(mut root) = isolated.single_mut() {
                model.turn(&mut root, pose.rotation, turn);
            }
            return;
        }
        match action {
            "enter" => {
                preview.update("hide");
                model.enter(&mut pose, &mut state, &mut layers);
            }
            "exit" => {
                preview.update("hide");
                model.leave(&mut pose, &mut state, &mut layers);
            }
            "show" if model.saved.is_some() => {
                model.focus = preview.update("model");
                if let Some(focus) = model.focus {
                    state.speed_multiplier = (focus.w * 0.35).clamp(0.02, 20.);
                }
            }
            "focus" => (),
            _ => return,
        }
        if let Some(focus) = model.focus {
            state.velocity = Vec3::ZERO;
            focus_editor(camera, &mut pose, focus);
        }
        return;
    }
    if let Some(payload) = command.strip_prefix("static-preview:") {
        if let Some(focus) = preview.update(payload)
            && let Ok((camera, mut transform)) = cameras.single_mut()
        {
            focus_editor(camera, &mut transform, focus);
        }
        return;
    }
    if let Some(payload) = command.strip_prefix("static-points:") {
        let _ = preview.update("");
        *marker_view = None;
        if !payload.is_empty() {
            if let Some(points) = editor::static_points(payload) {
                editor::publish("static-points", &format!("{points:?}"));
                *marker_view = Some(Mat4::ZERO);
            } else {
                editor::publish("static-points", "[]");
            }
        }
    }
    if let Some(last) = marker_view.as_mut()
        && let Ok((lens, camera)) = cameras.single()
    {
        let matrix = lens.clip_from_view() * camera.to_matrix().inverse();
        if matrix.is_finite() && matrix != *last {
            *last = matrix;
            editor::publish("static-view", &format!("{:?}", matrix.to_cols_array()));
        }
    }
    let key = match command.as_str() {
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
        "bsp-visual" => bsp_viewport::VISUAL_TOGGLE,
        "bsp-split" => KeyCode::KeyI,
        command if command.starts_with("bsp-focus:") || command.starts_with("static-focus:") => {
            if let Ok((camera, mut transform)) = cameras.single_mut()
                && let Some([x, y, z, r]) = command
                    .split_once(':')
                    .unwrap()
                    .1
                    .split(',')
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
                    .and_then(|v| <[f32; 4]>::try_from(v).ok())
                && [x, y, z, r]
                    .iter()
                    .all(|v| v.is_finite() && v.abs() < 100_000.)
                && r >= 0.
            {
                focus_editor(camera, &mut transform, Vec4::new(x, y, z, r));
            }
            return;
        }
        command if command.starts_with("bsp-pick:") => {
            bsp.pick = command["bsp-pick:".len()..]
                .split_once(',')
                .and_then(|(x, y)| {
                    let p = Vec2::new(x.parse().ok()?, y.parse().ok()?);
                    (p.min_element() >= 0. && p.max_element() <= 1. && p.is_finite()).then_some(p)
                });
            return;
        }
        command if command.starts_with("bsp-edit:") => {
            bsp.request = Some(command["bsp-edit:".len()..].to_owned());
            return;
        }
        "bsp-sheets" => KeyCode::KeyH,
        "zone-toggle" => KeyCode::KeyZ,
        "zone-prev" => KeyCode::BracketLeft,
        "zone-next" => KeyCode::BracketRight,
        "zone-mode" => KeyCode::KeyX,
        "zone-portals" => KeyCode::KeyV,
        "zone-camera" => KeyCode::KeyM,
        "bsp-ray" => KeyCode::KeyP,
        "bsp-walker" => KeyCode::KeyK,
        "bsp-stream-walker" => KeyCode::KeyJ,
        "bsp-surface" => KeyCode::KeyU,
        "bsp-preview" => KeyCode::F11,
        "bsp-stream" => KeyCode::F12,
        "gpu" => KeyCode::KeyG,
        "lod" => KeyCode::KeyL,
        "blend" => KeyCode::KeyO,
        _ => return,
    };
    keys.press(key);
    *previous = Some(key);
}
#[cfg(not(feature = "game-client"))]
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
        let (parts, seam_data) = geometry(state.fields.as_ref(), state.options, state.stitch);
        state.seam_data = seam_data;
        for entity in &regions {
            commands.entity(entity).despawn();
        }
        commands.insert_resource(Residency::new(state.fields.as_ref(), state.options, parts));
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
    if keys.just_pressed(KeyCode::KeyG) {
        state.gpu = !state.gpu;
    }
    if keys.just_pressed(KeyCode::KeyL) {
        state.adaptive_lod = !state.adaptive_lod;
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
#[cfg(not(feature = "game-client"))]
#[derive(Default)]
struct FrameWindow {
    seconds: f32,
    frames: u32,
}
#[cfg(not(feature = "game-client"))]
impl FrameWindow {
    fn sample(&mut self, delta: f32) -> Option<f32> {
        if delta <= 0. {
            return None;
        }
        self.seconds += delta;
        self.frames += 1;
        if self.seconds < 0.25 {
            return None;
        }
        let mean = self.seconds / self.frames as f32;
        *self = Self::default();
        Some(mean)
    }
}
#[cfg(all(test, not(feature = "game-client")))]
#[test]
fn fps_uses_all_frames_in_the_window() {
    let mut window = FrameWindow::default();
    for dt in [0., 0.01, 0.09, 0.01, 0.09] {
        assert_eq!(window.sample(dt), None);
    }
    assert!((window.sample(0.05).unwrap() - 0.05).abs() < 1e-6);
    assert_eq!(window.sample(0.01), None);
}
#[cfg(not(feature = "game-client"))]
fn hud(
    bench: Res<benchmark::Benchmark>,
    state: Res<TerrainState>,
    time: Res<Time<Real>>,
    cameras: Query<&Transform, With<Camera3d>>,
    mut labels: Query<(&mut Text, &mut Visibility), (With<Hud>, Without<Region>)>,
    mut frames: Local<FrameWindow>,
    patches: Res<Residency>,
) {
    let Some(mean) = frames.sample(time.delta_secs()) else {
        return;
    };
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
                .map(|v| {
                    format!(
                        "{}_{}: {:.2} m",
                        START_REGIONS[i][0], START_REGIONS[i][1], v
                    )
                })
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
    editor::publish(
        "gpu",
        if state.gpu_active() {
            "true"
        } else if state.gpu {
            "yaw"
        } else {
            "false"
        },
    );
    editor::publish(
        "blend",
        if state.ordered {
            "ordered"
        } else {
            "normalized"
        },
    );
    editor::publish("lod", if state.adaptive_lod { "true" } else { "false" });
    editor::publish("streaming", &patches.report());
    editor::publish("status", &bench.status());
    editor::publish("report", &bench.report);
    editor::publish(
        "metrics",
        &format!(
            "{:.1}|{:.2}|{}|{}|{}|{:.1}, {:.1}, {:.1}|{}|{}|{}|{}|{}|{}",
            1. / mean,
            mean * 1000.,
            patches.counts().0,
            patches.counts().1,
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
            "M1.3 patches | BSP visual | P ray | F11 BSP preview | F12 BSP chunks | F10 streaming | L adaptive LOD | G GPU height | F1 HUD | F3 colors | F4 yaw | F5 holes | F6 borders | F7 stitch | F8 reset | F9 masks/count | B/N bench overview/seam\nO blend: {} | RMB/M mouse | WASD | Q/E | Shift | wheel\nYaw applied: {} | Show hidden: {} | source yaw: -2704 / 0\nFrame: {:.1} ms | Camera: {:.1}, {:.1}, {:.1} m\nL2: {:.0}, {:.0}, {:.0} | Ground: {}\nResident patches: {}/{} | streaming: {}\nSeam triangles: {} | Source border max XZ gap: {:.2} m | mean height delta: {:.2} m\n{}",
            if state.ordered {
                "ordered (hypothesis)"
            } else {
                "normalized"
            },
            state.options.apply_yaw,
            state.options.show_hidden,
            mean * 1000.,
            p.x,
            p.y,
            p.z,
            p.x as f64 * 100. + REFERENCE_ORIGIN[0],
            p.z as f64 * 100. + REFERENCE_ORIGIN[1],
            p.y as f64 * 100.,
            height,
            patches.counts().0,
            patches.counts().1,
            state.distance_culling,
            state.seam_data.as_ref().map_or(0, |m| m.indices.len() / 3),
            gap,
            dz / n as f64,
            format_args!("{}\n{}", bench.status(), bench.report)
        );
    }
}
#[cfg(not(feature = "game-client"))]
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
