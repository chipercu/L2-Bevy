//! Static world. Terrain owns the resident set, this layer owns only its
//! chunk children and shares mesh sections while at least one chunk uses them.
#[cfg(not(feature = "game-client"))]
use super::editor;
use super::{
    Residency, START_REGIONS, TerrainState,
    static_preview::{Isolated, Preview, SharedParts},
};
#[cfg(feature = "game-client")]
#[path = "static_runtime.rs"]
pub(crate) mod runtime;
use bevy::prelude::*;
use l2_bevy::streaming::ChunkId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[cfg(not(feature = "game-client"))]
#[path = "mesh_edit.rs"]
pub(crate) mod edit;

const REQUESTS: usize = 4;
const SPAWNS: usize = 40;
type Key = (u64, bool); // AssetId, reflected winding

struct Instance {
    id: u64,
    key: Key,
    pose: Transform,
}

#[derive(Default)]
struct Chunk {
    origin: Vec3,
    rows: Vec<Instance>,
    root: Option<Entity>,
    waiting: VecDeque<usize>,
    errors: usize,
}

// See placementPacket in static-world.mjs. Validate the whole snapshot before
// publishing any entities, including uniqueness across region boundaries.
fn parse(data: &[u8]) -> Option<BTreeMap<ChunkId, Chunk>> {
    const ROW: usize = 76;
    if data.is_empty() || !data.len().is_multiple_of(ROW) {
        return None;
    }
    let mut chunks = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for row in data.chunks_exact(ROW) {
        let word = |at: usize| u16::from_le_bytes(row[at..at + 2].try_into().unwrap()) as i32;
        let id = u64::from_le_bytes(row[..8].try_into().unwrap());
        let asset = u64::from_le_bytes(row[8..16].try_into().unwrap());
        let index = ChunkId {
            region: [word(16), word(18)],
            x: word(20),
            y: word(22),
        };
        if !START_REGIONS.contains(&index.region)
            || word(6) != index.region[0]
            || word(4) != index.region[1]
            || !ids.insert(id)
        {
            return None;
        }
        let f = |at: usize| f32::from_le_bytes(row[at..at + 4].try_into().unwrap());
        let v = |at| Vec3::new(f(at), f(at + 4), f(at + 8));
        let origin = v(24);
        let translation = v(36);
        let rotation = Quat::from_xyzw(f(48), f(52), f(56), f(60));
        let scale = v(64);
        if !origin.is_finite()
            || !translation.is_finite()
            || !rotation.is_normalized()
            || !scale.is_finite()
            || scale.abs().min_element() == 0.
        {
            return None;
        }
        let chunk = chunks.entry(index).or_insert_with(|| Chunk {
            origin,
            ..default()
        });
        if chunk.origin != origin {
            return None;
        }
        let pose = Transform {
            translation,
            rotation,
            scale,
        };
        let mirror = scale.x * scale.y * scale.z < 0.;
        chunk.rows.push(Instance {
            id,
            key: (asset, mirror),
            pose,
        });
    }
    Some(chunks)
}

#[derive(Default)]
pub(super) struct Stream {
    #[cfg(not(feature = "game-client"))]
    epoch: u32,
    #[cfg(not(feature = "game-client"))]
    selected: Option<u64>,
    ticket: u32,
    chunks: BTreeMap<ChunkId, Chunk>,
    ready: BTreeMap<Key, SharedParts>,
    pending: BTreeMap<u32, Key>,
    queue: VecDeque<Key>,
    failed: BTreeSet<Key>,
    status: String,
    hidden: bool,
}

fn wanted(distance: Option<f32>, active: bool) -> bool {
    distance.is_some_and(|d| d <= if active { 140. } else { 100. })
}

