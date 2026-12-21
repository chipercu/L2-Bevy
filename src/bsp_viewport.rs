//! Opt-in derived BSP asset layer in the terrain viewport.
use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, io::Reader},
    prelude::*,
};
use l2_bevy::{
    bsp::edit::RebuiltMeshes,
    bsp_render::{
        RebuiltBspScene, VisualOnlyBspPart,
        precision::{SplitMaterial, split_mesh},
    },
};
#[derive(Asset, TypePath)]
struct BspMeshAsset(RebuiltMeshes);
#[derive(Default, TypePath)]
struct BspMeshLoader;
impl AssetLoader for BspMeshLoader {
    type Asset = BspMeshAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<BspMeshAsset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let mesh = l2_bevy::bsp::mesh_wire::decode(&bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok(BspMeshAsset(mesh))
    }
    fn extensions(&self) -> &[&str] {
        &["bsm1"]
    }
}
#[derive(Resource, Default)]
struct Layer {
    catalog: Option<Handle<BspCatalogAsset>>,
    scene: RebuiltBspScene,
    pending: Option<Handle<BspMeshAsset>>,
    revision: u64,
    status: String,
}
pub struct BspViewportPlugin;
impl Plugin for BspViewportPlugin {
    fn build(&self, app: &mut App) {
        super::bsp_zones::register(app);
        app.add_plugins(MaterialPlugin::<SplitMaterial>::default())
            .init_asset::<BspMeshAsset>()
            .init_asset_loader::<BspMeshLoader>()
            .init_resource::<Layer>()
            .init_asset::<BspCatalogAsset>()
            .init_asset_loader::<BspCatalogLoader>()
            .init_asset::<BspIndexAsset>()
            .init_asset_loader::<BspIndexLoader>()
            .init_asset::<BakedCollisionAsset>()
            .init_asset_loader::<BakedCollisionLoader>()
            .init_resource::<Streaming>()
            .init_asset::<VisualAsset>()
            .init_asset_loader::<VisualLoader>()
            .init_resource::<VisualLayer>()
            .init_asset::<CanonicalAsset>()
            .init_asset_loader::<CanonicalLoader>()
            .init_asset::<SurfaceCollisionAsset>()
            .init_asset_loader::<SurfaceCollisionLoader>()
            .init_resource::<CanonicalLayer>()
            .add_systems(
                Update,
                (
                    update,
                    stream,
                    visual_update,
                    super::bsp_zones::update,
                    sheet_update,
                    canonical_update,
                    split_update,
                    stream_walker,
                )
                    .chain()
                    .after(super::editor_input),
            );
    }
}
fn update(
    catalogs: Res<Assets<BspCatalogAsset>>,
    keys: Res<ButtonInput<KeyCode>>,
    server: Res<AssetServer>,
    assets: Res<Assets<BspMeshAsset>>,
    mut layer: ResMut<Layer>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if keys.just_pressed(KeyCode::F11) {
        if layer.pending.is_some() || layer.scene.revision().is_some() {
            layer.pending = None;
            layer.catalog = None;
            layer
                .scene
                .clear(&mut commands, &mut meshes, &mut materials);
            layer.status = "disabled".into();
        } else {
            layer.catalog = Some(server.load("world/bsp/materials.bmt1"));
            layer.pending = Some(server.load("world/bsp/preview.bsm1"));
            layer.status = "loading".into();
        }
    }
    if layer.catalog.as_ref().is_some_and(|h| {
        catalogs.get(h).is_none()
            && !matches!(server.get_load_state(h.id()), Some(LoadState::Failed(_)))
    }) {
        return;
    }
    if let Some(handle) = layer.pending.clone() {
        if let Some(asset) = assets.get(&handle) {
            if let Some(revision) = layer.revision.checked_add(1) {
                match {
                    let catalog = layer
                        .catalog
                        .as_ref()
                        .and_then(|h| catalogs.get(h))
                        .map(|c| (&c.0, &*server));
                    layer.scene.apply_catalog(
                        revision,
                        &asset.0,
                        catalog,
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                    )
                } {
                    Ok(_) => {
                        layer.revision = revision;
                        layer.status = "loaded".into();
                    }
                    Err(e) => layer.status = format!("render error: {e}"),
                }
            }
            layer.pending = None;
        } else if let Some(LoadState::Failed(e)) = server.get_load_state(handle.id()) {
            layer.status = format!("load error: {e}");
            layer.pending = None;
        }
    }
    if layer.is_changed() {
        super::editor::publish("bsp", &layer.status);
    }
}

