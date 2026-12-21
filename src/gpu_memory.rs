//! Free WebGPU allocations when Bevy retires them. Dropping wgpu's web
//! wrappers only releases JS references and can leave many frames awaiting GC.
use bevy::{
    asset::RenderAssetUsages,
    pbr::ViewClusterBindings,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_asset::{ExtractedAssets, RenderAssets},
        render_resource::{BindingResource, TextureUsages},
        texture::GpuImage,
    },
};
use std::collections::HashSet;

pub(super) fn register(app: &mut App) {
    let render = app.sub_app_mut(RenderApp);
    render.world_mut().add_observer(release_clusters);
    render.add_systems(
        Render,
        release_unused
            .after(RenderSystems::ExtractCommands)
            .before(RenderSystems::PrepareAssets),
    );
}

// Bevy 0.19 builds a fresh pair of buffers for each view in prepare_clusters.
// Discard sees the old bindings before replacement, after the previous submit.
fn release_clusters(event: On<Discard, ViewClusterBindings>, views: Query<&ViewClusterBindings>) {
    let Ok(old) = views.get(event.entity) else {
        return;
    };
    for binding in [
        old.clusterable_object_index_lists_binding(),
        old.offsets_and_counts_binding(),
    ] {
        if let Some(BindingResource::Buffer(buffer)) = binding {
            buffer.buffer.destroy();
        }
    }
}

// Keep only generational IDs, never strong handles. Bevy fills removed on
// AssetEvent::Unused (last handle dropped), then drains it in prepare_assets.
fn track(
    ids: &mut HashSet<AssetId<Image>>,
    changes: &ExtractedAssets<GpuImage>,
    mut release: impl FnMut(AssetId<Image>),
) {
    for &id in &changes.removed {
        if ids.remove(&id) {
            release(id);
        }
    }
    for (id, image) in &changes.extracted {
        let usage = image.texture_descriptor.usage;
        if image.asset_usage == RenderAssetUsages::RENDER_WORLD
            && image.data.is_some()
            && usage.contains(TextureUsages::TEXTURE_BINDING)
            && !usage.intersects(TextureUsages::RENDER_ATTACHMENT | TextureUsages::STORAGE_BINDING)
        {
            ids.insert(*id);
        } else {
            ids.remove(id);
        }
    }
}

fn release_unused(
    mut ids: Local<HashSet<AssetId<Image>>>,
    changes: Res<ExtractedAssets<GpuImage>>,
    images: Res<RenderAssets<GpuImage>>,
) {
    track(&mut ids, &changes, |id| {
        if let Some(image) = images.get(id) {
            image.texture.destroy();
        }
    });
}

#[test]
fn registers_without_a_gpu_and_handles_empty_bindings() {
    use bevy::render::render_resource::BufferBindingType;
    let mut app = App::new();
    app.insert_sub_app(RenderApp, SubApp::new());
    register(&mut app);
    let world = app.sub_app_mut(RenderApp).world_mut();
    let mut view = world.spawn(ViewClusterBindings::new(BufferBindingType::Uniform));
    view.insert(ViewClusterBindings::new(BufferBindingType::Storage {
        read_only: false,
    }));
    view.despawn();
}

#[test]
fn releases_only_unused_uploads_once_across_reloads() {
    let mut ids = HashSet::new();
    let mut assets = Assets::<Image>::default();
    let mut released = Vec::new();
    for _ in 0..10 {
        let mut image = Image::default();
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        let id = assets.add(image.clone()).id();
        let mut target = image.clone();
        target.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
        let target_id = assets.add(target.clone()).id();
        let mut changes = ExtractedAssets::default();
        changes.extracted = vec![(id, image), (target_id, target)];
        track(&mut ids, &changes, |_| panic!());
        assert_eq!(ids.len(), 1);
        changes.extracted.clear();
        track(&mut ids, &changes, |_| panic!());
        changes.removed.extend([id, target_id]);
        for _ in 0..2 {
            track(&mut ids, &changes, |id| released.push(id));
        }
        assert!(ids.is_empty());
        assert_eq!(released.last(), Some(&id));
    }
    assert_eq!(released.len(), 10);
}
