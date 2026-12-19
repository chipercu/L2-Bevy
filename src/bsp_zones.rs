//! Isolated Model400 diagnostic. Never controls terrain or collision residency.
use super::REFERENCE_ORIGIN;
#[cfg(not(feature = "game-client"))]
use super::{bsp_viewport::VisualLayer, editor::publish};
use bevy::prelude::*;
#[cfg(not(feature = "game-client"))]
use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, RenderAssetUsages, io::Reader},
    mesh::PrimitiveTopology,
};
use std::collections::BTreeMap;

#[cfg(not(feature = "game-client"))]
pub fn register(app: &mut App) {
    app.init_asset::<Tree>()
        .init_asset_loader::<inspector::Loader>()
        .init_resource::<inspector::Inspector>();
}

struct Node {
    plane: [f32; 4],
    links: [i32; 2],
    leaves: [i32; 2],
    zones: [u8; 2],
}

#[derive(Asset, TypePath)]
#[cfg_attr(feature = "game-client", allow(dead_code))]
pub struct Tree {
    nodes: Vec<Node>,
    neighbors: [u32; 17],
    batches: BTreeMap<(u32, bool, bool), Vec<[f32; 3]>>,
}

impl Tree {
    pub fn location(&self, p: [f32; 3]) -> Option<(u8, i32)> {
        locate(&self.nodes, world(p))
    }
}
fn locate(nodes: &[Node], p: [f32; 3]) -> Option<(u8, i32)> {
    let mut id = 0;
    for _ in 0..nodes.len() {
        let n = nodes.get(id)?;
        let [a, b, c, w] = n.plane.map(f64::from);
        let [x, y, z] = p.map(f64::from);
        let d = a * x + b * y + c * z - w;
        if !d.is_finite() {
            return None;
        }
        let side = usize::from(d >= 0.);
        match n.links[side] {
            -1 => return Some((n.zones[side], n.leaves[side])),
            child => id = usize::try_from(child).ok()?,
        }
    }
    None
}

fn world([x, y, z]: [f32; 3]) -> [f32; 3] {
    let p = [x, z, y];
    std::array::from_fn(|i| (f64::from(p[i]) * 100. + REFERENCE_ORIGIN[i]) as f32)
}
fn local(p: [f32; 3]) -> [f32; 3] {
    let axis = |i: usize| ((f64::from(p[i]) - REFERENCE_ORIGIN[i]) / 100.) as f32;
    [axis(0), axis(2), axis(1)]
}

// Exactly the six inward planes of brush ref 125 in this fingerprinted export.
fn outer_shell(p: [f32; 4]) -> bool {
    [327680., 262144., 16384.]
        .into_iter()
        .enumerate()
        .any(|(i, extent)| p[i].abs() == 1. && p[3] == -extent)
}

pub fn decode(bytes: &[u8]) -> Option<Tree> {
    // Reject another region or export revision before interpreting local zone ids.
    if bytes.len() != 248580
        || bytes.get(..4)? != b"BZP1"
        || bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        }) != 0x1c1456f7d799a44f
    {
        return None;
    }
    let mut rest = &bytes[12..];
    let mut nodes = Vec::with_capacity(2666);
    let mut neighbors = [0u32; 17];
    let mut batches = BTreeMap::new();
    for _ in 0..2666 {
        let (header, tail) = rest.split_at_checked(36)?;
        let word = |i: usize| <[u8; 4]>::try_from(&header[i * 4..i * 4 + 4]).unwrap();
        let zones = [header[32], header[33]];
        let [a, b] = zones;
        let portal = header[34] == 1;
        let size = usize::from(header[35]);
        if a > 16 || b > 16 || size < 3 {
            return None;
        }
        let plane = std::array::from_fn(|i| f32::from_le_bytes(word(i)));
        nodes.push(Node {
            plane,
            links: [4, 5].map(|i| i32::from_le_bytes(word(i))),
            leaves: [6, 7].map(|i| i32::from_le_bytes(word(i))),
            zones,
        });
        if portal && a != b {
            neighbors[a as usize] |= 1 << b;
            neighbors[b as usize] |= 1 << a;
        }
        let (points, next) = tail.split_at_checked(size * 12)?;
        rest = next;
        if cfg!(feature = "game-client") {
            continue;
        }
        let vertex = |i: usize| {
            local(std::array::from_fn(|j| {
                let k = i * 12 + j * 4;
                f32::from_le_bytes(points[k..k + 4].try_into().unwrap())
            }))
        };
        // Zero is unassigned, not a zone shared by every structural wall.
        let mask = ((1u32 << a) | (1u32 << b)) & !1;
        let batch = batches
            .entry((mask, portal, outer_shell(plane)))
            .or_insert_with(Vec::new);
        for i in 1..size - 1 {
            batch.extend([vertex(0), vertex(i), vertex(i + 1)]);
        }
    }
    rest.is_empty().then_some(Tree {
        nodes,
        neighbors,
        batches,
    })
}

