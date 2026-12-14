use super::{plane::Plane,polygon::{Polygon,PolygonSplit}};
pub struct Node {pub plane:Plane,pub coplanar:Vec<Polygon>,pub front:Option<Box<Node>>,pub back:Option<Box<Node>>}
/// Bounded partition tree; input must be validated convex polygons.
pub fn build(mut polygons:Vec<Polygon>,epsilon:f64,depth:usize,budget:&mut usize)->Result<Option<Box<Node>>, &'static str>{
 if polygons.is_empty(){return Ok(None);}
 if depth==0 || depth>128{return Err("BSP tree depth limit exceeded");}
 if *budget<polygons.len(){return Err("BSP build polygon budget exceeded");}
 *budget-=polygons.len();
 // Bounded deterministic sampling: prefer fewer splits, then balanced sides.
 let n=polygons.len();
 let mut best=n-1;
 let mut best_score=usize::MAX;
 if n>=8 && *budget>4096 {
 let mut sampling_left=(*budget/32).min(8192);
 'candidates:
 let samples=n.min(8);
 for i in 0..samples{
 let idx=i*(n-1)/(samples-1);
 let candidate=&polygons[idx];
 let Some(plane)=candidate.vertices.first().and_then(|v|Plane::from_point_normal(*v,candidate.surface.normal)) else{continue};
 let(mut front,mut back,mut split)=(0usize,0usize,0usize);
 // Sample at most 64 polygons; charge classification work to shared budget.
 let count=n.min(64);
 for j in 0..count{
 let p=&polygons[j*(n-1)/(count-1)];
 let(mut f,mut b)=(false,false);
 for &v in &p.vertices{
 if sampling_left==0{break 'candidates;}
 sampling_left-=1;*budget-=1;
 match plane.classify(v,epsilon).ok_or("invalid splitter sample")?{
 super::plane::Side::Front=>f=true,super::plane::Side::Back=>b=true,_=>{}
 }
 if f&&b{break;}
 }
 match(f,b){(true,true)=>split+=1,(true,false)=>front+=1,(false,true)=>back+=1,_=>{}}
 }
 let score=split*8+front.abs_diff(back);
 if score<best_score{best_score=score;best=idx;}
 }
 }
 let first=polygons.swap_remove(best);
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

impl Node {
    /// Keep polygons outside an oriented solid. Back leaves represent interior.
    /// Requires a valid closed, outward-oriented solid tree.
    pub fn clip_polygons(&self, polygons: Vec<Polygon>, epsilon:f64, budget:&mut usize) -> Result<Vec<Polygon>, &'static str> {
        self.clip_at(polygons,epsilon,budget,128)
    }
    fn clip_at(&self, polygons:Vec<Polygon>, epsilon:f64,budget:&mut usize,depth:usize)->Result<Vec<Polygon>, &'static str>{
        if polygons.is_empty(){return Ok(polygons);}
        if depth==0{return Err("BSP clipping depth limit exceeded");}
        if *budget<polygons.len(){return Err("BSP clipping polygon budget exceeded");}
        *budget-=polygons.len();
        let(mut front,mut back)=(Vec::new(),Vec::new());
        for p in polygons {
            match p.split(&self.plane,epsilon).ok_or("invalid clipping polygon")? {
                PolygonSplit::Front=>front.push(p),
                PolygonSplit::Back=>back.push(p),
                PolygonSplit::Coplanar=>{
                    let n=self.plane.normal();
                    let dot=(0..3).map(|i|n[i]*p.surface.normal[i]).sum::<f64>();
                    if !dot.is_finite() || dot==0.0{return Err("invalid coplanar normal");}
                    if dot>0.0{front.push(p);}else{back.push(p);}
                }
                PolygonSplit::Spanning{front:f,back:b}=>{front.push(f);back.push(b);}
            }
        }
        if let Some(n)=&self.front{front=n.clip_at(front,epsilon,budget,depth-1)?;}
        if let Some(n)=&self.back{front.extend(n.clip_at(back,epsilon,budget,depth-1)?);}
        Ok(front)
    }
    /// Return all boundary fragments, preserving their source attributes.
    pub fn into_polygons(self)->Vec<Polygon>{
        let mut out=self.coplanar;
        if let Some(n)=self.front{out.extend(n.into_polygons());}
        if let Some(n)=self.back{out.extend(n.into_polygons());}
        out
    }
}

impl Node {
    pub fn clip_to(&mut self, other:&Node,epsilon:f64,budget:&mut usize)->Result<(), &'static str>{
        self.coplanar=other.clip_polygons(std::mem::take(&mut self.coplanar),epsilon,budget)?;
        if let Some(n)=&mut self.front{n.clip_to(other,epsilon,budget)?;}
        if let Some(n)=&mut self.back{n.clip_to(other,epsilon,budget)?;}
        Ok(())
    }
}
