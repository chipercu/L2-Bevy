//! One prepared 17_22 package. The editor and the release consume the same bytes.
use crate::bsp_zones::{self, Tree};
use bevy::{
    asset::RenderAssetUsages,
    image::{
        CompressedImageFormats, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType,
    },
    prelude::*,
};
use l2_bevy::bsp_render::scene::{self, Scene};
use std::collections::BTreeMap;

pub struct Region {
    pub scene: Scene,
    pub zones: Tree,
    pub images: BTreeMap<i32, Image>,
}

// Keep UVs continuous for mip selection. Repeat at the sampler so bilinear
// filtering also reads the opposite edge at tile boundaries.
pub(super) fn surface_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    })
}

fn number(rest: &mut &[u8]) -> Result<u32, &'static str> {
    let (bytes, tail) = rest.split_at_checked(4).ok_or("Missing BSP word")?;
    *rest = tail;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}
fn section<'a>(rest: &mut &'a [u8]) -> Result<&'a [u8], &'static str> {
    let n = number(rest)? as usize;
    let (bytes, tail) = rest.split_at_checked(n).ok_or("Truncated BSP section")?;
    *rest = tail;
    Ok(bytes)
}

pub fn decode(mut bytes: &[u8]) -> Result<Region, &'static str> {
    bytes = bytes
        .strip_prefix(b"L2BSP001")
        .ok_or("Invalid BSP package")?;
    let topology = section(&mut bytes)?;
    let cells = section(&mut bytes)?;
    let zones = bsp_zones::decode(section(&mut bytes)?).ok_or("Invalid 17_22 zones")?;
    // Only indices and the original vertex count are stored alongside the cells.
    // Collision and rendering must use the same edited f64 positions.
    if topology.len() != 16 + 9540 * 12 || !topology.starts_with(b"BSPIDX01") {
        return Err("Invalid solid topology");
    }
    let n = number(&mut &topology[8..])? as usize;
    if n != 4818 || cells.len() < 12 + n * 24 {
        return Err("Invalid 17_22 vertex count");
    }
    let base = [&topology[..16], &cells[12..12 + n * 24], &topology[16..]].concat();
    let scene = scene::decode_game(&base, cells)?;
    let mut needed: std::collections::BTreeSet<_> =
        scene.batches.iter().filter_map(|b| b.2).collect();
    for (id, effect) in &scene.effects {
        if effect.profile[5].w > 0. && needed.contains(id) {
            needed.insert(*id + 0x10000000);
        }
    }
    let mut images = BTreeMap::new();
    if number(&mut bytes)? as usize != needed.len() || needed.len() > 256 {
        return Err("Invalid BSP material count");
    }
    let mut budget = 64 * 1024 * 1024usize;
    while !needed.is_empty() {
        let id = number(&mut bytes)? as i32;
        if !needed.remove(&id) {
            return Err("Unexpected BSP material");
        }
        let data = section(&mut bytes)?;
        // Restrict the KTX2 reader to the writer's 2D sRGB / Zstd profile.
        let mut fields = data.get(12..48).ok_or("Missing KTX2 header")?;
        let format = number(&mut fields)?;
        let unit = number(&mut fields)?;
        let w = number(&mut fields)?;
        let h = number(&mut fields)?;
        let levels = w.max(h).checked_ilog2().ok_or("Empty texture")? + 1;
        let layers = scene
            .effects
            .get(&id)
            .filter(|e| e.motion[1].z == 5.)
            .map_or(0, |e| e.motion[0].z as u32);
        if format != 43
            || unit != 1
            || !w.is_power_of_two()
            || !h.is_power_of_two()
            || w.max(h) > 2048
            || fields
                != [0u32, layers, 1, levels, 2]
                    .map(u32::to_le_bytes)
                    .as_flattened()
        {
            return Err("Invalid BSP texture profile");
        }
        for i in 0..levels {
            let offset = 80 + 24 * i as usize;
            let entry = data.get(offset..offset + 24).ok_or("Missing BSP mip")?;
            let size = ((w >> i).max(1) * (h >> i).max(1) * 4) as usize * layers.max(1) as usize;
            if entry[16..] != (size as u64).to_le_bytes() {
                return Err("Wrong BSP mip size");
            }
            budget = budget
                .checked_sub(size)
                .ok_or("BSP texture budget exceeded")?;
        }
        let image = Image::from_buffer(
            data,
            ImageType::Extension("ktx2"),
            CompressedImageFormats::NONE,
            true,
            surface_sampler(),
            RenderAssetUsages::RENDER_WORLD,
        )
        .map_err(|_| "Invalid BSP KTX2")?;
        images.insert(id, image);
    }
    if !bytes.is_empty() {
        return Err("Trailing BSP bytes");
    }
    Ok(Region {
        scene,
        zones,
        images,
    })
}

#[cfg(feature = "game-client")]
pub mod runtime {
    use super::*;
    use bevy::asset::{AssetLoader, LoadContext, LoadState, io::Reader};
    use l2_bevy::bsp::{collision_world::CollisionWorld, spatial::Cell};
    use l2_bevy::bsp_render::precision::SplitMaterial;

