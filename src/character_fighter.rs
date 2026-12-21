//! Editor-only GLB. The controller owns the anchor, the animation owns its children.
use bevy::{
    camera::visibility::NoFrustumCulling, ecs::system::SystemParam, gltf::Gltf,
    mesh::skinning::SkinnedMesh, prelude::*,
};
use l2_bevy::bsp_render::precision::MeshFx;
use std::time::Duration;

const NAMES: [&str; 5] = [
    "wait_Hand_MFighter",
    "walk_Hand_MFighter",
    "run_Hand_MFighter",
    "Atk01_Hand_MFighter",
    "CastMid_MFighter",
];

pub(super) struct Fighter {
    source: Handle<Gltf>,
    fallback: Entity,
    scene: Option<Entity>,
    playback: Option<Playback>,
    failed: bool,
}

struct Playback {
    player: Entity,
    indices: Vec<AnimationNodeIndex>,
    durations: [f32; 5],
}

#[derive(SystemParam)]
pub(crate) struct Models<'w, 's> {
    server: Res<'w, AssetServer>,
    files: Res<'w, Assets<Gltf>>,
    clips: Res<'w, Assets<AnimationClip>>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    children: Query<'w, 's, &'static Children>,
    players: Query<'w, 's, &'static mut AnimationPlayer>,
    transitions: Query<'w, 's, &'static mut AnimationTransitions>,
    surfaces: Query<'w, 's, &'static bevy::gltf::GltfMaterialName, With<SkinnedMesh>>,
    materials: Res<'w, Assets<bevy::gltf::GltfMaterial>>,
}

impl Models<'_, '_> {
    pub(super) fn load(&self, fallback: Entity) -> Fighter {
        Fighter {
            source: self.server.load("characters/MFighter.glb"),
            fallback,
            scene: None,
            playback: None,
            failed: false,
        }
    }

    fn prepare(
        &mut self,
        commands: &mut Commands,
        world: &mut Assets<MeshFx>,
        root: Entity,
        model: &mut Fighter,
    ) {
        if model.failed || model.playback.is_some() {
            return;
        }
        let Some(file) = self.files.get(&model.source) else {
            if matches!(
                self.server.load_state(&model.source),
                bevy::asset::LoadState::Failed(_)
            ) {
                model.failed = true;
                super::editor::publish("character-model", "fallback");
            }
            return;
        };
        let Some(scene) = &file.default_scene else {
            return;
        };
        let instance = *model.scene.get_or_insert_with(|| {
            commands
                .spawn((
                    WorldAssetRoot(scene.clone()),
                    Visibility::Hidden,
                    ChildOf(root),
                ))
                .id()
        });
        let Some(player) = self
            .children
            .iter_descendants(instance)
            .find(|&e| self.players.contains(e))
        else {
            return;
        };
        let mut handles = Vec::new();
        let mut durations = [0.; 5];
        for (i, name) in NAMES.iter().enumerate() {
            let Some(handle) = file.named_animations.get(*name) else {
                return;
            };
            let Some(clip) = self.clips.get(handle) else {
                return;
            };
            durations[i] = clip.duration();
            handles.push(handle.clone());
        }
        let mut pieces = Vec::new();
        for entity in self.children.iter_descendants(instance) {
            if let Ok(name) = self.surfaces.get(entity) {
                let Some(material) = file
                    .named_materials
                    .get(name.0.as_str())
                    .and_then(|h| self.materials.get(h))
                else {
                    return;
                };
                pieces.push((
                    entity,
                    StandardMaterial {
                        base_color: material.base_color,
                        base_color_texture: material.base_color_texture.clone(),
                        alpha_mode: material.alpha_mode,
                        ..default()
                    },
                ));
            }
        }
        if pieces.len() != 7 {
            return;
        }
        for (entity, material) in pieces {
            let fx = world.add(crate::static_preview::plain_world(material));
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((MeshMaterial3d(fx), NoFrustumCulling));
        }
        let (graph, indices) = AnimationGraph::from_clips(handles);
        commands.entity(player).insert((
            AnimationGraphHandle(self.graphs.add(graph)),
            AnimationTransitions::new(),
        ));
        commands.entity(instance).insert(Visibility::Inherited);
        commands.entity(model.fallback).despawn();
        model.playback = Some(Playback {
            player,
            indices,
            durations,
        });
        super::editor::publish("character-model", "fighter");
    }