impl Stream {
    #[cfg(not(feature = "game-client"))]
    fn packet(&mut self, data: &[u8], commands: &mut Commands, preview: &mut Preview) {
        if data.len() < 8 {
            return;
        }
        let epoch = u32::from_le_bytes(data[..4].try_into().unwrap());
        let ticket = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if epoch < self.epoch {
            return;
        }
        let bytes = &data[8..];
        if ticket == 0 {
            for old in self.chunks.values().filter_map(|c| c.root) {
                commands.entity(old).despawn();
            }
            *self = Self { epoch, ..default() };
            if !bytes.is_empty() {
                if let Some(chunks) = parse(bytes) {
                    self.chunks = chunks;
                } else {
                    editor::publish("world-status", "Ошибка размещений");
                }
            }
        } else if epoch == self.epoch
            && let Some(key) = self.pending.remove(&ticket)
        {
            match preview.shared(bytes, key.1) {
                Ok(parts) => {
                    self.ready.insert(key, parts);
                }
                Err(_) => {
                    self.failed.insert(key);
                }
            }
        }
    }

    fn reconcile(&mut self, mut active: Vec<(f32, ChunkId)>) {
        active.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut needed = BTreeSet::new();
        self.queue.clear();
        let fetching: BTreeSet<_> = self.pending.values().copied().collect();
        for (_, id) in active {
            for row in &self.chunks[&id].rows {
                let k = row.key;
                if needed.insert(k)
                    && !fetching.contains(&k)
                    && !self.ready.contains_key(&k)
                    && !self.failed.contains(&k)
                {
                    self.queue.push_back(k);
                }
            }
        }
        self.ready.retain(|k, _| needed.contains(k));
        self.failed.retain(|k| needed.contains(k));
        self.pending.retain(|_ticket, k| {
            if needed.contains(k) {
                return true;
            }
            #[cfg(not(feature = "game-client"))]
            editor::publish("world-cancel", &format!("{}:{_ticket}", self.epoch));
            false
        });
    }

    fn populate(&mut self, commands: &mut Commands, hidden: bool, diagnostic: bool) {
        while self.pending.len() < REQUESTS
            && let Some(key) = self.queue.pop_front()
        {
            self.ticket += 1;
            self.pending.insert(self.ticket, key);
            #[cfg(not(feature = "game-client"))]
            editor::publish(
                "world-request",
                &format!("{}:{}:{:016x}", self.epoch, self.ticket, key.0),
            );
        }
        let (mut count, mut total, mut waiting) = (0, 0, 0);
        let mut budget = SPAWNS;
        for chunk in self.chunks.values_mut() {
            let Some(root) = chunk.root else { continue };
            count += 1;
            total += chunk.rows.len();
            for _ in 0..chunk.waiting.len() {
                if budget == 0 || self.ready.is_empty() {
                    break;
                }
                let i = chunk.waiting.pop_front().unwrap();
                let row = &chunk.rows[i];
                let Some(parts) = self.ready.get(&row.key) else {
                    if self.failed.contains(&row.key) {
                        chunk.errors += 1;
                    } else {
                        chunk.waiting.push_back(i);
                    }
                    continue;
                };
                budget -= 1;
                let actor = commands
                    .spawn((
                        ChildOf(root),
                        Name::new(format!("StaticMesh {:016x}", row.id)),
                        row.pose,
                        Visibility::Inherited,
                    ))
                    .id();
                #[cfg(not(feature = "game-client"))]
                commands
                    .entity(actor)
                    .insert(edit::Placed(row.id, row.key, chunk.origin));
                parts.attach(commands, actor, chunk.origin);
            }
            waiting += chunk.waiting.len() + chunk.errors;
        }
        let status = if diagnostic {
            "Слой отключён при диагностике Yaw".to_owned()
        } else if hidden {
            "Окружение скрыто для предпросмотра".to_owned()
        } else {
            format!(
                "Чанков {} · объектов {}/{} · моделей {} · ошибок {}",
                count,
                total - waiting,
                total,
                self.ready.len(),
                self.failed.len()
            )
        };
        if status != self.status {
            #[cfg(not(feature = "game-client"))]
            editor::publish("world-status", &status);
            self.status = status;
        }
    }
}

