//! Partition the reference mesh without changing triangle topology or shared normals.
use super::reference::ReferenceMesh;
use std::collections::BTreeMap;

pub struct TerrainPatch {
    pub x: usize,
    pub y: usize,
    pub mesh: ReferenceMesh,
}

/// Split by source cell coordinates, not by rounded world positions.
/// The reference mesh must retain row-major source vertices.
pub fn partition(
    mesh: &ReferenceMesh,
    width: usize,
    height: usize,
    cells: usize,
) -> Option<Vec<TerrainPatch>> {
    if width < 2
        || height < 2
        || cells == 0
        || width.checked_mul(height)? != mesh.positions.len()
        || mesh.normals.len() != mesh.positions.len()
        || mesh.uv.len() != mesh.positions.len()
        || mesh.indices.len() % 3 != 0
    {
        return None;
    }
    let mut groups: BTreeMap<(usize, usize), Vec<[u32; 3]>> = BTreeMap::new();
    for tri in mesh.indices.chunks_exact(3) {
        let ids = [tri[0], tri[1], tri[2]];
        if ids.iter().any(|&i| i as usize >= mesh.positions.len()) {
            return None;
        }
        let x = ids.iter().map(|&i| i as usize % width).min()?;
        let y = ids.iter().map(|&i| i as usize / width).min()?;
        if x >= width - 1
            || y >= height - 1
            || ids
                .iter()
                .any(|&i| i as usize % width > x + 1 || i as usize / width > y + 1)
        {
            return None;
        }
        groups.entry((x / cells, y / cells)).or_default().push(ids);
    }
    let mut out = Vec::new();
    for ((x, y), triangles) in groups {
        let mut local = ReferenceMesh {
            positions: vec![],
            normals: vec![],
            uv: vec![],
            indices: vec![],
        };
        let mut remap = BTreeMap::new();
        for ids in triangles {
            for id in ids {
                let index = *remap.entry(id).or_insert_with(|| {
                    let i = id as usize;
                    let index = local.positions.len() as u32;
                    local.positions.push(mesh.positions[i]);
                    local.normals.push(mesh.normals[i]);
                    local.uv.push(mesh.uv[i]);
                    index
                });
                local.indices.push(index);
            }
        }
        out.push(TerrainPatch { x, y, mesh: local });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{
        format::Heightfield,
        reference::{self, REFERENCE_ORIGIN},
    };
    #[test]
    fn real_regions_preserve_every_triangle() {
        for bytes in [
            include_bytes!("../../../../assets/world/regions/17_22/terrain/height.bin").as_slice(),
            include_bytes!("../../../../assets/world/regions/17_23/terrain/height.bin").as_slice(),
        ] {
            let h = Heightfield::decode(bytes).unwrap();
            let m = reference::build(&h, REFERENCE_ORIGIN).unwrap();
            let patches = partition(&m, h.width(), h.height(), 64).unwrap();
            assert!(patches.len() <= 16);
            let mut original: Vec<_> = m
                .indices
                .chunks_exact(3)
                .map(|t| {
                    t.iter()
                        .map(|&i| m.positions[i as usize].map(f32::to_bits))
                        .collect::<Vec<_>>()
                })
                .collect();
            let mut split = Vec::new();
            for p in patches {
                split.extend(p.mesh.indices.chunks_exact(3).map(|t| {
                    t.iter()
                        .map(|&i| p.mesh.positions[i as usize].map(f32::to_bits))
                        .collect::<Vec<_>>()
                }));
            }
            original.sort_unstable();
            split.sort_unstable();
            assert_eq!(original, split);
        }
    }
}
