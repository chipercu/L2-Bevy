use super::polygon::Polygon;
/// Subdivide edges at existing vertices. Does not move vertices or alter UV basis.
/// Exact collinearity only; tolerance-based welding is a separate operation.
pub fn subdivide_edges(polygons:&[Polygon],mut budget:usize)->Result<Vec<Polygon>, &'static str>{
 let points:Vec<_>=polygons.iter().flat_map(|p|p.vertices.iter().copied()).collect();
 if !points.iter().flatten().all(|x|x.is_finite()){return Err("nonfinite vertex");}
 let mut out=Vec::new();
 for p in polygons{
  if p.vertices.len()<3{return Err("invalid polygon");}
  let mut q=p.clone();q.vertices.clear();
  for i in 0..p.vertices.len(){
   let a=p.vertices[i];let b=p.vertices[(i+1)%p.vertices.len()];
   let e:[f64;3]=std::array::from_fn(|k|b[k]-a[k]);
   let axis=(0..3).max_by(|&i,&j|e[i].abs().total_cmp(&e[j].abs())).unwrap();
   if e[axis]==0. || !e.iter().all(|x|x.is_finite()){return Err("invalid edge");}
   if budget<points.len(){return Err("repair budget exceeded");}budget-=points.len();
   let mut cuts=Vec::new();
   for &v in &points{
    let t=(v[axis]-a[axis])/e[axis];
    if t>0. && t<1. && (0..3).all(|k|a[k]+t*e[k]==v[k]){cuts.push((t,v));}
   }
   cuts.sort_by(|a,b|a.0.total_cmp(&b.0));cuts.dedup_by(|a,b|a.1==b.1);
   q.vertices.push(a);q.vertices.extend(cuts.into_iter().map(|(_,v)|v));
  }
  out.push(q);
 }
 Ok(out)
}
#[cfg(test)]
mod tests{
 use super::*;
 use super::super::polygon::Surface;
 fn poly(vertices:Vec<[f64;3]>)->Polygon{Polygon{vertices,surface:Surface{brush_ref:1,polygon_index:0,material_ref:-1,flags:0,base:[0.;3],normal:[0.,0.,1.],texture_u:[1.,0.,0.],texture_v:[0.,1.,0.]}}}
 #[test]
 fn welding_is_bounded_and_preserves_input(){
 let a=poly(vec![[0.,0.,0.],[2.,0.,0.],[0.,2.,0.]]);
 let b=poly(vec![[0.0001,0.,0.],[0.,-2.,0.],[2.,-2.,0.]]);
 let input=vec![a,b];
 let out=weld_vertices(&input,0.001,1e-8,1000).unwrap();
 assert_eq!(out[1].vertices[0],[0.;3]);
 assert_eq!(input[1].vertices[0],[0.0001,0.,0.]);
 assert_eq!(out[1].surface,input[1].surface);
 assert!(weld_vertices(&input,0.001,1e-8,0).is_err());
 assert!(weld_vertices(&input,3.,1e-8,1000).is_err());
 assert_eq!(weld_vertices(&input,0.001,1e-8,1000).unwrap(),out);
 }
 #[test]
 fn inserts_existing_midpoint_without_moving_geometry(){
 let a=poly(vec![[0.,0.,0.],[2.,0.,0.],[0.,2.,0.]]);
 let b=poly(vec![[1.,0.,0.],[0.,-1.,0.],[2.,-1.,0.]]);
 let input=vec![a.clone(),b];
 let out=subdivide_edges(&input,1000).unwrap();
 assert_eq!(out[0].vertices,vec![[0.,0.,0.],[1.,0.,0.],[2.,0.,0.],[0.,2.,0.]]);
 assert_eq!(out[0].surface,a.surface);
 assert_eq!(subdivide_edges(&out,1000).unwrap(),out);
 assert!(subdivide_edges(&input,0).is_err());
 }
}

/// Snap to the first existing representative within tolerance.
/// No transitive clustering; every displacement is bounded by tolerance.
/// Reject the entire result if snapping invalidates a polygon.
pub fn weld_vertices(polygons:&[Polygon],tolerance:f64,epsilon:f64,mut budget:usize)->Result<Vec<Polygon>, &'static str>{
 if !tolerance.is_finite() || tolerance<=0. || !epsilon.is_finite() || epsilon<=0.{return Err("invalid tolerance");}
 let mut representatives:Vec<[f64;3]>=Vec::new();
 let mut out=polygons.to_vec();
 for p in &mut out {
  for v in &mut p.vertices {
   if !v.iter().all(|x|x.is_finite()){return Err("nonfinite vertex");}
   let mut found=None;
   for &r in &representatives {
    if budget==0{return Err("weld budget exceeded");}budget-=1;
    let d=(v[0]-r[0]).hypot(v[1]-r[1]).hypot(v[2]-r[2]);
    if d<=tolerance{found=Some(r);break;}
   }
   if let Some(r)=found{*v=r;}else{representatives.push(*v);}
  }
  if !p.validate_boundary(epsilon,true){return Err("welding invalidated polygon");}
 }
 Ok(out)
}
