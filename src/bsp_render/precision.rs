//! Diagnostic rendering of the indexed solid mesh, independent of BSM1 and physics.
use bevy::{
    asset::RenderAssetUsages,
    math::DVec3,
    mesh::{Indices, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, VertexFormat,
    },
    shader::ShaderRef,
};

pub type Profile = [Vec4; 7];

pub fn read_profile(bytes: &[u8]) -> Result<Profile, &'static str> {
    if bytes.len() != 112 {
        return Err("Invalid profile size");
    }
    let p: [f32; 28] =
        std::array::from_fn(|i| f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()));
    if !p.iter().all(|x| x.is_finite() && x.abs() <= 64.)
        || ![3, 12, 13, 14, 16, 17, 18, 20, 21, 27]
            .into_iter()
            .all(|i| (0.0..=1.).contains(&p[i]))
        || !(0.0..=16.).contains(&p[22])
        || !(0.0..=4.).contains(&p[23])
        || !(0.0..=4.).contains(&p[26])
        || p[26].fract() != 0.
    {
        return Err("Invalid surface profile");
    }
    Ok(std::array::from_fn(|i| {
        Vec4::from_slice(&p[4 * i..4 * i + 4])
    }))
}

pub fn read_clip(bytes: &[u8]) -> Result<Vec4, &'static str> {
    if bytes.len() != 16 {
        return Err("Invalid clip size");
    }
    let [fps, start, count, pad]: [f32; 4] =
        std::array::from_fn(|i| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap()));
    if bytes.iter().all(|&v| v == 0) {
        return Ok(Vec4::ZERO);
    }
    // Static arrays use a mode instead of FPS. The fourth component is never a clock.
    let flag = matches!(start, 0. | 1.);
    let strength = (0.0..=16.).contains(&pad);
    let gain = (0.0..=4.).contains(&start);
    let axes = start.fract() == 0. && (0.0..=15.).contains(&start);
    if (fps == -23.
        && count.fract() == 0.
        && (4.0..=66.).contains(&count)
        && (0.01..=240.).contains(&start)
        && strength)
        || (fps == -4. && count == 2. && matches!(start, 0. | 1.) && pad == 0.)
        || (fps == -5. && count == 5. && start.abs() <= 64. && pad.abs() <= 64.)
        || (fps == -6. && count == 5. && start == 0. && pad == 0.)
        || (fps == -7. && count == 1. && start == 0. && pad == 0.)
        || (fps == -8. && count == 2. && (0.0..=4.0).contains(&start) && pad == 0.)
        || (fps == -9.
            && count == 3.
            && (flag || (2.0..=6.).contains(&start) || (7.0..=11.).contains(&start))
            && matches!(pad, 0. | 1. | 2.))
        || (fps == -10. && count == 2. && matches!(start, 0. | 1.) && pad == 0.)
        || (fps == -11. && count == 2. && start == 0. && pad == 0.)
        || (matches!(fps, -12. | -13.)
            && axes
            && (fps == -12. || start <= 2.)
            && ((count == 1. && pad == 0.) || (count == 3. && strength)))
        || (fps == -14. && flag && ((count == 3. && pad == 0.) || (count == 5. && strength)))
        || (fps == -15. && count == 1. && start == 0. && pad == 0.)
        || (matches!(fps, -16. | -17.) && count == 4. && flag && strength)
        || (fps == -18. && count == 4. && gain && strength)
        || (fps == -19. && count == 4. && (0.0..=16.).contains(&start) && pad == 0.)
        || (matches!(fps, -20. | -21.)
            && matches!(count, 2. | 4.)
            && start.abs() <= 64.
            && pad.abs() <= 64.)
        || (fps == -22. && count == 3. && (0.0..=16.).contains(&start) && pad == 0.)
    {
        return Ok(Vec4::new(fps, start, count, pad));
    }
    if count == 3.
        && ((fps == -1. && (0.0..=16.).contains(&start) && pad == 0.)
            || (fps == -2. && start.abs() <= 64. && pad.abs() <= 64.)
            || (fps == -3. && start == 0. && pad == 0.))
    {
        return Ok(Vec4::new(fps, start, count, pad));
    }
    if !(0.01..=240.).contains(&fps)
        || !(2.0..=256.).contains(&count)
        || count.fract() != 0.
        || !(-1.0..count).contains(&start)
        || start.fract() != 0.
        || pad != 0.
    {
        return Err("Invalid animation timing");
    }
    Ok(Vec4::new(fps, start, count, 0.))
}