use l2_bevy::bsp::{chunk_index, spatial::Cell};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Asset, TypePath)]
struct BspIndexAsset(chunk_index::Index);
#[derive(Default, TypePath)]
struct BspIndexLoader;
impl AssetLoader for BspIndexLoader {
    type Asset = BspIndexAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<BspIndexAsset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        chunk_index::decode(&bytes)
            .map(BspIndexAsset)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
    fn extensions(&self) -> &[&str] {
        &["bsi1"]
    }
}
#[derive(Asset, TypePath)]
struct BakedCollisionAsset(std::sync::Arc<l2_bevy::bsp::collision::CollisionMesh>);
#[derive(Default, TypePath)]
struct BakedCollisionLoader;
impl AssetLoader for BakedCollisionLoader {
    type Asset = BakedCollisionAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        l2_bevy::bsp::collision::CollisionMesh::decode_collision(&bytes, 250_000)
            .map(std::sync::Arc::new)
            .map(BakedCollisionAsset)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
    fn extensions(&self) -> &[&str] {
        &["bcol"]
    }
}
#[derive(Default, Resource)]
struct Streaming {
    walker: Option<l2_bevy::bsp::collision_world::Walker>,
    collision: Option<l2_bevy::bsp::collision_world::CollisionWorld>,
    collision_pending: BTreeMap<Cell, Handle<BakedCollisionAsset>>,
    collision_failed: BTreeSet<Cell>,
    catalog: Option<Handle<BspCatalogAsset>>,
    index: Option<Handle<BspIndexAsset>>,
    pending: BTreeMap<Cell, Handle<BspMeshAsset>>,
    resident: BTreeMap<Cell, (RebuiltBspScene, u64)>,
    failed: BTreeSet<Cell>,
    deferred: BTreeMap<Cell, u64>,
}
fn stream(
    baked: Res<Assets<BakedCollisionAsset>>,
    catalogs: Res<Assets<BspCatalogAsset>>,
    keys: Res<ButtonInput<KeyCode>>,
    server: Res<AssetServer>,
    indices: Res<Assets<BspIndexAsset>>,
    assets: Res<Assets<BspMeshAsset>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut state: ResMut<Streaming>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if keys.just_pressed(KeyCode::F12) {
        if state.index.is_some() {
            for (_, (mut scene, _)) in std::mem::take(&mut state.resident) {
                scene.clear(&mut commands, &mut meshes, &mut materials);
            }
            *state = Streaming::default();
            super::editor::publish("bsp-stream", "disabled");
            return;
        }
        state.catalog = Some(server.load("world/bsp/materials.bmt1"));
        state.index = Some(server.load("world/bsp/chunks/index.bsi1"));
    }
    let Some(handle) = state.index.clone() else {
        return;
    };
    let Some(index) = indices.get(&handle) else {
        if let Some(LoadState::Failed(e)) = server.get_load_state(handle.id()) {
            super::editor::publish("bsp-stream", &format!("index error: {e}"));
            state.index = None;
        } else {
            super::editor::publish("bsp-stream", "loading index");
        }
        return;
    };
    if state.catalog.as_ref().is_some_and(|h| {
        catalogs.get(h).is_none()
            && !matches!(server.get_load_state(h.id()), Some(LoadState::Failed(_)))
    }) {
        super::editor::publish("bsp-stream", "loading material catalog");
        return;
    }
    if state.collision.is_none() {
        state.collision = Some(l2_bevy::bsp::collision_world::CollisionWorld::new(
            index.0.clone(),
        ));
    }
    let Ok(camera) = cameras.single() else {
        return;
    };
    let focus = state
        .walker
        .map_or(camera.translation().to_array().map(f64::from), |w| w.center);
    let retained = state
        .resident
        .keys()
        .chain(state.pending.keys())
        .copied()
        .collect();
    let desired = chunk_index::select_hysteresis(&index.0, focus, 384., 448., 32, &retained);
    let wanted: BTreeSet<_> = desired.iter().copied().collect();
    state.pending.retain(|id, _| wanted.contains(id));
    state.collision_pending.retain(|id, _| wanted.contains(id));
    state.collision_failed.retain(|id| wanted.contains(id));
    state.failed.retain(|id| wanted.contains(id));
    state.deferred.retain(|id, _| wanted.contains(id));
    let evict: Vec<_> = state
        .resident
        .keys()
        .filter(|id| !wanted.contains(id))
        .copied()
        .collect();
    let collision_evict: Vec<_> = index
        .0
        .keys()
        .filter(|id| !wanted.contains(id))
        .copied()
        .collect();
    if let Some(world) = state.collision.as_mut() {
        for id in collision_evict {
            world.remove(id);
        }
    }
    for id in evict {
        if let Some(world) = state.collision.as_mut() {
            world.remove(id);
        }
        if let Some((mut scene, _)) = state.resident.remove(&id) {
            scene.clear(&mut commands, &mut meshes, &mut materials);
        }
    }
    // At most two GPU scene uploads per frame.
    let mut uploads = 0;
    for id in &desired {
        if uploads >= 2 {
            break;
        }
        let Some(handle) = state.pending.get(id).cloned() else {
            continue;
        };
        if let Some(asset) = assets.get(&handle) {
            let bytes = asset
                .0
                .values()
                .map(|m| 32 * m.positions.len() as u64 + 4 * m.indices.len() as u64)
                .sum::<u64>();
            let used = state.resident.values().map(|(_, b)| *b).sum::<u64>();
            if bytes > 64 * 1024 * 1024 {
                state.failed.insert(*id);
                state.pending.remove(id);
                continue;
            }
            if used + bytes > 128 * 1024 * 1024 {
                state.deferred.insert(*id, bytes);
                state.pending.remove(id);
                continue;
            }
            let mut scene = RebuiltBspScene::default();
            match scene.apply_catalog(
                1,
                &asset.0,
                state
                    .catalog
                    .as_ref()
                    .and_then(|h| catalogs.get(h))
                    .map(|c| (&c.0, &*server)),
                &mut commands,
                &mut meshes,
                &mut materials,
            ) {
                Ok(_) => {
                    state.resident.insert(*id, (scene, bytes));
                    uploads += 1;
                }
                Err(e) => {
                    if let Some(world) = state.collision.as_mut() {
                        world.remove(*id);
                    }
                    warn!("BSP chunk {id:?}: {e}");
                    state.failed.insert(*id);
                }
            }
            state.pending.remove(id);
        } else if let Some(LoadState::Failed(e)) = server.get_load_state(handle.id()) {
            warn!("BSP chunk {id:?}: {e}");
            state.failed.insert(*id);
            state.pending.remove(id);
        }
    }
    let free = 128 * 1024 * 1024 - state.resident.values().map(|(_, b)| *b).sum::<u64>();
    for id in desired {
        if state.pending.len() >= 4 {
            break;
        }
        if state.resident.contains_key(&id)
            || state.pending.contains_key(&id)
            || state.failed.contains(&id)
        {
            continue;
        }
        if state.deferred.get(&id).is_some_and(|&bytes| bytes > free) {
            continue;
        }
        state.deferred.remove(&id);
        state.pending.insert(
            id,
            server.load(format!("world/bsp/chunks/{}_{}.bsm1", id.0, id.1)),
        );
    }
    // Collision residency is independent of visual triangle data; missing files stay unknown.
    let pending: Vec<_> = state
        .collision_pending
        .iter()
        .map(|(&id, h)| (id, h.clone()))
        .collect();
    for (id, h) in pending {
        if let Some(asset) = baked.get(&h) {
            if let Some(world) = state.collision.as_mut() {
                if world.estimated_bytes() + asset.0.estimated_bytes() <= 64 * 1024 * 1024 {
                    if world.insert_shared(id, asset.0.clone()).is_err() {
                        state.collision_failed.insert(id);
                    }
                    state.collision_pending.remove(&id);
                }
            }
        } else if matches!(server.get_load_state(h.id()), Some(LoadState::Failed(_))) {
            state.collision_failed.insert(id);
            state.collision_pending.remove(&id);
        }
    }
    let ready: Vec<_> = wanted.iter().copied().collect();
    for id in ready {
        if state.collision_pending.len() >= 4 {
            break;
        }
        if state.collision_failed.contains(&id)
            || state.collision_pending.contains_key(&id)
            || state.collision.as_ref().is_some_and(|w| w.is_resident(id))
        {
            continue;
        }
        state.collision_pending.insert(
            id,
            server.load(format!("world/bsp/chunks/{}_{}.bcol", id.0, id.1)),
        );
    }
    super::editor::publish(
        "bsp-stream",
        &format!(
            "resident {} | pending {} | failed {} | total {} | deferred {} | mesh bytes {} | collision resident {} | collision bytes {} | collision pending {} | collision failed {}",
            state.resident.len(),
            state.pending.len(),
            state.failed.len(),
            index.0.len(),
            state.deferred.len(),
            state.resident.values().map(|(_, b)| *b).sum::<u64>(),
            state.collision.as_ref().map_or(0, |w| w.resident_count()),
            state.collision.as_ref().map_or(0, |w| w.estimated_bytes()),
            state.collision_pending.len(),
            state.collision_failed.len()
        ),
    );
}

