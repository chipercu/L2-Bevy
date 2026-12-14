//! Offline compiler using the same core as the browser worker.
use l2_bevy::bsp::{compile, mesh_wire};
use std::{fs, io::Write};
fn read(p: &str, max: u64) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if fs::metadata(p)?.len() > max {
        return Err("input limit".into());
    }
    Ok(fs::read(p)?)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args().collect();
    if a.len() != 5 {
        return Err(
            "usage: bsp_compile geometry.bsp1 reviewed.bse1 operations.bin new.bsm1".into(),
        );
    }
    let geometry = read(&a[1], 64 * 1024 * 1024)?;
    let overlay = read(&a[2], 1_000_064)?;
    let ops = read(&a[3], 10_000)?;
    let meshes = compile::compile(&geometry, &overlay, &ops, 10_000_000, 50_000_000)?;
    let bytes = mesh_wire::encode(&meshes)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&a[4])?
        .write_all(&bytes)?;
    println!("{} material batches, {} bytes", meshes.len(), bytes.len());
    Ok(())
}
