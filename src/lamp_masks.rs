//! Store one immutable visibility texture per revision. No per-frame shadow passes.
use super::Lamps;
use crate::lamp_depth::{self, HEIGHT, LIMIT, STRIDE, WIDTH};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use l2_bevy::bsp_render::precision::{MeshFx, SplitMaterial};

#[derive(Resource, Default)]
pub(crate) struct Walls(pub Vec<lamp_depth::Triangle>);

#[derive(Default, Resource)]
pub(super) struct Atlas {
    handle: Option<Handle<Image>>,
    enabled: bool,
    initialized: bool,
    #[cfg(not(feature = "game-client"))]
    positions: Vec<lamp_depth::Point>,
    #[cfg(not(feature = "game-client"))]
    cache: Vec<u8>,
}

impl Atlas {
    pub(super) fn update(
        &mut self,
        map: &Lamps,
        walls: Option<&Walls>,
        dirty: bool,
        changed: bool,
        enabled: bool,
        images: &mut Assets<Image>,
    ) {
        let rebuild = dirty || changed || !self.initialized;
        self.initialized = true;
        self.enabled = enabled;
        if !rebuild {
            return;
        }
        let n = map.0.len();
        if n == 0 || n > LIMIT {
            self.handle = None;
            #[cfg(not(feature = "game-client"))]
            self.positions.clear();
            return;
        }
        #[cfg(not(feature = "game-client"))]
        let positions: Vec<_> = map.0.iter().map(|l| l.position.to_array()).collect();
        #[cfg(not(feature = "game-client"))]
        if !dirty && self.positions == positions && self.handle.is_some() {
            return;
        }
        // Layer zero is reserved. The fallback binding when disabled has
        // just one layer, so no positive layer index can sample it.
        let mut pixels = vec![0; STRIDE * (n + 1)];
        #[cfg(feature = "game-client")]
        {
            let _ = walls;
            if map.1.len() != n * STRIDE {
                self.handle = None;
                return;
            }
            pixels[STRIDE..].copy_from_slice(&map.1);
        }
        #[cfg(not(feature = "game-client"))]
        {
            if let Some(walls) = walls {
                let mut updated = 0;
                for (i, p) in positions.iter().enumerate() {
                    let dst = &mut pixels[(i + 1) * STRIDE..(i + 2) * STRIDE];
                    if !dirty && let Some(old) = self.positions.iter().position(|q| q == p) {
                        dst.copy_from_slice(&self.cache[old * STRIDE..(old + 1) * STRIDE]);
                    } else {
                        lamp_depth::bake(dst, &walls.0, *p, 24.);
                        updated += 1;
                    }
                }
                self.positions.clone_from(&positions);
                self.cache = pixels[STRIDE..].to_vec();
                crate::editor::publish("lamp-bake", &format!("{updated},{n},{}", walls.0.len()));
            } else if map.1.len() == n * STRIDE {
                pixels[STRIDE..].copy_from_slice(&map.1);
            } else {
                self.handle = None;
                return;
            }
        }
        self.handle = Some(images.add(Image::new(
            Extent3d {
                width: WIDTH as u32,
                height: HEIGHT as u32,
                depth_or_array_layers: n as u32 + 1,
            },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rg8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        )));
    }
}

trait Receiver: Material {
    fn atlas(&mut self) -> &mut Option<Handle<Image>>;
}
macro_rules! receiver {
    ($kind:ty) => {
        impl Receiver for $kind {
            fn atlas(&mut self) -> &mut Option<Handle<Image>> {
                &mut self.lamp_depth
            }
        }
    };
}
receiver!(SplitMaterial);
receiver!(MeshFx);
receiver!(crate::terrain_material::TerrainMaterial);
receiver!(crate::gpu_terrain::HeightMaterial);

fn bind<M: Receiver>(
    atlas: Res<Atlas>,
    mut last: Local<Option<Handle<Image>>>,
    mut materials: ResMut<Assets<M>>,
    mut events: MessageReader<AssetEvent<M>>,
) {
    let handle = atlas.handle.as_ref().filter(|_| atlas.enabled);
    if last.as_ref() != handle {
        *last = handle.cloned();
        for (_, m) in materials.iter_mut() {
            *m.atlas() = handle.cloned()
        }
        events.clear();
    } else {
        for event in events.read() {
            if let AssetEvent::Added { id } = event
                && let Some(mut m) = materials.get_mut(*id)
            {
                *m.atlas() = handle.cloned();
            }
        }
    }
}
pub(super) fn register(app: &mut App) {
    app.init_resource::<Atlas>();
    app.add_systems(
        PostUpdate,
        (
            bind::<MeshFx>,
            bind::<crate::terrain_material::TerrainMaterial>,
            bind::<crate::gpu_terrain::HeightMaterial>,
        )
            .after(super::nearby),
    );
    if app.world().contains_resource::<Assets<SplitMaterial>>() {
        app.add_systems(PostUpdate, bind::<SplitMaterial>.after(super::nearby));
    }
}
