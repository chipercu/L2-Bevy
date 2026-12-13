//! Backend-independent chunk residency policy. No I/O or Bevy dependencies.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ChunkId {
    pub region: [i32; 2],
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChunkState {
    Unloaded,
    Requested,
    Loading,
    CpuReady,
    Spawning,
    Resident,
    Evicting,
    Failed,
}

#[derive(Clone, Copy, Debug)]
pub struct StreamingSettings {
    pub load_radius: u32,
    pub unload_radius: u32,
    pub max_concurrent_loads: usize,
    pub max_chunk_spawns_per_frame: usize,
    pub max_cpu_cache_bytes: u64,
    pub max_estimated_gpu_bytes: u64,
    pub update_interval_ms: u32,
}
impl Default for StreamingSettings {
    fn default() -> Self {
        Self {
            load_radius: 3,
            unload_radius: 4,
            max_concurrent_loads: 4,
            max_chunk_spawns_per_frame: 1,
            max_cpu_cache_bytes: 128 << 20,
            max_estimated_gpu_bytes: 256 << 20,
            update_interval_ms: 100,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChunkEntry {
    pub state: ChunkState,
    pub generation: u64,
    pub desired_lod: u8,
    pub current_lod: Option<u8>,
    pub cpu_bytes: u64,
    pub gpu_bytes: u64,
    pub last_access_frame: u64,
}
impl Default for ChunkEntry {
    fn default() -> Self {
        Self {
            state: ChunkState::Unloaded,
            generation: 0,
            desired_lod: 0,
            current_lod: None,
            cpu_bytes: 0,
            gpu_bytes: 0,
            last_access_frame: 0,
        }
    }
}

#[derive(Default)]
pub struct ChunkRegistry {
    entries: BTreeMap<ChunkId, ChunkEntry>,
    generation: u64,
}
impl ChunkRegistry {
    pub fn entries(&self) -> &BTreeMap<ChunkId, ChunkEntry> {
        &self.entries
    }
    pub fn request(&mut self, id: ChunkId, lod: u8, frame: u64) -> Option<u64> {
        let entry = self.entries.entry(id).or_default();
        entry.desired_lod = lod;
        entry.last_access_frame = frame;
        if entry.state != ChunkState::Unloaded {
            return None;
        }
        self.generation = self
            .generation
            .checked_add(1)
            .expect("generation exhausted");
        entry.generation = self.generation;
        entry.state = ChunkState::Requested;
        Some(entry.generation)
    }
    pub fn begin_load(
        &mut self,
        id: ChunkId,
        generation: u64,
        settings: &StreamingSettings,
    ) -> bool {
        if self
            .entries
            .values()
            .filter(|e| e.state == ChunkState::Loading)
            .count()
            >= settings.max_concurrent_loads
        {
            return false;
        }
        self.transition(id, generation, ChunkState::Requested, ChunkState::Loading)
    }
    fn transition(
        &mut self,
        id: ChunkId,
        generation: u64,
        from: ChunkState,
        to: ChunkState,
    ) -> bool {
        let Some(e) = self.entries.get_mut(&id) else {
            return false;
        };
        if e.generation != generation || e.state != from {
            return false;
        }
        e.state = to;
        true
    }
    pub fn usage(&self) -> (u64, u64) {
        self.entries.values().fold((0u64, 0u64), |(c, g), e| {
            (c.saturating_add(e.cpu_bytes), g.saturating_add(e.gpu_bytes))
        })
    }
    pub fn loaded(
        &mut self,
        id: ChunkId,
        generation: u64,
        bytes: u64,
        settings: &StreamingSettings,
    ) -> bool {
        let fits = self
            .usage()
            .0
            .checked_add(bytes)
            .is_some_and(|n| n <= settings.max_cpu_cache_bytes);
        if !fits {
            self.fail(id, generation);
            return false;
        }
        if !self.transition(id, generation, ChunkState::Loading, ChunkState::CpuReady) {
            return false;
        }
        self.entries.get_mut(&id).unwrap().cpu_bytes = bytes;
        true
    }
    pub fn begin_spawn(
        &mut self,
        id: ChunkId,
        generation: u64,
        gpu_bytes: u64,
        settings: &StreamingSettings,
    ) -> bool {
        if !self
            .usage()
            .1
            .checked_add(gpu_bytes)
            .is_some_and(|n| n <= settings.max_estimated_gpu_bytes)
        {
            return false;
        }
        if !self.transition(id, generation, ChunkState::CpuReady, ChunkState::Spawning) {
            return false;
        }
        self.entries.get_mut(&id).unwrap().gpu_bytes = gpu_bytes;
        true
    }
    pub fn resident(&mut self, id: ChunkId, generation: u64, lod: u8) -> bool {
        if !self.transition(id, generation, ChunkState::Spawning, ChunkState::Resident) {
            return false;
        }
        self.entries.get_mut(&id).unwrap().current_lod = Some(lod);
        true
    }
    pub fn fail(&mut self, id: ChunkId, generation: u64) -> bool {
        let Some(e) = self.entries.get_mut(&id) else {
            return false;
        };
        if e.generation != generation || e.state != ChunkState::Loading {
            return false;
        }
        e.state = ChunkState::Failed;
        true
    }
    /// Caller must cancel/drop outstanding work and release handles before finish_evict.
    pub fn evict(&mut self, id: ChunkId) -> Option<u64> {
        let e = self.entries.get_mut(&id)?;
        if matches!(e.state, ChunkState::Unloaded | ChunkState::Evicting) {
            return None;
        }
        e.state = ChunkState::Evicting;
        Some(e.generation)
    }
    pub fn finish_evict(&mut self, id: ChunkId, generation: u64) -> bool {
        if !self
            .entries
            .get(&id)
            .is_some_and(|e| e.generation == generation && e.state == ChunkState::Evicting)
        {
            return false;
        }
        self.entries.remove(&id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(x: i32) -> ChunkId {
        ChunkId {
            region: [17, 22],
            x,
            y: 0,
        }
    }
    #[test]
    fn lifecycle_and_stale_generation() {
        let mut r = ChunkRegistry::default();
        let s = StreamingSettings::default();
        let a = id(0);
        let g = r.request(a, 0, 1).unwrap();
        assert!(r.begin_load(a, g, &s));
        assert!(r.loaded(a, g, 100, &s));
        assert!(r.begin_spawn(a, g, 200, &s));
        assert!(r.resident(a, g, 0));
        assert_eq!(r.usage(), (100, 200));
        assert_eq!(r.evict(a), Some(g));
        assert!(r.finish_evict(a, g));
        assert_eq!(r.usage(), (0, 0));
        let next = r.request(a, 1, 2).unwrap();
        assert_ne!(g, next);
        assert!(r.begin_load(a, next, &s));
        assert!(!r.loaded(a, g, 100, &s));
        assert!(r.loaded(a, next, 100, &s));
    }
    #[test]
    fn limits_and_failed_load() {
        let mut r = ChunkRegistry::default();
        let s = StreamingSettings {
            max_concurrent_loads: 1,
            max_cpu_cache_bytes: 10,
            max_estimated_gpu_bytes: 20,
            ..Default::default()
        };
        let a = r.request(id(0), 0, 0).unwrap();
        let b = r.request(id(1), 0, 0).unwrap();
        assert!(r.begin_load(id(0), a, &s));
        assert!(!r.begin_load(id(1), b, &s));
        assert!(!r.loaded(id(0), a, 11, &s));
        assert_eq!(r.entries()[&id(0)].state, ChunkState::Failed);
        assert!(r.begin_load(id(1), b, &s));
        assert!(r.loaded(id(1), b, 10, &s));
        assert!(!r.begin_spawn(id(1), b, 21, &s));
        assert!(r.begin_spawn(id(1), b, 20, &s));
    }
}

/// Resolve a near-first working set. Missing candidates are outside the search tree.
/// Radius hysteresis retains live work only, never a previously evicted chunk.
pub fn working_set(
    mut candidates: Vec<(ChunkId, f32)>,
    registry: &ChunkRegistry,
    radii: Option<(f32, f32)>,
) -> Vec<(ChunkId, f32)> {
    candidates.retain(|(id, d)| {
        d.is_finite()
            && radii.is_none_or(|(enter, exit)| {
                *d <= enter || (*d <= exit && registry.entries.contains_key(id))
            })
    });
    candidates.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    candidates
}

impl ChunkRegistry {
    /// A LOD replacement keeps the old render allocation until the swap.
    /// Both generations must fit in the transient budget.
    pub fn replace_mesh(
        &mut self,
        id: ChunkId,
        generation: u64,
        lod: u8,
        bytes: u64,
        settings: &StreamingSettings,
    ) -> bool {
        let (cpu, gpu) = self.usage();
        if bytes > settings.max_cpu_cache_bytes.saturating_sub(cpu)
            || bytes > settings.max_estimated_gpu_bytes.saturating_sub(gpu)
        {
            return false;
        }
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        if entry.generation != generation
            || entry.state != ChunkState::Resident
            || entry.desired_lod != lod
        {
            return false;
        }
        entry.current_lod = Some(lod);
        entry.cpu_bytes = bytes;
        entry.gpu_bytes = bytes;
        true
    }
}

#[cfg(test)]
mod residency_tests {
    use super::*;
    fn chunk(x: i32) -> ChunkId {
        ChunkId {
            region: [17, 22],
            x,
            y: 0,
        }
    }

    #[test]
    fn hysteresis_and_priority_after_teleport() {
        let mut r = ChunkRegistry::default();
        let a = chunk(-1);
        let b = chunk(1);
        let g = r.request(a, 0, 0).unwrap();
        let radii = Some((300., 380.));
        assert_eq!(
            working_set(vec![(a, 350.), (b, 350.)], &r, radii),
            [(a, 350.)]
        );
        assert_eq!(working_set(vec![(a, 200.), (b, 30.)], &r, radii)[0].0, b);
        assert!(working_set(vec![(a, 381.)], &r, radii).is_empty());
        assert_eq!(r.evict(a), Some(g));
        assert!(r.finish_evict(a, g));
        assert!(working_set(vec![(a, 350.)], &r, radii).is_empty());
        assert_eq!(working_set(vec![(a, 999.)], &r, None).len(), 1);
    }

    #[test]
    fn replacement_is_atomic_and_budgeted() {
        let mut r = ChunkRegistry::default();
        let a = chunk(0);
        let s = StreamingSettings {
            max_estimated_gpu_bytes: 150,
            ..Default::default()
        };
        let g = r.request(a, 0, 1).unwrap();
        assert!(r.begin_load(a, g, &s) && r.loaded(a, g, 100, &s));
        assert!(r.begin_spawn(a, g, 100, &s) && r.resident(a, g, 0));
        r.request(a, 1, 2);
        assert!(!r.replace_mesh(a, g, 1, 51, &s));
        assert!(!r.replace_mesh(a, g, 2, 40, &s));
        assert!(!r.replace_mesh(a, g + 1, 1, 40, &s));
        assert_eq!(r.usage(), (100, 100));
        assert!(r.replace_mesh(a, g, 1, 40, &s));
        assert_eq!(r.usage(), (40, 40));
    }
}
