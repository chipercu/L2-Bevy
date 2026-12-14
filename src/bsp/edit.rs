use super::{
    brush::Brush,
    placement::Placement,
    preview::{BrushPreview, prepare_preview},
    transform::Affine,
};
#[derive(Clone, Copy)]
struct Edit {
    index: usize,
    before: Affine,
    after: Affine,
}
pub struct Editor {
    brushes: std::sync::Arc<[Brush]>,
    placements: Vec<Placement>,
    origin: [f64; 3],
    epsilon: f64,
    previews: Vec<BrushPreview>,
    past: Vec<Edit>,
    future: Vec<Edit>,
}
impl Editor {
    pub fn new(
        brushes: Vec<Brush>,
        placements: Vec<Placement>,
        origin: [f64; 3],
        epsilon: f64,
    ) -> Result<Self, &'static str> {
        let previews = prepare_preview(&brushes, &placements, origin, epsilon)?;
        Ok(Self {
            brushes: brushes.into(),
            placements,
            origin,
            epsilon,
            previews,
            past: Vec::new(),
            future: Vec::new(),
        })
    }
    pub fn previews(&self) -> &[BrushPreview] {
        &self.previews
    }
    pub fn brushes(&self) -> &[Brush] {
        &self.brushes
    }
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }
    fn apply(&mut self, index: usize, target: Affine) -> Result<(), &'static str> {
        if !target
            .translation
            .iter()
            .chain(target.linear.iter().flatten())
            .all(|v| v.is_finite())
            || !target.determinant().is_finite()
            || target.determinant() == 0.
        {
            return Err("invalid transform");
        }
        let p = &self.placements[index];
        let id = p.source_ref;
        let b = self
            .brushes
            .iter()
            .find(|b| b.source_ref == id)
            .ok_or("missing brush")?;
        let candidate = Placement {
            source_ref: id,
            world: target,
        };
        let mut preview = prepare_preview(
            std::slice::from_ref(b),
            std::slice::from_ref(&candidate),
            self.origin,
            self.epsilon,
        )?;
        let slot = self
            .previews
            .iter_mut()
            .find(|b| b.source_ref == id)
            .ok_or("missing preview")?;
        *slot = preview.pop().ok_or("empty preview")?;
        self.placements[index] = candidate;
        Ok(())
    }
    /// Delta is in Bevy local meters; stored placement remains in UE centimeters.
    pub fn translate(&mut self, id: i32, delta: [f64; 3]) -> Result<bool, &'static str> {
        let index = self
            .placements
            .iter()
            .position(|p| p.source_ref == id)
            .ok_or("unknown brush")?;
        let mut after = self.placements[index].world;
        after.translation = [
            after.translation[0] + delta[0] * 100.,
            after.translation[1] + delta[2] * 100.,
            after.translation[2] + delta[1] * 100.,
        ];
        self.set_transform(id, after)
    }
    /// Explicit resolved affine, not a legacy actor property rewrite.
    pub fn set_transform(&mut self, id: i32, after: Affine) -> Result<bool, &'static str> {
        let index = self
            .placements
            .iter()
            .position(|p| p.source_ref == id)
            .ok_or("unknown brush")?;
        let before = self.placements[index].world;
        if before.linear == after.linear && before.translation == after.translation {
            return Ok(false);
        }
        self.apply(index, after)?;
        if self.past.len() == 256 {
            self.past.remove(0);
        }
        self.past.push(Edit {
            index,
            before,
            after,
        });
        self.future.clear();
        Ok(true)
    }
    /// Scale in brush source axes, retaining the mapped source origin.
    pub fn scale_brush(&mut self, id: i32, factors: [f64; 3]) -> Result<bool, &'static str> {
        let p = self
            .placements
            .iter()
            .find(|p| p.source_ref == id)
            .ok_or("unknown brush")?;
        let scale = Affine::scale(factors).ok_or("invalid scale")?;
        let after = scale.then(&p.world).ok_or("invalid scale composition")?;
        self.set_transform(id, after)
    }
    /// Rotate about mapped source origin, around a UE world axis.
    pub fn rotate_brush(
        &mut self,
        id: i32,
        axis: usize,
        radians: f64,
    ) -> Result<bool, &'static str> {
        if axis >= 3 || !radians.is_finite() {
            return Err("invalid rotation");
        }
        let p = self
            .placements
            .iter()
            .find(|p| p.source_ref == id)
            .ok_or("unknown brush")?;
        let (sin, cos) = radians.sin_cos();
        let mut rotation = Affine::scale([1.; 3]).unwrap();
        let a = (axis + 1) % 3;
        let b = (axis + 2) % 3;
        rotation.linear[a][a] = cos;
        rotation.linear[b][b] = cos;
        rotation.linear[a][b] = -sin;
        rotation.linear[b][a] = sin;
        let mut after = p
            .world
            .then(&rotation)
            .ok_or("invalid rotation composition")?;
        after.translation = p.world.translation;
        self.set_transform(id, after)
    }
    pub fn undo(&mut self) -> Result<bool, &'static str> {
        let Some(e) = self.past.last().copied() else {
            return Ok(false);
        };
        self.apply(e.index, e.before)?;
        self.past.pop();
        self.future.push(e);
        Ok(true)
    }
    pub fn redo(&mut self) -> Result<bool, &'static str> {
        let Some(e) = self.future.last().copied() else {
            return Ok(false);
        };
        self.apply(e.index, e.after)?;
        self.future.pop();
        self.past.push(e);
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::super::polygon::{Polygon, Surface};
    use super::*;
    #[test]
    fn transactional_translation_history() {
        let b = Brush {
            source_ref: 1,
            order_index: 0,
            raw_operation: None,
            polygons: vec![Polygon {
                vertices: vec![[0., 0., 0.], [100., 0., 0.], [0., 100., 0.]],
                surface: Surface {
                    brush_ref: 1,
                    polygon_index: 0,
                    material_ref: -1,
                    flags: 0,
                    base: [0.; 3],
                    normal: [0., 0., 1.],
                    texture_u: [1., 0., 0.],
                    texture_v: [0., 1., 0.],
                },
            }],
        };
        let mut e = Editor::new(
            vec![b],
            vec![Placement {
                source_ref: 1,
                world: Affine::scale([1.; 3]).unwrap(),
            }],
            [0.; 3],
            1e-8,
        )
        .unwrap();
        let original = e.previews()[0].bounds;
        assert!(e.translate(1, [2., 3., 4.]).unwrap());
        assert_eq!(e.placements()[0].world.translation, [200., 400., 300.]);
        assert_eq!(e.previews()[0].bounds, [[2., 3., 4.], [3., 3., 5.]]);
        assert!(e.translate(1, [f64::NAN, 0., 0.]).is_err());
        assert!(e.undo().unwrap());
        assert_eq!(e.previews()[0].bounds, original);
        assert!(e.redo().unwrap());
        assert!(e.undo().unwrap());
        assert!(e.translate(1, [1., 0., 0.]).unwrap());
        assert!(!e.redo().unwrap());
        assert!(e.scale_brush(1, [2., 1., 1.]).unwrap());
        assert!(e.rotate_brush(1, 2, std::f64::consts::FRAC_PI_2).unwrap());
        assert!(e.scale_brush(1, [0., 1., 1.]).is_err());
        assert!(e.undo().unwrap());
        assert_eq!(e.placements()[0].world.linear[0][0], 2.);
        assert!(e.undo().unwrap());
        assert_eq!(e.placements()[0].world.linear[0][0], 1.);
        assert!(e.redo().unwrap());
        let saved = e.save_overlay([7; 32]).unwrap();
        e.translate(1, [5., 0., 0.]).unwrap();
        let changed = e.previews()[0].bounds;
        assert!(e.load_overlay(&saved, [8; 32]).is_err());
        assert!(e.load_overlay(&saved[..saved.len() - 1], [7; 32]).is_err());
        assert_eq!(e.previews()[0].bounds, changed);
        e.load_overlay(&saved, [7; 32]).unwrap();
        assert_eq!(e.save_overlay([7; 32]).unwrap(), saved);
        assert!(!e.undo().unwrap());
        assert_eq!(e.brushes()[0].polygons[0].vertices[1], [100., 0., 0.]);
    }
}