pub(super) fn update(
    mut commands: Commands,
    mut stream: Local<Stream>,
    #[cfg(not(feature = "game-client"))] mut edits: edit::Editor,
    mut preview: Preview,
    terrain: Res<TerrainState>,
    residency: Res<Residency>,
    cameras: Query<&Transform, With<Camera3d>>,
    isolated: Query<(), With<Isolated>>,
    #[cfg(feature = "game-client")] requests: Option<ResMut<runtime::Requests>>,
    #[cfg(feature = "game-client")] server: Res<AssetServer>,
    #[cfg(feature = "game-client")] packets: Res<Assets<runtime::Packet>>,
) {
    #[cfg(feature = "game-client")]
    if let Some(mut pending) = requests {
        runtime::poll(&mut stream, &mut pending, &server, &packets, &mut preview);
    }
    #[cfg(not(feature = "game-client"))]
    stream.packet(&editor::world_packet(), &mut commands, &mut preview);
    if stream.chunks.is_empty() {
        return;
    }
    let Ok(camera) = cameras.single() else { return };
    let hidden = !isolated.is_empty();
    let visibility = if hidden {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    let diagnostic = terrain.options.apply_yaw;
    #[cfg(not(feature = "game-client"))]
    edits.run(
        &mut stream,
        &mut commands,
        camera,
        &terrain,
        hidden || diagnostic,
    );
    let toggle = stream.hidden != hidden;
    stream.hidden = hidden;
    // The overview camera starts beyond both maps. Aim its working set at
    // the visible map instead of the empty ground directly below the camera.
    let forward = camera.forward();
    let height = (camera.translation.y - 50.).max(0.);
    let ahead = if forward.y < -0.2 {
        (height / -forward.y).min(500.)
    } else {
        0.
    };
    let observer = camera.translation.xz() + forward.xz() * ahead;
    let mut active = Vec::new();
    let mut changed = false;
    for (id, chunk) in &mut stream.chunks {
        let d = residency.resident_distance(id, observer);
        if !diagnostic && wanted(d, chunk.root.is_some()) {
            active.push((d.unwrap(), *id));
            if let Some(root) = chunk.root {
                if toggle {
                    commands.entity(root).insert(visibility);
                }
            } else {
                chunk.root = Some(
                    commands
                        .spawn((Transform::from_translation(chunk.origin), visibility))
                        .id(),
                );
                chunk.waiting = (0..chunk.rows.len()).collect();
                changed = true;
            }
        } else if let Some(root) = chunk.root.take() {
            commands.entity(root).despawn();
            chunk.waiting.clear();
            chunk.errors = 0;
            changed = true;
        }
    }
    if changed {
        stream.reconcile(active);
    }
    stream.populate(&mut commands, hidden, diagnostic);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_preserve_signed_scale_and_reject_invalid_snapshots() {
        let mut row = [0u8; 76];
        row[..8].copy_from_slice(&0x0011001600000001u64.to_le_bytes());
        row[16] = 17;
        row[18] = 22;
        for at in [60, 64, 68, 72] {
            row[at..at + 4].copy_from_slice(&1f32.to_le_bytes());
        }
        row[64..68].copy_from_slice(&(-2f32).to_le_bytes());
        let data = parse(&row).unwrap();
        let actor = &data.values().next().unwrap().rows[0];
        assert!(actor.key.1);
        assert_eq!(actor.pose.scale.x, -2.);
        assert!(parse(&[row, row].concat()).is_none());
        assert!(parse(&row[..75]).is_none());
        row[36..40].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(parse(&row).is_none());
    }
    #[test]
    fn terrain_limits_and_shared_requests() {
        assert!(wanted(Some(100.), false) && wanted(Some(120.), true));
        assert!(!wanted(None, true) && !wanted(Some(120.), false) && !wanted(Some(141.), true));
        let mut s = Stream::default();
        let a = ChunkId {
            region: START_REGIONS[0],
            x: 0,
            y: 0,
        };
        let b = ChunkId { x: 1, ..a };
        for id in [a, b] {
            let mut c = Chunk::default();
            c.rows.push(Instance {
                id: id.x as u64,
                key: (9, false),
                pose: Transform::IDENTITY,
            });
            s.chunks.insert(id, c);
        }
        s.reconcile(vec![(0., a), (5., b)]);
        assert_eq!(s.queue.len(), 1);
        s.ready.insert((9, false), SharedParts::default());
        s.reconcile(vec![(0., b)]);
        assert!(s.queue.is_empty() && s.ready.len() == 1);
        s.reconcile(vec![]);
        assert!(s.ready.is_empty());
    }
}
