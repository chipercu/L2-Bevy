use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::Image,
    render::render_resource::{TextureFormat, TextureViewDimension},
};

#[test]
fn reference_arrays_load_with_mobile_baseline_formats() {
    for (name, side, layers, levels, srgb) in [
        ("diffuse", 256, 9, 9, true),
        ("weights", 1024, 4, 11, false),
    ] {
        let bytes = std::fs::read(format!("assets/terrain/materials/{name}.ktx2")).unwrap();
        let image = Image::from_buffer(
            &bytes,
            ImageType::Extension("ktx2"),
            CompressedImageFormats::NONE,
            srgb,
            ImageSampler::linear(),
            RenderAssetUsages::default(),
        )
        .unwrap();
        let desc = image.texture_descriptor;
        assert_eq!(
            (
                desc.size.width,
                desc.size.height,
                desc.size.depth_or_array_layers
            ),
            (side, side, layers)
        );
        assert_eq!(desc.mip_level_count, levels);
        assert_eq!(
            desc.format,
            if srgb {
                TextureFormat::Rgba8UnormSrgb
            } else {
                TextureFormat::Rgba8Unorm
            }
        );
        assert_eq!(
            image.texture_view_descriptor.unwrap().dimension,
            Some(TextureViewDimension::D2Array)
        );
        let expected: u32 = (0..levels).map(|i| (side >> i).pow(2) * layers * 4).sum();
        assert_eq!(image.data.unwrap().len(), expected as usize);
    }
}
