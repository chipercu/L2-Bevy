//! Explicit collision residency. Missing indexed chunks are unknown, not empty.
use super::{collision::{CollisionMesh,Hit},chunk_index::Index,spatial::Cell};
use std::collections::BTreeMap;
pub enum Query{Unknown(Vec<Cell>),Known(Option<(Cell,Hit)>)}
pub struct CollisionWorld{index:Index,resident:BTreeMap<Cell,CollisionMesh>}
impl CollisionWorld{
 pub fn new(index:Index)->Self{Self{index,resident:BTreeMap::new()}}
 pub fn insert(&mut self,id:Cell,mesh:CollisionMesh)->Result<(),&'static str>{
 if !self.index.contains_key(&id){return Err("unknown cell");}
 self.resident.insert(id,mesh);Ok(())
 }
 pub fn remove(&mut self,id:Cell){self.resident.remove(&id);}
 pub fn ground(&self,origin:[f64;3],distance:f64,budget_per_chunk:usize)->Result<Query,&'static str>{
 if !origin.iter().all(|v|v.is_finite())||!distance.is_finite()||distance<0.{return Err("invalid query");}
 let bottom=origin[1]-distance;if !bottom.is_finite(){return Err("query overflow");}
 let relevant:Vec<_>=self.index.iter().filter(|(_,b)|[0,2].into_iter().all(|a|origin[a]>=f64::from(b[0][a])&&origin[a]<=f64::from(b[1][a]))&&origin[1]>=f64::from(b[0][1])&&bottom<=f64::from(b[1][1])).map(|(&id,_)|id).collect();
 let missing:Vec<_>=relevant.iter().filter(|id|!self.resident.contains_key(id)).copied().collect();
 if !missing.is_empty(){return Ok(Query::Unknown(missing));}
 let mut best:Option<(Cell,Hit)>=None;
 for id in relevant{if let Some(h)=self.resident[&id].raycast(origin,[0.,-1.,0.],distance,budget_per_chunk)?{
 if best.as_ref().is_none_or(|(_,old)|h.distance<old.distance){best=Some((id,h));}
 }}
 Ok(Query::Known(best))
 }
}
#[cfg(test)]
#[test]fn missing_is_not_empty(){
 let id=Cell(0,0);let mut index=Index::new();index.insert(id,[[0.;3],[2.;3]]);
 let mut world=CollisionWorld::new(index);
 assert!(matches!(world.ground([1.,3.,1.],4.,10).unwrap(),Query::Unknown(v) if v==vec![id]));
 world.insert(id,CollisionMesh::from_meshes(&Default::default(),|_|true,0).unwrap()).unwrap();
 assert!(matches!(world.ground([1.,3.,1.],4.,10).unwrap(),Query::Known(None)));
 world.remove(id);assert!(matches!(world.ground([1.,3.,1.],4.,10).unwrap(),Query::Unknown(_)));
}

pub enum CapsuleQuery{Unknown(Vec<Cell>),Known(Vec<(Cell,super::collision::Contact)>)}
impl CollisionWorld{
 pub fn capsule(&self,center:[f64;3],half:f64,radius:f64,budget_per_chunk:usize)->Result<CapsuleQuery,&'static str>{
 if !center.iter().all(|v|v.is_finite())||!half.is_finite()||half<0.||!radius.is_finite()||radius<=0.{return Err("invalid capsule");}
 let e=[radius,half+radius,radius];
 if !(0..3).all(|i|(center[i]+e[i]).is_finite()&&(center[i]-e[i]).is_finite()){return Err("capsule overflow");}
 let relevant:Vec<_>=self.index.iter().filter(|(_,b)|(0..3).all(|i|center[i]+e[i]>=f64::from(b[0][i])&&center[i]-e[i]<=f64::from(b[1][i]))).map(|(&id,_)|id).collect();
 let missing:Vec<_>=relevant.iter().filter(|id|!self.resident.contains_key(id)).copied().collect();
 if !missing.is_empty(){return Ok(CapsuleQuery::Unknown(missing));}
 let mut contacts=Vec::new();
 for id in relevant{contacts.extend(self.resident[&id].capsule_contacts(center,half,radius,budget_per_chunk)?.into_iter().map(|c|(id,c)));}
 Ok(CapsuleQuery::Known(contacts))
 }
}
