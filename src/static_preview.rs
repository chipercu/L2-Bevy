//! Shared mesh decoding and upload, with isolated previews in the editor.
use bevy::{
    asset::RenderAssetUsages,
    ecs::system::SystemParam,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use l2_bevy::bsp_render::precision::{MeshFx, Profile, read_profile};
use l2_bevy::static_mesh::ActorPlacement;
pub(super) enum SectionMaterial {
    Standard(Handle<StandardMaterial>),
    Custom(Handle<MeshFx>),
}
impl SectionMaterial {
    pub(super) fn attach(
        &self,
        commands: &mut Commands,
        parent: Entity,
        mesh: Handle<Mesh>,
    ) -> Entity {
        let mut e = commands.spawn((ChildOf(parent), Mesh3d(mesh)));
        match self {
            Self::Standard(m) => {
                e.insert(MeshMaterial3d(m.clone()));
            }
            Self::Custom(m) => {
                e.insert(MeshMaterial3d(m.clone()));
            }
        }
        e.id()
    }
}

#[derive(Component)]
pub(super) struct Isolated;
#[derive(Default)]
pub(super) struct SharedParts {
    #[cfg(not(feature = "game-client"))]
    pub(super) shape: crate::static_world::edit::Shape,
    #[cfg(not(feature = "game-client"))]
    treads: Option<crate::character::Treads>,
    sections: Vec<(Handle<Mesh>, SectionMaterial)>,
    billboard: bool,
}

impl SharedParts {
    pub(super) fn attach(&self, commands: &mut Commands, actor: Entity, origin: Vec3) {
        #[cfg(not(feature = "game-client"))]
        if let Some(treads) = &self.treads {
            commands.entity(actor).insert(treads.clone());
        }
        if self.billboard {
            commands.entity(actor).insert(Billboard { origin });
        }
        for (mesh, material) in &self.sections {
            material.attach(commands, actor, mesh.clone());
        }
    }
}

// Preview roots are identity. World roots only translate by the chunk origin.
// Rotate both flame layers together around the source pivot. Local -Z faces
// the camera, keeping the glow in front of the flame and the base upright.
#[derive(Component)]
pub(super) struct Billboard {
    origin: Vec3,
}

fn face_camera(pose: &mut Transform, origin: Vec3, eye: Vec3) {
    let delta = eye - (origin + pose.translation);
    if delta.xz().length_squared() < 1e-8 {
        return;
    }
    let sign = pose.scale.z.signum();
    let yaw = (-delta.x * sign).atan2(-delta.z * sign);
    pose.rotation = Quat::from_rotation_y(yaw);
}

pub(super) fn orient_billboards(
    camera: Query<&Transform, With<Camera3d>>,
    mut models: Query<(&Billboard, &mut Transform), Without<Camera3d>>,
) {
    let Ok(camera) = camera.single() else { return };
    for (billboard, mut pose) in &mut models {
        let mut next = *pose;
        face_camera(&mut next, billboard.origin, camera.translation);
        if next.rotation != pose.rotation {
            pose.rotation = next.rotation;
        }
    }
}

#[derive(SystemParam)]
pub struct Preview<'w, 's> {
    server: Res<'w, AssetServer>,
    commands: Commands<'w, 's>,
    #[cfg(not(feature = "game-client"))]
    current: Local<'s, Option<Entity>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    custom: ResMut<'w, Assets<MeshFx>>,
}

impl Preview<'_, '_> {
    #[cfg(not(feature = "game-client"))]
    pub fn update(&mut self, action: &str) -> Option<Vec4> {
        if action.is_empty() || action == "hide" {
            self.clear();
            return None;
        }
        let studio = action == "model";
        let action = if studio { "show||||" } else { action };
        // Validate the entire selection before creating any entity or asset.
        let scene = match prepare(action, &super::editor::static_packet()) {
            Ok(scene) => scene,
            Err(e) => {
                super::editor::publish("static-preview", e);
                return None;
            }
        };
        self.clear();
        let root = self
            .commands
            .spawn((Transform::IDENTITY, Visibility::Inherited, Isolated))
            .id();
        *self.current = Some(root);
        for batch in scene.batches {
            let parts = self.upload(batch.model, studio);
            for transform in batch.transforms {
                let parent = self
                    .commands
                    .spawn((ChildOf(root), transform, Visibility::Inherited))
                    .id();
                if studio {
                    if parts.billboard {
                        self.commands
                            .entity(parent)
                            .insert(Billboard { origin: Vec3::ZERO });
                    }
                    // RenderLayers is per drawable, it does not propagate down the hierarchy.
                    for (mesh, material) in &parts.sections {
                        let entity = material.attach(&mut self.commands, parent, mesh.clone());
                        self.commands.entity(entity).insert(super::model_layer());
                    }
                } else {
                    parts.attach(&mut self.commands, parent, Vec3::ZERO);
                }
            }
        }
        super::editor::publish("static-preview", "ok");
        Some(scene.focus)
    }

    fn upload(&mut self, model: Placed, studio: bool) -> SharedParts {
        SharedParts {
            #[cfg(not(feature = "game-client"))]
            shape: crate::static_world::edit::Shape::new(model.parts.iter().map(|(mesh, _)| mesh)),
            #[cfg(not(feature = "game-client"))]
            treads: if studio || model.billboard {
                None
            } else {
                crate::character::Treads::detect(model.parts.iter().map(|(mesh, _)| mesh))
            },
            billboard: model.billboard,
            sections: model
                .parts
                .into_iter()
                .map(|(mesh, surface)| {
                    (
                        self.meshes.add(mesh),
                        self.preview_material(surface, studio),
                    )
                })
                .collect(),
        }
    }

    pub(super) fn shared(
        &mut self,
        bytes: &[u8],
        mirrored: bool,
    ) -> Result<SharedParts, &'static str> {
        // Only the winding matters here. The manifest provides the full transform.
        let actor = ActorPlacement {
            draw_scale_3d: mirrored.then_some([-1., 1., 1.]),
            ..default()
        };
        Ok(self.upload(decode(bytes, actor)?, false))
    }

    #[cfg(not(feature = "game-client"))]
    fn clear(&mut self) {
        if let Some(id) = self.current.take() {
            self.commands.entity(id).despawn();
        }
    }

    fn preview_material(&mut self, surface: Surface, studio: bool) -> SectionMaterial {
        let mut material = StandardMaterial {
            // Plain color maps carry no specular signal. Reflections are authored in MeshFx.
            reflectance: 0.0,
            perceptual_roughness: 1.0,
            cull_mode: None,
            double_sided: true,
            ..default()
        };
        if let Some((digest, alpha_mode, fx)) = surface {
            let path = |digest: [u8; 32]| {
                let hash: String = digest.iter().map(|b| format!("{b:02x}")).collect();
                format!("textures/{hash}.ktx2")
            };
            let load = |file: String, srgb: bool| {
                self.server
                    .load_builder()
                    .with_settings(move |s: &mut ImageLoaderSettings| {
                        s.asset_usage = RenderAssetUsages::RENDER_WORLD;
                        s.is_srgb = srgb;
                        s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                            address_mode_u: ImageAddressMode::Repeat,
                            address_mode_v: ImageAddressMode::Repeat,
                            ..ImageSamplerDescriptor::linear()
                        });
                    })
                    .load(file)
            };
            let texture = load(path(digest), true);
            if let Some((mut profile, normal, clip)) = fx {
                let normals = if profile[5].w > 0. {
                    let file = path(normal);
                    #[cfg(all(feature = "game-client", target_arch = "wasm32"))]
                    let bc5 = crate::static_world::runtime::has_bc5(&file);
                    #[cfg(not(all(feature = "game-client", target_arch = "wasm32")))]
                    let bc5 = false;
                    if bc5 {
                        // Internal shader flag only. Serialized strength stays positive.
                        profile[5].w = -profile[5].w;
                        Some(load(format!("desktop/bc5/{file}"), false))
                    } else {
                        Some(load(file, true))
                    }
                } else {
                    None
                };
                return SectionMaterial::Custom(self.custom.add(MeshFx {
                    lamp_depth: None,
                    texture: (clip.z <= 1.).then(|| texture.clone()),
                    frames: (clip.z > 1.).then_some(texture),
                    clip,
                    profile,
                    normals,
                }));
            }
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
        if studio {
            SectionMaterial::Standard(self.materials.add(material))
        } else {
            SectionMaterial::Custom(self.custom.add(plain_world(material)))
        }
    }
}

