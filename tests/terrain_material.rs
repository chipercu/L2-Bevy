use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::Image,
    render::render_resource::{TextureFormat, TextureViewDimension},
};

#[test]
fn reference_arrays_load_with_mobile_baseline_formats() {
    for (name, side, layers, levels, srgb) in [
        ("textures/terrain/diffuse", 256, 9, 9, true),
        ("world/regions/17_22/terrain/weights", 1024, 2, 11, false),
        ("world/regions/17_23/terrain/weights", 1024, 2, 11, false),
    ] {
        let bytes = std::fs::read(format!("assets/{name}.ktx2")).unwrap();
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

#[test]
fn regional_layers_follow_verified_source_order_and_uvs() {
    use l2_bevy::terrain::layers::{Layers, START_REGIONS, directory};
    for (region, slices, offset) in [
        (START_REGIONS[0], &[0, 1, 2, 3, 4, 5, 6, 7][..], -0.0625),
        (START_REGIONS[1], &[8, 0, 2, 3, 5, 6][..], -0.078125),
    ] {
        let bytes = std::fs::read(format!("assets/{}/layers.l2t", directory(region))).unwrap();
        let layers = Layers::decode(&bytes).unwrap();
        assert_eq!(layers.region, region);
        assert_eq!(layers.diffuse_depth, 9);
        assert_eq!(layers.entries.len(), slices.len());
        for (slot, (layer, &slice)) in layers.entries.iter().zip(slices).enumerate() {
            assert_eq!(layer.slice, slice);
            // The same texture can have different UVs in two regions.
            let uv = if slot == 5 {
                [
                    0.0052083335,
                    0.0052083335,
                    0.03125,
                    if region == START_REGIONS[0] {
                        -0.041666668
                    } else {
                        -0.052083336
                    },
                ]
            } else {
                [0.0078125, 0.0078125, 0.046875, offset]
            };
            assert_eq!(layer.uv, uv);
        }
        for n in 0..bytes.len() {
            assert!(Layers::decode(&bytes[..n]).is_err());
        }
        for (offset, bad) in [
            (0, 0u32),
            (12, 0),
            (16, 0),
            (16, 9),
            (20, 9),
            (24, f32::NAN.to_bits()),
        ] {
            let mut copy = bytes.clone();
            copy[offset..offset + 4].copy_from_slice(&bad.to_le_bytes());
            assert!(Layers::decode(&copy).is_err());
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(Layers::decode(&extra).is_err());
    }
}
