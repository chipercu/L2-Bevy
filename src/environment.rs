//! Rendering policy for one sky shared by streamed regions.
//! The art-directed cycle is independent of map import and the clock source.
use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader},
    camera::visibility::{NoFrustumCulling, RenderLayers},
    light::{CascadeShadowConfigBuilder, NotShadowCaster},
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use std::io::{Error, Result};
#[path = "lamp_masks.rs"]
pub(crate) mod masks;

#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    hour: f32,
    sun: f32,
    fill: f32,
    moon: f32,
    clouds: f32,
    wind: f32,
    visibility: f32,
    lamps: f32,
    shadows: bool,
    lamp_shadows: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            hour: 13.,
            sun: 10000.,
            fill: 300.,
            moon: 1.,
            clouds: 0.75,
            wind: 1.,
            visibility: 650.,
            lamps: 1.,
            shadows: false,
            lamp_shadows: true,
        }
    }
}
#[cfg(any(test, not(feature = "game-client")))]
impl Settings {
    pub fn parse(s: &str) -> Option<Self> {
        let mut it = s.split(',');
        let mut read = |max: f32| {
            it.next()?
                .parse::<f32>()
                .ok()
                .filter(|v| (0.0..=max).contains(v))
        };
        let settings = Self {
            hour: read(24.)?,
            sun: read(40000.)?,
            fill: read(1200.)?,
            moon: read(2.)?,
            clouds: read(2.)?,
            wind: read(5.)?,
            visibility: read(2000.)?,
            lamps: read(3.)?,
            shadows: match read(1.)? {
                0. => false,
                1. => true,
                _ => return None,
            },
            lamp_shadows: match it.next() {
                Some("1") | None => true,
                Some("0") => false,
                _ => return None,
            },
        };
        it.next().is_none().then_some(settings)
    }
}

