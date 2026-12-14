//! Standalone diagnostic: rustc --edition=2024 tools/bsp-diagnose.rs -o bsp-diagnose
#![allow(dead_code)]
#[path="../src/bsp/mod.rs"] mod bsp;
use std::io::Write;
fn main()->Result<(),Box<dyn std::error::Error>>{
 let a:Vec<_>=std::env::args().collect();
 if a.len()!=3{return Err("usage: bsp-diagnose geometry.bsp1 new.tsv".into());}
 if std::fs::metadata(&a[1])?.len()>64*1024*1024{return Err("input limit".into());}
 let brushes=bsp::import::decode_geometry(&std::fs::read(&a[1])?)?;
 let mut out=std::fs::OpenOptions::new().write(true).create_new(true).open(&a[2])?;
 writeln!(out,"ref\torder\tpolygons\traw_operation\tstatus\tsigned_volume_ue3\tstrict_faces")?;
 for b in &brushes{
 let op=b.raw_operation.map(|v|v.to_string()).unwrap_or_else(||"null".into());
 let (status,volume,faces)=if b.polygons.len()==1{
 ("single-surface".to_string(),"-".into(),0)
 }else{
 match bsp::repair::strict_candidate(&b.polygons,1e-8,None,100_000){
 Ok(q)=>match bsp::repair::signed_volume(&q){
 Ok(v)=>(if v>0.{"positive-volume"}else if v<0.{"negative-volume"}else{"zero-volume"}.into(),v.to_string(),q.len()),
 Err(e)=>(e.into(),"-".into(),q.len())
 },
 Err(e)=>(e.into(),"-".into(),0)
 }
 };
 writeln!(out,"{}\t{}\t{}\t{}\t{}\t{}\t{}",b.source_ref,b.order_index,b.polygons.len(),op,status,volume,faces)?;
 }
 out.flush()?;
 println!("Diagnosed {} brushes; no source changes",brushes.len());Ok(())
}