#[cfg(not(feature = "game-client"))]
pub use inspector::update;
#[cfg(not(feature = "game-client"))]
mod inspector {
    use super::*;
    #[derive(Default, TypePath)]
    pub(super) struct Loader;
    impl AssetLoader for Loader {
        type Asset = Tree;
        type Settings = ();
        type Error = std::io::Error;
        async fn load(
            &self,
            reader: &mut dyn Reader,
            _: &(),
            _: &mut LoadContext<'_>,
        ) -> Result<Tree, Self::Error> {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).await?;
            decode(&bytes).ok_or_else(|| std::io::Error::other("Unsupported 17_22 zone preview"))
        }
        fn extensions(&self) -> &[&str] {
            &["bzp1"]
        }
    }

    struct Part {
        entity: Entity,
        mesh: Handle<Mesh>,
        material: Handle<StandardMaterial>,
        mask: u32,
        portal: bool,
        triangles: usize,
    }
    #[derive(Resource, Default)]
    pub struct Inspector {
        asset: Option<Handle<Tree>>,
        parts: Vec<Part>,
        selected: u8,
        mode: usize,
        portals_only: bool,
        last: Option<(u8, i32)>,
    }

    fn visible(
        mask: u32,
        portal: bool,
        mode: usize,
        selected: u8,
        neighbors: u32,
        only: bool,
    ) -> bool {
        let filter = match mode {
            1 => 1 << selected,
            2 => (1 << selected) | neighbors,
            _ => u32::MAX,
        };
        (!only || portal) && (mode == 0 || mask & filter != 0)
    }

    pub fn update(
        keys: Res<ButtonInput<KeyCode>>,
        visual: Res<VisualLayer>,
        server: Res<AssetServer>,
        trees: Res<Assets<Tree>>,
        mut state: ResMut<Inspector>,
        mut commands: Commands,
        mut meshes: ResMut<Assets<Mesh>>,
        mut materials: ResMut<Assets<StandardMaterial>>,
        camera: Query<&Transform, With<Camera3d>>,
    ) {
        let status = |message: &str| publish("bsp-zones", message);
        if keys.just_pressed(crate::bsp_viewport::VISUAL_TOGGLE) || keys.just_pressed(KeyCode::KeyZ)
        {
            if state.asset.is_some() {
                for part in state.parts.drain(..) {
                    commands.entity(part.entity).despawn();
                    meshes.remove(part.mesh.id());
                    materials.remove(part.material.id());
                }
                *state = Inspector::default();
                status("Off");
                return;
            }
            if keys.just_pressed(crate::bsp_viewport::VISUAL_TOGGLE) {
                status("Off");
                return;
            }
            if visual.busy() {
                status("Disable Visual BSP first");
                return;
            }
            state.asset = Some(server.load("world/bsp/visual-preview/zones.bzp1"));
            status("Loading Model400…");
        }
        let Some(handle) = state.asset.as_ref() else {
            return;
        };
        let Some(tree) = trees.get(handle) else {
            if matches!(
                server.get_load_state(handle.id()),
                Some(LoadState::Failed(_))
            ) {
                state.asset = None;
                status("Missing or invalid zones.bzp1 · see BSP_V202.md");
            }
            return;
        };
        let Ok(t) = camera.single() else {
            return;
        };
        let Some((zone, leaf)) = tree.location(t.translation.to_array()) else {
            return;
        };
        let initial = state.parts.is_empty();
        if initial {
            state.selected = if zone == 0 { 2 } else { zone };
            for (&(mask, portal, shell), vertices) in &tree.batches {
                let mut mesh = Mesh::new(
                    PrimitiveTopology::TriangleList,
                    RenderAssetUsages::default(),
                );
                mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices.clone());
                // Same hue per zone, with a brightness cue for perpendicular faces.
                if !portal && !shell {
                    let mut shades = Vec::with_capacity(vertices.len());
                    for face in vertices.chunks_exact(3) {
                        let a = Vec3::from(face[0]);
                        let n = (Vec3::from(face[1]) - a)
                            .cross(Vec3::from(face[2]) - a)
                            .normalize_or_zero();
                        let v = 0.36 + 0.64 * n.dot(Vec3::new(0.35, 0.9, 0.21)).abs();
                        shades.extend([[v, v, v, 1.]; 3]);
                    }
                    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, shades);
                }
                let mesh = meshes.add(mesh);
                let base_color = if portal {
                    Color::srgb_u8(255, 195, 32)
                } else if mask == 0 {
                    Color::srgb(0.45, 0.45, 0.45)
                } else {
                    Color::hsl((mask.trailing_zeros() as f32 * 137.5) % 360., 0.7, 0.53)
                };
                let material = materials.add(StandardMaterial {
                    base_color: if shell {
                        base_color.with_alpha(0.055)
                    } else {
                        base_color
                    },
                    alpha_mode: if shell {
                        AlphaMode::Blend
                    } else {
                        AlphaMode::Opaque
                    },
                    unlit: true,
                    cull_mode: None,
                    ..default()
                });
                let entity = commands
                    .spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())))
                    .id();
                state.parts.push(Part {
                    entity,
                    mesh,
                    material,
                    mask,
                    portal,
                    triangles: vertices.len() / 3,
                });
            }
        }
        let previous = (state.selected, state.mode, state.portals_only);
        if keys.just_pressed(KeyCode::BracketLeft) {
            state.selected = (state.selected + 14) % 16 + 1;
        }
        if keys.just_pressed(KeyCode::BracketRight) {
            state.selected = state.selected % 16 + 1;
        }
        if keys.just_pressed(KeyCode::KeyM) && zone != 0 {
            state.selected = zone;
        }
        if keys.just_pressed(KeyCode::KeyX) {
            state.mode = (state.mode + 1) % 3;
        }
        if keys.just_pressed(KeyCode::KeyV) {
            state.portals_only = !state.portals_only;
        }
        let selected = state.selected;
        let adjacent = tree.neighbors[selected as usize];
        let changed = initial || previous != (selected, state.mode, state.portals_only);
        if !changed && state.last == Some((zone, leaf)) {
            return;
        }
        state.last = Some((zone, leaf));
        let mut shown = 0;
        let mut total = 0;
        for part in &state.parts {
            let show = visible(
                part.mask,
                part.portal,
                state.mode,
                selected,
                adjacent,
                state.portals_only,
            );
            total += part.triangles;
            if show {
                shown += part.triangles;
            }
            if changed {
                commands.entity(part.entity).insert(if show {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
        let list = (1..=16)
            .filter(|i| adjacent & (1u32 << i) != 0)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let label = ["All", "Selected", "+ neighbors"][state.mode];
        let kind = if state.portals_only {
            "Portals only"
        } else {
            "Gold = portal flag"
        };
        let message = format!(
            "17_22 · Camera {zone} · Leaf {leaf}\nSelected {selected} · {label}\nNeighbors {}\n{kind} · {shown}/{total} triangles",
            if list.is_empty() { "—" } else { &list }
        );
        status(&message);
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn point_side_and_frame() {
            let tree = [Node {
                plane: [1., 0., 0., -81920.],
                links: [-1, -1],
                leaves: [3, 4],
                zones: [1, 2],
            }];
            assert_eq!(locate(&tree, world([0.; 3])), Some((2, 4)));
            assert_eq!(locate(&tree, world([-1., 0., 0.])), Some((1, 3)));
            assert_eq!(world([1., 2., 3.]), [-81820., 147756., 200.]);
            assert_eq!(local(world([1., 2., 3.])), [1., 2., 3.]);
            assert!(decode(b"BZP1").is_none());
        }
        #[test]
        fn compare_modes_keep_shared_boundaries() {
            let shared = (1 << 2) | (1 << 3);
            assert!(visible(shared, true, 1, 3, 0, true));
            assert!(!visible(shared, true, 1, 4, 0, false));
            assert!(visible(shared, true, 2, 4, 1 << 2, false));
            assert!(!visible(shared, false, 2, 4, 1 << 2, true));
            assert!(visible(0, false, 0, 4, 0, false));
        }
    }
}