impl Editor {
    /// Explicit operations keyed by source reference; never infer legacy CSG enums.
    /// Returns derived local-space geometry without changing editor state.
    pub fn rebuild(
        &self,
        operations: Vec<(i32, super::csg::Operation)>,
        budget: usize,
    ) -> Result<Vec<super::polygon::Polygon>, &'static str> {
        self.snapshot(operations, budget)?.execute()
    }
    pub fn snapshot(
        &self,
        operations: Vec<(i32, super::csg::Operation)>,
        budget: usize,
    ) -> Result<RebuildSnapshot, &'static str> {
        if budget == 0 {
            return Err("invalid rebuild budget");
        }
        let mut ops = std::collections::BTreeMap::new();
        for (id, op) in operations {
            if ops.insert(id, op).is_some() {
                return Err("duplicate operation");
            }
        }
        let axes = Affine::ue_to_local(self.origin).ok_or("invalid origin")?;
        let mut entries = Vec::new();
        let mut remaining = budget;
        for b in self.brushes.iter() {
            let p = self
                .placements
                .iter()
                .find(|p| p.source_ref == b.source_ref)
                .ok_or("missing placement")?;
            let transform = p.world.then(&axes).ok_or("invalid transform")?;
            let operation = ops.remove(&b.source_ref).ok_or("missing operation")?;
            for polygon in &b.polygons {
                remaining = remaining
                    .checked_sub(polygon.vertices.len())
                    .ok_or("snapshot budget exceeded")?;
            }
            entries.push((transform, operation));
        }
        if !ops.is_empty() {
            return Err("unused operation");
        }
        Ok(RebuildSnapshot {
            brushes: self.brushes.clone(),
            entries,
            epsilon: self.epsilon,
            budget,
        })
    }
}
/// Owned CPU-only input, independent of subsequent editor mutations.
pub struct RebuildSnapshot {
    brushes: std::sync::Arc<[Brush]>,
    entries: Vec<(Affine, super::csg::Operation)>,
    epsilon: f64,
    budget: usize,
}
impl RebuildSnapshot {
    pub fn execute(self) -> Result<Vec<super::polygon::Polygon>, &'static str> {
        let sequence: Vec<_> = self
            .brushes
            .iter()
            .zip(&self.entries)
            .map(
                |(brush, (transform, operation))| super::brush::ResolvedBrush {
                    brush,
                    transform,
                    operation: match operation {
                        super::csg::Operation::Union => super::csg::Operation::Union,
                        super::csg::Operation::Subtract => super::csg::Operation::Subtract,
                        super::csg::Operation::Intersect => super::csg::Operation::Intersect,
                    },
                },
            )
            .collect();
        super::brush::rebuild(&sequence, self.epsilon, self.budget)
    }
}
#[cfg(test)]
#[test]
fn edited_rebuild() {
    use super::csg::Operation;
    use super::polygon::{Polygon, Surface};
    let cube = |id: i32, order_index| {
        let v = [
            [0., 0., 0.],
            [100., 0., 0.],
            [100., 100., 0.],
            [0., 100., 0.],
            [0., 0., 100.],
            [100., 0., 100.],
            [100., 100., 100.],
            [0., 100., 100.],
        ];
        let faces = [
            ([0, 3, 2, 1], [0., 0., -1.]),
            ([4, 5, 6, 7], [0., 0., 1.]),
            ([0, 1, 5, 4], [0., -1., 0.]),
            ([3, 7, 6, 2], [0., 1., 0.]),
            ([0, 4, 7, 3], [-1., 0., 0.]),
            ([1, 2, 6, 5], [1., 0., 0.]),
        ];
        Brush {
            source_ref: id,
            order_index,
            raw_operation: None,
            polygons: faces
                .into_iter()
                .enumerate()
                .map(|(i, (ids, normal))| Polygon {
                    vertices: ids.map(|j| v[j]).to_vec(),
                    surface: Surface {
                        brush_ref: id,
                        polygon_index: i as u32,
                        material_ref: -id,
                        flags: 0,
                        base: [0.; 3],
                        normal,
                        texture_u: [1., 0., 0.],
                        texture_v: [0., 1., 0.],
                    },
                })
                .collect(),
        }
    };
    let mut e = Editor::new(
        vec![cube(1, 0), cube(2, 1)],
        vec![
            Placement {
                source_ref: 1,
                world: Affine::scale([1.; 3]).unwrap(),
            },
            Placement {
                source_ref: 2,
                world: Affine::scale([1.; 3]).unwrap(),
            },
        ],
        [0.; 3],
        1e-8,
    )
    .unwrap();
    let ops = || vec![(1, Operation::Union), (2, Operation::Subtract)];
    assert!(e.rebuild(ops(), 100000).unwrap().is_empty());
    let snapshot = e.snapshot(ops(), 100000).unwrap();
    e.translate(2, [0.5, 0., 0.]).unwrap();
    assert!(snapshot.execute().unwrap().is_empty());
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut worker = native::Worker::default();
        let id = worker
            .submit(e.snapshot(ops(), 100000).unwrap(), 100000)
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while worker.busy() {
            worker.poll();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let (revision, meshes) = worker.committed().unwrap();
        assert_eq!(revision, id);
        assert!(!meshes.is_empty());
    }
    let out = e.rebuild(ops(), 100000).unwrap();
    assert!(!out.is_empty());
    assert!(super::mesh::prepare_solid_meshes(&out, 1e-8, None, 100000).is_ok());
    assert!(e.rebuild(vec![], 100000).is_err());
    assert!(e.rebuild(ops(), 1).is_err());
    e.undo().unwrap();
    assert!(e.rebuild(ops(), 100000).unwrap().is_empty());
}

