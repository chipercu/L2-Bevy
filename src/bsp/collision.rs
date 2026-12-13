use super::{polygon::Polygon,triangulation::convex_fan};
/// Caller selects solid surfaces; legacy collision flags are not interpreted here.
pub fn convex_triangles(p:&Polygon)->Option<Vec<[[f64;3];3]>>{
 if !p.vertices.iter().flatten().all(|x|x.is_finite()){return None;}
 Some(convex_fan(p.vertices.len())?.into_iter().map(|t|t.map(|i|p.vertices[i as usize])).collect())
}
