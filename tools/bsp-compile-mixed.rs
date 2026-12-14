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
 let a:Vec<_>=std::env::args().collect();
 if !(a.len()==7||a.len()==8)||a[6]!="--experimental"||(a.len()==8&&a[7]!="--repair-source"){return Err("usage: bsp_compile_mixed geometry.bsp1 reviewed.bse1 operations.bin roles.bin new-directory --experimental [--repair-source]".into());}
 let out=Path::new(&a[5]);if out.exists(){return Err("destination exists".into());}
 let m=compile::compile_mixed_with_repair(&read(&a[1],64*1024*1024)?,&read(&a[2],1_000_064)?,&read(&a[3],10_000)?,&read(&a[4],10_000)?,10_000_000,50_000_000,a.len()==8)?;
 let solids=mesh_wire::encode(&m.solids)?;let surfaces=mesh_wire::encode(&m.surfaces)?;
 fs::create_dir(out)?;
 for (name,bytes) in [("solids.bsm1",solids),("surfaces.bsm1",surfaces)]{fs::OpenOptions::new().write(true).create_new(true).open(out.join(name))?.write_all(&bytes)?;}
 fs::OpenOptions::new().write(true).create_new(true).open(out.join("EXPERIMENTAL_COMPLETE"))?.write_all(b"Independent surfaces are not CSG-clipped or collision-approved.\n")?;
 Ok(())
}
