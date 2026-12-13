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

impl Editor{
 /// Explicit operations keyed by source reference; never infer legacy CSG enums.
 /// Returns derived local-space geometry without changing editor state.
 pub fn rebuild(&self,operations:Vec<(i32,super::csg::Operation)>,budget:usize)->Result<Vec<super::polygon::Polygon>, &'static str>{
 self.snapshot(operations,budget)?.execute()
 }
 pub fn snapshot(&self,operations:Vec<(i32,super::csg::Operation)>,budget:usize)->Result<RebuildSnapshot,&'static str>{
 if budget==0{return Err("invalid rebuild budget");}
 let mut ops=std::collections::BTreeMap::new();
 for (id,op) in operations{if ops.insert(id,op).is_some(){return Err("duplicate operation");}}
 let axes=Affine::ue_to_local(self.origin).ok_or("invalid origin")?;
 let mut entries=Vec::new();
 let mut remaining=budget;
 for b in &self.brushes{
 let p=self.placements.iter().find(|p|p.source_ref==b.source_ref).ok_or("missing placement")?;
 let transform=p.world.then(&axes).ok_or("invalid transform")?;
 let operation=ops.remove(&b.source_ref).ok_or("missing operation")?;
 for polygon in &b.polygons{remaining=remaining.checked_sub(polygon.vertices.len()).ok_or("snapshot budget exceeded")?;}
 entries.push((Brush{source_ref:b.source_ref,order_index:b.order_index,raw_operation:b.raw_operation,polygons:b.polygons.clone()},transform,operation));
 }
 if !ops.is_empty(){return Err("unused operation");}
 Ok(RebuildSnapshot{entries,epsilon:self.epsilon,budget})
 }
}
/// Owned CPU-only input, independent of subsequent editor mutations.
pub struct RebuildSnapshot{
 entries:Vec<(Brush,Affine,super::csg::Operation)>,epsilon:f64,budget:usize,
}
impl RebuildSnapshot{
 pub fn execute(self)->Result<Vec<super::polygon::Polygon>, &'static str>{
 let sequence:Vec<_>=self.entries.iter().map(|(brush,transform,operation)|super::brush::ResolvedBrush{brush,transform,operation:match operation{super::csg::Operation::Union=>super::csg::Operation::Union,super::csg::Operation::Subtract=>super::csg::Operation::Subtract,super::csg::Operation::Intersect=>super::csg::Operation::Intersect}}).collect();
 super::brush::rebuild(&sequence,self.epsilon,self.budget)
 }
}
#[cfg(test)]
#[test]
fn edited_rebuild(){
 use super::polygon::{Polygon,Surface};
 use super::csg::Operation;
 let cube=|id:i32,order_index| {
 let v=[[0.,0.,0.],[100.,0.,0.],[100.,100.,0.],[0.,100.,0.],[0.,0.,100.],[100.,0.,100.],[100.,100.,100.],[0.,100.,100.]];
 let faces=[([0,3,2,1],[0.,0.,-1.]),([4,5,6,7],[0.,0.,1.]),([0,1,5,4],[0.,-1.,0.]),([3,7,6,2],[0.,1.,0.]),([0,4,7,3],[-1.,0.,0.]),([1,2,6,5],[1.,0.,0.])];
 Brush{source_ref:id,order_index,raw_operation:None,polygons:faces.into_iter().enumerate().map(|(i,(ids,normal))|Polygon{vertices:ids.map(|j|v[j]).to_vec(),surface:Surface{brush_ref:id,polygon_index:i as u32,material_ref:-id,flags:0,base:[0.;3],normal,texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}}).collect()}
 };
 let mut e=Editor::new(vec![cube(1,0),cube(2,1)],vec![Placement{source_ref:1,world:Affine::scale([1.;3]).unwrap()},Placement{source_ref:2,world:Affine::scale([1.;3]).unwrap()}],[0.;3],1e-8).unwrap();
 let ops=||vec![(1,Operation::Union),(2,Operation::Subtract)];
 assert!(e.rebuild(ops(),100000).unwrap().is_empty());
 let snapshot=e.snapshot(ops(),100000).unwrap();
 e.translate(2,[0.5,0.,0.]).unwrap();
 assert!(snapshot.execute().unwrap().is_empty());
 let out=e.rebuild(ops(),100000).unwrap();
 assert!(!out.is_empty());
 assert!(super::mesh::prepare_solid_meshes(&out,1e-8,None,100000).is_ok());
 assert!(e.rebuild(vec![],100000).is_err());
 assert!(e.rebuild(ops(),1).is_err());
 e.undo().unwrap();
 assert!(e.rebuild(ops(),100000).unwrap().is_empty());
}