#[derive(Debug)]
struct SkyState {
    sun: Vec3,
    day: f32,
    glow: f32,
    horizon: Vec3,
    zenith: Vec3,
    key: Vec3,
    lux: f32,
    ambient: Vec3,
}
fn ramp(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn cycle(s: Settings) -> SkyState {
    let phase = (s.hour.rem_euclid(24.) - 6.) * std::f32::consts::TAU / 24.;
    let (h, east) = phase.sin_cos();
    // Inclined orbit keeps the light basis nonsingular at noon and midnight.
    let sun = Vec3::new(east, 0.84 * h, 0.5425864 * h).normalize();
    let day = ramp(-0.24, 0.28, h);
    let glow = 1. - ramp(0., 0.42, h.abs());
    let horizon = Vec3::new(0.033, 0.054, 0.12)
        .lerp(Vec3::new(0.62, 0.78, 0.94), day)
        .lerp(Vec3::new(0.94, 0.37, 0.16), glow * 0.85);
    let zenith = Vec3::new(0.002, 0.005, 0.025).lerp(Vec3::new(0.05, 0.23, 0.58), day);
    let daylight = ramp(0., 0.6, h);
    let sun_color = Vec3::new(1., 0.45, 0.21).lerp(Vec3::new(1., 0.95, 0.86), daylight);
    let (key, lux) = if h >= 0. {
        (sun_color, s.sun * ramp(0., 0.35, h))
    } else {
        (
            Vec3::new(0.48, 0.64, 1.),
            s.moon * 920. * ramp(0., 0.35, -h),
        )
    };
    let ambient = Vec3::new(0.12, 0.19, 0.36).lerp(Vec3::new(0.87, 0.94, 1.), day);
    SkyState {
        sun,
        day,
        glow,
        horizon,
        zenith,
        key,
        lux,
        ambient,
    }
}
fn color(v: Vec3) -> Color {
    Color::linear_rgb(v.x, v.y, v.z)
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Sky {
    #[uniform(0)]
    params: [Vec4; 4],
    #[texture(1, dimension = "2d_array")]
    #[sampler(2)]
    atlas: Option<Handle<Image>>,
}
impl Material for Sky {
    fn vertex_shader() -> ShaderRef {
        "shaders/sky.wgsl".into()
    }
    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }
    fn enable_shadows() -> bool {
        false
    }
    fn enable_prepass() -> bool {
        false
    }
}
#[derive(Component)]
struct Sun;

#[derive(Asset, TypePath)]
struct Lamps(Vec<Lamp>, Vec<u8>);
struct Lamp {
    position: Vec3,
    range: f32,
    intensity: f32,
    color: Color,
}
impl Lamp {
    fn point_light(&self, index: usize, strength: f32) -> PointLight {
        // Bevy 0.19 copies shadow_depth_bias unchanged into ClusteredLight.
        // Our lamps never use Bevy shadow maps. A negative value carries
        // the baked layer through cluster sorting (see world_light.wgsl).
        PointLight {
            color: self.color,
            intensity: strength,
            range: self.range,
            shadow_maps_enabled: false,
            shadow_depth_bias: -((index + 1) as f32),
            ..default()
        }
    }
}
fn decode(data: &[u8]) -> Result<Lamps> {
    let invalid = || Error::other("Invalid light data");
    let baked = data.starts_with(b"L2E2");
    if data.len() < 8 || (!baked && &data[..4] != b"L2E1") {
        return Err(invalid());
    }
    let count = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if count > 4096 || data.len() < 8 + count * 28 {
        return Err(invalid());
    }
    let mut lamps = Vec::new();
    let (rows, depth) = data[8..].split_at(count * 28);
    for row in rows.chunks_exact(28) {
        let f = |at: usize| f32::from_le_bytes(row[at..at + 4].try_into().unwrap());
        let position = Vec3::new(f(0), f(4), f(8));
        let (radius, brightness) = (f(12), f(16));
        if !position.is_finite()
            || position.abs().max_element() > 110000.
            || !(0.0..=4096.).contains(&radius)
            || !(0.0..=100000.).contains(&brightness)
            || row[25] > 1
            || row[26..] != [0, 0]
        {
            return Err(invalid());
        }
        // LT_None and LT_BackdropLight do not become additional point lights.
        if row[22] != 1 || radius == 0. || brightness == 0. {
            continue;
        }
        // Approximate photometry only. Radius and brightness remain editable source values.
        let hue = f32::from(row[20]) * 360. / 256.;
        let saturation = 1. - f32::from(row[21]) / 255.;
        let range = (radius * 0.25).clamp(1., 24.);
        let intensity = (brightness * 180.).min(90000.);
        lamps.push(Lamp {
            position,
            range,
            intensity,
            color: Color::hsv(hue, saturation, 1.),
        });
    }
    if (!baked && !depth.is_empty())
        || (baked
            && (lamps.len() > crate::lamp_depth::LIMIT
                || depth.len() != lamps.len() * crate::lamp_depth::STRIDE))
    {
        return Err(invalid());
    }
    Ok(Lamps(lamps, depth.to_vec()))
}
#[derive(Default, TypePath)]
struct LampLoader;
impl AssetLoader for LampLoader {
    type Asset = Lamps;
    type Settings = ();
    type Error = Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<Lamps> {
        let mut data = Vec::new();
        reader.read_to_end(&mut data).await?;
        decode(&data)
    }
    fn extensions(&self) -> &[&str] {
        &["l2e"]
    }
}
#[derive(Resource)]
struct Rig {
    sky: Handle<Sky>,
    lamps: Option<Handle<Lamps>>,
}
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function has_environment(){return globalThis.l2HasEnvironment===true;}"
)]
extern "C" {
    fn has_environment() -> bool;
}
#[cfg(not(target_arch = "wasm32"))]
fn has_environment() -> bool {
    std::path::Path::new("assets/world/environment/lights.l2e").is_file()
        && std::path::Path::new("assets/world/environment/sky.ktx2").is_file()
}

