//! Adapter from renderer-neutral BSP buffers to Bevy mesh assets.
pub mod precision;
pub mod scene;

use crate::bsp::mesh::RenderBuffers;
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::Mesh,
};

/// Positions must already be in local Bevy coordinates.
/// Texture dimensions are explicit; source UV units are not normalized by default.
pub fn to_bevy_mesh(b: RenderBuffers, texture_size: [f32; 2]) -> Result<Mesh, &'static str> {
    let n = b.positions.len();
    if n == 0
        || b.normals.len() != n
        || b.uv.len() != n
        || b.indices.is_empty()
        || b.indices.len() % 3 != 0
        || b.indices.iter().any(|&i| i as usize >= n)
    {
        return Err("invalid mesh buffers");
    }
    if !texture_size.iter().all(|x| x.is_finite() && *x > 0.) {
        return Err("invalid texture size");
    }
    let uv: Vec<[f32; 2]> =
        b.uv.into_iter()
            .map(|v| [v[0] / texture_size[0], v[1] / texture_size[1]])
            .collect();
    if !b
        .positions
        .iter()
        .flatten()
        .chain(b.normals.iter().flatten())
        .chain(uv.iter().flatten())
        .all(|x| x.is_finite())
    {
        return Err("nonfinite mesh attribute");
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(b.indices));
    Ok(mesh)
}

use crate::bsp::preview::BrushPreview;
use bevy::prelude::{
    Assets, Color, Commands, Component, Entity, Mesh3d, MeshMaterial3d, StandardMaterial,
};
#[derive(Component)]
pub struct ImportedBrushPart {
    pub source_ref: i32,
    pub material_ref: i32,
}
pub struct PreparedBrushPart {
    pub source_ref: i32,
    pub material_ref: i32,
    pub mesh: Mesh,
}
/// Prepare every mesh before changing the ECS. Diagnostic materials use unit UV scale.
pub fn prepare_brush_scene(
    previews: Vec<BrushPreview>,
) -> Result<Vec<PreparedBrushPart>, &'static str> {
    let mut out = Vec::new();
    for brush in previews {
        for (material_ref, buffers) in brush.batches {
            out.push(PreparedBrushPart {
                source_ref: brush.source_ref,
                material_ref,
                mesh: to_bevy_mesh(buffers, [1., 1.])?,
            });
        }
    }
    Ok(out)
}
/// Owns only the entities and assets allocated by this diagnostic scene.
#[derive(Default)]
pub struct ImportedBrushScene {
    parts: Vec<(
        Entity,
        bevy::prelude::Handle<Mesh>,
        bevy::prelude::Handle<StandardMaterial>,
    )>,
}
impl ImportedBrushScene {
    pub fn replace(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        prepared: Vec<PreparedBrushPart>,
    ) {
        self.clear(commands, meshes, materials);
        for part in prepared {
            let mesh = meshes.add(part.mesh);
            let material = materials.add(StandardMaterial {
                base_color: Color::srgb(0.55, 0.68, 0.8),
                ..Default::default()
            });
            let entity = commands
                .spawn((
                    ImportedBrushPart {
                        source_ref: part.source_ref,
                        material_ref: part.material_ref,
                    },
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                ))
                .id();
            self.parts.push((entity, mesh, material));
        }
    }
    pub fn clear(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        for (entity, mesh, material) in self.parts.drain(..) {
            commands.entity(entity).despawn();
            meshes.remove(mesh.id());
            materials.remove(material.id());
        }
    }
}

