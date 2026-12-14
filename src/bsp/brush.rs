use super::{polygon::Polygon,transform::Affine,csg::Operation};
/// Raw operation is retained independently from the verified interpretation.
pub struct Brush {
 pub source_ref:i32,
 pub order_index:usize,
 pub raw_operation:Option<i32>,
 pub polygons:Vec<Polygon>,
}
impl Brush {
 /// Caller supplies verified transform; never infer identity for missing data.
 pub fn transformed(&self,transform:&Affine,epsilon:f64)->Result<Vec<Polygon>, &'static str>{
 if self.source_ref<=0 || self.polygons.is_empty(){return Err("invalid brush");}
 self.polygons.iter().map(|p|{
 if p.surface.brush_ref!=self.source_ref{return Err("brush provenance mismatch");}
 let q=transform.polygon(p).ok_or("invalid brush transform")?;
 if let Some(reason)=q.boundary_error(epsilon,false){
 eprintln!("brush {} order {} polygon {} transformed: {}",self.source_ref,self.order_index,p.surface.polygon_index,reason);
 return Err("invalid transformed polygon");
 }
 Ok(q)
 }).collect()
 }
}
/// Explicit resolved operation; raw legacy enum mapping remains external.
pub struct ResolvedBrush<'a>{
 pub brush:&'a Brush,
 pub operation:Operation,
 pub transform:&'a Affine,
}