#[derive(Asset, TypePath)]
struct BspCatalogAsset(l2_bevy::bsp::material::Catalog);
#[derive(Default, TypePath)]
struct BspCatalogLoader;
impl AssetLoader for BspCatalogLoader {
    type Asset = BspCatalogAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<BspCatalogAsset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        l2_bevy::bsp::material::decode_catalog(&bytes)
            .map(BspCatalogAsset)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
    fn extensions(&self) -> &[&str] {
        &["bmt1"]
    }
}

#[derive(Asset, TypePath)]
struct VisualAsset(Vec<u8>);
#[derive(Default, TypePath)]
struct VisualLoader;
impl AssetLoader for VisualLoader {
    type Asset = VisualAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<VisualAsset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        l2_bevy::bsp::mesh_wire::decode(&bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok(VisualAsset(bytes))
    }
    fn extensions(&self) -> &[&str] {
        &["bsv1"]
    }
}
#[derive(Resource, Default)]
pub(crate) struct VisualLayer {
    scene: l2_bevy::bsp_render::VisualOnlyBspScene,
    pending: Option<[Handle<VisualAsset>; 2]>,
    active: bool,
    known_sheets: bool,
    colored: bool,
}

impl VisualLayer {
    pub(crate) fn busy(&self) -> bool {
        self.active || self.pending.is_some()
    }
}

// Local diagnostic fingerprint only. Material indices are package-local.
fn known_sheets(bytes: &[u8]) -> bool {
    bytes.len() == 14376
        && bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        }) == 0xa405369b59a1f9ec
}

fn sheet_update(
    keys: Res<ButtonInput<KeyCode>>,
    mut layer: ResMut<VisualLayer>,
    parts: Query<(&VisualOnlyBspPart, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let status = |s: &str| super::editor::publish("bsp-sheets", s);
    if keys.just_pressed(VISUAL_TOGGLE) {
        layer.colored = false;
        status("Off");
        return;
    }
    if !keys.just_pressed(KeyCode::KeyH) {
        return;
    }
    if !layer.active {
        status("Load visual BSP first");
        return;
    }
    if !layer.known_sheets {
        status("Unknown sheet set — colors unavailable");
        return;
    }
    layer.colored = !layer.colored;
    for (part, handle) in &parts {
        if !part.surface {
            continue;
        }
        let Some(mut m) = materials.get_mut(&handle.0) else {
            continue;
        };
        let rgb = match part.material_ref {
            -118 => 0x00e5ff, // ZonePortal
            -93 => 0xff3864,  // AntiPortal
            -261 => 0xc379ff, // WaterAntiportal
            -316 => 0x3060ff, // WaterShader01
            -368 => 0xffdf42, // Cloud_Final
            -129 => 0xff9030, // interior_A_d_wall
            _ => continue,
        };
        m.unlit = layer.colored;
        m.base_color = if layer.colored {
            Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
        } else {
            Color::srgb(0.35, 0.65, 0.8)
        };
    }
    status(if layer.colored {
        "17_22 · material references only"
    } else {
        "Off"
    });
}
#[test]
fn sheet_colors_are_opt_in_and_leave_solids_alone() {
    let mut app = App::new();
    app.init_resource::<VisualLayer>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, sheet_update);
    let [sheet, solid] = [true, false].map(|surface| {
        let handle = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        app.world_mut().spawn((
            VisualOnlyBspPart {
                surface,
                material_ref: -93,
            },
            MeshMaterial3d(handle.clone()),
        ));
        handle
    });
    let press = |app: &mut App, key| {
        let mut keys = ButtonInput::default();
        keys.press(key);
        app.insert_resource(keys).update();
    };
    app.world_mut().resource_mut::<VisualLayer>().active = true;
    press(&mut app, KeyCode::KeyH);
    assert!(!app.world().resource::<VisualLayer>().colored);
    app.world_mut().resource_mut::<VisualLayer>().known_sheets = true;
    press(&mut app, KeyCode::KeyH);
    let m = app.world().resource::<Assets<StandardMaterial>>();
    assert_eq!(
        m.get(&sheet).unwrap().base_color,
        Color::srgb_u8(255, 56, 100)
    );
    assert!(!m.get(&solid).unwrap().unlit);
    press(&mut app, KeyCode::KeyH);
    let m = app.world().resource::<Assets<StandardMaterial>>();
    assert_eq!(
        m.get(&sheet).unwrap().base_color,
        Color::srgb(0.35, 0.65, 0.8)
    );
    assert!(!m.get(&sheet).unwrap().unlit);
    press(&mut app, KeyCode::KeyH);
    press(&mut app, VISUAL_TOGGLE);
    assert!(!app.world().resource::<VisualLayer>().colored);
}

fn visual_update(
    keys: Res<ButtonInput<KeyCode>>,
    server: Res<AssetServer>,
    assets: Res<Assets<VisualAsset>>,
    mut layer: ResMut<VisualLayer>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if keys.just_pressed(VISUAL_TOGGLE) {
        if layer.active || layer.pending.is_some() {
            layer.pending = None;
            layer.active = false;
            layer
                .scene
                .clear(&mut commands, &mut meshes, &mut materials);
            info!("VISUAL ONLY BSP disabled");
            super::editor::publish("bsp", "visual only disabled");
        } else {
            layer.pending = Some([
                server.load("world/bsp/visual-preview/visual-solids.bsv1"),
                server.load("world/bsp/visual-preview/visual-surfaces.bsv1"),
            ]);
            info!("VISUAL ONLY BSP loading");
            super::editor::publish("bsp", "visual only loading");
        }
    }
    let Some(handles) = layer.pending.clone() else {
        return;
    };
    for h in &handles {
        if let Some(LoadState::Failed(e)) = server.get_load_state(h.id()) {
            warn!("VISUAL ONLY BSP load error: {e}");
            super::editor::publish("bsp", "visual only load error");
            layer.pending = None;
            return;
        }
    }
    let (Some(a), Some(b)) = (assets.get(&handles[0]), assets.get(&handles[1])) else {
        return;
    };
    match layer
        .scene
        .replace(&a.0, &b.0, &mut commands, &mut meshes, &mut materials)
    {
        Ok(()) => {
            layer.active = true;
            layer.known_sheets = known_sheets(&b.0);
            info!("VISUAL ONLY BSP loaded; no collision");
            super::editor::publish("bsp", "VISUAL ONLY - no collision");
        }
        Err(e) => {
            warn!("VISUAL ONLY BSP render error: {e}");
            super::editor::publish("bsp", "visual only render error");
        }
    }
    layer.pending = None;
}

