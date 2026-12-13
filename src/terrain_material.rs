use bevy::{
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct Params {
    pub region: Vec4,
    pub debug: Vec4,
    // Diagonal TerrainMatrix XY scales and offsets for the two reference exports.
    mapping: [Vec4; 16],
    slices: [UVec4; 4],
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct TerrainMaterial {
    #[uniform(0)]
    pub params: Params,
    #[texture(1, dimension = "2d_array")]
    #[sampler(2)]
    pub diffuse: Handle<Image>,
    #[texture(3, dimension = "2d_array")]
    #[sampler(4)]
    pub weights: Handle<Image>,
}

impl Material for TerrainMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain_reference.wgsl".into()
    }
}

// Both profiles keep the complete texture arrays and canonical layer weights.
pub const ANISOTROPY: u16 = if cfg!(feature = "terrain-low") { 1 } else { 4 };

pub fn make(server: &AssetServer, region: usize) -> TerrainMaterial {
    let north = Vec4::new(0.0078125, 0.0078125, 0.046875, -0.0625);
    let south = Vec4::new(0.0078125, 0.0078125, 0.046875, -0.078125);
    let mut mapping = [north; 16];
    mapping[8..].fill(south);
    mapping[5] = Vec4::new(0.0052083335, 0.0052083335, 0.03125, -0.041666668);
    mapping[13] = Vec4::new(0.0052083335, 0.0052083335, 0.03125, -0.052083336);
    TerrainMaterial {
        params: Params {
            region: Vec4::new(-81920., 147456., region as f32, 0.),
            debug: Vec4::ZERO,
            mapping,
            slices: [
                UVec4::new(0, 1, 2, 3),
                UVec4::new(4, 5, 6, 7),
                UVec4::new(8, 0, 2, 3),
                UVec4::new(5, 6, 0, 0),
            ],
        },
        diffuse: server
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = true;
                s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    anisotropy_clamp: ANISOTROPY,
                    ..ImageSamplerDescriptor::linear()
                });
            })
            .load("terrain/materials/diffuse.ktx2"),
        weights: server
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                s.sampler = ImageSampler::linear();
            })
            .load("terrain/materials/weights.ktx2"),
    }
}
