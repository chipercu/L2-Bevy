use super::{polygon::Polygon,tree::{Node,build}};
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Operation { Union, Subtract, Intersect }
/// Prepare a bounded partition tree for a solid. Boolean clipping and orientation
/// reversal are intentionally not exposed until solid validation is implemented.
pub fn prepare_solid(polygons:Vec<Polygon>,epsilon:f64,budget:usize)->Result<Option<Box<Node>>, &'static str>{
 let mut budget=budget;
 build(polygons,epsilon,128,&mut budget)
}

/// Experimental boolean operations on caller-validated closed outward-oriented solids.
/// Does not yet validate manifold topology or repair T-junctions.
pub fn boolean(a:Vec<Polygon>,b:Vec<Polygon>,op:Operation,epsilon:f64,mut budget:usize)->Result<Vec<Polygon>, &'static str>{
 if !epsilon.is_finite() || epsilon<=0.0{return Err("invalid epsilon");}
 if !a.iter().chain(&b).all(|p|p.validate_convex(epsilon)){return Err("invalid input polygon");}
 if a.is_empty() || b.is_empty(){return Ok(match op{Operation::Union=>a.into_iter().chain(b).collect(),Operation::Subtract=>a,Operation::Intersect=>Vec::new()});}
 let mut a=build(a,epsilon,128,&mut budget)?.ok_or("empty A")?;
 let mut b=build(b,epsilon,128,&mut budget)?.ok_or("empty B")?;
 match op {
 Operation::Union=>{
 a.clip_to(&b,epsilon,&mut budget)?;
 b.clip_to(&a,epsilon,&mut budget)?;
 b.invert();b.clip_to(&a,epsilon,&mut budget)?;b.invert();
 }
 Operation::Subtract=>{
 a.invert();a.clip_to(&b,epsilon,&mut budget)?;
 b.clip_to(&a,epsilon,&mut budget)?;
 b.invert();b.clip_to(&a,epsilon,&mut budget)?;b.invert();
 }
 Operation::Intersect=>{
 a.invert();b.clip_to(&a,epsilon,&mut budget)?;
 b.invert();a.clip_to(&b,epsilon,&mut budget)?;
 b.clip_to(&a,epsilon,&mut budget)?;
 }
 }
 let mut out=a.into_polygons();out.extend(b.into_polygons());
 if op!=Operation::Union{for p in &mut out{p.flip();}}
 Ok(out)
}
