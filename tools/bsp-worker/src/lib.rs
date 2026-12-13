#[path="../../../src/bsp/mod.rs"]
mod bsp;
use wasm_bindgen::prelude::*;
/// BSE1 placement bytes plus explicit operation codes in placement order.
#[wasm_bindgen]
pub fn rebuild(geometry:&[u8],overlay:&[u8],operations:&[u8],budget:u32,repair_budget:u32)->Result<Vec<u8>,JsValue>{
 run(geometry,overlay,operations,budget,repair_budget).map_err(JsValue::from_str)
}
fn run(geometry:&[u8],overlay:&[u8],operations:&[u8],budget:u32,repair_budget:u32)->Result<Vec<u8>, &'static str>{
 use bsp::{placement::Placement,transform::Affine,csg::Operation};
 if overlay.len()<64||&overlay[..4]!=b"BSE1"{return Err("invalid overlay");}
 let count=u32::from_le_bytes(overlay[60..64].try_into().unwrap()) as usize;
 if count>10000||overlay.len()!=64+100*count||operations.len()!=count||budget>10_000_000||repair_budget>50_000_000{return Err("request limits");}
 let mut origin=[0.;3];
 for (v,b) in origin.iter_mut().zip(overlay[36..60].chunks_exact(8)){*v=f64::from_le_bytes(b.try_into().unwrap());}
 let mut placements=Vec::new();let mut ops=Vec::new();
 for (row,&op) in overlay[64..].chunks_exact(100).zip(operations){
 let id=i32::from_le_bytes(row[..4].try_into().unwrap());
 let mut world=Affine{linear:[[0.;3];3],translation:[0.;3]};
 for (v,b) in world.linear.iter_mut().flatten().chain(&mut world.translation).zip(row[4..].chunks_exact(8)){*v=f64::from_le_bytes(b.try_into().unwrap());}
 if !world.determinant().is_finite()||world.determinant()==0.{return Err("invalid transform");}
 placements.push(Placement{source_ref:id,world});
 ops.push((id,match op{0=>Operation::Union,1=>Operation::Subtract,2=>Operation::Intersect,_=>return Err("invalid operation")}));
 }
 let meshes=bsp::edit::rebuild_imported(geometry,&placements,ops,origin,1e-8,budget as usize,repair_budget as usize)?;
 let mut out=b"BSM1".to_vec();out.extend((meshes.len() as u32).to_le_bytes());
 for (id,m) in meshes{
 let n=u32::try_from(m.positions.len()).map_err(|_|"vertex count")?;
 let i=u32::try_from(m.indices.len()).map_err(|_|"index count")?;
 if out.len() as u64+12+32*n as u64+4*i as u64>64*1024*1024{return Err("mesh output limit");}
 out.extend(id.to_le_bytes());out.extend(n.to_le_bytes());out.extend(i.to_le_bytes());
 for v in m.positions.into_iter().flatten().chain(m.normals.into_iter().flatten()).chain(m.uv.into_iter().flatten()){out.extend(v.to_le_bytes());}
 for v in m.indices{out.extend(v.to_le_bytes());}
 }
 Ok(out)
}
