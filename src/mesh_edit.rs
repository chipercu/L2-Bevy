//! Editor-only picking data lives exactly as long as its resident shared model.
use super::Stream;
use crate::{TerrainState, bsp_viewport::CanonicalLayer, editor};
use bevy::{
    ecs::system::SystemParam,
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
};

struct Section {
    vertices: Vec<[f32; 3]>,
    indices: Vec<u16>,
}
#[derive(Default)]
pub(crate) struct Shape {
    min: Vec3,
    max: Vec3,
    sections: Vec<Section>,
}

impl Shape {
    pub(crate) fn new<'a>(meshes: impl Iterator<Item = &'a Mesh>) -> Self {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = -min;
        let mut sections = Vec::new();
        for mesh in meshes {
            let (Some(VertexAttributeValues::Float32x3(vertices)), Some(Indices::U16(indices))) =
                (mesh.attribute(Mesh::ATTRIBUTE_POSITION), mesh.indices())
            else {
                continue;
            };
            for &p in vertices {
                min = min.min(p.into());
                max = max.max(p.into());
            }
            sections.push(Section {
                vertices: vertices.clone(),
                indices: indices.clone(),
            });
        }
        Self { min, max, sections }
    }

    fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.sections.iter().flat_map(|s| {
            s.indices
                .chunks_exact(3)
                .map(move |t| [0, 1, 2].map(|i| Vec3::from(s.vertices[t[i] as usize])))
        })
    }

    fn hit(&self, pose: &Transform, eye: Vec3, dir: Vec3, limit: f32) -> Option<f32> {
        // Keep ray parameter in world metres, including reflected/nonuniform scales.
        let inv = pose.rotation.inverse();
        let o = (inv * (eye - pose.translation)) / pose.scale;
        let d = (inv * dir) / pose.scale;
        let (mut near, mut far) = (0f32, limit);
        for i in 0..3 {
            if d[i] == 0. {
                if o[i] < self.min[i] || o[i] > self.max[i] {
                    return None;
                }
                continue;
            }
            let a = (self.min[i] - o[i]) / d[i];
            let b = (self.max[i] - o[i]) / d[i];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return None;
            }
        }
        let mut best = limit;
        for [a, b, c] in self.triangles() {
            let (e, f) = (b - a, c - a);
            let p = d.cross(f);
            let det = e.dot(p);
            if det.abs() <= f32::EPSILON * e.length() * p.length() {
                continue;
            }
            let v = o - a;
            let u = v.dot(p) / det;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = v.cross(e);
            let w = d.dot(q) / det;
            if w < 0. || u + w > 1. {
                continue;
            }
            let t = f.dot(q) / det;
            if t > 0. && t < best {
                best = t
            }
        }
        (best < limit).then_some(best)
    }

    fn outline(&self, pose: &Transform, g: &mut Gizmos) {
        if self.sections.is_empty() {
            return;
        }
        let color = Color::srgb(1., 0.76, 0.09);
        let corner = |bits: usize| {
            pose.transform_point(Vec3::from_array([0, 1, 2].map(|i| {
                if bits & (1usize << i) == 0 {
                    self.min[i]
                } else {
                    self.max[i]
                }
            })))
        };
        for i in 0..8 {
            for mask in [1, 2, 4] {
                if i & mask == 0 {
                    g.line(corner(i), corner(i | mask), color);
                }
            }
        }
        let count = self
            .sections
            .iter()
            .map(|s| s.indices.len() / 3)
            .sum::<usize>();
        if count <= 3000 {
            for t in self.triangles() {
                let [a, b, c] = t.map(|v| pose.transform_point(v));
                g.linestrip([a, b, c, a], Color::srgba(1., 0.77, 0.16, 0.46));
            }
        }
    }
}

#[derive(Component)]
pub(super) struct Placed(pub u64, pub super::Key, pub Vec3);

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(
    inline_js = "export function mesh_command(){return globalThis.l2MeshEdits?.shift() || '';}"
)]
extern "C" {
    fn mesh_command() -> String;
}
#[cfg(not(target_arch = "wasm32"))]
fn mesh_command() -> String {
    String::new()
}

#[derive(SystemParam)]
pub(crate) struct Editor<'w, 's> {
    items: Query<'w, 's, (Entity, &'static Placed, &'static Transform)>,
    lens: Query<'w, 's, &'static Camera, With<Camera3d>>,
    layer: Res<'w, CanonicalLayer>,
    gizmos: Gizmos<'w, 's>,
}

