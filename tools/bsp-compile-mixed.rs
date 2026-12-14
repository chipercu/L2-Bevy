//! Offline diagnostic only; keep outputs outside published assets.
#![allow(dead_code)]
#[path="../src/bsp/mod.rs"] mod bsp;
use bsp::{compile,mesh_wire};
use std::{fs,io::Write,path::Path};
fn read(p:&str,max:u64)->Result<Vec<u8>,Box<dyn std::error::Error>>{
 if fs::metadata(p)?.len()>max{return Err("input limit".into());}
 let b=fs::read(p)?;if b.len() as u64>max{return Err("input limit".into());}Ok(b)
}
fn main()->Result<(),Box<dyn std::error::Error>>{
 let mut a:Vec<_>=std::env::args().collect();
 let budget:u32=match std::env::var("L2_BSP_DIAGNOSTIC_BUDGET"){Ok(v)=>v.parse()?,Err(std::env::VarError::NotPresent)=>10_000_000,Err(e)=>return Err(e.into())};
 if !(1..=100_000_000).contains(&budget){return Err("diagnostic budget limits".into());}
 if a.len()==4&&a[1]=="--inspect-brush"{
 let id:i32=a[3].parse()?;
 let brushes=bsp::import::decode_geometry(&read(&a[2],64*1024*1024)?)?;
 let b=brushes.iter().find(|b|b.source_ref==id).ok_or("brush not found")?;
 println!("SOURCE UE units: brush={} order={} raw_operation={:?} polygons={}",b.source_ref,b.order_index,b.raw_operation,b.polygons.len());
 for p in &b.polygons{
 println!("surface {:?}; vertices={:?}",p.surface,p.vertices);
 }
 match bsp::repair::open_contours(&b.polygons,100_000){
 Ok(loops)=>{println!("exact open contours: {}",loops.len());for (i,p) in loops.iter().enumerate(){println!("contour {i}: {:?}",p);}},
 Err(e)=>println!("exact contour inspection rejected: {e}")
 }
 return Ok(());
 }
 if a.len()==4&&a[1]=="--validate-cap"{
 let bytes=read(&a[3],4096)?;
 let surface=parse_cap(std::str::from_utf8(&bytes)?)?;
 let brushes=bsp::import::decode_geometry(&read(&a[2],64*1024*1024)?)?;
 let b=brushes.iter().find(|b|b.source_ref==surface.brush_ref).ok_or("brush not found")?;
 let q=bsp::repair::reviewed_cap_candidate(&b.polygons,&surface,1e-8,0.0001,100_000)?;
 println!("brush {}: source polygons {}, repaired polygons {}, volume {}, closed {}",b.source_ref,b.polygons.len(),q.len(),bsp::repair::signed_volume(&q)?,bsp::csg::validate_closed_edges(&q,1e-8));
 return Ok(());
 }
 let cap=if a.len()>=2&&a[a.len()-2]=="--reviewed-cap"{
 let path=a.pop().unwrap();a.pop();
 let bytes=read(&path,4096)?;
 Some(parse_cap(std::str::from_utf8(&bytes)?)?)
 }else{None};
 if cap.is_some()&&(a.len()!=8||a[7]!="--repair-source"){return Err("reviewed cap requires --repair-source without checkpoints".into());}
 if !(a.len()==7||a.len()==8||a.len()==11||a.len()==12)||a[6]!="--experimental"||(a.len()>=8&&a[7]!="--repair-source"){return Err("usage: bsp_compile_mixed geometry.bsp1 reviewed.bse1 operations.bin roles.bin new-directory --experimental [--repair-source] [--reviewed-cap file (no checkpoints)]".into());}
 let out=Path::new(&a[5]);if out.exists(){return Err("destination exists".into());}
 let mut identity=[0u8;32];
 let mut resume=None;
 if a.len()>=11&&budget!=10_000_000{return Err("custom budget requires no checkpoints".into());}
 if a.len()>=11{
 if a[8]!="--checkpoint"||a[9].len()!=64||!a[9].is_ascii(){return Err("invalid checkpoint arguments".into());}
 for (i,x) in identity.iter_mut().enumerate(){*x=u8::from_str_radix(&a[9][2*i..2*i+2],16)?;}
 fs::create_dir_all(&a[10])?;
 if a.len()==12{resume=Some(bsp::checkpoint::decode(&read(&a[11],64*1024*1024)?,identity)?);}
 }
 let m=compile::compile_mixed_observed_with_cap(&read(&a[1],64*1024*1024)?,&read(&a[2],1_000_064)?,&read(&a[3],10_000)?,&read(&a[4],10_000)?,budget,50_000_000,a.len()>=8,resume,cap.as_ref(),|step,remaining,groups|{
 if a.len()<11||step%10!=0{return Ok(());}
 let c=bsp::checkpoint::Checkpoint{identity,step:step as u32,remaining:remaining as u32,groups:groups.to_vec()};
 let bytes=bsp::checkpoint::encode(&c)?;
 let dir=Path::new(&a[10]);let final_path=dir.join(format!("step-{step:05}.bsc1"));
 if final_path.exists(){return Err("checkpoint already exists");}
 let tmp=dir.join(format!("step-{step:05}.tmp"));
 let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|_|"checkpoint create failed")?;
 f.write_all(&bytes).and_then(|_|f.sync_all()).map_err(|_|"checkpoint write failed")?;drop(f);
 fs::rename(&tmp,&final_path).map_err(|_|"checkpoint rename failed")?;
 eprintln!("CSG checkpoint saved: {}",final_path.display());Ok(())
 })?;
 let solids=mesh_wire::encode(&m.solids)?;let surfaces=mesh_wire::encode(&m.surfaces)?;
 fs::create_dir(out)?;
 for (name,bytes) in [("solids.bsm1",solids),("surfaces.bsm1",surfaces)]{fs::OpenOptions::new().write(true).create_new(true).open(out.join(name))?.write_all(&bytes)?;}
 fs::OpenOptions::new().write(true).create_new(true).open(out.join("EXPERIMENTAL_COMPLETE"))?.write_all(b"Independent surfaces are not CSG-clipped or collision-approved.\n")?;
 Ok(())
}

 // Strict whitespace-separated record: IDs, flags, base, U, V.
 // Normal is derived from the reviewed contour, not supplied by the file.
 fn parse_cap(s:&str)->Result<bsp::polygon::Surface,Box<dyn std::error::Error>>{
 let t:Vec<_>=s.split_whitespace().collect();
 if t.len()!=13{return Err("cap requires brush_ref polygon_index material_ref flags base[3] texture_u[3] texture_v[3]".into());}
 let mut v=[0_f64;9];
 for (x,t) in v.iter_mut().zip(&t[4..]){*x=t.parse()?;if !x.is_finite(){return Err("nonfinite cap attribute".into());}}
 Ok(bsp::polygon::Surface{brush_ref:t[0].parse()?,polygon_index:t[1].parse()?,material_ref:t[2].parse()?,flags:t[3].parse()?,base:[v[0],v[1],v[2]],normal:[0.;3],texture_u:[v[3],v[4],v[5]],texture_v:[v[6],v[7],v[8]]})
 }

 #[cfg(test)]
 #[test]
 fn cap_descriptor_validation(){
 let s=parse_cap("78 54 -9 0 0 0 0 1 0 0 0 1 0").unwrap();
 assert_eq!((s.brush_ref,s.polygon_index,s.material_ref),(78,54,-9));
 assert_eq!(s.texture_u,[1.,0.,0.]);
 assert_eq!(s.texture_v,[0.,1.,0.]);
 assert!(parse_cap("78 54").is_err());
 assert!(parse_cap("78 54 -9 0 NaN 0 0 1 0 0 0 1 0").is_err());
 assert!(parse_cap("78 -1 -9 0 0 0 0 1 0 0 0 1 0").is_err());
 }
