use super::{polygon::Polygon,material::source_uv,triangulation::boundary_fan};
/// CPU mesh in source coordinates, not yet a Bevy render asset.
pub struct MeshData {pub positions:Vec<[f64;3]>,pub uv:Vec<[f64;2]>,pub triangles:Vec<[u32;3]>,pub material_ref:i32}
pub fn convex_mesh(p:&Polygon)->Option<MeshData>{boundary_mesh(p,1e-8)}
pub fn boundary_mesh(p:&Polygon,epsilon:f64)->Option<MeshData>{
 let (positions,triangles)=boundary_fan(p,epsilon)?;
 let uv=positions.iter().map(|&v|source_uv(&p.surface,v)).collect::<Option<_>>()?;
 Some(MeshData{positions,uv,triangles,material_ref:p.surface.material_ref})
}