#[derive(Asset, TypePath)]
struct CanonicalAsset {
    collision: std::sync::Arc<l2_bevy::bsp::collision::CollisionMesh>,
    indexed: Vec<u8>,
}
#[derive(Default, TypePath)]
struct CanonicalLoader;
impl AssetLoader for CanonicalLoader {
    type Asset = CanonicalAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<CanonicalAsset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        l2_bevy::bsp::collision::CollisionMesh::from_canonical_bytes(&bytes, 250_000)
            .map(std::sync::Arc::new)
            .map(|collision| CanonicalAsset {
                collision,
                indexed: bytes,
            })
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
    fn extensions(&self) -> &[&str] {
        &["bci1"]
    }
}
#[derive(Asset, TypePath)]
struct SurfaceCollisionAsset(String);
#[derive(Default, TypePath)]
struct SurfaceCollisionLoader;
impl AssetLoader for SurfaceCollisionLoader {
    type Asset = SurfaceCollisionAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "surface asset too large",
            ));
        }
        String::from_utf8(bytes)
            .map(SurfaceCollisionAsset)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
    fn extensions(&self) -> &[&str] {
        &["bscsv"]
    }
}
#[derive(Resource, Default)]
pub(crate) struct CanonicalLayer {
    pub(crate) request: Option<String>,
    pub(crate) pick: Option<Vec2>,
    last_view: Option<Mat4>,
    editing: bool,
    selection: Option<usize>,
    draft: Option<std::sync::Arc<l2_bevy::bsp::collision::CollisionMesh>>,
    surface: Option<Handle<SurfaceCollisionAsset>>,
    group: usize,
    picker: Option<l2_bevy::bsp_render::scene::Picker>,
    handle: Option<Handle<CanonicalAsset>>,
    reported: bool,
    world: Option<l2_bevy::bsp::collision_world::CollisionWorld>,
    probe: Option<(Vec3, Vec3, bool)>,
    walker: Option<l2_bevy::bsp::collision_world::Walker>,
}
impl CanonicalLayer {
    pub(crate) fn play_space(
        &self,
    ) -> Option<(
        &l2_bevy::bsp::collision_world::CollisionWorld,
        &l2_bevy::bsp::collision::CollisionMesh,
    )> {
        Some((self.world.as_ref()?, self.draft.as_deref()?))
    }
}