// The isolated model studio keeps its own preview material. Plain world
// sections must receive the same occluded local lights as authored graphs.
pub(crate) fn plain_world(material: StandardMaterial) -> MeshFx {
    let mut profile = [Vec4::ZERO; 7];
    profile[3] = Vec4::from_array(material.base_color.to_linear().to_f32_array());
    let (mode, threshold) = match material.alpha_mode {
        AlphaMode::Mask(cut) => (1., cut),
        AlphaMode::Blend => (2., 0.),
        AlphaMode::Add => (3., 0.),
        _ => (0., 0.),
    };
    profile[6] = Vec4::new(0., 0., mode, threshold);
    MeshFx {
        texture: material.base_color_texture,
        frames: None,
        normals: None,
        profile,
        // Private shader mode. Not a serialized material operation.
        clip: Vec4::new(-24., material.diffuse_transmission, 0., 0.),
        lamp_depth: None,
    }
}

#[test]
fn plain_world_material_preserves_alpha_and_transmission() {
    for alpha in [
        AlphaMode::Opaque,
        AlphaMode::Mask(0.625),
        AlphaMode::Blend,
        AlphaMode::Add,
    ] {
        let m = plain_world(StandardMaterial {
            alpha_mode: alpha,
            diffuse_transmission: 0.4,
            ..default()
        });
        assert_eq!(m.alpha_mode(), alpha);
        if let AlphaMode::Mask(cut) = alpha {
            assert_eq!(m.profile[6].w, cut)
        }
        assert_eq!(m.clip.y, 0.4);
    }
}

