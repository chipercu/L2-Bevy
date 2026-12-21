//! Run via scripts/prepare-chunks.ps1 (standalone Rust compiler, no Bevy).
use l2_world::terrain::{
    chunk::{CELLS, Window},
    chunk_asset,
    format::Heightfield,
    layers::{START_REGIONS, directory},
    lod,
    reference::{self, GeometryOptions, REFERENCE_ORIGIN},
    seam, surface,
};
use std::{fs, io, path::Path};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid reference terrain")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let started = std::time::Instant::now();
    println!("Preparing reference terrain...");
    let regions = START_REGIONS.map(|[x, y]| format!("{x}_{y}"));
    let mut sources = Vec::new();
    let fields = regions
        .iter()
        .map(|region| {
            let bytes = fs::read(format!("assets/world/regions/{region}/terrain/height.bin"))?;
            sources.push(format!(
                r#"{{"region":"{region}","bytes":{},"fingerprint":"{:016x}"}}"#,
                bytes.len(),
                chunk_asset::fingerprint(&bytes)
            ));
            Heightfield::decode(&bytes).map_err(|_| invalid())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let options = GeometryOptions {
        apply_yaw: false,
        show_hidden: false,
    };
    let mut parts = fields
        .iter()
        .map(|h| reference::build_with(h, REFERENCE_ORIGIN, options).map_err(|_| invalid()))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(mesh) = seam::build_all(&fields, REFERENCE_ORIGIN, options) {
        parts.push(mesh);
    }
    surface::unify(&mut parts);
    let mut total = 0;
    for (i, field) in fields.iter().enumerate() {
        let region = &regions[i];
        let output = Path::new("assets")
            .join(directory(START_REGIONS[i]))
            .join("chunks");
        fs::create_dir_all(&output)?;
        let mut records = Vec::new();
        println!("Preparing region {region}...");
        for tile in Window::catalog(field, options) {
            for level in 0..=3u8 {
                let mesh = lod::simplify(
                    tile.mesh(field, &parts[i].normals, options),
                    tile,
                    field,
                    level,
                );
                let bytes = chunk_asset::encode(&mesh).ok_or_else(invalid)?;
                let x = tile.x / CELLS;
                let y = tile.y / CELLS;
                let path = if level == 0 {
                    format!("{x}_{y}.l2c")
                } else {
                    format!("{x}_{y}_lod{level}.l2c")
                };
                fs::write(output.join(&path), &bytes)?;
                records.push(format!(
                r#"{{"region":"{region}","x":{x},"y":{y},"lod":{level},"path":"{path}","bytes":{},"triangles":{},"fingerprint":"{:016x}"}}"#,
                bytes.len(), mesh.indices.len()/3, chunk_asset::fingerprint(&bytes)
            ));
            }
        }
        total += records.len();
        let manifest = format!(
            "{{\"schema\":4,\"yaw\":false,\"hidden\":false,\"stitch\":true,\"lods\":[0,1,2,3],\"fingerprint_algorithm\":\"fnv1a64\",\"geometry_revision\":1,\"sources\":[{}],\"chunks\":[\n{}\n]}}\n",
            sources.join(","),
            records.join(",\n")
        );
        fs::write(output.join("manifest.json"), manifest)?;
    }
    println!(
        "Prepared {total} regional chunk variants ({:.2} s)",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
