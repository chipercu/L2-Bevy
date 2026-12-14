use l2_bevy::bsp::{collision::CollisionMesh, mesh_wire};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args().collect();
    if a.len() != 9 {
        return Err("usage: bsp_collision input.bsm1 ox oy oz dx dy dz max-distance (diagnostic all surfaces)".into());
    }
    if std::fs::metadata(&a[1])?.len() > 64 * 1024 * 1024 {
        return Err("input limit".into());
    }
    let m = mesh_wire::decode(&std::fs::read(&a[1])?)?;
    let c = CollisionMesh::from_meshes(&m, |_| true, 1_000_000)?;
    let v = a[2..]
        .iter()
        .map(|s| s.parse::<f64>())
        .collect::<Result<Vec<_>, _>>()?;
    println!(
        "triangles: {}; hit: {:?}",
        c.len(),
        c.raycast([v[0], v[1], v[2]], [v[3], v[4], v[5]], v[6], 2_000_000)?
    );
    Ok(())
}
