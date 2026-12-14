fn request(
    overlay: &[u8],
    operations: &[u8],
    budget: u32,
    repair_budget: u32,
) -> Result<
    (
        Vec<super::placement::Placement>,
        Vec<(i32, super::csg::Operation)>,
        [f64; 3],
    ),
    &'static str,
> {
    use super::{csg::Operation, placement::Placement, transform::Affine};
    if overlay.len() < 64 || &overlay[..4] != b"BSE1" {
        return Err("invalid overlay");
    }
    let count = u32::from_le_bytes(overlay[60..64].try_into().unwrap()) as usize;
    if count > 10000
        || overlay.len() != 64 + 100 * count
        || operations.len() != count
        || budget > 10_000_000
        || repair_budget > 50_000_000
    {
        return Err("request limits");
    }
    let mut origin = [0.; 3];
    for (v, b) in origin.iter_mut().zip(overlay[36..60].chunks_exact(8)) {
        *v = f64::from_le_bytes(b.try_into().unwrap());
    }
    let mut placements = Vec::new();
    let mut ops = Vec::new();
    for (row, &op) in overlay[64..].chunks_exact(100).zip(operations) {
        let id = i32::from_le_bytes(row[..4].try_into().unwrap());
        let mut world = Affine {
            linear: [[0.; 3]; 3],
            translation: [0.; 3],
        };
        for (v, b) in world
            .linear
            .iter_mut()
            .flatten()
            .chain(&mut world.translation)
            .zip(row[4..].chunks_exact(8))
        {
            *v = f64::from_le_bytes(b.try_into().unwrap());
        }
        if !world.determinant().is_finite() || world.determinant() == 0. {
            return Err("invalid transform");
        }
        placements.push(Placement {
            source_ref: id,
            world,
        });
        ops.push((
            id,
            match op {
                0 => Operation::Union,
                1 => Operation::Subtract,
                2 => Operation::Intersect,
                _ => return Err("invalid operation"),
            },
        ));
    }
    Ok((placements, ops, origin))
}

pub fn compile(
    geometry: &[u8],
    overlay: &[u8],
    operations: &[u8],
    budget: u32,
    repair_budget: u32,
) -> Result<super::edit::RebuiltMeshes, &'static str> {
    let (placements, ops, origin) = request(overlay, operations, budget, repair_budget)?;
    super::edit::rebuild_imported(
        geometry,
        &placements,
        ops,
        origin,
        1e-8,
        budget as usize,
        repair_budget as usize,
    )
}
/// Roles are explicit and aligned to BSP1 brush order: 0 solid, 1 independent surface.
pub fn compile_mixed(
    geometry: &[u8],
    overlay: &[u8],
    operations: &[u8],
    roles: &[u8],
    budget: u32,
    repair_budget: u32,
) -> Result<super::mixed::MixedMeshes, &'static str> {
    compile_mixed_with_repair(
        geometry,
        overlay,
        operations,
        roles,
        budget,
        repair_budget,
        false,
    )
}
pub fn compile_mixed_with_repair(
    geometry: &[u8],
    overlay: &[u8],
    operations: &[u8],
    roles: &[u8],
    budget: u32,
    repair_budget: u32,
    experimental: bool,
) -> Result<super::mixed::MixedMeshes, &'static str> {
    compile_mixed_observed(
        geometry,
        overlay,
        operations,
        roles,
        budget,
        repair_budget,
        experimental,
        None,
        |_, _, _| Ok(()),
    )
}
pub fn compile_mixed_observed(
    geometry: &[u8],
    overlay: &[u8],
    operations: &[u8],
    roles: &[u8],
    budget: u32,
    repair_budget: u32,
    experimental: bool,
    resume: Option<super::checkpoint::Checkpoint>,
    observe: impl FnMut(usize, usize, &[Vec<super::polygon::Polygon>]) -> Result<(), &'static str>,
) -> Result<super::mixed::MixedMeshes, &'static str> {
    compile_mixed_observed_with_cap(
        geometry,
        overlay,
        operations,
        roles,
        budget,
        repair_budget,
        experimental,
        resume,
        None,
        observe,
    )
}
pub fn compile_mixed_observed_with_cap(
    geometry: &[u8],
    overlay: &[u8],
    operations: &[u8],
    roles: &[u8],
    budget: u32,
    repair_budget: u32,
    experimental: bool,
    resume: Option<super::checkpoint::Checkpoint>,
    cap: Option<&super::polygon::Surface>,
    observe: impl FnMut(usize, usize, &[Vec<super::polygon::Polygon>]) -> Result<(), &'static str>,
) -> Result<super::mixed::MixedMeshes, &'static str> {
    if budget > 10_000_000
        && (!experimental || cfg!(target_arch = "wasm32") || budget > 100_000_000)
    {
        return Err("diagnostic budget limits");
    }
    let (placements, ops, origin) =
        request(overlay, operations, budget.min(10_000_000), repair_budget)?;
    let brushes = super::import::decode_geometry(geometry)?;
    if brushes.len() != placements.len() || roles.len() != brushes.len() {
        return Err("mixed count mismatch");
    }
    if !origin.iter().all(|v| v.is_finite()) {
        return Err("invalid origin");
    }
    let axes = super::transform::Affine::ue_to_local([0.; 3]).ok_or("invalid frame")?;
    let mut transforms = Vec::new();
    let mut kinds = Vec::new();
    for ((b, p), &role) in brushes.iter().zip(&placements).zip(roles) {
        if b.source_ref != p.source_ref {
            return Err("mixed order mismatch");
        }
        let mut relative = p.world;
        for (coordinate, offset) in relative.translation.iter_mut().zip(origin) {
            *coordinate -= offset;
        }
        transforms.push(relative);
        kinds.push(match role {
            0 => super::mixed::Role::Solid,
            1 => super::mixed::Role::Surface,
            _ => return Err("invalid role"),
        });
    }
    let entries: Vec<_> = brushes
        .iter()
        .zip(&transforms)
        .zip(ops)
        .map(
            |((brush, transform), (_, operation))| super::brush::ResolvedBrush {
                brush,
                transform,
                operation,
            },
        )
        .collect();
    if cap.is_some() && resume.is_some() {
        return Err("reviewed cap requires fresh compilation");
    }
    super::mixed::compile_in_frame(
        &entries,
        &kinds,
        1e-8,
        budget as usize,
        repair_budget as usize,
        experimental,
        resume,
        cap,
        Some(&axes),
        observe,
    )
}
