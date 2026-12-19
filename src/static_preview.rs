//! Single static mesh preview. This entity has no collision or saved placement.
use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use l2_bevy::static_mesh::ActorPlacement;

#[derive(SystemParam)]
pub struct Preview<'w, 's> {
    server: Res<'w, AssetServer>,
    commands: Commands<'w, 's>,
    current: Local<'s, Option<Entity>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
}

impl Preview<'_, '_> {
    pub fn update(&mut self, action: &str) -> Option<Vec4> {
        if let Some(id) = self.current.take() {
            self.commands.entity(id).despawn();
        }
        if action.is_empty() || action == "hide" {
            return None;
        }
        let result = actor_fields(action)
            .ok_or("Неверные поля размещения")
            .and_then(|actor| decode(&super::editor::static_packet(), actor));
        let Placed {
            transform,
            focus,
            parts,
        } = match result {
            Ok(v) => v,
            Err(e) => {
                super::editor::publish("static-preview", e);
                return None;
            }
        };
        let parent = self.commands.spawn((transform, Visibility::Inherited)).id();
        *self.current = Some(parent);
        for (mesh, surface) in parts {
            let mut material = StandardMaterial {
                perceptual_roughness: 0.8,
                cull_mode: None,
                double_sided: true,
                ..default()
            };
            if let Some((digest, alpha_mode)) = surface {
                let hash: String = digest.iter().map(|b| format!("{b:02x}")).collect();
                let texture = self
                    .server
                    .load_builder()
                    .with_settings(|s: &mut ImageLoaderSettings| {
                        s.is_srgb = true;
                        s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                            address_mode_u: ImageAddressMode::Repeat,
                            address_mode_v: ImageAddressMode::Repeat,
                            ..ImageSamplerDescriptor::linear()
                        });
                    })
                    .load(format!("textures/{hash}.ktx2"));
                material.base_color_texture = Some(texture);
                // Preview lighting for thin, two-sided cutouts. This is a Bevy
                // rendering choice, independent of the imported alpha threshold.
                if matches!(alpha_mode, AlphaMode::Mask(_)) {
                    material.diffuse_transmission = 0.4;
                }
                material.alpha_mode = alpha_mode;
            } else {
                material.base_color = Color::srgb(0.77, 0.79, 0.82);
            }
            self.commands.spawn((
                ChildOf(parent),
                Mesh3d(self.meshes.add(mesh)),
                MeshMaterial3d(self.materials.add(material)),
            ));
        }
        super::editor::publish("static-preview", "ok");
        Some(focus)
    }
}

type Surface = Option<([u8; 32], AlphaMode)>;
type Parts = Vec<(Mesh, Surface)>;

// The browser appends one record per nonempty section after checking the
// L2M1 slots and material descriptors. Geometry-only packets have no tail.
fn sections(
    bytes: &[u8],
    count: usize,
) -> Result<Vec<(std::ops::Range<usize>, Surface)>, &'static str> {
    if bytes.is_empty() {
        return Ok(vec![(0..count, None)]);
    }
    let bytes = bytes.strip_prefix(b"SUR1").ok_or("Invalid surface table")?;
    if bytes.len() > 44 * 1024 || bytes.len() % 44 != 0 {
        return Err("Invalid surface count");
    }
    let mut end = 0;
    let mut result = Vec::new();
    for record in bytes.chunks_exact(44) {
        let word = |i: usize| u32::from_le_bytes(record[i..i + 4].try_into().unwrap()) as usize;
        let first = word(0);
        let length = word(4);
        if first != end || length == 0 || length % 3 != 0 || length > count - end {
            return Err("Invalid surface range");
        }
        let mode = match word(8) {
            0 => AlphaMode::Opaque,
            n @ 1..=256 => AlphaMode::Mask((n - 1) as f32 / 255.0),
            _ => return Err("Invalid alpha reference"),
        };
        end += length;
        result.push((first..end, Some((record[12..].try_into().unwrap(), mode))));
    }
    if end != count {
        return Err("Incomplete surface table");
    }
    Ok(result)
}

fn actor_fields(action: &str) -> Option<ActorPlacement> {
    fn triple<T: std::str::FromStr>(s: &str) -> Option<[T; 3]> {
        let mut iter = s.split(',');
        let v = [
            iter.next()?.parse().ok()?,
            iter.next()?.parse().ok()?,
            iter.next()?.parse().ok()?,
        ];
        iter.next().is_none().then_some(v)
    }
    let mut fields = action.strip_prefix("show|")?.split('|');
    let actor = ActorPlacement {
        rotation: match fields.next()? {
            "" => None,
            s => Some(triple(s)?),
        },
        draw_scale: match fields.next()? {
            "" => None,
            s => Some(s.parse().ok()?),
        },
        draw_scale_3d: match fields.next()? {
            "" => None,
            s => Some(triple(s)?),
        },
        pre_pivot: match fields.next()? {
            "" => None,
            s => Some(triple(s)?),
        },
    };
    fields.next().is_none().then_some(actor)
}

struct Placed {
    transform: Transform,
    focus: Vec4,
    parts: Parts,
}