type Surface = Option<([u8; 32], AlphaMode, Option<(Profile, [u8; 32], Vec4)>)>;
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
    let (bytes, stride) = if let Some(b) = bytes.strip_prefix(b"SUR3") {
        (b, 204)
    } else if let Some(b) = bytes.strip_prefix(b"SUR2") {
        (b, 188)
    } else {
        (
            bytes.strip_prefix(b"SUR1").ok_or("Invalid surface table")?,
            44,
        )
    };
    if bytes.len() > stride * 1024 || bytes.len() % stride != 0 {
        return Err("Invalid surface count");
    }
    let mut end = 0;
    let mut result = Vec::new();
    for record in bytes.chunks_exact(stride) {
        let word = |i: usize| u32::from_le_bytes(record[i..i + 4].try_into().unwrap()) as usize;
        let first = word(0);
        let length = word(4);
        if first != end || length == 0 || length % 3 != 0 || length > count - end {
            return Err("Invalid surface range");
        }
        // Empty siblings of an assigned slot keep the untextured preview.
        if word(8) == 65535 && record[12..].iter().all(|v| *v == 0) {
            end += length;
            result.push((first..end, None));
            continue;
        }
        let mode = match word(8) {
            0 => AlphaMode::Opaque,
            n @ 1..=256 => AlphaMode::Mask((n - 1) as f32 / 255.0),
            257 => AlphaMode::Blend,
            258 => AlphaMode::Add,
            _ => return Err("Invalid alpha reference"),
        };
        end += length;
        let fx = if record[44..].iter().any(|v| *v != 0) {
            let profile = read_profile(&record[44..156])?;
            let normal: [u8; 32] = record[156..188].try_into().unwrap();
            if (normal != [0; 32]) != (profile[5].w > 0.) {
                return Err("Invalid normal map");
            }
            let clip = if stride == 204 {
                l2_bevy::bsp_render::precision::read_clip(&record[188..])?
            } else {
                Vec4::ZERO
            };
            Some((profile, normal, clip))
        } else {
            None
        };
        result.push((
            first..end,
            Some((record[12..44].try_into().unwrap(), mode, fx)),
        ));
    }
    if end != count {
        return Err("Incomplete surface table");
    }
    Ok(result)
}

