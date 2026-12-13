use super::{polygon::Polygon,material::source_uv,triangulation::boundary_fan};
/// CPU mesh in source coordinates, not yet a Bevy render asset.
pub struct MeshData {pub positions:Vec<[f64;3]>,pub uv:Vec<[f64;2]>,pub triangles:Vec<[u32;3]>,pub material_ref:i32}
pub fn convex_mesh(p:&Polygon)->Option<MeshData>{boundary_mesh(p,1e-8)}
pub fn boundary_mesh(p:&Polygon,epsilon:f64)->Option<MeshData>{
 let (positions,triangles)=boundary_fan(p,epsilon)?;
 let uv=positions.iter().map(|&v|source_uv(&p.surface,v)).collect::<Option<_>>()?;
 Some(MeshData{positions,uv,triangles,material_ref:p.surface.material_ref})
}

/// Prepare derived meshes without mutating source polygons.
/// Welding is opt-in. Empty boolean results are valid.
pub fn prepare_solid_meshes(polygons:&[Polygon],epsilon:f64,weld:Option<f64>,budget:usize)->Result<Vec<MeshData>, &'static str>{
 if !epsilon.is_finite() || epsilon<=0.0{return Err("invalid epsilon");}
 if polygons.is_empty(){return Ok(Vec::new());}
 let welded=match weld{
 Some(t)=>super::repair::weld_vertices(polygons,t,epsilon,budget/2)?,
 None=>polygons.to_vec(),
 };
 let repaired=super::repair::subdivide_edges(&welded,if weld.is_some(){budget-budget/2}else{budget})?;
 if !super::csg::validate_closed_edges(&repaired,epsilon){return Err("open or invalid boundary");}
 repaired.iter().map(|p|boundary_mesh(p,epsilon).ok_or("mesh conversion failed")).collect()
}
