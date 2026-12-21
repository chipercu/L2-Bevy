//! Optional height-fetch experiment. Preserve reference normals, indices and
//! conservative source bounds so only vertex height decoding changes.
use crate::{PatchMaterials, Region, TerrainMaterial, TerrainState, terrain_material::Params};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat},
    shader::ShaderRef,
};
use l2_bevy::terrain::{
    format::Heightfield,
    reference::{REFERENCE_ORIGIN, UNITS_PER_METER},
};

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct HeightMaterial {
    #[uniform(0)]
    params: Params,
    #[texture(1, dimension = "2d_array")]
    #[sampler(2)]
    diffuse: Handle<Image>,
    #[texture(3, dimension = "2d_array")]
    #[sampler(4)]
    weights: Handle<Image>,
    #[texture(5, sample_type = "u_int", visibility(vertex))]
    heights: Handle<Image>,
    #[uniform(6)]
    grid: Vec4,
    #[uniform(7)]
    vertical: Vec4,
    #[texture(9, dimension = "2d_array")]
    pub(crate) lamp_depth: Option<Handle<Image>>,
}

impl Material for HeightMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/terrain_height.wgsl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain_reference.wgsl".into()
    }
}

fn grid(h: &Heightfield) -> (Vec4, Vec4) {
    let header = h.header();
    let origin =
        |i: usize| ((f64::from(header.origin[i]) - REFERENCE_ORIGIN[i]) / UNITS_PER_METER) as f32;
    let step = |i: usize| header.scale[i] / UNITS_PER_METER as f32;
    (
        Vec4::new(origin(0), origin(1), step(0), step(1)),
        Vec4::new(
            header.origin[2],
            header.scale[2],
            REFERENCE_ORIGIN[2] as f32,
            UNITS_PER_METER as f32,
        ),
    )
}

fn height_image(h: &Heightfield) -> Image {
    let data = h.samples().iter().flat_map(|v| v.to_le_bytes()).collect();
    Image::new(
        Extent3d {
            width: h.width() as u32,
            height: h.height() as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::R16Uint,
        RenderAssetUsages::default(),
    )
}

pub(super) fn sync(
    mut commands: Commands,
    state: Res<TerrainState>,
    handles: Res<PatchMaterials>,
    reference: Res<Assets<TerrainMaterial>>,
    mut materials: ResMut<Assets<HeightMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut cache: Local<Vec<Handle<HeightMaterial>>>,
    chunks: Query<(Entity, &Region, Has<MeshMaterial3d<HeightMaterial>>)>,
) {
    let enabled = state.gpu_active();
    if enabled {
        for (i, handle) in handles.0.iter().enumerate() {
            let Some(source) = reference.get(handle) else {
                return;
            };
            if i >= cache.len() {
                let field = &state.fields[i];
                let (grid, vertical) = grid(field);
                cache.push(materials.add(HeightMaterial {
                    lamp_depth: None,
                    params: source.params,
                    diffuse: source.diffuse.clone(),
                    weights: source.weights.clone(),
                    heights: images.add(height_image(field)),
                    grid,
                    vertical,
                }));
            } else if materials.get(&cache[i]).is_some_and(|m| {
                m.params.debug != source.params.debug || m.diffuse != source.diffuse
            }) {
                let mut material = materials.get_mut(&cache[i]).unwrap();
                material.params = source.params;
                material.diffuse = source.diffuse.clone();
            }
        }
    }
    for (entity, region, gpu) in &chunks {
        if enabled == gpu {
            continue;
        }
        let mut root = commands.entity(entity);
        if enabled {
            root.remove::<MeshMaterial3d<TerrainMaterial>>()
                .insert(MeshMaterial3d(cache[region.0].clone()));
        } else {
            root.remove::<MeshMaterial3d<HeightMaterial>>()
                .insert(MeshMaterial3d(handles.0[region.0].clone()));
        }
    }
    if !enabled {
        cache.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use l2_bevy::terrain::reference::{self, GeometryOptions};
    #[test]
    fn texture_and_grid_roundtrip_every_source_vertex() {
        for bytes in [
            include_bytes!("../assets/world/regions/17_22/terrain/height.bin").as_slice(),
            include_bytes!("../assets/world/regions/17_23/terrain/height.bin").as_slice(),
        ] {
            let h = Heightfield::decode(bytes).unwrap();
            let (g, v) = grid(&h);
            let image = height_image(&h);
            assert_eq!(image.texture_descriptor.format, TextureFormat::R16Uint);
            let data = image.data.unwrap();
            for y in 0..h.height() {
                for x in 0..h.width() {
                    let p = reference::vertex_with(
                        &h,
                        x,
                        y,
                        REFERENCE_ORIGIN,
                        GeometryOptions {
                            apply_yaw: false,
                            show_hidden: false,
                        },
                    )
                    .map(|n| n as f32);
                    let i = ((p[0] - g.x) / g.z + h.width() as f32 * 0.5).round() as usize;
                    let j = ((p[2] - g.y) / g.w + h.height() as f32 * 0.5).round() as usize;
                    assert_eq!((i, j), (x, y));
                    let offset = 2 * (j * h.width() + i);
                    let raw = u16::from_le_bytes([data[offset], data[offset + 1]]);
                    assert_eq!(Some(raw), h.sample(x, y));
                    let height = (v.x + (raw as f32 - 32768.) * v.y / 256. - v.z) / v.w;
                    assert!((height - p[1]).abs() < 0.0001);
                }
            }
        }
    }
}
