use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader},
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use l2_bevy::terrain::{
    format::Heightfield,
    layers::{Layers, START_REGIONS, directory},
    reference::REFERENCE_ORIGIN,
};

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct Params {
    pub region: Vec4,
    pub debug: Vec4,
    masks: [Vec4; 2],
    counts: UVec4,
    seam: Vec4,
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
    #[texture(5, dimension = "2d_array")]
    pub adjacent_weights: Handle<Image>,
}

impl Material for TerrainMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain_reference.wgsl".into()
    }
}

// Both profiles keep the complete texture arrays and canonical layer weights.
pub const ANISOTROPY: u16 = if cfg!(feature = "terrain-low") { 1 } else { 4 };

#[derive(Asset, TypePath)]
pub struct LayerAsset(pub Layers);

#[derive(Default, TypePath)]
pub struct LayerLoader;
impl AssetLoader for LayerLoader {
    type Asset = LayerAsset;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<LayerAsset, Self::Error> {
        let mut data = Vec::new();
        reader.read_to_end(&mut data).await?;
        Layers::decode(&data).map(LayerAsset)
    }
    fn extensions(&self) -> &[&str] {
        &["l2t"]
    }
}

pub struct Inputs {
    pub layers: [Handle<LayerAsset>; 2],
    pub diffuse: Handle<Image>,
    pub weights: [Handle<Image>; 2],
}

impl Inputs {
    pub fn load(server: &AssetServer, regions: [[i32; 2]; 2]) -> Self {
        let paths = regions.map(directory);
        Self {
            layers: paths
                .each_ref()
                .map(|base| server.load(format!("{base}/layers.l2t"))),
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
                .load("textures/terrain/diffuse.ktx2"),
            weights: paths.map(|base| {
                server
                    .load_builder()
                    .with_settings(|s: &mut ImageLoaderSettings| {
                        s.is_srgb = false;
                        s.sampler = ImageSampler::linear();
                    })
                    .load(format!("{base}/weights.ktx2"))
            }),
        }
    }

    pub fn params(
        &self,
        fields: [&Heightfield; 2],
        sets: &Assets<LayerAsset>,
        images: &Assets<Image>,
    ) -> Result<Option<Params>, &'static str> {
        let Some(diffuse) = images.get(&self.diffuse) else {
            return Ok(None);
        };
        let origin = Vec2::new(REFERENCE_ORIGIN[0] as f32, REFERENCE_ORIGIN[1] as f32);
        let mut params = Params {
            region: origin.extend(0.).extend(0.),
            debug: Vec4::W,
            mapping: [Vec4::ZERO; 16],
            slices: [UVec4::ZERO; 4],
            masks: [Vec4::ZERO; 2],
            counts: UVec4::ZERO,
            seam: Vec4::ZERO,
        };
        for (i, field) in fields.iter().enumerate() {
            let (Some(set), Some(weights)) =
                (sets.get(&self.layers[i]), images.get(&self.weights[i]))
            else {
                return Ok(None);
            };
            let layers = &set.0;
            if layers.region != START_REGIONS[i]
                || layers.diffuse_depth != diffuse.texture_descriptor.size.depth_or_array_layers
                || weights.texture_descriptor.size.depth_or_array_layers != 2
            {
                return Err("Region or texture array does not match terrain layers");
            }
            params.counts[i] = layers.entries.len() as u32;
            for (j, layer) in layers.entries.iter().enumerate() {
                params.mapping[i * 8 + j] = Vec4::from_array(layer.uv);
                params.slices[i * 2 + j / 4][j % 4] = layer.slice;
            }
            let h = field.header();
            let extent = Vec2::new(
                field.width() as f32 * h.scale[0],
                field.height() as f32 * h.scale[1],
            );
            let center = Vec2::new(h.origin[0], h.origin[1]) - origin;
            let bias = Vec2::splat(0.5) - center / extent;
            params.masks[i] = Vec4::new(extent.x, extent.y, bias.x, bias.y);
            // The current seam spans the final sample row and the next grid's first row.
            params.seam[i] = if i == 0 {
                center.y + extent.y * 0.5 - h.scale[1]
            } else {
                center.y - extent.y * 0.5
            };
        }
        if params.seam.y <= params.seam.x {
            return Err("Invalid terrain seam interval");
        }
        Ok(Some(params))
    }

    pub fn material(&self, mut params: Params, region: usize) -> TerrainMaterial {
        params.region.z = region as f32;
        TerrainMaterial {
            params,
            diffuse: self.diffuse.clone(),
            weights: self.weights[0].clone(),
            adjacent_weights: self.weights[1].clone(),
        }
    }
}
