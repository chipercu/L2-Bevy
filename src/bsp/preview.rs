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