fn frame(transform: &Transform, min: Vec3, max: Vec3) -> Result<Vec4, &'static str> {
    let center = transform.transform_point((min + max) * 0.5);
    let radius = ((max - min) * transform.scale).length() * 0.5;
    let focus = center.extend(radius);
    if !focus.is_finite() || focus.abs().max_element() >= 100_000. {
        return Err("Модель вне области просмотра");
    }
    Ok(focus)
}

fn decode(bytes: &[u8], actor: ActorPlacement) -> Result<Placed, &'static str> {
    if bytes.len() < 20 {
        return Err("Missing GLB preview");
    }
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let n = word(0) as usize;
    let count = word(4) as usize;
    if !(3..=65536).contains(&n)
        || !(3..=3_000_000).contains(&count)
        || count % 3 != 0
        || bytes.len() < 20 + n * 32 + (count * 2).next_multiple_of(4)
    {
        return Err("Invalid GLB preview size");
    }
    let bindings = sections(
        &bytes[20 + n * 32 + (count * 2).next_multiple_of(4)..],
        count,
    )?;
    let float = |at| f32::from_bits(word(at));
    let xyz = |at| [float(at), float(at + 4), float(at + 8)];
    let offset = Vec3::from_array(xyz(8));
    if !offset.is_finite() {
        return Err("Invalid preview origin");
    }
    let transform = actor.preview_transform(offset)?;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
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
        min = min.min(Vec3::from_array(p));
        max = max.max(Vec3::from_array(p));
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
    let focus = frame(&transform, min, max)?;
    // A reflected parent reverses front faces. Correct only the preview copy.
    if transform.scale.x * transform.scale.y * transform.scale.z < 0. {
        for triangle in indices.chunks_exact_mut(3) {
            triangle.swap(1, 2);
        }
    }
    let mut parts = Vec::new();
    // Compact each section independently. Vertices shared by multiple sections
    // keep their original attributes. Empty slots create no draw calls.
    for (range, surface) in bindings {
        let mut remap = std::collections::HashMap::new();
        let mut vertices = Vec::new();
        let mut directions = Vec::new();
        let mut coords = Vec::new();
        let mut local = Vec::with_capacity(range.len());
        for &i in &indices[range] {
            local.push(*remap.entry(i).or_insert_with(|| {
                let index = vertices.len() as u16;
                vertices.push(pos[i as usize]);
                directions.push(normals[i as usize]);
                coords.push(uv[i as usize]);
                index
            }));
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, directions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, coords);
        mesh.insert_indices(Indices::U16(local));
        parts.push((mesh, surface));
    }
    Ok(Placed {
        transform,
        focus,
        parts,
    })
}

#[test]
fn sections_keep_opaque_and_masked_ranges() {
    let mut records = b"SUR1".to_vec();
    for (start, alpha) in [(0u32, 0u32), (3, 11)] {
        records.extend(start.to_le_bytes());
        records.extend(3u32.to_le_bytes());
        records.extend(alpha.to_le_bytes());
        records.extend([42u8; 32]);
    }
    let parts = sections(&records, 6).unwrap();
    assert!(matches!(parts[0].1, Some((_, AlphaMode::Opaque))));
    assert!(matches!(parts[1].1,Some((_,AlphaMode::Mask(x))) if x==10.0/255.0));
    assert!(sections(&records, 9).is_err());
    assert!(sections(&records[0..90], 6).is_err());
    records[48] = 2;
    assert!(sections(&records, 6).is_err());
}

#[test]
fn actor_command_preserves_signed_fields_and_centers_the_scaled_model() {
    let actor = actor_fields("show|0,16384,0|2|-1,2,3|").unwrap();
    let transform = actor.preview_transform(Vec3::new(1., 2., 3.)).unwrap();
    let target = frame(&transform, Vec3::ZERO, Vec3::new(2., 2., 2.)).unwrap();
    assert!(target.abs_diff_eq(Vec4::new(-3., 8., 1., 56_f32.sqrt()), 1e-5));
    assert_eq!(actor_fields("show||||").unwrap().rotation, None);
    for invalid in [
        "show",
        "show|||",
        "show|0,0|||",
        "show||||0,1,2|",
        "show|1.5,1,2|||",
    ] {
        assert!(actor_fields(invalid).is_none());
    }
}

#[test]
fn preview_checks_size_indices_and_coordinates() {
    let mut bytes = vec![0u8; 124];
    bytes[0] = 3;
    bytes[4] = 3;
    bytes[32..36].copy_from_slice(&1_f32.to_le_bytes());
    bytes[48..52].copy_from_slice(&1_f32.to_le_bytes());
    bytes[118] = 1;
    bytes[120] = 2;
    assert_eq!(
        decode(&bytes, ActorPlacement::default()).unwrap().parts[0]
            .0
            .count_vertices(),
        3
    );
    assert!(decode(&bytes[..123], ActorPlacement::default()).is_err());
    let mirror = ActorPlacement {
        draw_scale_3d: Some([-1., 1., 1.]),
        ..Default::default()
    };
    let placed = decode(&bytes, mirror).unwrap();
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) =
        placed.parts[0].0.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!()
    };
    assert_eq!(v, &[[0., 0., 0.], [0., 1., 0.], [1., 0., 0.]]);
    assert_eq!(bytes[118], 1);
    bytes[120] = 3;
    assert!(decode(&bytes, ActorPlacement::default()).is_err());
    bytes[120] = 2;
    bytes[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(decode(&bytes, ActorPlacement::default()).is_err());
}