// Until server clock synchronization, the game uses a local four-hour
// preview cycle. Quantize only the GPU updates, never the source clock.
#[cfg(any(feature = "game-client", test))]
fn local_hour(seconds: f64) -> f32 {
    (13.0 + (seconds.floor() / 600.0)).rem_euclid(24.) as f32
}
#[cfg(feature = "game-client")]
fn game_clock(time: Res<Time<Real>>, mut settings: ResMut<Settings>) {
    let h = local_hour(time.elapsed_secs_f64());
    if h != settings.hour {
        settings.hour = h;
    }
}

// Skip translucent sheets, animated cutouts and water until they have
// dedicated depth shaders. An opaque box shadow would close openings.
fn filter_casters<M: Material>(
    mut commands: Commands,
    materials: Res<Assets<M>>,
    changed: Query<(Entity, &MeshMaterial3d<M>, Has<NotShadowCaster>), Changed<MeshMaterial3d<M>>>,
) {
    for (entity, handle, disabled) in &changed {
        let opaque = materials
            .get(&handle.0)
            .is_some_and(|m| m.alpha_mode() == AlphaMode::Opaque);
        if opaque && disabled {
            commands.entity(entity).remove::<NotShadowCaster>();
        }
        if !opaque && !disabled {
            commands.entity(entity).insert(NotShadowCaster);
        }
    }
}

pub fn register(app: &mut App) {
    masks::register(app);
    use l2_bevy::bsp_render::precision::{MeshFx, SplitMaterial};
    #[cfg(feature = "game-client")]
    app.add_systems(Update, game_clock);
    if app.world().contains_resource::<Assets<SplitMaterial>>() {
        app.add_systems(
            PostUpdate,
            filter_casters::<SplitMaterial>.before(TransformSystems::Propagate),
        );
    }
    app.add_systems(
        PostUpdate,
        filter_casters::<MeshFx>.before(TransformSystems::Propagate),
    );
    app.init_resource::<Settings>()
        .init_asset::<Lamps>()
        .init_asset_loader::<LampLoader>()
        .add_plugins(MaterialPlugin::<Sky>::default())
        .add_systems(Startup, setup)
        .add_systems(
            PostUpdate,
            (sync, nearby).before(TransformSystems::Propagate),
        );
}
fn setup(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut skies: ResMut<Assets<Sky>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let enabled = has_environment();
    let sky = skies.add(Sky {
        params: [Vec4::ZERO; 4],
        atlas: enabled.then(|| {
            server
                .load_builder()
                .with_settings(|s: &mut bevy::image::ImageLoaderSettings| {
                    s.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
                })
                .load("world/environment/sky.ktx2")
        }),
    });
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(2., 2.))),
        MeshMaterial3d(sky.clone()),
        NoFrustumCulling,
        NotShadowCaster,
    ));
    commands.spawn((
        Sun,
        DirectionalLight::default(),
        CascadeShadowConfigBuilder {
            num_cascades: 2,
            first_cascade_far_bound: 18.,
            maximum_distance: 68.,
            ..default()
        }
        .build(),
        RenderLayers::from_layers(&[0, 1]),
    ));
    commands.insert_resource(Rig {
        sky,
        lamps: enabled.then(|| server.load("world/environment/lights.l2e")),
    });
}
fn world(layers: Option<&RenderLayers>) -> bool {
    layers.is_none_or(|l| l.intersects(&RenderLayers::default()))
}

