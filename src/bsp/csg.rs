use super::{polygon::Polygon,tree::{Node,build}};
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Operation { Union, Subtract, Intersect }
/// Prepare a bounded partition tree for a solid. Boolean clipping and orientation
/// reversal are intentionally not exposed until solid validation is implemented.
pub fn prepare_solid(polygons:Vec<Polygon>,epsilon:f64,budget:usize)->Result<Option<Box<Node>>, &'static str>{
 let mut budget=budget;
 build(polygons,epsilon,128,&mut budget)
}