pub type RebuiltMeshes = std::collections::BTreeMap<i32, super::mesh::RenderBuffers>;
impl RebuildSnapshot {
    /// CSG, seam repair, closed-boundary validation and material batching off the render thread.
    pub fn execute_meshes(self, repair_budget: usize) -> Result<RebuiltMeshes, &'static str> {
        let epsilon = self.epsilon;
        let polygons = self.execute()?;
        if polygons.is_empty() {
            return Ok(Default::default());
        }
        let repaired = super::repair::subdivide_edges(&polygons, repair_budget)?;
        if !super::csg::validate_closed_edges(&repaired, epsilon) {
            return Err("open rebuilt boundary");
        }
        super::mesh::render_buffers(&repaired, epsilon)
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub mod native {
    use super::super::scheduler::{Completion, Scheduler};
    use super::*;
    use std::sync::mpsc::{self, Receiver, TryRecvError};
    type ResultMeshes = Result<RebuiltMeshes, &'static str>;
    pub struct Worker {
        scheduler: Scheduler<(RebuildSnapshot, usize), RebuiltMeshes>,
        active: Option<(u64, Receiver<ResultMeshes>)>,
        pub last_error: Option<&'static str>,
    }
    impl Default for Worker {
        fn default() -> Self {
            Self {
                scheduler: Default::default(),
                active: None,
                last_error: None,
            }
        }
    }
    impl Worker {
        pub fn submit(
            &mut self,
            snapshot: RebuildSnapshot,
            repair_budget: usize,
        ) -> Result<u64, &'static str> {
            self.scheduler.submit((snapshot, repair_budget))
        }
        pub fn busy(&self) -> bool {
            self.scheduler.busy()
        }
        pub fn committed(&self) -> Option<(u64, &RebuiltMeshes)> {
            self.scheduler.committed()
        }
        /// Nonblocking polling. At most one native thread is active per worker.
        pub fn poll(&mut self) -> Option<Completion> {
            let done = self
                .active
                .as_ref()
                .and_then(|(id, rx)| match rx.try_recv() {
                    Ok(r) => Some((*id, r)),
                    Err(TryRecvError::Disconnected) => Some((*id, Err("worker disconnected"))),
                    Err(TryRecvError::Empty) => None,
                });
            let mut event = None;
            if let Some((id, result)) = done {
                self.active = None;
                let error = result.as_ref().err().copied();
                let status = self.scheduler.complete(id, result);
                match status {
                    Completion::Applied => self.last_error = None,
                    Completion::Failed => self.last_error = error,
                    _ => {}
                }
                event = Some(status);
            }
            if self.active.is_none() {
                if let Some((id, (snapshot, budget))) = self.scheduler.dispatch() {
                    let (tx, rx) = mpsc::channel();
                    match std::thread::Builder::new()
                        .name("bsp-rebuild".into())
                        .spawn(move || {
                            let _ = tx.send(snapshot.execute_meshes(budget));
                        }) {
                        Ok(_) => self.active = Some((id, rx)),
                        Err(_) => {
                            self.last_error = Some("worker spawn failed");
                            event = Some(
                                self.scheduler
                                    .complete(id, Err::<RebuiltMeshes, _>("worker spawn failed")),
                            );
                        }
                    }
                }
            }
            event
        }
    }
}

