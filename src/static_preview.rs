//! Single diagnostic GLB preview. This entity has no collision or saved placement.
use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

#[derive(SystemParam)]
pub struct Preview<'w, 's> {
    commands: Commands<'w, 's>,
    current: Local<'s, Option<Entity>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
}

impl Preview<'_, '_> {
    pub fn update(&mut self, action: &str) {
        if let Some(id) = self.current.take() {
            self.commands.entity(id).despawn();
        }
        if action != "show" {
            return;
        }
        match decode(&super::editor::static_packet()) {
            Ok((position, mesh)) => {
                let material = StandardMaterial {
                    base_color: Color::srgb(0.77, 0.79, 0.82),
                    perceptual_roughness: 0.8,
                    cull_mode: None,
                    double_sided: true,
                    ..default()
                };
                *self.current = Some(
                    self.commands
                        .spawn((
                            Mesh3d(self.meshes.add(mesh)),
                            MeshMaterial3d(self.materials.add(material)),
                            Transform::from_translation(position),
                        ))
                        .id(),
                );
                super::editor::publish("static-preview", "ok");
            }
            Err(e) => super::editor::publish("static-preview", e),
        }
    }
}

// The web inspector verifies the generated GLB profile, then passes its BIN
// chunk with a small header. All sections share the same gray preview material.
fn decode(bytes: &[u8]) -> Result<(Vec3, Mesh), &'static str> {
    if bytes.len() < 20 {
        return Err("Missing GLB preview");
    }
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let n = word(0) as usize;
    let count = word(4) as usize;
    if !(3..=65536).contains(&n)
        || !(3..=3_000_000).contains(&count)
        || count % 3 != 0
        || bytes.len() != 20 + n * 32 + (count * 2).next_multiple_of(4)
    {
        return Err("Invalid GLB preview size");
    }
    let float = |at| f32::from_bits(word(at));
    let xyz = |at| [float(at), float(at + 4), float(at + 8)];
    let offset = Vec3::from_array(xyz(8));
    if !offset.is_finite() {
        return Err("Invalid preview origin");
    }
    let mut pos = Vec::with_capacity(n);
    let mut normals = Vec::with_capacity(n);
    let mut uv = Vec::with_capacity(n);
    for i in 0..n {
        let p = xyz(20 + 12 * i);
        let normal = xyz(20 + 12 * n + 12 * i);
        let at = 20 + 24 * n + 8 * i;
        let tex = [float(at), float(at + 4)];
        if !p.iter().chain(&normal).chain(&tex).all(|v| v.is_finite()) {
            return Err("Invalid preview attribute");
        }
        pos.push(p);
        normals.push(normal);
        uv.push(tex);
    }
    let mut indices = Vec::with_capacity(count);
    for b in bytes[20 + n * 32..][..count * 2].chunks_exact(2) {
        let index = u16::from_le_bytes([b[0], b[1]]);
        if index as usize >= n {
            return Err("Invalid preview index");
        }
        indices.push(index);
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U16(indices));
    Ok((offset, mesh))
}

#[test]
fn preview_checks_size_indices_and_coordinates() {
    let mut bytes = vec![0u8; 124];
    bytes[0] = 3;
    bytes[4] = 3;
    bytes[118] = 1;
    bytes[120] = 2;
    assert_eq!(decode(&bytes).unwrap().1.count_vertices(), 3);
    assert!(decode(&bytes[..123]).is_err());
    bytes[120] = 3;
    assert!(decode(&bytes).is_err());
    bytes[120] = 2;
    bytes[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(decode(&bytes).is_err());
}
