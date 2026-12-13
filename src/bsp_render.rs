//! Adapter from renderer-neutral BSP buffers to Bevy mesh assets.
use bevy::{asset::RenderAssetUsages,mesh::{Indices,PrimitiveTopology},prelude::Mesh};
use crate::bsp::mesh::RenderBuffers;

/// Positions must already be in local Bevy coordinates.
/// Texture dimensions are explicit; source UV units are not normalized by default.
pub fn to_bevy_mesh(b:RenderBuffers,texture_size:[f32;2])->Result<Mesh,&'static str>{
 let n=b.positions.len();
 if n==0 || b.normals.len()!=n || b.uv.len()!=n || b.indices.is_empty() || b.indices.len()%3!=0 || b.indices.iter().any(|&i|i as usize>=n){return Err("invalid mesh buffers");}
 if !texture_size.iter().all(|x|x.is_finite() && *x>0.){return Err("invalid texture size");}
 let uv:Vec<[f32;2]>=b.uv.into_iter().map(|v|[v[0]/texture_size[0],v[1]/texture_size[1]]).collect();
 if !b.positions.iter().flatten().chain(b.normals.iter().flatten()).chain(uv.iter().flatten()).all(|x|x.is_finite()){return Err("nonfinite mesh attribute");}
 let mut mesh=Mesh::new(PrimitiveTopology::TriangleList,RenderAssetUsages::default());
 mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION,b.positions);
 mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL,b.normals);
 mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0,uv);
 mesh.insert_indices(Indices::U32(b.indices));
 Ok(mesh)
}
