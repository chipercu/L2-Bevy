use super::{polygon::Polygon,triangulation::boundary_fan};
/// Caller selects solid surfaces; legacy collision flags are not interpreted here.
pub fn convex_triangles(p:&Polygon)->Option<Vec<[[f64;3];3]>>{
 let (vertices,triangles)=boundary_fan(p,1e-8)?;
 Some(triangles.into_iter().map(|t|t.map(|i|vertices[i as usize])).collect())
}

/// Derived static triangle queries. Inclusion is explicit, never inferred from material flags.
#[derive(Clone,Copy,Debug)]
pub struct Triangle{pub vertices:[[f64;3];3],pub material:i32}
#[derive(Clone,Copy,Debug)]
pub struct Hit{pub distance:f64,pub triangle:usize,pub material:i32,pub position:[f64;3]}
#[derive(Debug)]
struct Node{bounds:[[f64;3];2],range:std::ops::Range<usize>,children:Option<[usize;2]>}
pub struct CollisionMesh{triangles:Vec<Triangle>,order:Vec<usize>,nodes:Vec<Node>}
fn sub(a:[f64;3],b:[f64;3])->[f64;3]{std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:[f64;3],b:[f64;3])->f64{(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
impl CollisionMesh{
 pub fn from_meshes(meshes:&super::edit::RebuiltMeshes,include:impl Fn(i32)->bool,limit:usize)->Result<Self,&'static str>{
 let mut triangles=Vec::new();
 for (&material,m) in meshes{
 if !include(material){continue;}
 if m.indices.len()%3!=0{return Err("invalid indices");}
 for t in m.indices.chunks_exact(3){
 if triangles.len()>=limit.min(1_000_000){return Err("collision triangle limit");}
 let mut vertices=[[0.;3];3];
 for (v,&i) in vertices.iter_mut().zip(t){*v=m.positions.get(i as usize).ok_or("invalid index")?.map(f64::from);}
 if !vertices.iter().flatten().all(|v|v.is_finite()){return Err("invalid vertex");}
 let n=cross(sub(vertices[1],vertices[0]),sub(vertices[2],vertices[0]));
 if dot(n,n)==0.{return Err("degenerate collision triangle");}
 triangles.push(Triangle{vertices,material});
 }}
 let mut out=Self{order:(0..triangles.len()).collect(),triangles,nodes:Vec::new()};
 if !out.order.is_empty(){out.build(0,out.order.len());}Ok(out)
 }
 pub fn len(&self)->usize{self.triangles.len()}
 pub fn is_empty(&self)->bool{self.triangles.is_empty()}
 fn build(&mut self,start:usize,end:usize)->usize{
 let mut bounds=[[f64::INFINITY;3],[f64::NEG_INFINITY;3]];
 for &id in &self.order[start..end]{for p in self.triangles[id].vertices{for a in 0..3{bounds[0][a]=bounds[0][a].min(p[a]);bounds[1][a]=bounds[1][a].max(p[a]);}}}
 let id=self.nodes.len();self.nodes.push(Node{bounds,range:start..end,children:None});
 if end-start>8{
 let axis=(0..3).max_by(|&a,&b|(bounds[1][a]-bounds[0][a]).total_cmp(&(bounds[1][b]-bounds[0][b]))).unwrap();
 let triangles=&self.triangles;
 self.order[start..end].sort_unstable_by(|&a,&b|{
 let center=|i:usize|triangles[i].vertices.iter().map(|p|p[axis]).sum::<f64>();
 center(a).total_cmp(&center(b)).then(a.cmp(&b))
 });
 let mid=start+(end-start)/2;let left=self.build(start,mid);let right=self.build(mid,end);self.nodes[id].children=Some([left,right]);
 }id
 }
 /// Two-sided nearest ray hit, normalized direction, bounded traversal. Budget exhaustion is an error, not a miss.
 pub fn raycast(&self,origin:[f64;3],direction:[f64;3],max:f64,mut budget:usize)->Result<Option<Hit>,&'static str>{
 let len=direction[0].hypot(direction[1]).hypot(direction[2]);
 if !origin.iter().all(|v|v.is_finite())||!len.is_finite()||len==0.||!max.is_finite()||max<0.{return Err("invalid ray");}
 let d=direction.map(|v|v/len);let mut best:Option<Hit>=None;
 let mut stack=Vec::new();if !self.nodes.is_empty(){stack.push(0);}
 while let Some(id)=stack.pop(){
 budget=budget.checked_sub(1).ok_or("collision query budget")?;
 let node=&self.nodes[id];let cap=best.map_or(max,|h|h.distance);
 if !slab(node.bounds,origin,d,cap){continue;}
 if let Some([a,b])=node.children{stack.push(b);stack.push(a);continue;}
 for &i in &self.order[node.range.clone()]{
 budget=budget.checked_sub(1).ok_or("collision query budget")?;
 let t=&self.triangles[i];let [a,b,c]=t.vertices;let e=sub(b,a);let f=sub(c,a);let p=cross(d,f);let det=dot(e,p);
 if det.abs()<=1e-12*dot(e,e).sqrt()*dot(f,f).sqrt(){continue;}
 let s=sub(origin,a);let u=dot(s,p)/det;if !(0. ..=1.).contains(&u){continue;}
 let q=cross(s,e);let v=dot(d,q)/det;if v<0.||u+v>1.{continue;}
 let distance=dot(f,q)/det;
 if !distance.is_finite()||distance<0.||distance>max||best.is_some_and(|h|distance>h.distance||(distance==h.distance&&i>=h.triangle)){continue;}
 best=Some(Hit{distance,triangle:i,material:t.material,position:std::array::from_fn(|a|origin[a]+d[a]*distance)});
 }
 }Ok(best)
 }
}
fn slab(bounds:[[f64;3];2],o:[f64;3],d:[f64;3],max:f64)->bool{
 let(mut lo,mut hi)=(0f64,max);
 for a in 0..3{
 if d[a]==0.{if o[a]<bounds[0][a]||o[a]>bounds[1][a]{return false;}continue;}
 let x=(bounds[0][a]-o[a])/d[a];let y=(bounds[1][a]-o[a])/d[a];lo=lo.max(x.min(y));hi=hi.min(x.max(y));if lo>hi{return false;}
 }true
}
#[cfg(test)]
#[test]fn nearest_and_budget(){
 use super::{edit::RebuiltMeshes,mesh::RenderBuffers};
 let mut meshes=RebuiltMeshes::new();let mut m=RenderBuffers::default();
 for y in 0..20{let i=m.positions.len() as u32;m.positions.extend([[0.,y as f32,0.],[1.,y as f32,0.],[0.,y as f32,1.]]);m.indices.extend([i,i+1,i+2]);}
 meshes.insert(-7,m);
 let c=CollisionMesh::from_meshes(&meshes,|_|true,20).unwrap();
 let h=c.raycast([0.2,25.,0.2],[0.,-2.,0.],30.,100).unwrap().unwrap();assert_eq!(h.distance,6.);assert_eq!(h.material,-7);
 assert!(c.raycast([2.,25.,2.],[0.,-1.,0.],30.,100).unwrap().is_none());
 assert!(c.raycast([0.2,25.,0.2],[0.,-1.,0.],30.,0).is_err());
 assert!(CollisionMesh::from_meshes(&meshes,|_|false,0).unwrap().is_empty());
}
