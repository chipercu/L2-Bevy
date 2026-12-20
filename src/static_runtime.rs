//! Requests use the release AssetServer and its verified OPFS fetch adapter.
use super::{Preview, Stream};
use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, io::Reader},
    prelude::*,
};
use std::collections::BTreeMap;

#[derive(Asset, TypePath)]
pub(crate) struct Packet(Vec<u8>);
#[derive(Default, TypePath)]
struct Loader;
impl AssetLoader for Loader {
    type Asset = Packet;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<Packet, Self::Error> {
        let mut data = Vec::new();
        reader.read_to_end(&mut data).await?;
        if data.is_empty() || data.len() > 17 * 1024 * 1024 {
            return Err(std::io::Error::other("Invalid static packet size"));
        }
        Ok(Packet(data))
    }
    fn extensions(&self) -> &[&str] {
        &["l2s"]
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function has_static_layer(){return globalThis.l2HasStatic===true;}"
)]
extern "C" {
    fn has_static_layer() -> bool;
}
#[cfg(not(target_arch = "wasm32"))]
fn has_static_layer() -> bool {
    std::path::Path::new("assets/world/static.l2s").is_file()
}

#[derive(Resource, Default)]
pub(crate) struct Requests(BTreeMap<u32, Handle<Packet>>);

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function texture_features(bits){globalThis.l2AssetManager?.setTextureFeatures?.(bits)} export function has_bc5(path){return globalThis.l2AssetManager?.hasBc5?.(path)===true}"
)]
extern "C" {
    fn texture_features(bits: u32);
    pub(crate) fn has_bc5(path: &str) -> bool;
}

#[cfg(target_arch = "wasm32")]
fn choose_textures(device: Res<bevy::render::renderer::RenderDevice>) {
    use bevy::render::render_resource::WgpuFeatures as F;
    let flags = device.features();
    let bits = u32::from(flags.contains(F::TEXTURE_COMPRESSION_BC))
        | (u32::from(flags.contains(F::TEXTURE_COMPRESSION_ASTC)) << 1)
        | (u32::from(flags.contains(F::TEXTURE_COMPRESSION_ETC2)) << 2);
    texture_features(bits);
}

pub(crate) fn register(app: &mut App) {
    #[cfg(target_arch = "wasm32")]
    app.add_systems(PreStartup, choose_textures);
    app.init_asset::<Packet>().init_asset_loader::<Loader>();
    if has_static_layer() {
        app.add_systems(
            Startup,
            |mut commands: Commands, server: Res<AssetServer>| {
                commands.insert_resource(Requests(BTreeMap::from([(
                    0,
                    server.load("world/static.l2s"),
                )])));
            },
        );
    }
}
pub(super) fn poll(
    stream: &mut Stream,
    requests: &mut Requests,
    server: &AssetServer,
    assets: &Assets<Packet>,
    preview: &mut Preview,
) {
    requests.0.retain(|ticket, handle| {
        if *ticket != 0 && !stream.pending.contains_key(ticket) {
            return false;
        }
        let bytes = if let Some(packet) = assets.get(handle.id()) {
            &packet.0[..]
        } else if matches!(server.load_state(handle.id()), LoadState::Failed(_)) {
            &[]
        } else {
            return true;
        };
        if *ticket == 0 {
            if let Some(chunks) = super::parse(bytes) {
                stream.chunks = chunks;
            } else {
                error!("Invalid static world");
            }
        } else if let Some(key) = stream.pending.remove(ticket) {
            match preview.shared(bytes, key.1) {
                Ok(parts) => {
                    stream.ready.insert(key, parts);
                }
                Err(e) => {
                    stream.failed.insert(key);
                    warn!("Static mesh {:016x}: {e}", key.0);
                }
            }
        }
        false
    });
    for (&ticket, &(id, _)) in &stream.pending {
        requests
            .0
            .entry(ticket)
            .or_insert_with(|| server.load(format!("world/meshes/{id:016x}.l2s")));
    }
}
