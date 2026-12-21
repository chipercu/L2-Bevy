//! Explicit collision residency. Missing indexed chunks are unknown, not empty.
use super::{
    chunk_index::Index,
    collision::{CollisionMesh, Hit},
    spatial::Cell,
};
use std::collections::BTreeMap;
pub enum Query {
    Unknown(Vec<Cell>),
    Known(Option<(Cell, Hit)>),
}
pub struct CollisionWorld {
    index: Index,
    resident: BTreeMap<Cell, std::sync::Arc<CollisionMesh>>,
}
impl CollisionWorld {
    pub fn new(index: Index) -> Self {
        Self {
            index,
            resident: BTreeMap::new(),
        }
    }
    pub fn insert(&mut self, id: Cell, mesh: CollisionMesh) -> Result<(), &'static str> {
        if !self.index.contains_key(&id) {
            return Err("unknown cell");
        }
        self.insert_shared(id, std::sync::Arc::new(mesh))
    }
    pub fn insert_shared(
        &mut self,
        id: Cell,
        mesh: std::sync::Arc<CollisionMesh>,
    ) -> Result<(), &'static str> {
        let bounds = self.index.get(&id).ok_or("unknown cell")?;
        if let Some(actual) = mesh.bounds() {
            if (0..3).any(|k| {
                actual[0][k] < f64::from(bounds[0][k]) || actual[1][k] > f64::from(bounds[1][k])
            }) {
                return Err("collision outside indexed bounds");
            }
        }
        self.resident.insert(id, mesh);
        Ok(())
    }
    pub fn remove(&mut self, id: Cell) {
        self.resident.remove(&id);
    }
    pub fn ground(
        &self,
        origin: [f64; 3],
        distance: f64,
        budget_per_chunk: usize,
    ) -> Result<Query, &'static str> {
        if !origin.iter().all(|v| v.is_finite()) || !distance.is_finite() || distance < 0. {
            return Err("invalid query");
        }
        let bottom = origin[1] - distance;
        if !bottom.is_finite() {
            return Err("query overflow");
        }
        let relevant: Vec<_> = self
            .index
            .iter()
            .filter(|(_, b)| {
                [0, 2]
                    .into_iter()
                    .all(|a| origin[a] >= f64::from(b[0][a]) && origin[a] <= f64::from(b[1][a]))
                    && origin[1] >= f64::from(b[0][1])
                    && bottom <= f64::from(b[1][1])
            })
            .map(|(&id, _)| id)
            .collect();
        let missing: Vec<_> = relevant
            .iter()
            .filter(|id| !self.resident.contains_key(id))
            .copied()
            .collect();
        if !missing.is_empty() {
            return Ok(Query::Unknown(missing));
        }
        let mut best: Option<(Cell, Hit)> = None;
        for id in relevant {
            if let Some(h) =
                self.resident[&id].raycast(origin, [0., -1., 0.], distance, budget_per_chunk)?
            {
                if best
                    .as_ref()
                    .is_none_or(|(_, old)| h.distance < old.distance)
                {
                    best = Some((id, h));
                }
            }
        }
        Ok(Query::Known(best))
    }
}
#[cfg(test)]
#[test]
fn missing_is_not_empty() {
    let id = Cell(0, 0);
    let mut index = Index::new();
    index.insert(id, [[0.; 3], [2.; 3]]);
    let mut world = CollisionWorld::new(index);
    assert!(matches!(world.ground([1.,3.,1.],4.,10).unwrap(),Query::Unknown(v) if v==vec![id]));
    world
        .insert(
            id,
            CollisionMesh::from_meshes(&Default::default(), |_| true, 0).unwrap(),
        )
        .unwrap();
    assert!(matches!(
        world.ground([1., 3., 1.], 4., 10).unwrap(),
        Query::Known(None)
    ));
    world.remove(id);
    assert!(matches!(
        world.ground([1., 3., 1.], 4., 10).unwrap(),
        Query::Unknown(_)
    ));
}