    const FILE: &str = "world/regions/17_22/bsp/scene.l2b";
    #[derive(Asset, TypePath)]
    struct Prepared(Option<Region>);
    #[derive(Default, TypePath)]
    struct Loader;
    impl AssetLoader for Loader {
        type Asset = Prepared;
        type Settings = ();
        type Error = std::io::Error;
        async fn load(
            &self,
            reader: &mut dyn Reader,
            _: &(),
            _: &mut LoadContext<'_>,
        ) -> Result<Prepared, Self::Error> {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).await?;
            decode(&bytes)
                .map(|region| Prepared(Some(region)))
                .map_err(std::io::Error::other)
        }
        fn extensions(&self) -> &[&str] {
            &["l2b"]
        }
    }
    #[derive(Resource)]
    struct Pending(Handle<Prepared>);
    #[derive(Resource)]
    struct Environment {
        _collision: CollisionWorld,
        zones: Tree,
        location: Option<(u8, i32)>,
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen::prelude::wasm_bindgen(
        inline_js = "export function has_bsp(){return globalThis.l2HasBsp===true;}"
    )]
    extern "C" {
        fn has_bsp() -> bool;
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn has_bsp() -> bool {
        std::path::Path::new("assets").join(FILE).is_file()
    }

    pub fn register(app: &mut App) {
        if has_bsp() {
            app.add_plugins(MaterialPlugin::<SplitMaterial>::default())
                .init_asset::<Prepared>()
                .init_asset_loader::<Loader>()
                .add_systems(
                    Startup,
                    |mut commands: Commands, server: Res<AssetServer>| {
                        commands.insert_resource(Pending(server.load(FILE)));
                    },
                )
                .add_systems(
                    Update,
                    (
                        install.run_if(resource_exists::<Pending>),
                        locate.run_if(resource_exists::<Environment>),
                    ),
                );
        }
    }
    fn locate(mut env: ResMut<Environment>, camera: Query<&Transform, With<Camera3d>>) {
        if let Ok(t) = camera.single() {
            env.location = env.zones.location(t.translation.to_array());
        }
    }
    fn install(
        mut commands: Commands,
        pending: Res<Pending>,
        server: Res<AssetServer>,
        mut assets: ResMut<Assets<Prepared>>,
        mut meshes: ResMut<Assets<Mesh>>,
        mut materials: ResMut<Assets<SplitMaterial>>,
        mut images: ResMut<Assets<Image>>,
    ) {
        let Some(Region {
            scene,
            images: textures,
            zones,
        }) = assets
            .get_mut(&pending.0)
            .and_then(|mut asset| asset.0.take())
        else {
            if let Some(LoadState::Failed(err)) = server.get_load_state(&pending.0) {
                error!("BSP 17_22: {err}");
                commands.remove_resource::<Pending>();
            }
            return;
        };
        commands.remove_resource::<Pending>();
        let Ok(world) = CollisionWorld::diagnostic_region(Cell(0, 0), scene.solids.clone()) else {
            error!("BSP 17_22 collision unavailable");
            return;
        };
        let handles: BTreeMap<_, _> = textures
            .into_iter()
            .map(|(id, image)| (id, images.add(image)))
            .collect();
        info!(
            "BSP 17_22 ready: {} batches, {} textures, {} solids",
            scene.batches.len(),
            handles.len(),
            scene.solids.len()
        );
        for (mesh, color, id) in scene.batches {
            let texture = id.map(|key| handles[&key].clone());
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(
                    materials.add(SplitMaterial::surface(
                        color,
                        texture,
                        id.and_then(|i| scene.effects.get(&i)),
                        id.and_then(|i| i.checked_add(0x10000000))
                            .and_then(|i| handles.get(&i).cloned()),
                    )),
                ),
            ));
        }
        commands.insert_resource(Environment {
            _collision: world,
            zones,
            location: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_package_lengths() {
        for input in [
            b"".as_slice(),
            b"L2BSP001",
            b"L2BSP001\xff\xff\xff\xff",
            b"L2BSP001\x01\0\0\0x",
        ] {
            assert!(decode(input).is_err());
        }
    }
    #[test]
    fn installed_region_if_available() {
        let path = std::env::var("L2_BSP_PACKAGE")
            .unwrap_or_else(|_| "assets/world/regions/17_22/bsp/scene.l2b".into());
        if !std::path::Path::new(&path).exists() {
            return;
        }
        let mut data = std::fs::read(path).unwrap();
        let region = decode(&data).unwrap();
        let mesh = &region.scene.solids;
        let mut rest = &data[8..];
        section(&mut rest).unwrap();
        if section(&mut rest).unwrap().starts_with(b"BSPED277") {
            assert_eq!(mesh.len(), 8161);
            // Both directions through the entrance, with neighboring walls
            // and the church lintel as positive collision controls.
            for (p, dir, blocked) in [
                ([-80700., 150830., -2980.], [1., 0., 0.], false),
                ([-80700., 150748., -2980.], [1., 0., 0.], true),
                ([-80700., 150830., -2800.], [1., 0., 0.], true),
                ([-84604., 150228., -3100.], [0., 0., 1.], false),
                ([-84590., 149918., -3100.], [0., 0., 1.], false),
                ([-84410., 149918., -3100.], [0., 0., 1.], true),
                ([-84060., 149764., -3101.], [1., 0., 0.], false),
            ] {
                let [x, y, z] = p;
                let center = [(x + 81920.) / 100., z / 100., (y - 147456.) / 100.];
                for sign in [-1., 1.] {
                    let d = dir.map(|v| v * sign);
                    let start = std::array::from_fn(|i| center[i] - 0.3 * d[i]);
                    assert_eq!(
                        mesh.raycast(start, d, 0.6, 100_000).unwrap().is_some(),
                        blocked,
                        "{p:?}"
                    );
                }
            }
        } else {
            assert_eq!(mesh.len(), 9540);
        }
        assert!(region.zones.location([0.; 3]).is_some());
        assert!(!region.scene.batches.is_empty());
        assert!(region.scene.picker.is_none());
        eprintln!(
            "17_22: {} textures, {} batches",
            region.images.len(),
            region.scene.batches.len()
        );
        data.pop();
        assert!(decode(&data).is_err());
        data[8] = 0;
        assert!(decode(&data).is_err());
    }
}
