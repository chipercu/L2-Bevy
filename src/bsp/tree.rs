use super::{plane::Plane,polygon::{Polygon,PolygonSplit}};
pub struct Node {pub plane:Plane,pub coplanar:Vec<Polygon>,pub front:Option<Box<Node>>,pub back:Option<Box<Node>>}
/// Bounded partition tree; input must be validated convex polygons.
pub fn build(mut polygons:Vec<Polygon>,epsilon:f64,depth:usize,budget:&mut usize)->Result<Option<Box<Node>>, &'static str>{
 if polygons.is_empty(){return Ok(None);}
 if depth==0 || depth>128 || *budget<polygons.len(){return Err("BSP budget exceeded");}
 *budget-=polygons.len();
 let first=polygons.pop().unwrap();
 let plane=Plane::from_point_normal(*first.vertices.first().ok_or("empty polygon")?,first.surface.normal).ok_or("invalid plane")?;
 if !first.vertices.iter().all(|&v|plane.classify(v,epsilon)==Some(super::plane::Side::Coplanar)){return Err("invalid splitter polygon");}
 let(mut coplanar,mut front,mut back)=(vec![first],Vec::new(),Vec::new());
 for p in polygons {match p.split(&plane,epsilon).ok_or("invalid split")?{
 PolygonSplit::Front=>front.push(p),PolygonSplit::Back=>back.push(p),PolygonSplit::Coplanar=>coplanar.push(p),
 PolygonSplit::Spanning{front:f,back:b}=>{front.push(f);back.push(b);}
 }}
 Ok(Some(Box::new(Node{plane,coplanar,front:build(front,epsilon,depth-1,budget)?,back:build(back,epsilon,depth-1,budget)?})))
}

impl Node {
    pub fn invert(&mut self) {
        self.plane = self.plane.flipped();
        for p in &mut self.coplanar { p.flip(); }
        if let Some(n)=&mut self.front { n.invert(); }
        if let Some(n)=&mut self.back { n.invert(); }
        std::mem::swap(&mut self.front,&mut self.back);
    }
}
