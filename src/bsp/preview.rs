use super::{brush::Brush,placement::{Placement,placed_polygons},mesh::{RenderBuffers,render_buffers}};
pub struct BrushPreview{
 pub source_ref:i32,
 pub order_index:usize,
 pub raw_operation:Option<i32>,
 pub bounds:[[f32;3];2],
 pub batches:std::collections::BTreeMap<i32,RenderBuffers>,
}
/// Diagnostic geometry only: no boolean evaluation, collision or legacy flag interpretation.
pub fn prepare_preview(brushes:&[Brush],placements:&[Placement],origin:[f64;3],epsilon:f64)->Result<Vec<BrushPreview>, &'static str>{
 let polygons=placed_polygons(brushes,placements,origin,epsilon)?;
 brushes.iter().zip(polygons).map(|(brush,polygons)|{
 let batches=render_buffers(&polygons,epsilon)?;
 let mut bounds=[[f32::INFINITY;3],[f32::NEG_INFINITY;3]];
 for p in batches.values().flat_map(|b|b.positions.iter()){
 for k in 0..3{bounds[0][k]=bounds[0][k].min(p[k]);bounds[1][k]=bounds[1][k].max(p[k]);}
 }
 if !bounds.iter().flatten().all(|v|v.is_finite()){return Err("empty preview bounds");}
 Ok(BrushPreview{source_ref:brush.source_ref,order_index:brush.order_index,raw_operation:brush.raw_operation,bounds,batches})
 }).collect()
}
#[cfg(test)]
mod tests{
 use super::*;
 use super::super::{polygon::{Polygon,Surface},transform::Affine};
 #[test]fn separate_brush_batches(){
 let make=|id:i32|Brush{source_ref:id,order_index:id as usize,raw_operation:Some(2),polygons:vec![Polygon{vertices:vec![[0.,0.,0.],[100.,0.,0.],[0.,100.,0.]],surface:Surface{brush_ref:id,polygon_index:0,material_ref:-1,flags:0,base:[0.;3],normal:[0.,0.,1.],texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}}]};
 let brushes=[make(1),make(2)];
 let placements=[Placement{source_ref:1,world:Affine::scale([1.;3]).unwrap()},Placement{source_ref:2,world:Affine{linear:Affine::scale([1.;3]).unwrap().linear,translation:[200.,0.,0.]}}];
 let out=prepare_preview(&brushes,&placements,[0.;3],1e-8).unwrap();
 assert_eq!(out.len(),2);assert_eq!(out[0].source_ref,1);assert_eq!(out[1].source_ref,2);
 assert_eq!(out[0].bounds,[[0.,0.,0.],[1.,0.,1.]]);
 assert_eq!(out[1].bounds,[[2.,0.,0.],[3.,0.,1.]]);
 assert_eq!(out[1].raw_operation,Some(2));assert_eq!(out[0].batches[&-1].indices.len(),9);
 }
}

#[derive(Debug,PartialEq)]
pub struct BrushInfo{
 pub source_ref:i32,pub order_index:usize,pub raw_operation:Option<i32>,
 pub bounds:[[f32;3];2],pub materials:usize,pub render_vertices:usize,pub triangles:usize,
}
impl BrushPreview{
 pub fn info(&self)->BrushInfo{
 BrushInfo{source_ref:self.source_ref,order_index:self.order_index,raw_operation:self.raw_operation,bounds:self.bounds,materials:self.batches.len(),render_vertices:self.batches.values().map(|b|b.positions.len()).sum(),triangles:self.batches.values().map(|b|b.indices.len()/3).sum()}
 }
}
/// Broad-phase selection only. Distance is in local meters; direction is normalized.
pub fn pick_bounds(brushes:&[BrushPreview],origin:[f64;3],direction:[f64;3],max_distance:f64)->Result<Option<(i32,f64)>, &'static str>{
 let len=direction[0].hypot(direction[1]).hypot(direction[2]);
 if !origin.iter().all(|v|v.is_finite())||!len.is_finite()||len==0.||!max_distance.is_finite()||max_distance<0.{return Err("invalid ray");}
 let d=direction.map(|v|v/len);
 let mut best:Option<(i32,f64)>=None;
 for b in brushes{
 let mut near=0f64;let mut far=max_distance;
 for k in 0..3{
 let lo=b.bounds[0][k] as f64;let hi=b.bounds[1][k] as f64;
 if !lo.is_finite()||!hi.is_finite()||lo>hi{return Err("invalid bounds");}
 if d[k]==0.{if origin[k]<lo||origin[k]>hi{near=f64::INFINITY;}}
 else{
 let a=(lo-origin[k])/d[k];let z=(hi-origin[k])/d[k];
 near=near.max(a.min(z));far=far.min(a.max(z));
 }
 }
 if near<=far && best.is_none_or(|(id,t)|near<t||(near==t&&b.source_ref<id)){best=Some((b.source_ref,near));}
 }
 Ok(best)
}
#[cfg(test)]
#[test]
fn bounds_selection(){
 let make=|id,x|BrushPreview{source_ref:id,order_index:0,raw_operation:None,bounds:[[x,0.,0.],[x+1.,1.,1.]],batches:Default::default()};
 let b=[make(2,4.),make(1,2.)];
 assert_eq!(pick_bounds(&b,[0.,0.5,0.5],[2.,0.,0.],10.).unwrap(),Some((1,2.)));
 assert_eq!(pick_bounds(&b,[2.5,0.5,0.5],[1.,0.,0.],10.).unwrap(),Some((1,0.)));
 assert_eq!(pick_bounds(&b,[0.,2.,0.5],[1.,0.,0.],10.).unwrap(),None);
 assert_eq!(pick_bounds(&b,[0.,0.5,0.5],[1.,0.,0.],1.).unwrap(),None);
 assert!(pick_bounds(&b,[0.;3],[0.;3],10.).is_err());
 assert_eq!(b[0].info().materials,0);
}