pub enum CapsuleQuery {
    Unknown(Vec<Cell>),
    Known(Vec<(Cell, super::collision::Contact)>),
}
impl CollisionWorld {
    pub fn capsule(
        &self,
        center: [f64; 3],
        half: f64,
        radius: f64,
        budget_per_chunk: usize,
    ) -> Result<CapsuleQuery, &'static str> {
        if !center.iter().all(|v| v.is_finite())
            || !half.is_finite()
            || half < 0.
            || !radius.is_finite()
            || radius <= 0.
        {
            return Err("invalid capsule");
        }
        let e = [radius, half + radius, radius];
        if !(0..3).all(|i| (center[i] + e[i]).is_finite() && (center[i] - e[i]).is_finite()) {
            return Err("capsule overflow");
        }
        let relevant: Vec<_> = self
            .index
            .iter()
            .filter(|(_, b)| {
                (0..3).all(|i| {
                    center[i] + e[i] >= f64::from(b[0][i]) && center[i] - e[i] <= f64::from(b[1][i])
                })
            })
            .map(|(&id, _)| id)
            .collect();
        let missing: Vec<_> = relevant
            .iter()
            .filter(|id| !self.resident.contains_key(id))
            .copied()
            .collect();
        if !missing.is_empty() {
            return Ok(CapsuleQuery::Unknown(missing));
        }
        let mut contacts = Vec::new();
        for id in relevant {
            contacts.extend(
                self.resident[&id]
                    .capsule_contacts(center, half, radius, budget_per_chunk)?
                    .into_iter()
                    .map(|c| (id, c)),
            );
        }
        Ok(CapsuleQuery::Known(contacts))
    }
}

pub enum WorldSweep {
    Unknown(Vec<Cell>),
    Known(super::collision::Sweep),
}
impl CollisionWorld {
    pub fn sweep(
        &self,
        center: [f64; 3],
        half: f64,
        radius: f64,
        delta: [f64; 3],
        budget_per_chunk: usize,
    ) -> Result<WorldSweep, &'static str> {
        use super::collision::Sweep;
        if !center.iter().chain(&delta).all(|v| v.is_finite())
            || !half.is_finite()
            || half < 0.
            || !radius.is_finite()
            || radius <= 0.
        {
            return Err("invalid sweep");
        }
        let end: [f64; 3] = std::array::from_fn(|i| center[i] + delta[i]);
        let e = [radius, half + radius, radius];
        let lo: [f64; 3] = std::array::from_fn(|i| center[i].min(end[i]) - e[i]);
        let hi: [f64; 3] = std::array::from_fn(|i| center[i].max(end[i]) + e[i]);
        if !lo.iter().chain(&hi).all(|v| v.is_finite()) {
            return Err("sweep overflow");
        }
        let relevant: Vec<_> = self
            .index
            .iter()
            .filter(|(_, b)| {
                (0..3).all(|i| lo[i] <= f64::from(b[1][i]) && hi[i] >= f64::from(b[0][i]))
            })
            .map(|(&id, _)| id)
            .collect();
        let missing: Vec<_> = relevant
            .iter()
            .filter(|id| !self.resident.contains_key(id))
            .copied()
            .collect();
        if !missing.is_empty() {
            return Ok(WorldSweep::Unknown(missing));
        }
        let mut fraction = 1.0f64;
        let mut limited = false;
        for id in relevant {
            match self.resident[&id].sweep_capsule(center, half, radius, delta, budget_per_chunk)? {
                Sweep::Clear => {}
                Sweep::Blocked { fraction: f, .. } | Sweep::Unresolved { fraction: f } => {
                    fraction = fraction.min(f);
                    limited = true;
                }
            }
        }
        // Local triangle identifiers cannot identify a world contact; expose only safe travel.
        Ok(WorldSweep::Known(if limited {
            Sweep::Unresolved { fraction }
        } else {
            Sweep::Clear
        }))
    }
}

impl CollisionWorld {
    pub fn resident_count(&self) -> usize {
        self.resident.len()
    }
    pub fn estimated_bytes(&self) -> u64 {
        self.resident.values().map(|m| m.estimated_bytes()).sum()
    }
}