#[cfg(any(test, not(feature = "game-client")))]
fn triple<T: std::str::FromStr>(s: &str) -> Option<[T; 3]> {
    let mut iter = s.split(',');
    let v = [
        iter.next()?.parse().ok()?,
        iter.next()?.parse().ok()?,
        iter.next()?.parse().ok()?,
    ];
    iter.next().is_none().then_some(v)
}
#[cfg(any(test, not(feature = "game-client")))]
fn actor_fields(action: &str) -> Option<ActorPlacement> {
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

#[cfg_attr(feature = "game-client", allow(dead_code))]
struct Placed {
    billboard: bool,
    transform: Transform,
    min: Vec3,
    max: Vec3,
    parts: Parts,
}

#[cfg(any(test, not(feature = "game-client")))]
const BAD_GROUP: &str = "Неверный набор размещений";

#[cfg(any(test, not(feature = "game-client")))]
struct Scene {
    focus: Vec4,
    batches: Vec<Batch>,
}
#[cfg(any(test, not(feature = "game-client")))]
struct Batch {
    model: Placed,
    transforms: Vec<Transform>,
}

// The first line for a model consumes its geometry, subsequent zero sizes
// reuse that packet. Opposite handedness requires a separate index order.
#[cfg(any(test, not(feature = "game-client")))]
fn prepare(action: &str, bytes: &[u8]) -> Result<Scene, &'static str> {
    let Some(lines) = action.strip_prefix("group\n") else {
        let actor = actor_fields(action).ok_or("Неверные поля размещения")?;
        let model = decode(bytes, actor)?;
        let focus = frame(&model.transform, model.min, model.max)?;
        return Ok(Scene {
            focus,
            batches: vec![Batch {
                transforms: vec![model.transform],
                model,
            }],
        });
    };
    if lines.len() > 8192 || bytes.len() > 16 * 1024 * 1024 {
        return Err(BAD_GROUP);
    }
    let mut remaining = bytes;
    let mut packet = None;
    let mut variants = [None; 2];
    let mut batches: Vec<Batch> = Vec::new();
    let mut corners = Vec::new();
    let mut sections = 0;
    for (i, line) in lines.lines().enumerate() {
        if i >= 32 {
            return Err(BAD_GROUP);
        }
        let mut fields = line.splitn(3, ':');
        let size = fields
            .next()
            .and_then(|v| v.parse::<usize>().ok())
            .ok_or(BAD_GROUP)?;
        if size != 0 {
            let (chunk, rest) = remaining.split_at_checked(size).ok_or(BAD_GROUP)?;
            packet = Some(chunk);
            remaining = rest;
            variants = [None; 2];
        }
        let bytes = packet.ok_or(BAD_GROUP)?;
        let point = triple(fields.next().ok_or(BAD_GROUP)?).ok_or(BAD_GROUP)?;
        let actor = fields.next().and_then(actor_fields).ok_or(BAD_GROUP)?;
        let transform = actor.preview_transform(Vec3::from_array(point))?;
        let variant = usize::from(reflected(&transform));
        let index = match variants[variant] {
            Some(index) => index,
            None => {
                let model = decode(bytes, actor)?;
                let index = batches.len();
                batches.push(Batch {
                    model,
                    transforms: vec![],
                });
                variants[variant] = Some(index);
                index
            }
        };
        let batch = &mut batches[index];
        sections += batch.model.parts.len();
        if sections > 1024 {
            return Err("Слишком много секций. Уменьшите радиус.");
        }
        batch.transforms.push(transform);
        let (lo, hi) = (batch.model.min, batch.model.max);
        for x in [lo.x, hi.x] {
            for y in [lo.y, hi.y] {
                for z in [lo.z, hi.z] {
                    let p = transform.transform_point(Vec3::new(x, y, z));
                    if !p.is_finite() || p.abs().max_element() >= 100_000. {
                        return Err(BAD_GROUP);
                    }
                    corners.push(p);
                }
            }
        }
    }
    if !remaining.is_empty() || corners.is_empty() {
        return Err(BAD_GROUP);
    }
    let lo = corners.iter().copied().reduce(Vec3::min).unwrap();
    let hi = corners.iter().copied().reduce(Vec3::max).unwrap();
    let center = (lo + hi) * 0.5;
    let radius = corners
        .iter()
        .map(|p| p.distance(center))
        .fold(0., f32::max);
    Ok(Scene {
        focus: center.extend(radius),
        batches,
    })
}

fn reflected(t: &Transform) -> bool {
    t.scale.x * t.scale.y * t.scale.z < 0.
}