fn sync(
    settings: Res<Settings>,
    rig: Res<Rig>,
    mut skies: ResMut<Assets<Sky>>,
    mut sun: Query<(&mut Transform, &mut DirectionalLight), With<Sun>>,
    mut camera: Query<(&mut AmbientLight, &mut DistanceFog, Option<&RenderLayers>), With<Camera3d>>,
    mut last: Local<Option<(Settings, bool)>>,
) {
    let (Ok((mut ambient, mut fog, layers)), Ok((mut pose, mut light))) =
        (camera.single_mut(), sun.single_mut())
    else {
        return;
    };
    let scene = world(layers);
    if *last == Some((*settings, scene)) {
        return;
    }
    *last = Some((*settings, scene));
    let s = if scene {
        *settings
    } else {
        Settings::default()
    };
    let sky = cycle(s);
    let key = if !scene {
        Vec3::new(12., 28., -8.).normalize()
    } else if sky.sun.y >= 0. {
        sky.sun
    } else {
        -sky.sun
    };
    *pose = Transform::from_translation(key).looking_at(Vec3::ZERO, Vec3::Y);
    light.color = color(sky.key);
    light.illuminance = sky.lux;
    light.shadow_maps_enabled = scene && s.shadows && sky.lux > 1.;
    ambient.color = color(sky.ambient);
    ambient.brightness = s.fill;
    fog.color = color(sky.horizon).with_alpha(if scene && s.visibility > 0. { 1. } else { 0. });
    let end = s.visibility.max(1.);
    fog.falloff = FogFalloff::Linear {
        start: end * 0.14,
        end,
    };
    if let Some(mut material) = skies.get_mut(&rig.sky) {
        material.params = [
            sky.sun.extend(sky.day),
            sky.horizon.extend(sky.glow),
            sky.zenith.extend(s.clouds),
            Vec4::new(
                s.wind,
                s.moon,
                s.hour,
                if material.atlas.is_some() { 1. } else { 0. },
            ),
        ];
    }
}

