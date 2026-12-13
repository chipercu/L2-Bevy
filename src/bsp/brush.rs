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

/// Evaluate an explicitly resolved brush sequence. No legacy enum inference.
/// Budget is per stage, not a global work limit.
pub fn rebuild(brushes:&[ResolvedBrush<'_>],epsilon:f64,stage_budget:usize)->Result<Vec<Polygon>, &'static str>{
 if !epsilon.is_finite() || epsilon<=0. || stage_budget==0{return Err("invalid rebuild limits");}
 let mut previous=None;
 let mut refs=std::collections::BTreeSet::new();
 let mut solid=Vec::new();
 for b in brushes{
 if previous.is_some_and(|i|i>=b.brush.order_index) || !refs.insert(b.brush.source_ref){return Err("invalid brush order or duplicate reference");}
 previous=Some(b.brush.order_index);
 let p=b.brush.transformed(b.transform,epsilon)?;
 if !super::csg::validate_closed_edges(&p,epsilon){return Err("open brush boundary");}
 solid=super::csg::boolean(solid,p,b.operation,epsilon,stage_budget)?;
 // Repair between stages; the next BSP build requires strict convex polygons.
 // Do not insert collinear vertices here; final mesh preparation repairs seams.
 }
 Ok(solid)
}