#[cfg(any(test, not(feature = "game-client")))]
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
    let tail = &bytes[20 + n * 32 + (count * 2).next_multiple_of(4)..];
    let billboard = tail.starts_with(b"BB01");
    let tail = tail.strip_prefix(b"BB01").unwrap_or(tail);
    let (colors, records) = if let Some(body) = tail.strip_prefix(b"VC01") {
        let (color, rest) = body.split_at_checked(4 * n).ok_or("short vertex colors")?;
        (Some(color), rest)
    } else {
        (None, tail)
    };
    // UV01 lists three 2-bit channel indices for each nonempty section, followed by
    // only the referenced extra streams, in ascending channel order.
    let mut streams = [None; 4];
    let (channels, records) = if let Some(body) = records.strip_prefix(b"UV01") {
        let (size, body) = body.split_at_checked(2).ok_or("short UV header")?;
        let len = u16::from_le_bytes(size.try_into().unwrap()) as usize;
        let (channels, mut rest) = body.split_at_checked(len).ok_or("short UV list")?;
        if !(1..=1024).contains(&len) || channels.iter().any(|&k| k > 63) {
            return Err("invalid UV list");
        }
        for (k, stream) in streams.iter_mut().enumerate().skip(1) {
            if channels
                .iter()
                .any(|&v| [v & 3, (v >> 2) & 3, v >> 4].contains(&(k as u8)))
            {
                let (data, next) = rest.split_at_checked(8 * n).ok_or("short UV stream")?;
                if data
                    .chunks_exact(4)
                    .any(|b| !f32::from_le_bytes(b.try_into().unwrap()).is_finite())
                {
                    return Err("invalid UV stream");
                }
                *stream = Some(data);
                rest = next;
            }
        }
        (Some(channels), rest)
    } else {
        (None, records)
    };
    let bindings = sections(records, count)?;
    if channels.is_some_and(|list| list.len() != bindings.len()) {
        return Err("UV section mismatch");
    }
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

    // A reflected parent reverses front faces. Correct only the preview copy.
    if reflected(&transform) {
        for triangle in indices.chunks_exact_mut(3) {
            triangle.swap(1, 2);
        }
    }
    let mut parts = Vec::new();
    // Compact each section independently. Vertices shared by multiple sections
    // keep their original attributes. Empty slots create no draw calls.
    for (slot, (range, surface)) in bindings.into_iter().enumerate() {
        let code = channels.map_or(0, |list| list[slot]);
        let pair = matches!(&surface,Some((_,_,Some((_,_,clip)))) if matches!(clip.x,-8.|-9.|-10.|-17.|-18.|-22.));
        // A texture mask and VertexColor are mutually exclusive. Reuse the
        // float color attribute for a third UV without a separate vertex shader.
        let mask_uv =
            matches!(&surface,Some((_,_,Some((_,_,clip)))) if clip.x == -9. && clip.w == 2.);
        let (a, b, m) = (code & 3, (code >> 2) & 3, code >> 4);
        if (!pair && code > 3)
            || (!mask_uv && (m != 0 || pair && a == b))
            || (mask_uv && (m == a || m == b))
        {
            return Err("incompatible UV pair");
        }
        let coord = |channel: u8, i: usize| {
            if let Some(data) = streams[channel as usize] {
                let at = i * 8;
                [at, at + 4].map(|j| f32::from_le_bytes(data[j..j + 4].try_into().unwrap()))
            } else {
                uv[i]
            }
        };
        let mut secondary = Vec::new();
        let mut remap = std::collections::HashMap::new();
        let mut vertices = Vec::new();
        let mut directions = Vec::new();
        let mut coords = Vec::new();
        let mut rgba: Vec<[f32; 4]> = Vec::new();
        let needs_colors = matches!(&surface,Some((_,_,Some((_,_,clip)))) if matches!(clip.x,-4.|-7.|-10.|-15.|-16.|-17.));
        if needs_colors && colors.is_none() {
            return Err("missing vertex colors");
        }
        let mut local = Vec::with_capacity(range.len());
        for &i in &indices[range] {
            local.push(*remap.entry(i).or_insert_with(|| {
                let index = vertices.len() as u16;
                vertices.push(pos[i as usize]);
                directions.push(normals[i as usize]);
                coords.push(coord(a, i as usize));
                if pair {
                    secondary.push(coord(b, i as usize));
                }
                if mask_uv {
                    let [u, v] = coord(m, i as usize);
                    rgba.push([u, v, 0., 1.]);
                }
                if needs_colors && let Some(bgra) = colors {
                    let at = i as usize * 4;
                    rgba.push([2, 1, 0, 3].map(|k| f32::from(bgra[at + k]) / 255.));
                }
                index
            }));
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, directions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, coords);
        if pair {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, secondary);
        }
        if needs_colors || mask_uv {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, rgba);
        }
        mesh.insert_indices(Indices::U16(local));
        parts.push((mesh, surface));
    }
    Ok(Placed {
        billboard,
        transform,
        min,
        max,
        parts,
    })
}

