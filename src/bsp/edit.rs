use super::{brush::Brush,placement::Placement,transform::Affine,preview::{BrushPreview,prepare_preview}};
#[derive(Clone,Copy)]
struct Edit{index:usize,before:[f64;3],after:[f64;3]}
pub struct Editor{
 brushes:Vec<Brush>,placements:Vec<Placement>,origin:[f64;3],epsilon:f64,
 previews:Vec<BrushPreview>,past:Vec<Edit>,future:Vec<Edit>,
}
impl Editor{
 pub fn new(brushes:Vec<Brush>,placements:Vec<Placement>,origin:[f64;3],epsilon:f64)->Result<Self,&'static str>{
 let previews=prepare_preview(&brushes,&placements,origin,epsilon)?;
 Ok(Self{brushes,placements,origin,epsilon,previews,past:Vec::new(),future:Vec::new()})
 }
 pub fn previews(&self)->&[BrushPreview]{&self.previews}
 pub fn brushes(&self)->&[Brush]{&self.brushes}
 pub fn placements(&self)->&[Placement]{&self.placements}
 fn apply(&mut self,index:usize,target:[f64;3])->Result<(),&'static str>{
 if !target.iter().all(|v|v.is_finite()){return Err("invalid translation");}
 let p=&self.placements[index];
 let id=p.source_ref;
 let b=self.brushes.iter().find(|b|b.source_ref==id).ok_or("missing brush")?;
 let candidate=Placement{source_ref:id,world:Affine{linear:p.world.linear,translation:target}};
 let mut preview=prepare_preview(std::slice::from_ref(b),std::slice::from_ref(&candidate),self.origin,self.epsilon)?;
 let slot=self.previews.iter_mut().find(|b|b.source_ref==id).ok_or("missing preview")?;
 *slot=preview.pop().ok_or("empty preview")?;
 self.placements[index]=candidate;Ok(())
 }
 /// Delta is in Bevy local meters; stored placement remains in UE centimeters.
 pub fn translate(&mut self,id:i32,delta:[f64;3])->Result<bool,&'static str>{
 let index=self.placements.iter().position(|p|p.source_ref==id).ok_or("unknown brush")?;
 let before=self.placements[index].world.translation;
 let after=[before[0]+delta[0]*100.,before[1]+delta[2]*100.,before[2]+delta[1]*100.];
 if before==after{return Ok(false);}
 self.apply(index,after)?;
 if self.past.len()==256{self.past.remove(0);}
 self.past.push(Edit{index,before,after});self.future.clear();Ok(true)
 }
 pub fn undo(&mut self)->Result<bool,&'static str>{
 let Some(e)=self.past.last().copied() else{return Ok(false);};
 self.apply(e.index,e.before)?;self.past.pop();self.future.push(e);Ok(true)
 }
 pub fn redo(&mut self)->Result<bool,&'static str>{
 let Some(e)=self.future.last().copied() else{return Ok(false);};
 self.apply(e.index,e.after)?;self.future.pop();self.past.push(e);Ok(true)
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 use super::super::polygon::{Polygon,Surface};
 #[test]fn transactional_translation_history(){
 let b=Brush{source_ref:1,order_index:0,raw_operation:None,polygons:vec![Polygon{vertices:vec![[0.,0.,0.],[100.,0.,0.],[0.,100.,0.]],surface:Surface{brush_ref:1,polygon_index:0,material_ref:-1,flags:0,base:[0.;3],normal:[0.,0.,1.],texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}}]};
 let mut e=Editor::new(vec![b],vec![Placement{source_ref:1,world:Affine::scale([1.;3]).unwrap()}],[0.;3],1e-8).unwrap();
 let original=e.previews()[0].bounds;
 assert!(e.translate(1,[2.,3.,4.]).unwrap());
 assert_eq!(e.placements()[0].world.translation,[200.,400.,300.]);
 assert_eq!(e.previews()[0].bounds,[[2.,3.,4.],[3.,3.,5.]]);
 assert!(e.translate(1,[f64::NAN,0.,0.]).is_err());
 assert!(e.undo().unwrap());assert_eq!(e.previews()[0].bounds,original);
 assert!(e.redo().unwrap());assert!(e.undo().unwrap());
 assert!(e.translate(1,[1.,0.,0.]).unwrap());assert!(!e.redo().unwrap());
 assert_eq!(e.brushes()[0].polygons[0].vertices[1],[100.,0.,0.]);
 }
}