fn transform(v: &[f32], old: &Transform) -> Option<Transform> {
    if v.len() != 10 || !v.iter().all(|x| x.is_finite()) {
        return None;
    }
    let rotation = Quat::from_xyzw(v[3], v[4], v[5], v[6]);
    let scale = Vec3::new(v[7], v[8], v[9]);
    if !rotation.is_normalized()
        || scale.abs().min_element() == 0.
        || scale.signum() != old.scale.signum()
    {
        return None;
    }
    Some(Transform {
        translation: Vec3::new(v[0], v[1], v[2]),
        rotation,
        scale,
    })
}

impl Editor<'_, '_> {
    pub(super) fn run(
        &mut self,
        stream: &mut Stream,
        commands: &mut Commands,
        camera: &Transform,
        terrain: &TerrainState,
        hidden: bool,
    ) {
        let cmd = mesh_command();
        let mut fields = cmd.split(':');
        let op = fields.next().unwrap_or_default();
        let epoch = fields.next().and_then(|s| s.parse::<u32>().ok());
        let id = fields.next().and_then(|s| u64::from_str_radix(s, 16).ok());
        if epoch == Some(stream.epoch) {
            let values = fields
                .next()
                .unwrap_or_default()
                .split(',')
                .map(str::parse::<f32>)
                .collect::<Result<Vec<_>, _>>()
                .unwrap_or_default();
            match op {
                "select" => stream.selected = id,
                "pick" => {
                    let hit = if hidden {
                        None
                    } else {
                        self.pick(stream, camera, terrain, &values)
                    };
                    editor::publish(
                        "mesh-picked",
                        &format!("{}:{:016x}", stream.epoch, hit.unwrap_or(0)),
                    );
                }
                "pose" => {
                    if let Some(id) = id {
                        if let Some(row) = stream
                            .chunks
                            .values_mut()
                            .flat_map(|c| &mut c.rows)
                            .find(|r| r.id == id)
                            && let Some(pose) = transform(&values, &row.pose)
                        {
                            row.pose = pose;
                            if let Some((entity, _, _)) =
                                self.items.iter().find(|(_, m, _)| m.0 == id)
                            {
                                commands.entity(entity).insert(pose);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if !hidden
            && let Some(id) = stream.selected
            && let Some((_, m, t)) = self.items.iter().find(|(_, m, _)| m.0 == id)
            && let Some(parts) = stream.ready.get(&m.1)
        {
            let mut pose = *t;
            pose.translation += m.2;
            parts.shape.outline(&pose, &mut self.gizmos);
        }
    }

    fn pick(
        &self,
        stream: &Stream,
        camera: &Transform,
        terrain: &TerrainState,
        xy: &[f32],
    ) -> Option<u64> {
        let &[x, y] = xy else { return None };
        let ndc = Vec2::new(x, y);
        if !ndc.is_finite() || ndc.abs().max_element() > 1. {
            return None;
        }
        let view = self
            .lens
            .single()
            .ok()?
            .clip_from_view()
            .inverse()
            .project_point3(ndc.extend(1.));
        let dir = (camera.rotation * view).try_normalize()?;
        let eye = camera.translation;
        let mut best = f32::INFINITY;
        let mut hit = None;
        for (_, m, t) in &self.items {
            let Some(parts) = stream.ready.get(&m.1) else {
                continue;
            };
            let mut pose = *t;
            pose.translation += m.2;
            if let Some(d) = parts.shape.hit(&pose, eye, dir, best) {
                best = d;
                hit = Some(m.0);
            }
        }
        let id = hit?;
        if let Some((_, mesh)) = self.layer.play_space()
            && crate::character::trace(mesh, terrain, eye, dir, best)
                .ok()?
                .is_some_and(|d| d + 0.002 < best)
        {
            return None;
        }
        Some(id)
    }
}

#[test]
fn hit_uses_faces_not_box_and_preserves_world_distance() {
    let shape = Shape {
        min: Vec3::ZERO,
        max: Vec3::new(1., 1., 0.),
        sections: vec![Section {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            indices: vec![0, 1, 2],
        }],
    };
    let t = Transform::from_xyz(3., 0., 2.).with_scale(Vec3::new(-2., 3., 4.));
    let hit = |x, y, limit| shape.hit(&t, Vec3::new(x, y, 7.), Vec3::NEG_Z, limit);
    assert_eq!(hit(2.5, 0.5, 10.), Some(5.));
    assert_eq!(hit(1.25, 2., 10.), None);
    assert_eq!(hit(2.5, 0.5, 4.), None);
    assert_eq!(hit(4., 0., 10.), None);
}
#[test]
fn edit_keeps_winding_and_rejects_invalid_pose() {
    let mut data = [1., 2., 3., 0., 0., 0., 1., 1., 2., 3.];
    for v in [0., -1., f32::NAN] {
        data[7] = v;
        assert!(transform(&data, &Transform::IDENTITY).is_none());
    }
}
