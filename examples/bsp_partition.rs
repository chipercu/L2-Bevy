//! Offline derived geometry publisher; never overwrites an existing directory.
use l2_bevy::bsp::{mesh_wire, spatial};
use std::{fs, io::Write, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 {
        return Err("usage: bsp_partition input.bsm1 new-directory cell-size-m".into());
    }
    let size: f64 = args[3].parse()?;
    if fs::metadata(&args[1])?.len() > 64 * 1024 * 1024 {
        return Err("input limit".into());
    }
    let chunks = spatial::partition(&mesh_wire::decode(&fs::read(&args[1])?)?, size, 1_000_000)?;
    let dir = Path::new(&args[2]);
    fs::create_dir(dir)?;
    let mut index = String::from("BSI1\n");
    for (id, chunk) in chunks {
        let bytes = mesh_wire::encode(&chunk.meshes)?;
        let name = format!("{}_{}.bsm1", id.0, id.1);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(name))?
            .write_all(&bytes)?;
        let [a, b] = chunk.bounds;
        index.push_str(&format!(
            "{} {} {} {} {} {} {} {}\n",
            id.0, id.1, a[0], a[1], a[2], b[0], b[1], b[2]
        ));
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join("index.bsi1"))?
        .write_all(index.as_bytes())?;
    Ok(())
}