fn canonical_update(
    keys: Res<ButtonInput<KeyCode>>,
    server: Res<AssetServer>,
    assets: Res<Assets<CanonicalAsset>>,
    mut state: ResMut<CanonicalLayer>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut gizmos: Gizmos,
    time: Res<Time>,
    terrain: Option<Res<super::TerrainState>>,
    surfaces: Res<Assets<SurfaceCollisionAsset>>,
    visual: Res<VisualLayer>,
) {
    // Keep the two layers in sync even when a BSV1 request failed.
    if !visual.active && visual.pending.is_none() {
        if state.handle.is_some() {
            *state = CanonicalLayer::default();
            super::editor::publish("bsp-canonical", "Disabled");
            super::editor::publish("bsp-ray", "");
        }
        return;
    }
    if state.handle.is_none() {
        state.handle = Some(server.load("world/bsp/visual-preview/diagnostic-collision.bci1"));
        super::editor::publish("bsp-canonical", "Loading diagnostic collision");
    }
    if keys.just_pressed(KeyCode::KeyK) {
        info!("Diagnostic walker requested");
        if state.world.is_none() {
            warn!("Diagnostic walker requires loaded canonical collision");
        }
    }
    let Some(h) = state.handle.clone() else {
        return;
    };
    let Some(asset) = assets.get(&h) else {
        if let Some(LoadState::Failed(e)) = server.get_load_state(h.id()) {
            if !state.reported {
                warn!("Canonical diagnostic collision: {e}");
                super::editor::publish("bsp-canonical", &format!("Load error: {e}"));
                state.reported = true;
            }
        }
        return;
    };
    if !state.reported {
        match l2_bevy::bsp::collision_world::CollisionWorld::diagnostic_region(
            Cell(0, 0),
            asset.collision.clone(),
        ) {
            Ok(w) => {
                state.world = Some(w);
                info!(
                    "Canonical diagnostic collision loaded: {} triangles",
                    asset.collision.len()
                );
                super::editor::publish(
                    "bsp-canonical",
                    &format!(
                        "Diagnostic f64: {} triangles; no player collision",
                        asset.collision.len()
                    ),
                );
            }
            Err(e) => warn!("Canonical world: {e}"),
        }
        state.reported = true;
    }
    let collision = state
        .draft
        .clone()
        .unwrap_or_else(|| asset.collision.clone());
    // Explicit diagnostic opt-in: cycle exact flag groups, never infer production policy.
    if keys.just_pressed(KeyCode::KeyU) {
        if state.picker.is_none() && state.surface.is_none() {
            state.surface = Some(server.load("world/bsp/visual-preview/surface-triangles.bscsv"));
            info!("Loading diagnostic surface groups; press U again when loaded");
            super::editor::publish(
                "bsp-ray",
                "Loading surface groups; press U again when loaded",
            );
        } else if let Some(csv) = state.picker.as_ref().map(|p| &p.surfaces).or_else(|| {
            state
                .surface
                .as_ref()
                .and_then(|h| surfaces.get(h))
                .map(|a| &a.0)
        }) {
            let groups = match l2_bevy::bsp::collision::surface_flag_groups(csv, 250_000) {
                Ok(groups) => groups,
                Err(e) => {
                    warn!("Invalid surface groups: {e}");
                    return;
                }
            };
            let next = (state.group + 1) % (groups.len() + 1);
            let mut layers = vec![(Cell(0, 0), collision.clone())];
            let result = (|| {
                if next != 0 {
                    let mesh = l2_bevy::bsp::collision::CollisionMesh::from_surface_csv(
                        csv,
                        |f| f == groups[next - 1],
                        250_000,
                    )?;
                    if mesh.is_empty() {
                        return Err("surface group empty");
                    }
                    layers.push((Cell(1, 0), std::sync::Arc::new(mesh)));
                }
                l2_bevy::bsp::collision_world::CollisionWorld::diagnostic_regions(layers)
            })();
            match result {
                Ok(world) => {
                    state.world = Some(world);
                    state.group = next;
                    state.walker = None;
                    let label = if next == 0 {
                        "Surface collision off".to_string()
                    } else {
                        format!("Diagnostic surface flags {:08x}", groups[next - 1])
                    };
                    info!("{label}");
                    super::editor::publish("bsp-ray", &label);
                }
                Err(e) => warn!("Surface group unchanged: {e}"),
            }
        } else if let Some(LoadState::Failed(e)) = state
            .surface
            .as_ref()
            .and_then(|h| server.get_load_state(h.id()))
        {
            warn!("Diagnostic surface asset failed: {e}");
            super::editor::publish("bsp-ray", &format!("Surface asset error: {e}"));
            state.surface = None;
        } else {
            warn!("Diagnostic surface asset not ready");
        }
    }
    let pick = state.pick.take().filter(|_| state.editing);
    let Ok((lens, camera)) = cameras.single() else {
        if keys.just_pressed(KeyCode::KeyK) {
            warn!("Diagnostic walker requires exactly one Camera3d");
        }
        return;
    };
    let o = camera.translation();
    let d = *camera.forward();
    // Other world tools also need the camera when BSP editing is off.
    {
        let matrix = lens.clip_from_view() * camera.to_matrix().inverse();
        if matrix.is_finite() && state.last_view != Some(matrix) {
            state.last_view = Some(matrix);
            super::editor::publish("bsp-view", &format!("{:?}", matrix.to_cols_array()));
        }
    }
    if let Some(uv) = pick {
        state.probe = None;
        state.selection = lens.logical_viewport_rect().and_then(|rect| {
            let ray = lens
                .viewport_to_world(camera, rect.min + rect.size() * uv)
                .ok()?;
            state
                .picker
                .as_ref()
                .map_or(&*collision, |p| &p.mesh)
                .raycast(
                    ray.origin.as_dvec3().to_array(),
                    ray.direction.as_dvec3().to_array(),
                    2000.,
                    100_000,
                )
                .ok()
                .flatten()
                .map(|hit| {
                    state
                        .picker
                        .as_ref()
                        .map_or(hit.triangle, |p| p.ids[hit.triangle])
                })
        });
        super::editor::publish(
            "bsp-selection",
            &state.selection.map(|i| i.to_string()).unwrap_or_default(),
        );
    }
    if keys.just_pressed(KeyCode::KeyP) {
        if let Some(world) = &state.world {
            match world.ground(o.to_array().map(f64::from), 2000., 100_000) {
                Ok(l2_bevy::bsp::collision_world::Query::Known(Some((_, h)))) => {
                    info!("Canonical ground: {:?}", h.position)
                }
                Ok(l2_bevy::bsp::collision_world::Query::Known(None)) => {
                    info!("Canonical ground: miss in diagnostic region")
                }
                Ok(l2_bevy::bsp::collision_world::Query::Unknown(_)) => {
                    info!("Canonical ground: unknown")
                }
                Err(e) => warn!("Canonical ground: {e}"),
            }
        }
    }
    if keys.just_pressed(KeyCode::KeyP) {
        state.selection = None;
        match state
            .picker
            .as_ref()
            .map_or(&*collision, |p| &p.mesh)
            .raycast(
                o.to_array().map(f64::from),
                d.to_array().map(f64::from),
                2000.,
                100_000,
            ) {
            Ok(Some(hit)) => {
                let selected = state
                    .picker
                    .as_ref()
                    .map_or(hit.triangle, |p| p.ids[hit.triangle]);
                state.selection = Some(selected);
                let p = Vec3::from_array(hit.position.map(|x| x as f32));
                state.probe = Some((o, p, true));
                info!(
                    "Canonical ray hit: triangle {}, distance {:.6}, position {:?}",
                    selected, hit.distance, hit.position
                );
                super::editor::publish(
                    "bsp-ray",
                    &format!(
                        "Hit #{} at {:.3} m; {:?}; frozen probe",
                        selected, hit.distance, hit.position
                    ),
                );
            }
            Ok(None) => {
                state.probe = Some((o, o + d * 100., false));
                info!("Canonical ray: miss");
                super::editor::publish("bsp-ray", "Miss (diagnostic region only); frozen probe");
            }
            Err(e) => {
                state.probe = None;
                warn!("Canonical ray: {e}");
                super::editor::publish("bsp-ray", &format!("Query error: {e}"));
            }
        }
        if state.editing {
            super::editor::publish(
                "bsp-selection",
                &state.selection.map(|i| i.to_string()).unwrap_or_default(),
            );
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if state.editing
        && let Some(tri) = state.selection.and_then(|i| collision.triangle(i))
    {
        let points = tri.vertices.map(|p| Vec3::from_array(p.map(|x| x as f32)));
        let colors = [
            Color::srgb(1., 0.15, 0.15),
            Color::srgb(0.2, 1., 0.3),
            Color::srgb(0.2, 0.55, 1.),
        ];
        for (i, p) in points.into_iter().enumerate() {
            gizmos.line(p, points[(i + 1) % 3], Color::srgb(1., 0.85, 0.1));
            gizmos.cross(p, 0.055, colors[i]);
        }
    }
    // Independent test avatar: camera remains free, no production movement.
    use l2_bevy::bsp::collision_world::{CapsuleQuery, Walker};
    if keys.just_pressed(KeyCode::KeyK) {
        if state.walker.is_some() {
            state.walker = None;
            info!("Diagnostic walker disabled");
        } else if let Some(world) = &state.world {
            let origin = o.to_array().map(f64::from);
            let height = |x, z| {
                terrain.as_ref().and_then(|terrain| {
                    terrain
                        .fields
                        .iter()
                        .find_map(|h| {
                            super::reference::height_at_with(
                                h,
                                super::REFERENCE_ORIGIN,
                                x,
                                z,
                                terrain.options,
                            )
                        })
                        .or_else(|| {
                            terrain
                                .seam_data
                                .as_ref()
                                .and_then(|m| super::seam::height_at(m, x, z))
                        })
                })
            };
            let bsp = match asset.collision.ground(origin, 2000., 100_000) {
                Ok(Some((hit, n))) if n[1] >= 0.707 => Some(hit.position[1]),
                Ok(_) => None,
                Err(e) => {
                    warn!("Walker spawn query: {e}");
                    return;
                }
            };
            let ground = height(origin[0], origin[2])
                .filter(|h| h.is_finite() && *h <= origin[1] && origin[1] - *h <= 2000.);
            let floor = match (bsp, ground) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            if let Some(y) = floor {
                let center = [
                    origin[0],
                    y + Walker::HALF + Walker::RADIUS + 0.01,
                    origin[2],
                ];
                if matches!(world.capsule(center,Walker::HALF,Walker::RADIUS,100_000),Ok(CapsuleQuery::Known(c)) if c.is_empty())
                {
                    state.walker = Some(Walker {
                        center,
                        vertical_speed: 0.,
                        grounded: false,
                    });
                    info!("Diagnostic walker spawned: {center:?}");
                } else {
                    warn!("Diagnostic walker spawn obstructed");
                }
            } else {
                warn!("Diagnostic walker requires BSP or terrain below camera");
            }
        }
    }
    if let Some(mut walker) = state.walker {
        let x = (keys.pressed(KeyCode::ArrowRight) as i32 - keys.pressed(KeyCode::ArrowLeft) as i32)
            as f64;
        let z = (keys.pressed(KeyCode::ArrowDown) as i32 - keys.pressed(KeyCode::ArrowUp) as i32)
            as f64;
        let len = x.hypot(z).max(1.);
        if let Some(world) = &state.world {
            let dt = f64::from(time.delta_secs()).min(0.05);
            if dt > 0. {
                let previous = walker;
                if let Err(e) = walker.step(world, [x * 3. / len, z * 3. / len], dt) {
                    warn!("Diagnostic walker stopped: {e}");
                    state.walker = None;
                    return;
                }
                // Heightfield support only; not a continuous terrain capsule sweep.
                let height = |x, z| {
                    terrain.as_ref().and_then(|terrain| {
                        terrain
                            .fields
                            .iter()
                            .find_map(|h| {
                                super::reference::height_at_with(
                                    h,
                                    super::REFERENCE_ORIGIN,
                                    x,
                                    z,
                                    terrain.options,
                                )
                            })
                            .or_else(|| {
                                terrain
                                    .seam_data
                                    .as_ref()
                                    .and_then(|m| super::seam::height_at(m, x, z))
                            })
                    })
                };
                let foot = Walker::HALF + Walker::RADIUS;
                if let Some(h) = height(walker.center[0], walker.center[2]) {
                    if walker.center[1] - foot < h {
                        let old_floor = height(previous.center[0], previous.center[2]);
                        let run = (walker.center[0] - previous.center[0])
                            .hypot(walker.center[2] - previous.center[2]);
                        let rise = h - (previous.center[1] - foot);
                        let slope_ok = old_floor.is_some_and(|old| h - old <= run + 0.02);
                        if slope_ok && rise <= run + 0.02 && walker.vertical_speed <= 0. {
                            let mut supported = walker.center;
                            supported[1] = h + foot + Walker::SKIN;
                            if matches!(world.capsule(supported,Walker::HALF,Walker::RADIUS,100_000),Ok(CapsuleQuery::Known(c)) if c.is_empty())
                            {
                                walker.center = supported;
                                walker.vertical_speed = 0.;
                                walker.grounded = true;
                            } else {
                                walker = previous;
                            }
                        } else {
                            walker = previous;
                        }
                    }
                } else if height(previous.center[0], previous.center[2]).is_some() {
                    walker = previous;
                }
            }
        }
        let p = Vec3::from_array(walker.center.map(|v| v as f32));
        let color = if walker.grounded {
            Color::srgb(0.2, 1., 0.3)
        } else {
            Color::srgb(1., 0.7, 0.2)
        };
        for i in 0..24 {
            let a = i as f32 * std::f32::consts::TAU / 24.;
            let b = (i + 1) as f32 * std::f32::consts::TAU / 24.;
            let r = Walker::RADIUS as f32;
            let h = Walker::HALF as f32;
            let u = Vec3::new(a.cos() * r, 0., a.sin() * r);
            let v = Vec3::new(b.cos() * r, 0., b.sin() * r);
            for y in [-h, 0., h] {
                gizmos.line(p + u + Vec3::Y * y, p + v + Vec3::Y * y, color);
            }
            if i % 6 == 0 {
                gizmos.line(p + u - Vec3::Y * h, p + u + Vec3::Y * h, color);
            }
        }
        gizmos.line(p - Vec3::Y * 0.85, p + Vec3::Y * 0.85, color);
        state.walker = Some(walker);
    }
    if let Some((origin, end, hit)) = state.probe {
        let color = if hit {
            Color::srgb(0.2, 1., 0.3)
        } else {
            Color::srgb(1., 0.2, 0.2)
        };
        gizmos.line(origin, end, color);
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            gizmos.line(origin - axis * 0.4, origin + axis * 0.4, color);
            gizmos.line(
                end - axis * 0.5,
                end + axis * 0.5,
                Color::srgb(1., 0.4, 0.1),
            );
        }
    }
}

fn replace_draft(
    layer: &mut CanonicalLayer,
    asset: &CanonicalAsset,
    request: Option<&str>,
) -> Result<Option<Mesh>, &'static str> {
    use l2_bevy::bsp::{collision::CollisionMesh, collision_world::CollisionWorld, corrections};
    let (mesh, collision) = if let Some(request) = request {
        let bytes = corrections::apply(&asset.indexed, request)?;
        let collision = std::sync::Arc::new(CollisionMesh::from_canonical_bytes(&bytes, 250_000)?);
        (Some(split_mesh(&bytes)?), collision)
    } else {
        (None, asset.collision.clone())
    };
    let world = CollisionWorld::diagnostic_region(Cell(0, 0), collision.clone())?;
    layer.world = Some(world);
    layer.picker = None;
    layer.draft = request.map(|_| collision);
    layer.walker = None;
    layer.probe = None;
    layer.group = 0;
    super::editor::publish("bsp-ray", "Surface collision off");
    Ok(mesh)
}

