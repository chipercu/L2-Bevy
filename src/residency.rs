//! Mesh ownership for the two reference regions. The canonical height query
//! source and unified normals outlive transient Bevy mesh assets.
use super::{PatchMaterials, PreparedChunk, Region, TerrainState, render_mesh};
use bevy::asset::LoadState;
use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use l2_bevy::{
    streaming::{ChunkId, ChunkRegistry, ChunkState, StreamingSettings, working_set},
    terrain::{
        chunk::{self, Window as Tile},
        format::Heightfield,
        lod,
        reference::{GeometryOptions, ReferenceMesh},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const UPLOAD_LIMIT: u64 = 256 * 1024;
const EVICT_LIMIT: usize = 4;
const RADII: (f32, f32) = (300., 380.);

struct Build {
    generation: u64,
    lod: u8,
    task: Task<ReferenceMesh>,
}
struct Download {
    generation: u64,
    lod: u8,
    handle: Handle<PreparedChunk>,
    started: std::time::Duration,
}
struct Ready {
    generation: u64,
    lod: u8,
    mesh: ReferenceMesh,
}
struct Root {
    entity: Entity,
    triangles: usize,
}

#[derive(Resource, Default)]
pub(super) struct Residency {
    catalog: BTreeMap<ChunkId, (usize, Tile)>,
    normals: Vec<Arc<Vec<[f32; 3]>>>,
    registry: ChunkRegistry,
    trees: Vec<lod::Node>,
    settings: StreamingSettings,
    wanted: Vec<(ChunkId, f32)>,
    jobs: BTreeMap<ChunkId, Build>,
    ready: BTreeMap<ChunkId, Ready>,
    downloads: BTreeMap<ChunkId, Download>,
    unavailable: BTreeSet<(ChunkId, u8)>,
    http_ok: u64,
    http_fallback: u64,
    http_bytes: u64,
    roots: BTreeMap<ChunkId, Root>,
    observer: Option<(Vec2, bool, bool)>,
    frame: u64,
    cancelled: u64,
    evicted: u64,
    uploaded: u64,
}

impl Residency {
    pub fn new(
        fields: &[Heightfield],
        options: GeometryOptions,
        parts: Vec<ReferenceMesh>,
    ) -> Self {
        let mut this = Self::default();
        for (i, part) in parts.into_iter().enumerate() {
            this.normals.push(Arc::new(part.normals));
            let mut leaves = vec![];
            for tile in Tile::catalog(&fields[i], options) {
                let id = ChunkId {
                    region: super::START_REGIONS[i],
                    x: (tile.x / chunk::CELLS) as i32,
                    y: (tile.y / chunk::CELLS) as i32,
                };
                this.catalog.insert(id, (i, tile));
                leaves.push((id, tile));
            }
            if let Some(root) = lod::Node::build(&leaves) {
                this.trees.push(root);
            }
        }
        this
    }

    #[cfg(not(feature = "game-client"))]
    pub(super) fn resident_distance(&self, id: &ChunkId, camera: Vec2) -> Option<f32> {
        self.roots.get(id)?;
        let tile = self.catalog.get(id)?.1;
        let min = Vec2::new(tile.min[0], tile.min[2]);
        let max = Vec2::new(tile.max[0], tile.max[2]);
        Some(camera.distance(camera.clamp(min, max)))
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.roots.len(), self.catalog.len())
    }

    pub fn settled(&self) -> bool {
        self.frame > 0
            && self.wanted.len() == self.roots.len()
            && self.wanted.iter().all(|(id, _)| {
                self.registry
                    .entries()
                    .get(id)
                    .is_some_and(|e| e.current_lod == Some(e.desired_lod))
            })
    }

    fn select(&mut self, camera: Vec2, culling: bool, adaptive: bool, commands: &mut Commands) {
        let observer = (camera, culling, adaptive);
        if self.observer == Some(observer) && self.registry.entries().len() == self.wanted.len() {
            return;
        }
        self.observer = Some(observer);
        let mut candidates = Vec::with_capacity(self.catalog.len());
        let radius = if culling { RADII.1 } else { f32::INFINITY };
        for tree in &self.trees {
            tree.search(camera.to_array(), radius, &mut candidates);
        }
        self.wanted = working_set(candidates, &self.registry, culling.then_some(RADII));
        let wanted: std::collections::BTreeSet<_> = self.wanted.iter().map(|(id, _)| *id).collect();
        let mut removed = 0;
        let old: Vec<_> = self.registry.entries().keys().copied().collect();
        for id in old {
            if wanted.contains(&id) {
                continue;
            }
            // Cancel all out-of-range jobs immediately. Only ECS teardown is throttled.
            if self.roots.contains_key(&id) && removed >= EVICT_LIMIT {
                continue;
            }
            let Some(g) = self.registry.evict(id) else {
                continue;
            };
            if self.jobs.remove(&id).is_some()
                | self.ready.remove(&id).is_some()
                | self.downloads.remove(&id).is_some()
            {
                self.cancelled += 1;
            }
            if let Some(root) = self.roots.remove(&id) {
                commands.entity(root.entity).despawn();
                removed += 1;
                self.evicted += 1;
            }
            self.registry.finish_evict(id, g);
        }
        for &(id, distance) in &self.wanted {
            let old = self.registry.entries().get(&id).copied();
            let desired = if adaptive {
                lod::select(self.catalog[&id].1, distance, old.map(|e| e.desired_lod))
            } else {
                0
            };
            if let Some(e) = old
                && e.desired_lod != desired
            {
                if self.jobs.remove(&id).is_some()
                    | self.ready.remove(&id).is_some()
                    | self.downloads.remove(&id).is_some()
                {
                    self.cancelled += 1;
                }
                if !self.roots.contains_key(&id) {
                    self.registry.evict(id);
                    self.registry.finish_evict(id, e.generation);
                }
            }
            self.registry.request(id, desired, self.frame);
        }
    }

    fn poll(&mut self) {
        self.jobs.retain(|&id, job| {
            let Some(mesh) = check_ready(&mut job.task) else {
                return true;
            };
            let g = job.generation;
            if !self
                .registry
                .entries()
                .get(&id)
                .is_some_and(|e| e.generation == g && e.desired_lod == job.lod)
            {
                self.cancelled += 1;
                return false;
            }
            if self.roots.contains_key(&id)
                || self
                    .registry
                    .loaded(id, g, chunk::bytes(&mesh), &self.settings)
            {
                self.ready.insert(
                    id,
                    Ready {
                        generation: g,
                        lod: job.lod,
                        mesh,
                    },
                );
            }
            false
        });
    }

    fn poll_downloads(
        &mut self,
        state: &TerrainState,
        server: &AssetServer,
        assets: &Assets<PreparedChunk>,
        now: std::time::Duration,
    ) {
        let ids: Vec<_> = self.downloads.keys().copied().collect();
        for id in ids {
            let job = &self.downloads[&id];
            let loaded = assets.get(&job.handle);
            if loaded.is_none()
                && now.saturating_sub(job.started) < std::time::Duration::from_secs(10)
                && !matches!(
                    server.get_load_state(job.handle.id()),
                    Some(LoadState::Failed(_))
                )
            {
                continue;
            }
            let job = self.downloads.remove(&id).unwrap();
            if !self
                .registry
                .entries()
                .get(&id)
                .is_some_and(|e| e.generation == job.generation && e.desired_lod == job.lod)
            {
                self.cancelled += 1;
                continue;
            }
            let (region, tile) = self.catalog[&id];
            // Pilot: verify the derived cache against canonical geometry until
            // source identity is bound by a validated manifest.
            let field = &state.fields[region];
            let expected = lod::simplify(
                tile.mesh(field, &self.normals[region], state.options),
                tile,
                field,
                job.lod,
            );
            let mesh = if let Some(asset) = assets.get(&job.handle) {
                let m = &asset.0;
                self.http_bytes += chunk::bytes(m) + 12;
                if m.positions == expected.positions
                    && m.normals == expected.normals
                    && m.uv == expected.uv
                    && m.indices == expected.indices
                {
                    self.http_ok += 1;
                    ReferenceMesh {
                        positions: m.positions.clone(),
                        normals: m.normals.clone(),
                        uv: m.uv.clone(),
                        indices: m.indices.clone(),
                    }
                } else {
                    self.unavailable.insert((id, job.lod));
                    self.http_fallback += 1;
                    expected
                }
            } else {
                self.unavailable.insert((id, job.lod));
                self.http_fallback += 1;
                expected
            };
            if self.roots.contains_key(&id)
                || self
                    .registry
                    .loaded(id, job.generation, chunk::bytes(&mesh), &self.settings)
            {
                self.ready.insert(
                    id,
                    Ready {
                        generation: job.generation,
                        lod: job.lod,
                        mesh,
                    },
                );
            }
        }
    }

    fn dispatch(
        &mut self,
        state: &TerrainState,
        server: Option<&AssetServer>,
        now: std::time::Duration,
    ) {
        for &(id, _) in &self.wanted {
            if self.jobs.len() + self.ready.len() + self.downloads.len()
                >= self.settings.max_concurrent_loads
            {
                break;
            }
            if self.jobs.contains_key(&id)
                || self.ready.contains_key(&id)
                || self.downloads.contains_key(&id)
            {
                continue;
            }
            let e = self.registry.entries()[&id];
            if e.state == ChunkState::Requested {
                if !self.registry.begin_load(id, e.generation, &self.settings) {
                    continue;
                }
            } else if e.state != ChunkState::Resident || e.current_lod == Some(e.desired_lod) {
                continue;
            }
            let (region, tile) = self.catalog[&id];
            if let Some(server) = server
                && state.distance_culling
                && state.stitch
                && !state.options.apply_yaw
                && !state.options.show_hidden
                && !self.unavailable.contains(&(id, e.desired_lod))
            {
                let suffix = if e.desired_lod == 0 {
                    String::new()
                } else {
                    format!("_lod{}", e.desired_lod)
                };
                let path = format!(
                    "world/regions/{}_{}/terrain/chunks/{}_{}{}.l2c",
                    id.region[0], id.region[1], id.x, id.y, suffix
                );
                self.downloads.insert(
                    id,
                    Download {
                        generation: e.generation,
                        lod: e.desired_lod,
                        handle: server.load(path),
                        started: now,
                    },
                );
                continue;
            }
            let normals = self.normals[region].clone();
            let fields = state.fields.clone();
            let options = state.options;
            let lod = e.desired_lod;
            let task = AsyncComputeTaskPool::get().spawn(async move {
                let field = &fields[region];
                lod::simplify(tile.mesh(field, &normals, options), tile, field, lod)
            });
            self.jobs.insert(
                id,
                Build {
                    generation: e.generation,
                    lod,
                    task,
                },
            );
            // Browser tasks share the main thread. Avoid a burst of four builds.
            if cfg!(target_arch = "wasm32") {
                break;
            }
        }
    }

    fn upload(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &PatchMaterials,
    ) {
        self.uploaded = 0;
        let mut count = 0;
        for &(id, _) in &self.wanted {
            if count >= self.settings.max_chunk_spawns_per_frame {
                break;
            }
            let Some(next) = self.ready.get(&id) else {
                continue;
            };
            let bytes = chunk::bytes(&next.mesh);
            if self.uploaded + bytes > UPLOAD_LIMIT {
                continue;
            }
            let (g, lod) = (next.generation, next.lod);
            let accepted = if self.roots.contains_key(&id) {
                self.registry
                    .replace_mesh(id, g, lod, bytes, &self.settings)
            } else {
                self.registry.begin_spawn(id, g, bytes, &self.settings)
                    && self.registry.resident(id, g, lod)
            };
            if !accepted {
                continue;
            }
            let (i, tile) = self.catalog[&id];
            let next = self.ready.remove(&id).unwrap();
            let triangles = next.mesh.indices.len() / 3;
            let mesh = Mesh3d(meshes.add(render_mesh(next.mesh)));
            if let Some(root) = self.roots.get_mut(&id) {
                commands.entity(root.entity).insert(mesh);
                root.triangles = triangles;
            } else {
                let entity = commands
                    .spawn((
                        Region(i),
                        bevy::camera::primitives::Aabb::from_min_max(
                            tile.min.into(),
                            tile.max.into(),
                        ),
                        mesh,
                        MeshMaterial3d(materials.0[i].clone()),
                        Transform::default(),
                    ))
                    .id();
                self.roots.insert(id, Root { entity, triangles });
            }
            self.uploaded += bytes;
            count += 1;
        }
    }
}

impl Residency {
    pub fn seam_ready(&self, column: usize, last_row: usize) -> bool {
        let id = ChunkId {
            region: super::START_REGIONS[0],
            x: column as i32,
            y: last_row as i32,
        };
        self.roots.contains_key(&id)
            && self.roots.contains_key(&ChunkId {
                region: super::START_REGIONS[1],
                y: 0,
                ..id
            })
    }
}

pub(super) fn update(
    mut commands: Commands,
    mut runtime: ResMut<Residency>,
    state: Res<TerrainState>,
    cameras: Query<&Transform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<PatchMaterials>,
    server: Option<Res<AssetServer>>,
    prepared: Option<Res<Assets<PreparedChunk>>>,
    time: Res<Time>,
) {
    let Ok(t) = cameras.single() else { return };
    runtime.frame += 1;
    runtime.select(
        t.translation.xz(),
        state.distance_culling,
        state.adaptive_lod,
        &mut commands,
    );
    runtime.poll();
    if let (Some(server), Some(prepared)) = (&server, &prepared) {
        runtime.poll_downloads(&state, server, prepared, time.elapsed());
    }
    runtime.upload(&mut commands, &mut meshes, &materials);
    runtime.dispatch(&state, server.as_deref(), time.elapsed());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TerrainMaterial, geometry};

    #[test]
    fn headless_load_cancel_evict_reload() {
        let fields = [
            Heightfield::decode(include_bytes!(
                "../assets/world/regions/17_22/terrain/height.bin"
            ))
            .unwrap(),
            Heightfield::decode(include_bytes!(
                "../assets/world/regions/17_23/terrain/height.bin"
            ))
            .unwrap(),
        ];
        let options = GeometryOptions {
            apply_yaw: false,
            show_hidden: false,
        };
        let (parts, seam_data) = geometry(&fields, options, true);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Mesh>>()
            .insert_resource(PatchMaterials(
                vec![Handle::<TerrainMaterial>::default(); 2],
                Handle::default(),
            ))
            .insert_resource(Residency::new(&fields, options, parts))
            .insert_resource(TerrainState {
                fields: Arc::new(fields),
                options,
                colors: false,
                ordered: false,
                visible: false,
                borders: false,
                stitch: true,
                seam_data,
                distance_culling: true,
                adaptive_lod: true,
                gpu: false,
            })
            .add_systems(Update, update);
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), Transform::default()))
            .id();
        let far = Transform::from_xyz(5000., 0., 5000.);
        app.update();
        assert!(!app.world().resource::<Residency>().jobs.is_empty());
        app.world_mut().entity_mut(camera).insert(far);
        app.update();
        assert!(app.world().resource::<Residency>().cancelled > 0);
        for _ in 0..2 {
            app.world_mut()
                .entity_mut(camera)
                .insert(Transform::default());
            for _ in 0..1000 {
                app.update();
                let r = app.world().resource::<Residency>();
                assert!(r.uploaded <= UPLOAD_LIMIT);
                assert!(r.jobs.len() + r.ready.len() <= 4);
                if r.settled() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let r = app.world().resource::<Residency>();
            assert!(r.settled() && !r.roots.is_empty());
            let mut n = r.roots.len();
            assert!(r.seam_ready(1, 3));
            let original_entities: Vec<_> = r.roots.values().map(|r| r.entity).collect();
            app.world_mut().resource_mut::<TerrainState>().adaptive_lod = false;
            for _ in 0..1000 {
                app.update();
                let r = app.world().resource::<Residency>();
                assert_eq!(r.roots.len(), n);
                if r.settled() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let r = app.world().resource::<Residency>();
            assert!(
                r.registry
                    .entries()
                    .values()
                    .all(|e| e.current_lod == Some(0))
            );
            assert_eq!(
                original_entities,
                r.roots.values().map(|r| r.entity).collect::<Vec<_>>()
            );
            app.world_mut().resource_mut::<TerrainState>().adaptive_lod = true;
            app.world_mut().entity_mut(camera).insert(far);
            for _ in 0..10 {
                app.update();
                let r = app.world().resource::<Residency>();
                assert!(n - r.roots.len() <= EVICT_LIMIT);
                n = r.roots.len();
            }
            assert_eq!(n, 0);
            assert!(!app.world().resource::<Residency>().seam_ready(1, 3));
            assert_eq!(app.world().resource::<Residency>().registry.usage(), (0, 0));
            let world = app.world_mut();
            assert_eq!(world.query::<&Region>().iter(world).count(), 0);
        }
    }
}

