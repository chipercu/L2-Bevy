//! Browser editor bridge; native builds retain keyboard controls.
#[cfg(target_arch = "wasm32")]
mod browser {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(
        inline_js = "export function editor_publish(channel, value) { globalThis.dispatchEvent(new CustomEvent('l2-editor', {detail:{channel,value}})); } export function editor_command() { return (globalThis.l2EditorCommands || []).shift() || ''; } export function editor_packet(){const packet=globalThis.l2BspPacket; globalThis.l2BspPacket=null; return packet || new Uint8Array();}"
    )]
    extern "C" {
        pub fn editor_publish(channel: &str, value: &str);
        pub fn editor_command() -> String;
        pub fn editor_packet() -> Vec<u8>;
    }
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
