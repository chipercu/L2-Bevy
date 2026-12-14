//! Structural editing of a derived brush document; original source is never rewritten.
use super::{
    brush::Brush,
    csg::Operation,
    edit::{Editor, RebuildSnapshot},
    placement::Placement,
    transform::Affine,
};
use std::sync::Arc;
#[derive(Clone)]
struct Entry {
    brush: Arc<Brush>,
    world: Affine,
    operation: Operation,
}
type State = Vec<Entry>;
pub struct Document {
    state: State,
    past: Vec<State>,
    future: Vec<State>,
    origin: [f64; 3],
    epsilon: f64,
    next_id: i32,
}
fn copy_brush(b: &Brush, id: i32, order: usize) -> Brush {
    let mut polygons = b.polygons.clone();
    for p in &mut polygons {
        p.surface.brush_ref = id;
    }
    Brush {
        source_ref: id,
        order_index: order,
        raw_operation: b.raw_operation,
        polygons,
    }
}
impl Document {
    pub fn new(
        brushes: Vec<Brush>,
        placements: Vec<Placement>,
        operations: Vec<(i32, Operation)>,
        origin: [f64; 3],
        epsilon: f64,
    ) -> Result<Self, &'static str> {
        let mut ps = std::collections::BTreeMap::new();
        let mut ops = std::collections::BTreeMap::new();
        for p in placements {
            if ps.insert(p.source_ref, p.world).is_some() {
                return Err("duplicate placement");
            }
        }
        for (id, op) in operations {
            if ops.insert(id, op).is_some() {
                return Err("duplicate operation");
            }
        }
        let mut state = Vec::new();
        let mut next_id = 1;
        for b in brushes {
            let id = b.source_ref;
            next_id = next_id.max(id.checked_add(1).ok_or("id exhausted")?);
            state.push(Entry {
                brush: Arc::new(b),
                world: ps.remove(&id).ok_or("missing placement")?,
                operation: ops.remove(&id).ok_or("missing operation")?,
            });
        }
        if !ps.is_empty() || !ops.is_empty() {
            return Err("unused placement or operation");
        }
        let d = Self {
            state,
            past: vec![],
            future: vec![],
            origin,
            epsilon,
            next_id,
        };
        d.editor()?;
        Ok(d)
    }
    fn build(&self, state: &State) -> Result<Editor, &'static str> {
        if state.len() > 10000 {
            return Err("brush limit");
        }
        let mut vertices = 0usize;
        for e in state {
            for p in &e.brush.polygons {
                vertices = vertices
                    .checked_add(p.vertices.len())
                    .ok_or("vertex overflow")?;
                if vertices > 1000000 {
                    return Err("document vertex limit");
                }
            }
        }
        Editor::new(
            state
                .iter()
                .enumerate()
                .map(|(i, e)| copy_brush(&e.brush, e.brush.source_ref, i))
                .collect(),
            state
                .iter()
                .map(|e| Placement {
                    source_ref: e.brush.source_ref,
                    world: e.world,
                })
                .collect(),
            self.origin,
            self.epsilon,
        )
    }
    pub fn editor(&self) -> Result<Editor, &'static str> {
        self.build(&self.state)
    }
    pub fn ids(&self) -> Vec<i32> {
        self.state.iter().map(|e| e.brush.source_ref).collect()
    }
    fn index(&self, id: i32) -> Result<usize, &'static str> {
        self.state
            .iter()
            .position(|e| e.brush.source_ref == id)
            .ok_or("unknown brush")
    }
    fn commit(&mut self, state: State) -> Result<(), &'static str> {
        self.build(&state)?;
        if self.past.len() == 32 {
            self.past.remove(0);
        }
        self.past.push(std::mem::replace(&mut self.state, state));
        self.future.clear();
        Ok(())
    }
    pub fn insert(
        &mut self,
        brush: &Brush,
        world: Affine,
        operation: Operation,
    ) -> Result<i32, &'static str> {
        let id = self.next_id;
        let next = id.checked_add(1).ok_or("id exhausted")?;
        let mut state = self.state.clone();
        let mut b = copy_brush(brush, id, state.len());
        b.raw_operation = None;
        state.push(Entry {
            brush: Arc::new(b),
            world,
            operation,
        });
        self.commit(state)?;
        self.next_id = next;
        Ok(id)
    }
    pub fn duplicate(&mut self, id: i32) -> Result<i32, &'static str> {
        let e = self.state[self.index(id)?].clone();
        self.insert(&e.brush, e.world, e.operation)
    }
    pub fn delete(&mut self, id: i32) -> Result<(), &'static str> {
        let mut state = self.state.clone();
        state.remove(self.index(id)?);
        self.commit(state)
    }
    pub fn move_order(&mut self, id: i32, index: usize) -> Result<(), &'static str> {
        if index >= self.state.len() {
            return Err("invalid order");
        }
        let old = self.index(id)?;
        if old == index {
            return Ok(());
        }
        let mut state = self.state.clone();
        let e = state.remove(old);
        state.insert(index, e);
        self.commit(state)
    }
    pub fn set_operation(&mut self, id: i32, operation: Operation) -> Result<(), &'static str> {
        let i = self.index(id)?;
        if self.state[i].operation == operation {
            return Ok(());
        }
        let mut state = self.state.clone();
        state[i].operation = operation;
        self.commit(state)
    }
    pub fn set_transform(&mut self, id: i32, world: Affine) -> Result<(), &'static str> {
        let i = self.index(id)?;
        let mut state = self.state.clone();
        state[i].world = world;
        self.commit(state)
    }
    pub fn replace_geometry(&mut self, id: i32, brush: &Brush) -> Result<(), &'static str> {
        let i = self.index(id)?;
        let mut state = self.state.clone();
        let mut b = copy_brush(brush, id, i);
        b.raw_operation = state[i].brush.raw_operation;
        state[i].brush = Arc::new(b);
        self.commit(state)
    }
    pub fn undo(&mut self) -> bool {
        if let Some(s) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.state, s));
            true
        } else {
            false
        }
    }
    pub fn redo(&mut self) -> bool {
        if let Some(s) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.state, s));
            true
        } else {
            false
        }
    }
    pub fn snapshot(&self, budget: usize) -> Result<RebuildSnapshot, &'static str> {
        self.editor()?.snapshot(
            self.state
                .iter()
                .map(|e| (e.brush.source_ref, e.operation))
                .collect(),
            budget,
        )
    }
}
#[cfg(test)]
#[test]
fn structural_history() {
    use super::polygon::{Polygon, Surface};
    let b = Brush {
        source_ref: 1,
        order_index: 0,
        raw_operation: Some(1),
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
    let w = Affine::scale([1.; 3]).unwrap();
    let mut d = Document::new(
        vec![copy_brush(&b, 1, 0)],
        vec![Placement {
            source_ref: 1,
            world: w,
        }],
        vec![(1, Operation::Union)],
        [0.; 3],
        1e-8,
    )
    .unwrap();
    let id = d.duplicate(1).unwrap();
    assert_eq!(id, 2);
    d.move_order(id, 0).unwrap();
    assert_eq!(d.ids(), vec![2, 1]);
    d.delete(1).unwrap();
    assert!(d.undo());
    assert_eq!(d.ids(), vec![2, 1]);
    assert!(d.redo());
    assert_eq!(d.ids(), vec![2]);
    assert!(d.undo());
    let mut bad = copy_brush(&b, 1, 0);
    bad.polygons.clear();
    assert!(d.replace_geometry(1, &bad).is_err());
    assert!(d.redo());
    assert!(d.undo());
    assert_eq!(d.duplicate(1).unwrap(), 3);
    assert!(!d.redo());
    assert_eq!(b.polygons[0].surface.brush_ref, 1);
}
