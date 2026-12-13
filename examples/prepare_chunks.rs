//! Run from repository root: cargo run --locked --example prepare_chunks
use l2_bevy::terrain::{
    chunk::{CELLS, Window}, chunk_asset, format::Heightfield,
    reference::{self, GeometryOptions, REFERENCE_ORIGIN}, seam, surface,
};
use std::{fs, io, path::Path};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid reference terrain")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let regions = ["17_22", "17_23"];
    let fields = regions.iter().map(|region| {
        let bytes = fs::read(format!("assets/world/regions/{region}/height.bin"))?;
        Heightfield::decode(&bytes).map_err(|_| invalid())
    }).collect::<Result<Vec<_>, _>>()?;
    let options = GeometryOptions { apply_yaw: false, show_hidden: false };
    let mut parts = fields.iter().map(|h| {
        reference::build_with(h, REFERENCE_ORIGIN, options).ok_or_else(invalid)
    }).collect::<Result<Vec<_>, _>>()?;
    if let Some(mesh) = seam::build_all(&fields, REFERENCE_ORIGIN, options) {
        parts.push(mesh);
    }
    surface::unify(&mut parts);
    let output = Path::new("assets/world/prepared-v1");
    fs::create_dir_all(output)?;
    let mut records = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        let region = regions[i];
        fs::create_dir_all(output.join(region))?;
        for tile in Window::catalog(field, options) {
            let mesh = tile.mesh(field, &parts[i].normals, options);
            let bytes = chunk_asset::encode(&mesh).ok_or_else(invalid)?;
            let x = tile.x / CELLS;
            let y = tile.y / CELLS;
            let path = format!("{region}/{x}_{y}.l2c");
            fs::write(output.join(&path), &bytes)?;
            records.push(format!(
                r#"{{"region":"{region}","x":{x},"y":{y},"path":"{path}","bytes":{},"triangles":{}}}"#,
                bytes.len(), mesh.indices.len()/3
            ));
        }
    }
    let manifest = format!(
        "{{\"schema\":1,\"yaw\":false,\"hidden\":false,\"stitch\":true,\"lod\":0,\"chunks\":[\n{}\n]}}\n",
        records.join(",\n")
    );
    fs::write(output.join("manifest.json"), manifest)?;
    println!("Prepared {} chunks in {}", records.len(), output.display());
    Ok(())
}