fn split_update(
    keys: Res<ButtonInput<KeyCode>>,
    visual: Res<VisualLayer>,
    mut canonical: ResMut<CanonicalLayer>,
    assets: Res<Assets<CanonicalAsset>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SplitMaterial>>,
    mut parts: Query<(&VisualOnlyBspPart, &mut Visibility)>,
    mut preview: Local<Option<Entity>>,
    server: Option<Res<AssetServer>>,
    mut images: Option<ResMut<Assets<Image>>>,
) {
    let status = |message: &str| {
        info!("BSP split: {message}");
        super::editor::publish("bsp-split", message);
    };
    let request = canonical.request.take();
    if keys.just_pressed(VISUAL_TOGGLE) {
        if let Some(entity) = preview.take() {
            commands.entity(entity).despawn();
        }
        super::editor::publish("bsp-edit-base", "");
        status("Off");
        return;
    }
    let asset = canonical
        .handle
        .as_ref()
        .and_then(|h| assets.get(h))
        .filter(|_| visual.active);
    if let Some(request) = request {
        if let (Some(entity), Some(asset)) = (*preview, asset) {
            if request == "scene" {
                let bytes = super::editor::packet();
                let mut textures = std::collections::BTreeMap::new();
                let decoded = if bytes.starts_with(b"L2BSP001") {
                    super::bsp_game::decode(&bytes).and_then(|region| {
                        let images = images.as_mut().ok_or("No BSP image storage")?;
                        for (id, image) in region.images {
                            textures.insert(id, images.add(image));
                        }
                        info!(
                            "BSP 17_22 preview: {} textures, zone {:?}",
                            textures.len(),
                            region.zones.location([0.; 3])
                        );
                        Ok(region.scene)
                    })
                } else {
                    l2_bevy::bsp_render::scene::decode(&asset.indexed, &bytes)
                }
                .and_then(|scene| {
                    let world = l2_bevy::bsp::collision_world::CollisionWorld::diagnostic_region(
                        Cell(0, 0),
                        scene.solids.clone(),
                    )?;
                    Ok((scene, world))
                });
                let (scene, world) = match decoded {
                    Ok(data) => data,
                    Err(e) => {
                        super::editor::publish("bsp-edit-result", e);
                        return;
                    }
                };
                if let Some(triangles) = crate::lamp_depth::blockers(&bytes) {
                    commands.insert_resource(crate::environment::masks::Walls(triangles));
                }
                canonical.world = Some(world);
                canonical.picker = scene.picker;
                canonical.draft = Some(scene.solids);
                canonical.group = 0;
                canonical.walker = None;
                canonical.probe = None;
                canonical.selection = None;
                commands.entity(entity).despawn();
                *preview = Some(
                    commands
                        .spawn((Transform::default(), Visibility::Inherited))
                        .with_children(|parent| {
                            for (mesh, color, id) in scene.batches {
                                let image = |i:i32| {
                                    if let Some(handle) = textures.get(&i) {
                                        return Some(handle.clone());
                                    }
                                    server
                                        .as_ref()
                                        .map(|s| s.load_builder().with_settings(|settings:&mut bevy::image::ImageLoaderSettings|{
                                            settings.sampler=super::bsp_game::surface_sampler();
                                            settings.asset_usage=bevy::asset::RenderAssetUsages::RENDER_WORLD;
                                            settings.is_srgb=true;
                                        }).load(format!("bsp-local/{i}.ktx2")))
                                };
                                let effect=id.and_then(|i|scene.effects.get(&i));
                                let normal=id.filter(|_|effect.is_some_and(|e|e.profile[5].w>0.)).and_then(|i|image(i+0x10000000));
                                parent.spawn((
                                    Mesh3d(meshes.add(mesh)),
                                    MeshMaterial3d(materials.add(SplitMaterial::surface(color,id.and_then(image),effect,normal))),
                                ));
                            }
                        })
                        .id(),
                );
                for (_, mut v) in &mut parts {
                    *v = Visibility::Hidden;
                }
                super::editor::publish("bsp-ray", "Surface collision off");
                super::editor::publish("bsp-edit-result", "ok");
                return;
            }
            match replace_draft(&mut canonical, asset, Some(&request)) {
                Ok(Some(mesh)) => {
                    commands.entity(entity).insert(Mesh3d(meshes.add(mesh)));
                    super::editor::publish("bsp-edit-result", "ok");
                }
                Err(error) => super::editor::publish("bsp-edit-result", error),
                Ok(None) => unreachable!(),
            }
        } else {
            super::editor::publish("bsp-edit-result", "Enable BSP editing first");
        }
        return;
    }
    if !keys.just_pressed(KeyCode::KeyI) {
        return;
    }
    let Some(asset) = asset else {
        status("Load visual BSP and diagnostic collision first");
        return;
    };
    if let Some(entity) = *preview {
        if canonical.draft.is_some()
            && let Err(e) = replace_draft(&mut canonical, asset, None)
        {
            status(e);
            return;
        }
        canonical.editing = false;
        canonical.selection = None;
        *preview = None;
        commands.entity(entity).despawn();
        super::editor::publish("bsp-edit-base", "");
        status("Off");
    } else {
        let mesh = match split_mesh(&asset.indexed) {
            Ok(mesh) => mesh,
            Err(error) => {
                status(error);
                return;
            }
        };
        status(&format!(
            "BCI1 high + low: {} vertices, {} triangles (before projection)",
            mesh.count_vertices(),
            asset.collision.len()
        ));
        canonical.editing = true;
        canonical.last_view = None;
        canonical.selection = None;
        super::editor::publish(
            "bsp-edit-base",
            &l2_bevy::bsp::corrections::key(&asset.indexed),
        );
        *preview = Some(
            commands
                .spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(materials.add(SplitMaterial {
                        texture: None,
                        color: LinearRgba::rgb(0.35, 0.85, 0.5),
                        ..default()
                    })),
                ))
                .id(),
        );
    }
    for (part, mut visibility) in &mut parts {
        if !part.surface || preview.is_none() {
            *visibility = if preview.is_some() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
}

#[cfg(test)]
#[test]
fn split_toggle_replaces_only_solids_and_resets_with_f2() {
    let mut indexed = b"BSPIDX01".to_vec();
    indexed.extend(4u32.to_le_bytes());
    indexed.extend(4u32.to_le_bytes());
    for p in [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
        indexed.extend(p.into_iter().flat_map(f64::to_le_bytes));
    }
    indexed.extend(
        [0u32, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    let collision = l2_bevy::bsp::collision::CollisionMesh::from_canonical_bytes(&indexed, 4)
        .unwrap()
        .into();
    let revision = l2_bevy::bsp::corrections::key(&indexed);
    let mut assets = Assets::default();
    let handle = assets.add(CanonicalAsset { collision, indexed });
    let mut app = App::new();
    app.insert_resource(assets)
        .insert_resource(CanonicalLayer {
            handle: Some(handle),
            ..default()
        })
        .insert_resource(VisualLayer {
            active: true,
            ..default()
        })
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<SplitMaterial>>()
        .add_systems(Update, split_update);
    let [solid, surface] = [false, true].map(|surface| {
        app.world_mut()
            .spawn((
                VisualOnlyBspPart {
                    surface,
                    material_ref: 0,
                },
                Visibility::Inherited,
            ))
            .id()
    });
    let mut press = |key, count, visible, edit: Option<&str>, expected: Option<f64>| {
        let mut keys = ButtonInput::default();
        keys.press(key);
        app.world_mut().resource_mut::<CanonicalLayer>().request =
            edit.map(|row| format!("{revision};{row}"));
        app.insert_resource(keys).update();
        let world = app.world_mut();
        let layer = world.resource::<CanonicalLayer>();
        assert_eq!(
            layer
                .draft
                .as_ref()
                .map(|m| m.triangle(0).unwrap().vertices[0][2]),
            expected
        );
        if expected.is_some() {
            assert!(layer.world.is_some());
        }
        assert_eq!(world.get::<Visibility>(solid), Some(&visible));
        assert_eq!(
            world.get::<Visibility>(surface),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            world
                .query::<&MeshMaterial3d<SplitMaterial>>()
                .iter(world)
                .count(),
            count
        );
    };
    press(KeyCode::KeyI, 1, Visibility::Hidden, None, None);
    press(
        KeyCode::KeyP,
        1,
        Visibility::Hidden,
        Some("0,3,0,0,100"),
        Some(0.1),
    );
    // A rejected edit must keep the previous collision and visible mesh.
    press(
        KeyCode::KeyP,
        1,
        Visibility::Hidden,
        Some("0,3,0,0,1000"),
        Some(0.1),
    );
    press(KeyCode::KeyI, 0, Visibility::Inherited, None, None);
    press(KeyCode::KeyI, 1, Visibility::Hidden, None, None);
    // visual_update despawns both original parts on F2 in the running client.
    press(VISUAL_TOGGLE, 0, Visibility::Hidden, None, None);
}

fn stream_walker(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<Streaming>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    time: Res<Time>,
    mut gizmos: Gizmos,
    terrain: Option<Res<super::TerrainState>>,
) {
    use l2_bevy::bsp::collision_world::{CapsuleQuery, Query as GroundQuery, Walker};
    let height = |x, z| {
        terrain.as_ref().and_then(|terrain| {
            terrain
                .fields
                .iter()
                .find_map(|h| {
                    super::reference::height_at_with(
                        h,
                        super::REFERENCE_ORIGIN,
                        x,
                        z,
                        terrain.options,
                    )
                })
                .or_else(|| {
                    terrain
                        .seam_data
                        .as_ref()
                        .and_then(|m| super::seam::height_at(m, x, z))
                })
        })
    };
    if keys.just_pressed(KeyCode::KeyJ) {
        if state.walker.take().is_some() {
            return;
        }
        let Ok(camera) = cameras.single() else {
            return;
        };
        let Some(world) = state.collision.as_ref() else {
            return;
        };
        let origin = camera.translation().to_array().map(f64::from);
        let bsp = match world.ground(origin, 2000., 100_000) {
            Ok(GroundQuery::Known(hit)) => hit.map(|(_, h)| h.position[1]),
            _ => {
                warn!("Streaming walker requires known collision residency");
                return;
            }
        };
        let ground = height(origin[0], origin[2])
            .filter(|h| h.is_finite() && *h <= origin[1] && origin[1] - *h <= 2000.);
        let floor = match (bsp, ground) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        match floor {
            Some(y) => {
                let center = [
                    origin[0],
                    y + Walker::HALF + Walker::RADIUS + 0.01,
                    origin[2],
                ];
                if matches!(world.capsule(center,Walker::HALF,Walker::RADIUS,100_000),Ok(CapsuleQuery::Known(c)) if c.is_empty())
                {
                    state.walker = Some(Walker {
                        center,
                        vertical_speed: 0.,
                        grounded: false,
                    });
                    info!("Streaming walker spawned: {center:?}");
                }
            }
            _ => warn!("Streaming walker requires resident ground"),
        }
    }
    let Some(mut walker) = state.walker else {
        return;
    };
    let Some(world) = state.collision.as_ref() else {
        return;
    };
    let x =
        (keys.pressed(KeyCode::ArrowRight) as i32 - keys.pressed(KeyCode::ArrowLeft) as i32) as f64;
    let z =
        (keys.pressed(KeyCode::ArrowDown) as i32 - keys.pressed(KeyCode::ArrowUp) as i32) as f64;
    let len = x.hypot(z).max(1.);
    let dt = f64::from(time.delta_secs()).min(0.05);
    if dt > 0. {
        let previous = walker;
        if let Err(e) = walker.step(world, [x * 3. / len, z * 3. / len], dt) {
            super::editor::publish("bsp-ray", &format!("Streaming walker paused: {e}"));
        } else {
            let foot = Walker::HALF + Walker::RADIUS;
            let old = height(previous.center[0], previous.center[2]);
            if let Some(h) = height(walker.center[0], walker.center[2]) {
                if walker.center[1] - foot < h {
                    let run = (walker.center[0] - previous.center[0])
                        .hypot(walker.center[2] - previous.center[2]);
                    let mut supported = walker.center;
                    supported[1] = h + foot + Walker::SKIN;
                    if old.is_some_and(|o| h - o <= run + 0.02)
                        && h - (previous.center[1] - foot) <= run + 0.02
                        && walker.vertical_speed <= 0.
                        && matches!(world.capsule(supported,Walker::HALF,Walker::RADIUS,100_000),Ok(CapsuleQuery::Known(c)) if c.is_empty())
                    {
                        walker.center = supported;
                        walker.vertical_speed = 0.;
                        walker.grounded = true;
                    } else {
                        walker = previous;
                    }
                }
            } else if old.is_some() {
                walker = previous;
            }
        }
    }
    let p = Vec3::from_array(walker.center.map(|v| v as f32));
    let color = Color::srgb(0.3, 0.8, 1.);
    for i in 0..24 {
        let a = i as f32 * std::f32::consts::TAU / 24.;
        let b = (i + 1) as f32 * std::f32::consts::TAU / 24.;
        let r = Walker::RADIUS as f32;
        for y in [-Walker::HALF as f32, 0., Walker::HALF as f32] {
            gizmos.line(
                p + Vec3::new(a.cos() * r, y, a.sin() * r),
                p + Vec3::new(b.cos() * r, y, b.sin() * r),
                color,
            );
        }
    }
    gizmos.line(p - Vec3::Y * 0.85, p + Vec3::Y * 0.85, color);
    state.walker = Some(walker);
}

// F2 belongs to the browser workspace. The native viewer keeps its shortcut.
pub(crate) const VISUAL_TOGGLE: KeyCode = if cfg!(target_arch = "wasm32") {
    KeyCode::F13
} else {
    KeyCode::F2
};