impl Residency {
    pub fn report(&self) -> String {
        use std::fmt::Write;
        let (cpu, gpu) = self.registry.usage();
        let triangles: usize = self.roots.values().map(|r| r.triangles).sum();
        let count = |state| {
            self.registry
                .entries()
                .values()
                .filter(|e| e.state == state)
                .count()
        };
        let mut report = format!(
            "Wanted {} · Queue {} · Failed {}|Building {} · Ready {} · Limit {} · HTTP {}|Mesh CPU {} KiB · GPU ≈ {} KiB|Last frame {} / {} KiB|{} triangles · Evicted {}|Cancelled {} · {} · HTTP OK {} / fallback {} / {} KiB",
            self.wanted.len(),
            count(ChunkState::Requested),
            count(ChunkState::Failed),
            self.jobs.len(),
            self.ready.len(),
            self.settings.max_concurrent_loads,
            self.downloads.len(),
            cpu.div_ceil(1024),
            gpu.div_ceil(1024),
            self.uploaded.div_ceil(1024),
            UPLOAD_LIMIT / 1024,
            triangles,
            self.evicted,
            self.cancelled,
            if self.settled() { "Stable" } else { "Updating" },
            self.http_ok,
            self.http_fallback,
            self.http_bytes.div_ceil(1024)
        );
        for id in self.catalog.keys() {
            let e = self.registry.entries().get(id).copied().unwrap_or_default();
            let lod = e.current_lod.map_or_else(|| "-".into(), |n| n.to_string());
            let triangles = self.roots.get(id).map_or(0, |r| r.triangles);
            let _ = write!(
                report,
                "\n{}_{},{},{},{:?},{},{},{},{},{}",
                id.region[0],
                id.region[1],
                id.x,
                id.y,
                e.state,
                lod,
                e.desired_lod,
                e.generation,
                triangles,
                e.gpu_bytes.div_ceil(1024)
            );
        }
        report
    }
}