/// Worker-side construction from immutable BSP1 bytes and explicit resolved placements.
/// Does not build editor previews or require Bevy.
pub fn rebuild_imported(
    bytes: &[u8],
    placements: &[Placement],
    operations: Vec<(i32, super::csg::Operation)>,
    origin: [f64; 3],
    epsilon: f64,
    budget: usize,
    repair_budget: usize,
) -> Result<RebuiltMeshes, &'static str> {
    if !epsilon.is_finite() || epsilon <= 0. || budget == 0 {
        return Err("invalid rebuild limits");
    }
    let brushes = super::import::decode_geometry(bytes)?;
    let axes = Affine::ue_to_local(origin).ok_or("invalid origin")?;
    let mut map = std::collections::BTreeMap::new();
    for p in placements {
        if map.insert(p.source_ref, &p.world).is_some() {
            return Err("duplicate placement");
        }
    }
    let mut ops = std::collections::BTreeMap::new();
    for (id, op) in operations {
        if ops.insert(id, op).is_some() {
            return Err("duplicate operation");
        }
    }
    let mut entries = Vec::new();
    for b in &brushes {
        let transform = map
            .remove(&b.source_ref)
            .ok_or("missing placement")?
            .then(&axes)
            .ok_or("invalid transform")?;
        let operation = ops.remove(&b.source_ref).ok_or("missing operation")?;
        entries.push((transform, operation));
    }
    if !map.is_empty() || !ops.is_empty() {
        return Err("unused placement or operation");
    }
    RebuildSnapshot {
        brushes: brushes.into(),
        entries,
        epsilon,
        budget,
    }
    .execute_meshes(repair_budget)
}
#[cfg(test)]
#[test]
fn imported_worker_rejects_bad_request() {
    assert!(rebuild_imported(b"BSP1", &[], vec![], [0.; 3], 1e-8, 100, 100).is_err());
}

