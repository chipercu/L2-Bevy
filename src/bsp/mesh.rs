use super::{polygon::Polygon,material::source_uv,triangulation::convex_fan};
/// CPU mesh in source coordinates, not yet a Bevy render asset.
pub struct MeshData {pub positions:Vec<[f64;3]>,pub uv:Vec<[f64;2]>,pub triangles:Vec<[u32;3]>,pub material_ref:i32}
pub fn convex_mesh(p:&Polygon)->Option<MeshData>{
 Some(MeshData{positions:p.vertices.clone(),uv:p.vertices.iter().map(|&v|source_uv(&p.surface,v)).collect::<Option<_>>()?,triangles:convex_fan(p.vertices.len())?,material_ref:p.surface.material_ref})
}