#[derive(Component)]
pub struct RebuiltBspPart {
    pub material_ref: i32,
    pub revision: u64,
}
#[derive(Default)]
pub struct RebuiltBspScene {
    revision: Option<u64>,
    parts: Vec<(
        Entity,
        bevy::prelude::Handle<Mesh>,
        bevy::prelude::Handle<StandardMaterial>,
    )>,
}
impl RebuiltBspScene {
    pub fn revision(&self) -> Option<u64> {
        self.revision
    }
    pub fn apply(
        &mut self,
        revision: u64,
        buffers: &crate::bsp::edit::RebuiltMeshes,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Result<bool, &'static str> {
        self.apply_catalog(revision, buffers, None, commands, meshes, materials)
    }
    /// Optional reviewed catalog; missing references retain diagnostic gray.
    pub fn apply_catalog(
        &mut self,
        revision: u64,
        buffers: &crate::bsp::edit::RebuiltMeshes,
        catalog: Option<(&crate::bsp::material::Catalog, &bevy::prelude::AssetServer)>,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Result<bool, &'static str> {
        if self.revision.is_some_and(|old| revision <= old) {
            return Ok(false);
        }
        let prepared = buffers
            .iter()
            .map(|(&id, b)| {
                let copy = RenderBuffers {
                    positions: b.positions.clone(),
                    normals: b.normals.clone(),
                    uv: b.uv.clone(),
                    indices: b.indices.clone(),
                };
                let binding = catalog.and_then(|(c, _)| c.get(&id));
                let texture = binding.and_then(|b| {
                    catalog
                        .map(|(_, server)| server.load::<bevy::prelude::Image>(b.texture.clone()))
                });
                Ok((
                    id,
                    to_bevy_mesh(copy, binding.map_or([1., 1.], |b| b.size))?,
                    texture,
                ))
            })
            .collect::<Result<Vec<_>, &'static str>>()?;
        self.clear(commands, meshes, materials);
        for (material_ref, m, texture) in prepared {
            let mesh = meshes.add(m);
            let material = materials.add(StandardMaterial {
                base_color: if texture.is_some() {
                    Color::WHITE
                } else {
                    Color::srgb(0.65, 0.68, 0.72)
                },
                base_color_texture: texture,
                ..Default::default()
            });
            let entity = commands
                .spawn((
                    RebuiltBspPart {
                        material_ref,
                        revision,
                    },
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                ))
                .id();
            self.parts.push((entity, mesh, material));
        }
        self.revision = Some(revision);
        Ok(true)
    }
    pub fn clear(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        for (entity, mesh, material) in self.parts.drain(..) {
            commands.entity(entity).despawn();
            meshes.remove(mesh.id());
            materials.remove(material.id());
        }
        self.revision = None;
    }
}

impl RebuiltBspScene {
    pub fn apply_wire(
        &mut self,
        revision: u64,
        bytes: &[u8],
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Result<bool, &'static str> {
        if self.revision.is_some_and(|old| revision <= old) {
            return Ok(false);
        }
        let buffers = crate::bsp::mesh_wire::decode(bytes)?;
        self.apply(revision, &buffers, commands, meshes, materials)
    }
}

/// Separate visual-only scene; never publishes a rebuilt revision or collision.
#[derive(Component)]
pub struct VisualOnlyBspPart {
    pub material_ref: i32,
    pub surface: bool,
}
#[derive(Default)]
pub struct VisualOnlyBspScene {
    parts: Vec<(
        Entity,
        bevy::prelude::Handle<Mesh>,
        bevy::prelude::Handle<StandardMaterial>,
    )>,
}
impl VisualOnlyBspScene {
    pub fn replace(
        &mut self,
        solids: &[u8],
        surfaces: &[u8],
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Result<(), &'static str> {
        let mut prepared = Vec::new();
        for (surface, bytes) in [(false, solids), (true, surfaces)] {
            for (id, b) in crate::bsp::mesh_wire::decode(bytes)? {
                prepared.push((surface, id, to_bevy_mesh(b, [1., 1.])?));
            }
        }
        self.clear(commands, meshes, materials);
        for (surface, material_ref, m) in prepared {
            let mesh = meshes.add(m);
            let material = materials.add(StandardMaterial {
                base_color: if surface {
                    Color::srgb(0.35, 0.65, 0.8)
                } else {
                    Color::srgb(0.72, 0.72, 0.72)
                },
                cull_mode: None,
                ..Default::default()
            });
            let entity = commands
                .spawn((
                    VisualOnlyBspPart {
                        material_ref,
                        surface,
                    },
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                ))
                .id();
            self.parts.push((entity, mesh, material));
        }
        Ok(())
    }
    pub fn clear(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        for (entity, mesh, material) in self.parts.drain(..) {
            commands.entity(entity).despawn();
            meshes.remove(mesh.id());
            materials.remove(material.id());
        }
    }
}