impl Editor {
    /// Bounded overlay of resolved placements. Identity is a caller-verified source digest.
    pub fn save_overlay(&self, source_digest: [u8; 32]) -> Result<Vec<u8>, &'static str> {
        if self.placements.len() > 10000 {
            return Err("overlay count limit");
        }
        let mut out = b"BSE1".to_vec();
        out.extend(source_digest);
        for v in self.origin {
            out.extend(v.to_le_bytes());
        }
        out.extend((self.placements.len() as u32).to_le_bytes());
        for p in &self.placements {
            out.extend(p.source_ref.to_le_bytes());
            for v in p.world.linear.iter().flatten().chain(&p.world.translation) {
                out.extend(v.to_le_bytes());
            }
        }
        Ok(out)
    }
    /// Restore all placements transactionally; successful load starts a new history.
    pub fn load_overlay(
        &mut self,
        bytes: &[u8],
        source_digest: [u8; 32],
    ) -> Result<(), &'static str> {
        if bytes.len() < 64 || &bytes[..4] != b"BSE1" || bytes[4..36] != source_digest {
            return Err("overlay identity mismatch");
        }
        let mut offset = 36;
        fn read<const N: usize>(bytes: &[u8], offset: &mut usize) -> Result<[u8; N], &'static str> {
            let end = offset.checked_add(N).ok_or("overlay overflow")?;
            let v = bytes
                .get(*offset..end)
                .ok_or("truncated overlay")?
                .try_into()
                .unwrap();
            *offset = end;
            Ok(v)
        }
        for v in self.origin {
            if f64::from_le_bytes(read(bytes, &mut offset)?) != v {
                return Err("overlay origin mismatch");
            }
        }
        let count = u32::from_le_bytes(read(bytes, &mut offset)?) as usize;
        if count > 10000 || count != self.placements.len() || bytes.len() != 64 + 100 * count {
            return Err("overlay size mismatch");
        }
        let mut placements = Vec::with_capacity(count);
        for _ in 0..count {
            let source_ref = i32::from_le_bytes(read(bytes, &mut offset)?);
            let mut world = Affine {
                linear: [[0.; 3]; 3],
                translation: [0.; 3],
            };
            for v in world
                .linear
                .iter_mut()
                .flatten()
                .chain(&mut world.translation)
            {
                *v = f64::from_le_bytes(read(bytes, &mut offset)?);
                if !v.is_finite() {
                    return Err("nonfinite overlay transform");
                }
            }
            if !world.determinant().is_finite() || world.determinant() == 0. {
                return Err("singular overlay transform");
            }
            placements.push(Placement { source_ref, world });
        }
        let previews = prepare_preview(&self.brushes, &placements, self.origin, self.epsilon)?;
        self.placements = placements;
        self.previews = previews;
        self.past.clear();
        self.future.clear();
        Ok(())
    }
}