impl CollisionWorld {
    /// Diagnostic single-region world. Bounds rounded outward to avoid losing f64 geometry.
    pub fn diagnostic_region(
        id: Cell,
        mesh: std::sync::Arc<CollisionMesh>,
    ) -> Result<Self, &'static str> {
        Self::diagnostic_regions([(id, mesh)])
    }
    /// Diagnostic layers have distinct IDs even when their bounds overlap.
    pub fn diagnostic_regions(
        layers: impl IntoIterator<Item = (Cell, std::sync::Arc<CollisionMesh>)>,
    ) -> Result<Self, &'static str> {
        let mut index = Index::new();
        let mut resident = BTreeMap::new();
        for (id, mesh) in layers {
            if resident.contains_key(&id) {
                return Err("duplicate collision layer");
            }
            let b = mesh.bounds().ok_or("empty collision region")?;
            let mut bounds = [[0f32; 3]; 2];
            for k in 0..3 {
                let lo = b[0][k] as f32;
                let hi = b[1][k] as f32;
                bounds[0][k] = if f64::from(lo) > b[0][k] {
                    lo.next_down()
                } else {
                    lo
                };
                bounds[1][k] = if f64::from(hi) < b[1][k] {
                    hi.next_up()
                } else {
                    hi
                };
            }
            if !bounds.iter().flatten().all(|v| v.is_finite()) {
                return Err("collision bounds overflow");
            }
            index.insert(id, bounds);
            resident.insert(id, mesh);
        }
        Ok(Self { index, resident })
    }
}

/// Diagnostic capsule controller. The caller owns spawn validation and terrain policy.
#[derive(Clone, Copy, Debug)]
pub struct Walker {
    pub center: [f64; 3],
    pub vertical_speed: f64,
    pub grounded: bool,
}
impl Walker {
    pub const HALF: f64 = 0.55;
    pub const RADIUS: f64 = 0.30;
    pub const SKIN: f64 = 0.002;
    pub fn step(
        &mut self,
        world: &CollisionWorld,
        horizontal: [f64; 2],
        dt: f64,
    ) -> Result<(), &'static str> {
        self.step_capsule(world, horizontal, dt, Self::HALF, Self::RADIUS)
    }

    /// Half-length of the capsule axis excludes the two hemispheres.
    pub fn step_capsule(
        &mut self,
        world: &CollisionWorld,
        horizontal: [f64; 2],
        dt: f64,
        half: f64,
        radius: f64,
    ) -> Result<(), &'static str> {
        use super::collision::{Sweep, constrain_motion};
        if !half.is_finite()
            || half < 0.
            || !radius.is_finite()
            || radius <= 0.
            || !dt.is_finite()
            || dt <= 0.
            || dt > 0.05
            || !horizontal.iter().all(|v| v.is_finite() && v.abs() <= 10.)
        {
            return Err("invalid walker step");
        }
        let mut next = *self;
        next.vertical_speed = (next.vertical_speed - 9.81 * dt).max(-30.);
        let mut delta = [
            horizontal[0] * dt,
            next.vertical_speed * dt,
            horizontal[1] * dt,
        ];
        next.grounded = false;
        for _ in 0..4 {
            let length = delta[0].hypot(delta[1]).hypot(delta[2]);
            if length < 1e-8 {
                break;
            }
            let fraction = match world.sweep(next.center, half, radius, delta, 100_000)? {
                WorldSweep::Unknown(_) => return Err("walker collision unavailable"),
                WorldSweep::Known(Sweep::Clear) => {
                    for k in 0..3 {
                        next.center[k] += delta[k];
                    }
                    break;
                }
                WorldSweep::Known(
                    Sweep::Blocked { fraction, .. } | Sweep::Unresolved { fraction },
                ) => fraction,
            };
            let safe = (fraction - Self::SKIN / length).max(0.);
            for k in 0..3 {
                next.center[k] += delta[k] * safe;
            }
            let contacts =
                match world.capsule(next.center, half, radius + Self::SKIN * 2., 100_000)? {
                    CapsuleQuery::Unknown(_) => return Err("walker contacts unavailable"),
                    CapsuleQuery::Known(c) => c,
                };
            let normals: Vec<_> = contacts.iter().map(|(_, c)| c.normal).collect();
            if normals.is_empty() {
                break;
            }
            if next.vertical_speed < 0. && normals.iter().any(|n| n[1] >= 0.707) {
                next.grounded = true;
                next.vertical_speed = 0.;
            }
            if next.vertical_speed > 0. && normals.iter().any(|n| n[1] < -0.5) {
                next.vertical_speed = 0.;
            }
            delta = constrain_motion(delta.map(|v| v * (1. - safe)), &normals, 8)?;
        }
        *self = next;
        Ok(())
    }
}
#[cfg(test)]
#[test]
fn walker_floor_and_wall() {
    use super::mesh::RenderBuffers;
    let mut meshes = super::edit::RebuiltMeshes::new();
    meshes.insert(
        1,
        RenderBuffers {
            positions: vec![
                [-10., 0., -10.],
                [-10., 0., 10.],
                [10., 0., 10.],
                [10., 0., -10.],
                [2., 0., -10.],
                [2., 4., -10.],
                [2., 4., 10.],
                [2., 0., 10.],
            ],
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
            ..Default::default()
        },
    );
    let world = CollisionWorld::diagnostic_region(
        Cell(0, 0),
        std::sync::Arc::new(CollisionMesh::from_meshes(&meshes, |_| true, 4).unwrap()),
    )
    .unwrap();
    let mut w = Walker {
        center: [0., 2., 0.],
        vertical_speed: 0.,
        grounded: false,
    };
    for _ in 0..180 {
        w.step(&world, [2., 1.], 1. / 60.).unwrap();
    }
    assert!(w.center[0] <= 1.701);
    assert!(w.center[1] >= 0.849);
    assert!(w.center[2] > 1.);
    assert!(w.grounded);
    let mut fighter = Walker {
        center: [0., 0.5, 0.],
        vertical_speed: 0.,
        grounded: false,
    };
    for _ in 0..120 {
        fighter
            .step_capsule(&world, [1.32, 0.], 1. / 60., 0.14, 0.09)
            .unwrap();
    }
    assert!(fighter.grounded);
    assert!((fighter.center[1] - 0.23).abs() < 0.005);
    assert!((fighter.center[0] - 1.91).abs() < 0.005);
    assert!(
        fighter
            .step_capsule(&world, [0.; 2], 0.01, -1., 0.09)
            .is_err()
    );
}