#[test]
fn billboard_tracks_each_eye_position_around_the_chunk_pivot() {
    let origin = Vec3::new(81.92, 0., -163.84);
    let mut pose = Transform::from_xyz(25., -32., 4.).with_scale(Vec3::new(2., 3., 0.5));
    let pivot = origin + pose.translation;
    for dir in [
        Vec3::X,
        -Vec3::X,
        Vec3::Z,
        -Vec3::Z,
        Vec3::new(0.6, 0., 0.8),
    ] {
        face_camera(&mut pose, origin, pivot + dir * 12. + Vec3::Y * 8.);
        assert!(pose.forward().as_vec3().abs_diff_eq(dir, 1e-5));
        assert!(pose.up().as_vec3().abs_diff_eq(Vec3::Y, 1e-5));
        assert_eq!(origin + pose.translation, pivot);
        assert_eq!(pose.scale, Vec3::new(2., 3., 0.5));
    }
    let saved = pose.rotation;
    face_camera(&mut pose, origin, pivot + Vec3::Y);
    assert_eq!(pose.rotation, saved);
    pose.scale.z *= -1.;
    face_camera(&mut pose, origin, pivot + Vec3::X);
    assert!(pose.transform_point(Vec3::NEG_Z).x > pose.translation.x);
}

#[test]
fn profile_is_per_section() {
    let mut data = vec![0u8; 192];
    data[..4].copy_from_slice(b"SUR2");
    data[8..12].copy_from_slice(&3u32.to_le_bytes());
    data[48..52].copy_from_slice(&0.5f32.to_le_bytes());
    assert_eq!(
        sections(&data, 3).unwrap()[0].1.unwrap().2.unwrap().0[0].x,
        0.5
    );
    data[48..52].copy_from_slice(&f32::INFINITY.to_le_bytes());
    assert!(sections(&data, 3).is_err());
    assert!(sections(&data[..191], 3).is_err());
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
    assert!(matches!(parts[0].1, Some((_, AlphaMode::Opaque, None))));
    assert!(matches!(parts[1].1,Some((_,AlphaMode::Mask(x),None)) if x==10.0/255.0));
    assert!(sections(&records, 9).is_err());
    assert!(sections(&records[0..90], 6).is_err());
    records[56..60].copy_from_slice(&257u32.to_le_bytes());
    assert!(matches!(
        sections(&records, 6).unwrap()[1].1,
        Some((_, AlphaMode::Blend, None))
    ));
    records[56..60].copy_from_slice(&258u32.to_le_bytes());
    assert!(matches!(
        sections(&records, 6).unwrap()[1].1,
        Some((_, AlphaMode::Add, None))
    ));
    records[56..60].copy_from_slice(&65535u32.to_le_bytes());
    records[60..92].fill(0);
    assert!(sections(&records, 6).unwrap()[1].1.is_none());
    records[60] = 1;
    assert!(sections(&records, 6).is_err());
    records[56..60].copy_from_slice(&259u32.to_le_bytes());
    assert!(sections(&records, 6).is_err());
    records[56..60].copy_from_slice(&0u32.to_le_bytes());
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
    let mut placed = decode(&bytes, ActorPlacement::default()).unwrap();
    let mesh = &mut placed.parts[0].0;
    assert_eq!(mesh.asset_usage, RenderAssetUsages::RENDER_WORLD);
    let uploaded = mesh.take_gpu_data().unwrap();
    assert_eq!(uploaded.count_vertices(), 3);
    assert!(mesh.take_gpu_data().is_err());
    assert_eq!(
        decode(&bytes, ActorPlacement::default()).unwrap().parts[0]
            .0
            .count_vertices(),
        3
    );
    assert!(!decode(&bytes, ActorPlacement::default()).unwrap().billboard);
    let mut uv = bytes.clone();
    uv.extend(b"UV01\x01\x00\x02");
    uv.extend(0.75f32.to_le_bytes());
    uv.extend([0; 20]);
    let placed = decode(&uv, ActorPlacement::default()).unwrap();
    let Some(bevy::mesh::VertexAttributeValues::Float32x2(v)) =
        placed.parts[0].0.attribute(Mesh::ATTRIBUTE_UV_0)
    else {
        panic!()
    };
    assert_eq!(v[0], [0.75, 0.]);
    assert!(decode(&uv[..uv.len() - 1], ActorPlacement::default()).is_err());
    let mut pair = uv.clone();
    pair[130] = 8;
    pair.extend(b"SUR3");
    let mut section = [0; 204];
    section[4] = 3;
    for (i, v) in [-8f32, 1., 2., 0.].iter().enumerate() {
        section[188 + i * 4..192 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    pair.extend(section);
    let mesh = &decode(&pair, ActorPlacement::default()).unwrap().parts[0].0;
    let Some(bevy::mesh::VertexAttributeValues::Float32x2(b)) =
        mesh.attribute(Mesh::ATTRIBUTE_UV_1)
    else {
        panic!()
    };
    assert_eq!(b[0], [0.75, 0.]);
    let mut triple = uv[..131].to_vec();
    triple[130] = 18; // UV2, UV0, mask UV1
    triple.extend((-1.5f32).to_le_bytes());
    triple.extend([0; 20]);
    triple.extend(&uv[131..]);
    triple.extend(b"SUR3");
    for (i, v) in [-9f32, 0., 3., 2.].iter().enumerate() {
        section[188 + i * 4..192 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    triple.extend(section);
    let mesh = &decode(&triple, ActorPlacement::default()).unwrap().parts[0].0;
    let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
        mesh.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!()
    };
    assert_eq!(colors[0], [-1.5, 0., 0., 1.]);
    uv[130] = 4;
    assert!(decode(&uv, ActorPlacement::default()).is_err());
    let mut flagged = bytes.clone();
    flagged.extend_from_slice(b"BB01");
    assert!(
        decode(&flagged, ActorPlacement::default())
            .unwrap()
            .billboard
    );
    flagged.extend_from_slice(b"BB01");
    assert!(decode(&flagged, ActorPlacement::default()).is_err());
    let mut short = bytes.clone();
    short.extend(b"VC01");
    assert!(decode(&short, ActorPlacement::default()).is_err());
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

#[test]
fn comparison_reuses_sections_and_accounts_for_handedness_and_bounds() {
    let mut bytes = vec![0u8; 124];
    bytes[0] = 3;
    bytes[4] = 3;
    bytes[118] = 1;
    bytes[120] = 2;
    bytes[32..36].copy_from_slice(&2_f32.to_le_bytes());
    bytes[48..52].copy_from_slice(&1_f32.to_le_bytes());
    let line = "124:0,0,0:show||||";
    let repeat = "0:4,0,0:show|0,16384,0|||";
    let mirror = "0:-4,0,0:show||2|-1,1,1|";
    let action = format!("group\n{line}\n{repeat}\n{mirror}");
    let scene = prepare(&action, &bytes).unwrap();
    assert_eq!(scene.batches.len(), 2);
    assert_eq!(scene.batches[0].transforms.len(), 2);
    assert_eq!(scene.batches[1].transforms.len(), 1);
    assert!(
        scene
            .focus
            .truncate()
            .abs_diff_eq(Vec3::new(-2., 1., 1.), 1e-5)
    );
    let pair = format!("group\n{line}\n{line}");
    let data = [bytes.as_slice(), bytes.as_slice()].concat();
    assert_eq!(prepare(&pair, &data).unwrap().batches.len(), 2);
    assert!(prepare(&pair, &bytes).is_err());
    assert!(prepare(&action, &data).is_err());
    assert!(prepare(&format!("group\n{repeat}"), &bytes).is_err());
    assert!(prepare(&format!("group\n{line}\n0:NaN,0,0:show||||"), &bytes).is_err());
    assert!(prepare(&format!("group\n{line}\n0:0,0,0:show||||0,1,0"), &bytes).is_err());
    assert!(
        prepare(
            &format!("group\n{line}{}", format!("\n{repeat}").repeat(32)),
            &bytes
        )
        .is_err()
    );
    assert!(prepare("show||||", &bytes).is_ok());
}