const MAX_LAMPS: usize = 24;
#[derive(Default)]
struct Pool {
    entities: Vec<Entity>,
    active: Vec<(usize, f32)>,
    last: Option<(Vec3, f32)>,
    candidates: Vec<(f32, usize)>,
}
#[cfg(not(feature = "game-client"))]
impl Pool {
    // A colour or position change can leave both the slot and strength unchanged.
    // Keep the old slot count so surplus entities are still hidden this frame.
    fn invalidate(&mut self) {
        self.last = None;
        for slot in &mut self.active {
            slot.0 = usize::MAX;
        }
    }
}
fn nearby(
    #[cfg(not(feature = "game-client"))] mut draft: Local<Option<Lamps>>,
    mut commands: Commands,
    settings: Res<Settings>,
    rig: Res<Rig>,
    maps: Res<Assets<Lamps>>,
    camera: Query<(&Transform, Option<&RenderLayers>), With<Camera3d>>,
    mut pool: Local<Pool>,
    mut atlas: ResMut<masks::Atlas>,
    mut images: ResMut<Assets<Image>>,
    walls: Option<Res<masks::Walls>>,
) {
    let Some(map) = rig.lamps.as_ref().and_then(|h| maps.get(h)) else {
        return;
    };
    let Ok((pose, layers)) = camera.single() else {
        return;
    };
    #[cfg(not(feature = "game-client"))]
    let map = {
        if let Some(bytes) = super::editor::lamp_packet() {
            match decode(&bytes) {
                Ok(lamps) => {
                    *draft = Some(lamps);
                    pool.invalidate();
                    super::editor::publish("lamp-preview", "ok");
                }
                Err(_) => super::editor::publish("lamp-preview", "invalid"),
            }
        }
        draft.as_ref().unwrap_or(map)
    };
    atlas.update(
        map,
        walls.as_deref(),
        walls.as_ref().is_some_and(|w| w.is_changed()),
        pool.last.is_none(),
        settings.lamp_shadows,
        &mut images,
    );
    let eye = pose.translation;
    let scale = if world(layers) { settings.lamps } else { 0. };
    if pool
        .last
        .is_some_and(|(p, s)| s == scale && eye.distance_squared(p) < 0.25)
    {
        return;
    }
    pool.last = Some((eye, scale));
    let pool = &mut *pool;
    pool.candidates.clear();
    if scale > 0. {
        for (i, lamp) in map.0.iter().enumerate() {
            let d = eye.distance(lamp.position) - lamp.range;
            if d < 72. {
                pool.candidates.push((d, i));
            }
        }
        if pool.candidates.len() > MAX_LAMPS {
            pool.candidates
                .select_nth_unstable_by(MAX_LAMPS, |a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            pool.candidates.truncate(MAX_LAMPS);
        }
        pool.candidates.sort_unstable_by_key(|c| c.1);
    }
    for (k, &(dist, i)) in pool.candidates.iter().enumerate() {
        let lamp = &map.0[i];
        let strength = lamp.intensity * scale * (1. - ramp(42., 72., dist));
        if pool.active.get(k) == Some(&(i, strength)) {
            continue;
        }
        if k == pool.active.len() {
            pool.active.push((i, strength));
        } else {
            pool.active[k] = (i, strength);
        }
        let item = (
            Transform::from_translation(lamp.position),
            lamp.point_light(i, strength),
        );
        if k == pool.entities.len() {
            pool.entities.push(commands.spawn(item).id())
        } else {
            commands
                .entity(pool.entities[k])
                .insert((item, Visibility::Inherited));
        }
    }
    if pool.candidates.len() < pool.active.len() {
        for &e in &pool.entities[pool.candidates.len()..pool.active.len()] {
            commands.entity(e).insert(Visibility::Hidden);
        }
        pool.active.truncate(pool.candidates.len());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cluster_order_does_not_change_baked_layers() {
        let lamp = Lamp {
            position: Vec3::ZERO,
            range: 7.5,
            intensity: 30.,
            color: Color::WHITE,
        };
        for index in [crate::lamp_depth::LIMIT - 1, 0, MAX_LAMPS, 2] {
            let light = lamp.point_light(index, 10.);
            assert!(!light.shadow_maps_enabled);
            assert_eq!(-light.shadow_depth_bias, (index + 1) as f32);
            assert_eq!(light.intensity, 10.);
            assert_eq!(light.range, lamp.range);
        }
        assert!(PointLight::default().shadow_depth_bias >= 0.);
    }

    #[test]
    fn time_wrap_and_sky_are_continuous() {
        assert_eq!(local_hour(0.), local_hour(14400.));
        assert_eq!(local_hour(6600.), 0.);
        let at = |hour| cycle(Settings { hour, ..default() });
        assert_eq!(at(0.).sun, at(24.).sun);
        assert!(at(12.).sun.y > 0.8 && at(0.).sun.y < -0.8);
        assert!(at(12.).lux > at(0.).lux);
        for minute in 0..1440 {
            let sky = at(minute as f32 / 60.);
            assert!(sky.sun.is_normalized() && sky.horizon.is_finite());
            assert!((sky.day - at((minute + 1) as f32 / 60.).day).abs() < 0.02);
        }
        assert_eq!(
            Settings::parse("13,10000,300,1,0.75,1,650,1,0"),
            Some(Settings::default())
        );
        for bad in ["25", "-1", "NaN", "inf"] {
            assert!(Settings::parse(&format!("{bad},10000,300,1,0.75,1,650,1,0")).is_none());
        }
    }
    #[cfg(not(feature = "game-client"))]
    #[test]
    fn preview_reuses_slots_but_rewrites_unchanged_strengths() {
        let mut pool = Pool {
            active: vec![(0, 500.), (1, 120.)],
            last: Some((Vec3::ZERO, 1.)),
            ..default()
        };
        pool.invalidate();
        assert!(pool.last.is_none());
        assert_eq!(pool.active, [(usize::MAX, 500.), (usize::MAX, 120.)]);
    }
    #[test]
    fn lamp_file_is_bounded_and_skips_disabled_lights() {
        let mut b = b"L2E1".to_vec();
        b.extend(3u32.to_le_bytes());
        for mode in [0, 1, 6] {
            for n in [5f32, 1., 2., 12., 60.] {
                b.extend(n.to_le_bytes());
            }
            b.extend([0, 255, mode, 3, 80, 0, 0, 0]);
        }
        let l = decode(&b).unwrap();
        assert_eq!(l.0.len(), 1);
        assert_eq!(l.0[0].position, Vec3::new(5., 1., 2.));
        assert!(decode(&b[..b.len() - 1]).is_err());
        let mut baked = b.clone();
        baked[3] = b'2';
        assert!(decode(&baked).is_err());
        baked.resize(b.len() + crate::lamp_depth::STRIDE, 255);
        assert_eq!(decode(&baked).unwrap().0.len(), 1);
        baked.push(0);
        assert!(decode(&baked).is_err());
        b[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&b).is_err());
    }
}