#[test]
fn clip_timing_is_bounded() {
    let parse = |a: [f32; 4]| read_clip(a.map(f32::to_le_bytes).as_flattened());
    assert_eq!(parse([-2., 1., 3., -0.25]).unwrap().w, -0.25);
    assert!(parse([-1., 0.5, 3., 0.]).is_ok());
    assert!(parse([-3., 0., 3., 0.]).is_ok());
    assert!(parse([-4., 1., 2., 0.]).is_ok());
    assert!(parse([-4., 0., 3., 0.]).is_err());
    assert!(parse([-5., 1., 5., -2.]).is_ok());
    assert!(parse([-6., 1., 5., 0.]).is_err());
    assert!(parse([-7., 0., 1., 0.]).is_ok());
    assert!(parse([-8., 2., 2., 0.]).is_ok());
    assert!(parse([-9., 0., 3., 1.]).is_ok());
    assert!(parse([-9., 0., 3., 2.]).is_ok());
    assert!(parse([-9., 0., 3., 3.]).is_err());
    assert!(parse([-10., 1., 2., 0.]).is_ok());
    assert!(parse([-11., 0., 2., 0.]).is_ok());
    for clip in [
        [-9., 9., 3., 1.],
        [-12., 15., 1., 0.],
        [-13., 2., 3., 1.],
        [-14., 1., 5., 1.],
        [-15., 0., 1., 0.],
        [-16., 0., 4., 1.],
        [-17., 1., 4., 1.],
        [-18., 4., 4., 1.],
        [-19., 1., 4., 0.],
        [-20., -2., 2., 0.5],
        [-21., 0., 4., 1.],
        [-22., 1., 3., 0.],
    ] {
        assert!(parse(clip).is_ok());
        assert!(parse([clip[0], clip[1], 6., clip[3]]).is_err());
    }
    assert!(parse([-23., 16., 18., 1.]).is_ok());
    assert!(parse([-23., 16., 3., 1.]).is_err());
    assert!(parse([-13., 3., 1., 0.]).is_err());
    assert!(parse([-12., 2.5, 1., 0.]).is_err());
    assert!(parse([-18., 1., 4., f32::NAN]).is_err());
    assert!(parse([-1., 1., 2., 0.]).is_err());
    assert!(parse([-2., 0., 3., f32::NAN]).is_err());
    assert_eq!(parse([20., 1., 10., 0.]).unwrap().z, 10.);
    assert!(parse([20., 10., 10., 0.]).is_err());
    assert!(parse([f32::NAN, 0., 10., 0.]).is_err());
    assert!(parse([20., 0., 1., 0.]).is_err());
}

pub fn blend(p: &Profile) -> AlphaMode {
    match p[6].z as i32 {
        1 => AlphaMode::Mask(p[6].w),
        2 | 4 => AlphaMode::Blend,
        3 => AlphaMode::Add,
        _ => AlphaMode::Opaque,
    }
}

