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

use bevy::prelude::{Component,Commands,Assets,Entity,Mesh3d,MeshMaterial3d,StandardMaterial,Color};
use crate::bsp::preview::BrushPreview;
#[derive(Component)]
pub struct ImportedBrushPart{pub source_ref:i32,pub material_ref:i32}
pub struct PreparedBrushPart{pub source_ref:i32,pub material_ref:i32,pub mesh:Mesh}
/// Prepare every mesh before changing the ECS. Diagnostic materials use unit UV scale.
pub fn prepare_brush_scene(previews:Vec<BrushPreview>)->Result<Vec<PreparedBrushPart>, &'static str>{
 let mut out=Vec::new();
 for brush in previews{
 for (material_ref,buffers) in brush.batches{
 out.push(PreparedBrushPart{source_ref:brush.source_ref,material_ref,mesh:to_bevy_mesh(buffers,[1.,1.])?});
 }
 }
 Ok(out)
}
/// Owns only the entities and assets allocated by this diagnostic scene.
#[derive(Default)]
pub struct ImportedBrushScene{
 parts:Vec<(Entity,bevy::prelude::Handle<Mesh>,bevy::prelude::Handle<StandardMaterial>)>,
}
impl ImportedBrushScene{
 pub fn replace(&mut self,commands:&mut Commands,meshes:&mut Assets<Mesh>,materials:&mut Assets<StandardMaterial>,prepared:Vec<PreparedBrushPart>){
 self.clear(commands,meshes,materials);
 for part in prepared{
 let mesh=meshes.add(part.mesh);
 let material=materials.add(StandardMaterial{base_color:Color::srgb(0.55,0.68,0.8),..Default::default()});
 let entity=commands.spawn((ImportedBrushPart{source_ref:part.source_ref,material_ref:part.material_ref},Mesh3d(mesh.clone()),MeshMaterial3d(material.clone()))).id();
 self.parts.push((entity,mesh,material));
 }
 }
 pub fn clear(&mut self,commands:&mut Commands,meshes:&mut Assets<Mesh>,materials:&mut Assets<StandardMaterial>){
 for (entity,mesh,material) in self.parts.drain(..){
 commands.entity(entity).despawn();
 meshes.remove(mesh.id());materials.remove(material.id());
 }
 }
}
