#![allow(dead_code)]
#[path="../src/bsp/mod.rs"] mod bsp;
fn main()->Result<(),Box<dyn std::error::Error>>{
 let a:Vec<_>=std::env::args().collect();
 if a.len()!=2{return Err("usage: bsp-inspect-failures geometry.bsp1".into());}
 if std::fs::metadata(&a[1])?.len()>64*1024*1024{return Err("input limit".into());}
 let brushes=bsp::import::decode_geometry(&std::fs::read(&a[1])?)?;
 for b in brushes{
 if b.polygons.len()<2{continue;}
 if bsp::repair::diagnose_candidate(&b.polygons,100_000).is_ok(){continue;}
 println!("BRUSH {} order {} operation {:?}",b.source_ref,b.order_index,b.raw_operation);
 for t in [0.0001,0.01]{
 match bsp::repair::combined_candidate(&b.polygons,1e-8,t,100_000){
 Ok(q)=>println!("combined {t}: volume {:?}",bsp::repair::signed_volume(&q)),
 Err(e)=>println!("combined {t}: {e}")
 }
 }
 for p in &b.polygons{println!("face {} normal {:?} vertices {:?} error {:?}",p.surface.polygon_index,p.surface.normal,p.vertices,p.boundary_error(1e-8,true));}
 }
 Ok(())
}