#[test]
fn bounded_profile() {
    let mut p = [0u8; 112];
    p[104..108].copy_from_slice(&3f32.to_le_bytes());
    assert!(matches!(blend(&read_profile(&p).unwrap()), AlphaMode::Add));
    assert!(read_profile(&p[..111]).is_err());
    p[104..108].copy_from_slice(&4f32.to_le_bytes());
    assert!(matches!(
        blend(&read_profile(&p).unwrap()),
        AlphaMode::Blend
    ));
    for invalid in [0.5, 5., f32::NAN] {
        p[104..108].copy_from_slice(&invalid.to_le_bytes());
        assert!(read_profile(&p).is_err());
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct MeshFx {
    #[texture(1)]
    #[sampler(2)]
    pub texture: Option<Handle<Image>>,
    #[uniform(4)]
    pub profile: Profile,
    #[texture(5)]
    pub normals: Option<Handle<Image>>,
    #[texture(6, dimension = "2d_array")]
    #[sampler(7)]
    pub frames: Option<Handle<Image>>,
    #[uniform(8)]
    pub clip: Vec4,
    #[texture(9, dimension = "2d_array")]
    pub lamp_depth: Option<Handle<Image>>,
}
impl Material for MeshFx {
    fn alpha_mode(&self) -> AlphaMode {
        blend(&self.profile)
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/bsp_split.wgsl".into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        true
    }
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(f) = &mut descriptor.fragment {
            f.shader_defs.push("STATIC_SURFACE".into());
        }
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

const POSITION_LOW: MeshVertexAttribute =
    MeshVertexAttribute::new("BspPositionLow", 0x42535001, VertexFormat::Float32x3);

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone, Default)]
pub struct SplitMaterial {
    #[uniform(0)]
    pub color: LinearRgba,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Option<Handle<Image>>,
    #[uniform(3)]
    pub motion: [Vec4; 2],
    #[uniform(4)]
    pub profile: Profile,
    #[texture(5)]
    pub normals: Option<Handle<Image>>,
    #[texture(6, dimension = "2d_array")]
    #[sampler(7)]
    pub frames: Option<Handle<Image>>,
    #[uniform(8)]
    pub clip: Vec4,
    #[texture(9, dimension = "2d_array")]
    pub lamp_depth: Option<Handle<Image>>,
}

// Mark playback only once the texture is loaded. An open chain must not
// start on its last layer when a model is selected late in a session.
trait ClipSource: Material {
    fn frames(&self) -> Option<&Handle<Image>>;
    fn timing(&mut self) -> &mut Vec4;
}
impl ClipSource for MeshFx {
    fn frames(&self) -> Option<&Handle<Image>> {
        self.frames.as_ref().filter(|_| self.clip.x > 0.)
    }
    fn timing(&mut self) -> &mut Vec4 {
        &mut self.clip
    }
}
impl ClipSource for SplitMaterial {
    fn frames(&self) -> Option<&Handle<Image>> {
        self.frames.as_ref().filter(|_| self.clip.x > 0.)
    }
    fn timing(&mut self) -> &mut Vec4 {
        &mut self.clip
    }
}
fn start_clips<T: ClipSource>(
    mut changes: MessageReader<AssetEvent<T>>,
    mut materials: ResMut<Assets<T>>,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
    time: Res<Time>,
    mut waiting: Local<Vec<AssetId<T>>>,
) {
    for event in changes.read() {
        if let AssetEvent::Added { id } = event
            && materials.get(*id).and_then(ClipSource::frames).is_some()
        {
            waiting.push(*id);
        }
    }
    waiting.retain(|&id| {
        let Some(texture) = materials.get(id).and_then(ClipSource::frames) else {
            return false;
        };
        if !images.contains(texture.id()) && !server.is_loaded(texture.id()) {
            return !matches!(
                server.get_load_state(texture.id()),
                Some(bevy::asset::LoadState::Failed(_))
            );
        }
        if let Some(mut m) = materials.get_mut(id) {
            m.timing().w = time.elapsed_secs_wrapped();
        }
        false
    });
}
pub fn register_clip_clocks(app: &mut App) {
    app.add_systems(Update, start_clips::<MeshFx>);
    if app.world().contains_resource::<Assets<SplitMaterial>>() {
        app.add_systems(Update, start_clips::<SplitMaterial>);
    }
}

impl SplitMaterial {
    pub fn surface(
        color: LinearRgba,
        texture: Option<Handle<Image>>,
        effect: Option<&super::scene::Effect>,
        normals: Option<Handle<Image>>,
    ) -> Self {
        let clip = effect
            .filter(|p| p.motion[1].z == 5.)
            .map_or(Vec4::ZERO, |p| p.motion[0]);
        let (texture, frames) = if clip.z > 1. {
            (None, texture)
        } else {
            (texture, None)
        };
        Self {
            lamp_depth: None,
            clip,
            frames,
            color: effect.map_or(color, |p| p.tint),
            texture,
            profile: effect.map_or(default(), |p| p.profile),
            normals,
            motion: effect.map_or([Vec4::ZERO; 2], |p| p.motion),
        }
    }
}

impl Material for SplitMaterial {
    fn alpha_mode(&self) -> AlphaMode {
        if self.motion[1].z == 5. {
            return blend(&self.profile);
        }
        if self.color.alpha < 1. || self.motion[1].z >= 2. {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    }

    fn vertex_shader() -> ShaderRef {
        "shaders/bsp_split.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    // Only the depth map may approximate positions using the high component.
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        true
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // For opaque shadow draws the default position is the rounded f32
        // vertex, already much finer than a shadow texel. Keep Bevy's layout.
        if descriptor.fragment.is_none() {
            descriptor.primitive.cull_mode = None;
            return Ok(());
        }
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            POSITION_LOW.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
        ])?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

fn normal([a, b, c]: [DVec3; 3]) -> DVec3 {
    (b - a).cross(c - a)
}

/// Use the same BSPIDX01 bytes as the validated collision asset. Keep every
/// index, including separate topological vertices at coincident contacts.
pub fn split_mesh(bytes: &[u8]) -> Result<Mesh, &'static str> {
    let (vertices, triangles) =
        crate::bsp::mixed::contacts::decode_indexed(bytes, 1_000_000, 250_000)?;
    let uv = vec![[0., 0.]; vertices.len()];
    build(&vertices, &triangles, uv)
}

pub(super) fn build(
    vertices: &[[f64; 3]],
    triangles: &[[usize; 3]],
    uv: Vec<[f32; 2]>,
) -> Result<Mesh, &'static str> {
    if triangles.is_empty() {
        return Err("empty BSP mesh");
    }
    let mut high = Vec::with_capacity(vertices.len());
    let mut low = Vec::with_capacity(vertices.len());
    for &vertex in vertices {
        let p = DVec3::from_array(vertex);
        let hi = p.as_vec3();
        let lo = (p - hi.as_dvec3()).as_vec3();
        if !hi.is_finite() || !lo.is_finite() {
            return Err("BSP position outside f32 range");
        }
        high.push(hi.to_array());
        low.push(lo.to_array());
    }

    let mut indices = Vec::with_capacity(triangles.len() * 3);
    for &ids in triangles {
        let exact = normal(ids.map(|i| DVec3::from_array(vertices[i])));
        let decoded =
            normal(ids.map(|i| {
                Vec3::from_array(high[i]).as_dvec3() + Vec3::from_array(low[i]).as_dvec3()
            }));
        let dot = decoded.dot(exact);
        if !dot.is_finite() || dot <= 0. {
            return Err("BSP split position loses triangle orientation");
        }
        indices.extend(ids.map(|i| i as u32));
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, high);
    mesh.insert_attribute(POSITION_LOW, low);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(indices));
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(x: f64, next: f64) -> Vec<u8> {
        let mut bytes = b"BSPIDX01".to_vec();
        bytes.extend(4u32.to_le_bytes());
        bytes.extend(2u32.to_le_bytes());
        for p in [[x, 0., 0.], [next, 0., 0.], [x, 1., 0.], [x, 0., 0.]] {
            bytes.extend(p.into_iter().flat_map(f64::to_le_bytes));
        }
        bytes.extend([0u32, 1, 2, 3, 2, 1].into_iter().flat_map(u32::to_le_bytes));
        bytes
    }

    #[test]
    fn retains_collapsed_edge_and_distinct_contact_ids() {
        let mesh = split_mesh(&fixture(100., 100. + 1e-10)).unwrap();
        let hi = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let lo = mesh.attribute(POSITION_LOW).unwrap().as_float3().unwrap();
        assert_eq!(hi.len(), 4);
        assert_eq!(hi[0], hi[1]);
        assert_ne!(lo[0], lo[1]);
        assert_eq!(hi[0], hi[3]);
        assert_eq!(lo[0], lo[3]);
        assert_eq!(
            mesh.indices().unwrap().iter().collect::<Vec<_>>(),
            [0, 1, 2, 3, 2, 1]
        );
    }

    #[test]
    fn rejects_invalid_or_unrepresentable_mesh_as_a_whole() {
        assert!(split_mesh(&fixture(0., 1e-60)).is_err());
        assert!(split_mesh(&fixture(0., 1e40)).is_err());
        assert!(split_mesh(&fixture(0., f64::NAN)).is_err());
        let mut bytes = fixture(0., 1.);
        bytes.pop();
        assert!(split_mesh(&bytes).is_err());
    }
}