impl CollisionWorld {
    pub fn is_resident(&self, id: Cell) -> bool {
        self.resident.contains_key(&id)
    }
}

#[cfg(test)]
#[test]
fn rejects_collision_outside_index() {
    use super::collision::Triangle;
    let id = Cell(0, 0);
    let mut index = Index::new();
    index.insert(id, [[0.; 3], [1.; 3]]);
    let mut world = CollisionWorld::new(index);
    let mesh = CollisionMesh::from_open_triangles(
        vec![Triangle {
            vertices: [[0., 0., 0.], [2., 0., 0.], [0., 0., 1.]],
            material: 1,
        }],
        1,
    )
    .unwrap();
    assert!(world.insert(id, mesh).is_err());
    assert!(!world.is_resident(id));
}

#[cfg(test)]
#[test]
fn walker_crosses_resident_chunk_boundary() {
    use super::collision::Triangle;
    let mut index = Index::new();
    let mut meshes = Vec::new();
    for (id, a, b) in [(Cell(0, 0), -4., 0.), (Cell(1, 0), 0., 4.)] {
        index.insert(id, [[a as f32, 0., -4.], [b as f32, 0., 4.]]);
        let mesh = CollisionMesh::from_open_triangles(
            vec![
                Triangle {
                    vertices: [[a, 0., -4.], [a, 0., 4.], [b, 0., 4.]],
                    material: 1,
                },
                Triangle {
                    vertices: [[a, 0., -4.], [b, 0., 4.], [b, 0., -4.]],
                    material: 1,
                },
            ],
            2,
        )
        .unwrap();
        meshes.push((id, mesh));
    }
    let mut world = CollisionWorld::new(index);
    let (id, mesh) = meshes.remove(0);
    world.insert(id, mesh).unwrap();
    let mut walker = Walker {
        center: [-0.31, 0.852, 0.],
        vertical_speed: 0.,
        grounded: true,
    };
    let previous = walker;
    assert!(walker.step(&world, [3., 0.], 0.05).is_err());
    assert_eq!(walker.center, previous.center);
    let (id, mesh) = meshes.remove(0);
    world.insert(id, mesh).unwrap();
    for _ in 0..30 {
        walker.step(&world, [3., 0.], 1. / 60.).unwrap();
    }
    assert!(walker.center[0] > 0.5);
    assert!(walker.center[1] >= 0.849);
    assert!(walker.grounded);
}
