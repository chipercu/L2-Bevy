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
 if !q.validate_convex(epsilon){return Err("invalid transformed polygon");}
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
