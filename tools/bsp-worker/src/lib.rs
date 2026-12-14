#[path="../../../src/bsp/mod.rs"]
mod bsp;
use wasm_bindgen::prelude::*;
/// Caller must verify the BSE1 digest against exact BSP1 bytes.
#[wasm_bindgen]
pub fn rebuild(geometry:&[u8],overlay:&[u8],operations:&[u8],budget:u32,repair_budget:u32)->Result<Vec<u8>,JsValue>{
 let meshes=bsp::compile::compile(geometry,overlay,operations,budget,repair_budget).map_err(JsValue::from_str)?;
 bsp::mesh_wire::encode(&meshes).map_err(JsValue::from_str)
}