/// Evaluate an explicitly resolved brush sequence. No legacy enum inference.
/// Shared partition/clipping budget plus input vertex accounting.
pub fn rebuild(brushes:&[ResolvedBrush<'_>],epsilon:f64,stage_budget:usize)->Result<Vec<Polygon>, &'static str>{
 rebuild_observed(brushes,epsilon,stage_budget,|_,_,_|Ok(()))
}
/// Observe only completed operations; callback errors stop compilation.
/// Groups are borrowed, not copied. No checkpoint is trusted as input yet.
pub fn rebuild_observed(brushes:&[ResolvedBrush<'_>],epsilon:f64,stage_budget:usize,observe:impl FnMut(usize,usize,&[Vec<Polygon>])->Result<(), &'static str>)->Result<Vec<Polygon>, &'static str>{
 rebuild_resume(brushes,epsilon,stage_budget,None,observe)
}
/// Resume only from a checkpoint whose identity was verified by the offline caller.
pub fn rebuild_resume(brushes:&[ResolvedBrush<'_>],epsilon:f64,mut stage_budget:usize,resume:Option<super::checkpoint::Checkpoint>,mut observe:impl FnMut(usize,usize,&[Vec<Polygon>])->Result<(), &'static str>)->Result<Vec<Polygon>, &'static str>{
 if !epsilon.is_finite() || epsilon<=0. || stage_budget==0{return Err("invalid rebuild limits");}
 let (start,mut groups)=if let Some(c)=resume{
 let step=c.step as usize;
 if epsilon!=1e-8||step>brushes.len()||c.remaining as usize>stage_budget{return Err("invalid resume limits");}
 let refs:std::collections::BTreeSet<_>=brushes[..step].iter().map(|b|b.brush.source_ref).collect();
 if c.groups.iter().any(|g|g.is_empty()||g.iter().any(|p|!refs.contains(&p.surface.brush_ref)||!p.validate_convex(epsilon))){return Err("invalid resume geometry");}
 stage_budget=c.remaining as usize;
 (step,c.groups)
 }else{(0,Vec::new())};
 let mut previous=None;
 let mut refs=std::collections::BTreeSet::new();

 for (step,b) in brushes.iter().enumerate(){
 if previous.is_some_and(|i|i>=b.brush.order_index) || !refs.insert(b.brush.source_ref){return Err("invalid brush order or duplicate reference");}
 previous=Some(b.brush.order_index);
 if step<start{continue;}
 for p in &b.brush.polygons {
 stage_budget=stage_budget.checked_sub(p.vertices.len()).ok_or("rebuild budget exceeded")?;
 }
 let p=b.brush.transformed(b.transform,epsilon)?;
 if !super::csg::validate_closed_edges(&p,epsilon){return Err("open brush boundary");}
 let before=groups.iter().map(Vec::len).sum::<usize>();
 let mut solid=Vec::new();
 let mut untouched=Vec::new();
 for group in groups.drain(..){
 if super::csg::separated_bounds(&group,&p,epsilon){if b.operation!=Operation::Intersect{untouched.push(group);}}else{solid.extend(group);}
 }
 solid=match super::csg::boolean_with_budget(solid,p,b.operation,epsilon,&mut stage_budget){
 Ok(q)=>q,Err(e)=>{eprintln!("CSG failed at brush {} order {} operation {:?}, accumulator {} polygons, remaining budget {}: {}",b.brush.source_ref,b.brush.order_index,b.operation,before,stage_budget,e);return Err(e);}
 };
 if !solid.is_empty(){untouched.push(solid);}
 groups=untouched;
 observe(step+1,stage_budget,&groups)?;
 eprintln!("CSG brush {} order {} {:?}: {} -> {} polygons, groups {}, budget {}",b.brush.source_ref,b.brush.order_index,b.operation,before,groups.iter().map(Vec::len).sum::<usize>(),groups.len(),stage_budget);
 // The next BSP build requires strict convex polygons.
 // Do not insert collinear vertices here; final mesh preparation repairs seams.
 }
 Ok(groups.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests{
 use super::*;
 use super::super::polygon::Surface;
 fn cube(id:i32,order_index:usize)->Brush{
 let v=[[0.,0.,0.],[1.,0.,0.],[1.,1.,0.],[0.,1.,0.],[0.,0.,1.],[1.,0.,1.],[1.,1.,1.],[0.,1.,1.]];
 let faces=[([0,3,2,1],[0.,0.,-1.]),([4,5,6,7],[0.,0.,1.]),([0,1,5,4],[0.,-1.,0.]),([3,7,6,2],[0.,1.,0.]),([0,4,7,3],[-1.,0.,0.]),([1,2,6,5],[1.,0.,0.])];
 Brush{source_ref:id,order_index,raw_operation:None,polygons:faces.into_iter().enumerate().map(|(i,(ids,normal))|Polygon{vertices:ids.map(|j|v[j]).to_vec(),surface:Surface{brush_ref:id,polygon_index:i as u32,material_ref:-id,flags:0,base:[0.;3],normal,texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}}).collect()}
 }
 #[test]
 fn disjoint_groups_and_bridge(){
 let a=cube(1,0);let b=cube(2,1);let c=cube(3,2);
 let identity=Affine::scale([1.;3]).unwrap();
 let far=Affine{linear:identity.linear,translation:[3.,0.,0.]};
 let bridge=Affine{linear:[[4.,0.,0.],[0.,1.,0.],[0.,0.,1.]],translation:[0.;3]};
 for (op,want) in [(Operation::Union,4.),(Operation::Subtract,0.),(Operation::Intersect,2.)]{
 let seq=[ResolvedBrush{brush:&a,operation:Operation::Union,transform:&identity},ResolvedBrush{brush:&b,operation:Operation::Union,transform:&far},ResolvedBrush{brush:&c,operation:op,transform:&bridge}];
 let out=rebuild(&seq,1e-8,1000000).unwrap();
 let volume=if out.is_empty(){0.}else{super::super::repair::signed_volume(&out).unwrap()};
 assert!((volume-want).abs()<1e-8,"{op:?}: {volume}");
 }
 }
 #[test]
 fn resume_matches_uninterrupted(){
 let a=cube(1,0);let b=cube(2,1);let identity=Affine::scale([1.;3]).unwrap();
 let moved=Affine{linear:identity.linear,translation:[0.5,0.,0.]};
 let seq=[ResolvedBrush{brush:&a,operation:Operation::Union,transform:&identity},ResolvedBrush{brush:&b,operation:Operation::Subtract,transform:&moved}];
 let mut saved=None;
 let expected=rebuild_observed(&seq,1e-8,100000,|step,remaining,groups|{
 if step==1{saved=Some(super::super::checkpoint::Checkpoint{identity:[3;32],step:1,remaining:remaining as u32,groups:groups.to_vec()});}Ok(())
 }).unwrap();
 let bytes=super::super::checkpoint::encode(&saved.unwrap()).unwrap();
 let checkpoint=super::super::checkpoint::decode(&bytes,[3;32]).unwrap();
 let actual=rebuild_resume(&seq,1e-8,100000,Some(checkpoint),|_,_,_|Ok(())).unwrap();
 assert_eq!(actual,expected);
 }
 #[test]
 fn observer_reports_only_completed_steps(){
 let a=cube(1,0);let b=cube(2,1);
 let identity=Affine::scale([1.;3]).unwrap();
 let seq=[ResolvedBrush{brush:&a,operation:Operation::Union,transform:&identity},ResolvedBrush{brush:&b,operation:Operation::Subtract,transform:&identity}];
 let mut steps=Vec::new();
 let out=rebuild_observed(&seq,1e-8,100000,|step,_,groups|{steps.push((step,groups.len()));Ok(())}).unwrap();
 assert!(out.is_empty());assert_eq!(steps,vec![(1,1),(2,0)]);
 assert!(rebuild_observed(&seq,1e-8,100000,|_,_,_|Err("checkpoint write failed")).is_err());
 }
 #[test]
 fn rebuild_order_and_edit(){
 let a=cube(1,0);let b=cube(2,1);
 let identity=Affine::scale([1.;3]).unwrap();
 let moved=Affine{linear:identity.linear,translation:[0.5,0.,0.]};
 let sequence=[ResolvedBrush{brush:&a,operation:Operation::Union,transform:&identity},ResolvedBrush{brush:&b,operation:Operation::Subtract,transform:&moved}];
 let out=rebuild(&sequence,1e-8,100000).unwrap();
 assert!(!out.is_empty());
 assert!(rebuild(&sequence,1e-8,24).is_err());
 assert!(super::super::mesh::prepare_solid_meshes(&out,1e-8,None,100000).is_ok());
 assert!(rebuild(&[ResolvedBrush{brush:&b,operation:Operation::Union,transform:&identity},ResolvedBrush{brush:&a,operation:Operation::Union,transform:&identity}],1e-8,100000).is_err());
 assert_eq!(a.polygons[0].vertices[0],[0.;3]);
 }
}

#[cfg(test)]
#[test]
fn separated_groups_preserve_ordered_boolean_semantics(){
 use super::csg::Operation;
 // The existing cube tests exercise the common rebuild path; verify disjoint
 // bounds directly with a minimal pair of polygons.
 let mk=|x:f64| Polygon{vertices:vec![[x,0.,0.],[x+1.,0.,0.],[x,1.,0.]],surface:super::polygon::Surface{brush_ref:1,polygon_index:0,material_ref:0,flags:0,base:[0.;3],normal:[0.,0.,1.],texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}};
 assert!(super::csg::separated_bounds(&[mk(0.)],&[mk(2.)],1e-8));
 assert!(!super::csg::separated_bounds(&[mk(0.)],&[mk(1.)],1e-8));
}
