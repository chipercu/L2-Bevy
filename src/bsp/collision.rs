use super::{polygon::Polygon,triangulation::boundary_fan};
/// Caller selects solid surfaces; legacy collision flags are not interpreted here.
pub fn convex_triangles(p:&Polygon)->Option<Vec<[[f64;3];3]>>{
 let (vertices,triangles)=boundary_fan(p,1e-8)?;
 Some(triangles.into_iter().map(|t|t.map(|i|vertices[i as usize])).collect())
}
