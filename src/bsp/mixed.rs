//! Explicit experimental separation of solid CSG and independent surfaces.
use super::{brush::{ResolvedBrush,rebuild},edit::RebuiltMeshes,mesh::render_buffers,polygon::Polygon};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Role{Solid,Surface}
pub struct MixedMeshes{pub solids:RebuiltMeshes,pub surfaces:RebuiltMeshes}
/// Independent surfaces are not clipped by CSG and are not collision solids.
pub fn compile(entries:&[ResolvedBrush<'_>],roles:&[Role],epsilon:f64,budget:usize,repair_budget:usize)->Result<MixedMeshes,&'static str>{
 if entries.len()!=roles.len()||entries.len()>10000||!epsilon.is_finite()||epsilon<=0.||budget==0||budget>10_000_000||repair_budget>50_000_000{return Err("mixed request limits");}
 let mut seen=std::collections::BTreeSet::new();let mut previous=None;
 let mut solids=Vec::new();let mut surfaces:Vec<Polygon>=Vec::new();let mut remaining=budget;
 for (e,role) in entries.iter().zip(roles){
 if previous.is_some_and(|i|i>=e.brush.order_index)||!seen.insert(e.brush.source_ref){return Err("invalid mixed order");}
 previous=Some(e.brush.order_index);
 match role{
 Role::Solid=>solids.push(ResolvedBrush{brush:e.brush,transform:e.transform,operation:e.operation}),
 Role::Surface=>{
 for p in &e.brush.polygons{remaining=remaining.checked_sub(p.vertices.len()).ok_or("surface budget exceeded")?;}
 surfaces.extend(e.brush.transformed(e.transform,epsilon)?);
 }
 }
 }
 let solid=if solids.is_empty(){vec![]}else{rebuild(&solids,epsilon,remaining)?};
 let solid=if solid.is_empty(){solid}else{
 let repaired=super::repair::subdivide_edges(&solid,repair_budget)?;
 if !super::csg::validate_closed_edges(&repaired,epsilon){return Err("open rebuilt boundary");}
 repaired
 };
 Ok(MixedMeshes{solids:render_buffers(&solid,epsilon)?,surfaces:render_buffers(&surfaces,epsilon)?})
}
#[cfg(test)]
#[test]
fn explicit_surface_is_not_a_solid(){
 use super::super::{brush::Brush,polygon::Surface,transform::Affine,csg::Operation};
 let b=Brush{source_ref:1,order_index:0,raw_operation:None,polygons:vec![Polygon{vertices:vec![[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],surface:Surface{brush_ref:1,polygon_index:0,material_ref:-1,flags:0,base:[0.;3],normal:[0.,0.,1.],texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}}]};
 let a=Affine::scale([1.;3]).unwrap();
 let entries=[ResolvedBrush{brush:&b,transform:&a,operation:Operation::Union}];
 assert!(compile(&entries,&[Role::Solid],1e-8,1000,1000).is_err());
 let m=compile(&entries,&[Role::Surface],1e-8,1000,1000).unwrap();
 assert!(m.solids.is_empty());assert!(!m.surfaces.is_empty());
 assert!(compile(&entries,&[],1e-8,1000,1000).is_err());
 assert!(compile(&entries,&[Role::Surface],1e-8,2,1000).is_err());
}
