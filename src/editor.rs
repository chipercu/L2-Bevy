//! Browser editor bridge; native builds retain keyboard controls.
#[cfg(target_arch = "wasm32")]
mod browser {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(
        inline_js = "export function editor_publish(channel, value) { globalThis.dispatchEvent(new CustomEvent('l2-editor', {detail:{channel,value}})); } export function editor_command() { return (globalThis.l2EditorCommands || []).shift() || ''; } export function editor_packet(){const packet=globalThis.l2BspPacket; globalThis.l2BspPacket=null; return packet || new Uint8Array();} export function static_packet(){const data=globalThis.l2StaticPreview; globalThis.l2StaticPreview=null; return data || new Uint8Array();} export function terrain_packet(){const p=globalThis.l2TerrainPacket;globalThis.l2TerrainPacket=null;return p || new Uint8Array();} export function lamp_packet(){const p=globalThis.l2LampPreview; if(p)globalThis.l2LampPreview=null;return p;} export function world_packet(){return globalThis.l2WorldPackets?.shift() || new Uint8Array();}"
    )]
    extern "C" {
        pub fn editor_publish(channel: &str, value: &str);
        pub fn editor_command() -> String;
        pub fn editor_packet() -> Vec<u8>;
        pub fn terrain_packet() -> Vec<u8>;
        pub fn world_packet() -> Vec<u8>;
        pub fn lamp_packet() -> Option<Vec<u8>>;
        pub fn static_packet() -> Vec<u8>;
    }
}
pub fn lamp_packet() -> Option<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    return browser::lamp_packet();
    #[cfg(not(target_arch = "wasm32"))]
    None
}
pub fn static_packet() -> Vec<u8> {
    #[cfg(target_arch = "wasm32")]
    return browser::static_packet();
    #[cfg(not(target_arch = "wasm32"))]
    Vec::new()
}
pub fn terrain_packet() -> Vec<u8> {
    #[cfg(target_arch = "wasm32")]
    return browser::terrain_packet();
    #[cfg(not(target_arch = "wasm32"))]
    Vec::new()
}
pub fn world_packet() -> Vec<u8> {
    #[cfg(target_arch = "wasm32")]
    return browser::world_packet();
    #[cfg(not(target_arch = "wasm32"))]
    Vec::new()
}
pub fn packet() -> Vec<u8> {
    #[cfg(target_arch = "wasm32")]
    return browser::editor_packet();
    #[cfg(not(target_arch = "wasm32"))]
    Vec::new()
}
pub fn publish(channel: &str, value: &str) {
    #[cfg(target_arch = "wasm32")]
    browser::editor_publish(channel, value);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (channel, value);
}
pub fn command() -> String {
    #[cfg(target_arch = "wasm32")]
    return browser::editor_command();
    #[cfg(not(target_arch = "wasm32"))]
    String::new()
}

/// A one-time conversion per inventory. Keep source XYZ on the JS side and
/// use the terrain mapper here, including the common origin for both maps.
pub fn static_points(payload: &str) -> Option<Vec<[f32; 3]>> {
    use l2_bevy::{static_mesh::local_position, terrain::reference::REFERENCE_ORIGIN};
    if payload.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut points = Vec::new();
    for row in payload.split(';') {
        if points.len() >= 50_000 {
            return None;
        }
        let mut fields = row.split(',');
        let mut source = [0.; 3];
        for v in &mut source {
            *v = fields.next()?.parse().ok()?;
        }
        if fields.next().is_some() {
            return None;
        }
        points.push(local_position(source, REFERENCE_ORIGIN)?);
    }
    Some(points)
}

#[test]
fn static_markers_share_terrain_origin_and_reject_partial_batches() {
    assert_eq!(
        static_points("-81920,147456,0;-81820,147656,300"),
        Some(vec![[0.; 3], [1., 3., 2.]])
    );
    for bad in ["", "1,2,3;4,5", "1,2,3,4", "1,NaN,0", "1e80,0,1"] {
        assert!(static_points(bad).is_none());
    }
}