    pub(super) fn update(
        &mut self,
        commands: &mut Commands,
        world: &mut Assets<MeshFx>,
        session: &mut super::Session,
        position: Vec3,
        gesture: (f32, f32),
    ) {
        self.prepare(commands, world, session.root, &mut session.model);
        let Some(state) = &mut session.model.playback else {
            return;
        };
        let Some(scene) = session.model.scene else {
            return;
        };
        commands
            .entity(scene)
            .insert(Transform::from_translation(position).with_rotation(session.facing));
        let (index, progress) = match session.status {
            "walk" => (1, session.phase / std::f32::consts::TAU),
            "run" => (2, session.phase / std::f32::consts::TAU),
            "attack" => (3, gesture.0),
            "cast" => (4, gesture.1),
            _ => (0, 0.),
        };
        self.play(state, index, progress);
    }

    fn play(&mut self, state: &Playback, index: usize, progress: f32) {
        let Ok(mut player) = self.players.get_mut(state.player) else {
            return;
        };
        let Ok(mut transitions) = self.transitions.get_mut(state.player) else {
            return;
        };
        let node = state.indices[index];
        if transitions.get_main_animation() != Some(node) {
            let active = transitions.play(&mut player, node, Duration::from_millis(100));
            if index < 3 {
                active.repeat();
            }
        }
        if index != 0
            && let Some(active) = player.animation_mut(node)
        {
            active
                .set_speed(0.)
                .set_seek_time(progress * state.durations[index]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        asset::AssetPlugin, mesh::MeshPlugin, world_serialization::WorldSerializationPlugin,
    };

    #[derive(Resource)]
    struct Demo(Entity, Fighter, usize);

    fn preview(
        mut commands: Commands,
        mut models: Models,
        mut assets: super::super::rig::RigAssets,
        demo: Option<ResMut<Demo>>,
    ) {
        if let Some(mut demo) = demo {
            let Demo(root, model, frame) = &mut *demo;
            models.prepare(&mut commands, &mut assets.materials, *root, model);
            assert!(!model.failed, "failed to load MFighter");
            if let Some(p) = &model.playback {
                models.play(p, *frame / 40, (*frame % 40) as f32 / 40.);
                *frame += 1;
            }
        } else {
            let fallback = commands.spawn_empty().id();
            let root = commands
                .spawn((Transform::default(), Visibility::default()))
                .add_child(fallback)
                .id();
            commands.insert_resource(Demo(root, models.load(fallback), 0));
        }
    }

    #[test]
    #[ignore = "requires content/characters/MFighter.glb"]
    fn local_fighter_scene() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin {
                file_path: format!("{}/content", env!("CARGO_MANIFEST_DIR")),
                ..default()
            },
            WorldSerializationPlugin,
            ImagePlugin::default(),
            MeshPlugin,
            bevy::gltf::GltfPlugin::default(),
            bevy::animation::AnimationPlugin,
        ))
        .init_asset::<MeshFx>()
        .add_systems(Update, preview);
        app.finish();
        app.cleanup();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f32(1. / 60.),
        ));
        let mut poses = Vec::new();
        for _ in 0..1000 {
            app.update();
            let world = app.world_mut();
            if world.resource::<Demo>().1.playback.is_none() {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let mut query = world.query::<(&Name, &GlobalTransform)>();
            let (_, hand) = query
                .iter(world)
                .find(|(name, _)| name.as_str() == "Bip01_R_Hand")
                .unwrap();
            poses.push(hand.translation());
            if poses.len() == 200 {
                break;
            }
        }
        let world = app.world_mut();
        let demo = world.resource::<Demo>();
        let root = demo.0;
        assert!(demo.1.playback.is_some(), "scene did not become ready");
        assert!(world.get_entity(demo.1.fallback).is_err());
        assert_eq!(poses.len(), 200);
        assert!(
            poses[5..]
                .iter()
                .all(|p| p.is_finite() && p.y > 0. && p.y < 1.4 * super::super::STANDING_HEIGHT)
        );
        for (i, group) in poses.chunks_exact(40).enumerate() {
            assert!(
                group[10..].iter().any(|p| p.distance(group[10]) > 0.001),
                "static hand in {}",
                NAMES[i]
            );
        }
        let mut query = world.query::<(&SkinnedMesh, &MeshMaterial3d<MeshFx>)>();
        assert_eq!(query.iter(world).count(), 7);
        for (skin, material) in query.iter(world) {
            assert_eq!(skin.joints.len(), 70);
            let fx = world.resource::<Assets<MeshFx>>().get(&material.0).unwrap();
            assert!(
                world
                    .resource::<Assets<Image>>()
                    .get(fx.texture.as_ref().unwrap())
                    .is_some()
            );
        }
        world.despawn(root);
        assert_eq!(query.iter(world).count(), 0);
    }
}
