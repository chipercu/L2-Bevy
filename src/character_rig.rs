//! Original, replaceable test armour. One palette mesh, GPU skinning and
//! parent-relative joints. The controller only provides displacement and facing.
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::DynamicSkinnedMeshBounds,
    ecs::system::SystemParam,
    mesh::{
        PrimitiveTopology, VertexAttributeValues,
        skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    },
    prelude::*,
};
use l2_bevy::bsp_render::precision::MeshFx;

#[derive(Component, Clone, Copy)]
pub(super) enum Joint {
    Root,
    Chest,
    Head,
    Cloak,
    Arm(f32),
    Elbow,
    Thigh(f32),
    Knee(f32),
    Ankle(f32),
}
use Joint::*;
const BONES: [(Joint, usize, Vec3); 14] = [
    (Root, 0, Vec3::new(0., 0.87, 0.)),
    (Chest, 0, Vec3::new(0., 1.04, 0.)),
    (Head, 1, Vec3::new(0., 1.43, 0.)),
    (Cloak, 1, Vec3::new(0., 1.37, 0.14)),
    (Arm(-1.), 1, Vec3::new(-0.26, 1.36, 0.)),
    (Elbow, 4, Vec3::new(-0.29, 1.08, 0.)),
    (Thigh(-1.), 0, Vec3::new(-0.11, 0.86, 0.)),
    (Knee(-1.), 6, Vec3::new(-0.11, 0.47, 0.)),
    (Ankle(-1.), 7, Vec3::new(-0.11, 0.095, 0.)),
    (Arm(1.), 1, Vec3::new(0.26, 1.36, 0.)),
    (Elbow, 9, Vec3::new(0.29, 1.08, 0.)),
    (Thigh(1.), 0, Vec3::new(0.11, 0.86, 0.)),
    (Knee(1.), 11, Vec3::new(0.11, 0.47, 0.)),
    (Ankle(1.), 12, Vec3::new(0.11, 0.095, 0.)),
];
#[derive(Component)]
pub(crate) struct Bone(usize);

impl Bone {
    pub(super) fn pose(
        &self,
        p: Vec3,
        facing: Quat,
        phase: f32,
        blend: f32,
        time: f32,
        grounded: bool,
        gesture: (f32, f32),
    ) -> Transform {
        let (joint, parent, bind) = BONES[self.0];
        let swing = phase.sin() * blend;
        let lift = |side: f32| (-side * phase.cos()).max(0.) * blend;
        let breath = (time * 2.7).sin();
        let air = if grounded { 0. } else { 1. };
        let x = Quat::from_rotation_x;
        let y = Quat::from_rotation_y;
        let z = Quat::from_rotation_z;
        let (hit, spell) = gesture;
        let pulse = |t: f32| (std::f32::consts::PI * t).sin().powi(2);
        let windup = pulse((hit / 0.45).min(1.));
        let strike = pulse(((hit - 0.23) / 0.77).max(0.));
        let cast = pulse(spell);
        let rot = match joint {
            Root => {
                let bob = 0.004 * breath + 0.029 * phase.cos().abs() * blend;
                let scale = super::STANDING_HEIGHT / 1.70;
                return Transform::from_translation(p + (bind + Vec3::Y * bob) * scale)
                    .with_scale(Vec3::splat(scale))
                    .with_rotation(facing * y(swing * 0.10));
            }
            Chest => {
                y(-swing * 0.27 + 0.42 * (strike - windup))
                    * x(-blend * 0.17 + breath * 0.016 - 0.15 * strike)
            }
            Head => y(swing * 0.17) * x(blend * 0.14 - breath * 0.02),
            Cloak => x(-0.12 - blend * 0.43 + breath * 0.028) * z(swing * 0.06),
            Arm(k) => {
                let punch = if k > 0. {
                    1.65 * strike - 0.45 * windup
                } else {
                    0.48 * pulse(hit)
                };
                z(k * (0.09 + 0.48 * air + 0.58 * cast))
                    * x(-k * swing * 0.85 - 0.16 - blend * 0.30 + punch + 2.1 * cast)
            }
            Elbow => x(0.32 + blend * 0.82 + windup - 0.3 * strike + 0.5 * cast),
            Thigh(k) => {
                x(k * swing * 0.81 + lift(k) * 0.46 + 0.09 * blend + air * (0.35 + k * 0.25))
            }
            Knee(k) => x(-1.12 * lift(k) - blend * 0.13 - air * 0.68),
            Ankle(k) => x(-k * swing * 0.53 + 0.22 * lift(k)),
        };
        Transform::from_translation(bind - BONES[parent].2).with_rotation(rot)
    }
}

#[derive(Default)]
struct Skin {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
}
type Ring = (f32, f32, f32, f32); // height, half width, half depth, forward offset
const STEEL: u32 = 0x8297aa;
const SILVER: u32 = 0xc2d4df;
const DARK: u32 = 0x25314a;
const BRASS: u32 = 0xe9af57;
const TEAL: u32 = 0x147d81;
const LEATHER: u32 = 0x59302a;
impl Skin {
    fn triangle(&mut self, id: usize, color: u32, points: [Vec3; 3]) {
        let [a, b, c] = points;
        let Some(n) = (b - a).cross(c - a).try_normalize() else {
            return;
        };
        let [_, r, g, b] = color.to_be_bytes();
        let tint = Color::srgb_u8(r, g, b).to_linear().to_f32_array();
        for p in points {
            let (_, parent, bind) = BONES[id];
            // Blend the joint seams of the sleeves, leggings and breastplate.
            let weight = if matches!(BONES[id].0, Elbow | Knee(_) | Chest) {
                0.48 * (1. - (p.y - bind.y).abs() / 0.10).max(0.)
            } else {
                0.
            };
            self.positions.push(p.to_array());
            self.normals.push(n.to_array());
            self.colors.push(tint);
            self.joints.push([id as u16, parent as u16, 0, 0]);
            self.weights.push([1. - weight, weight, 0., 0.]);
        }
    }
    fn piece(&mut self, id: usize, color: u32, rings: &[Ring]) {
        let vertex = |(y, w, d, z): Ring, i: usize| {
            let a = (i as f32 + 0.5) * std::f32::consts::TAU / 10.;
            Vec3::new(BONES[id].2.x + w * a.cos(), y, z + d * a.sin())
        };
        for i in 0..10 {
            let j = (i + 1) % 10;
            for pair in rings.windows(2) {
                let [a, b, c, d] = [
                    vertex(pair[0], i),
                    vertex(pair[1], i),
                    vertex(pair[1], j),
                    vertex(pair[0], j),
                ];
                self.triangle(id, color, [a, b, c]);
                self.triangle(id, color, [a, c, d]);
            }
            let lo = rings[0];
            let hi = rings[rings.len() - 1];
            self.triangle(id, color, [vertex(lo, 0), vertex(lo, i), vertex(lo, j)]);
            self.triangle(id, color, [vertex(hi, 0), vertex(hi, j), vertex(hi, i)]);
        }
    }
    fn band(&mut self, id: usize, color: u32, y: f32, h: f32, w: f32, d: f32, z: f32) {
        self.piece(id, color, &[(y, w, d, z), (y + h, w, d, z)]);
    }
    fn armour() -> Self {
        let mut s = Self::default();
        s.piece(
            0,
            TEAL,
            &[
                (0.73, 0.26, 0.18, 0.),
                (0.94, 0.20, 0.14, 0.),
                (1.09, 0.17, 0.12, 0.),
            ],
        );
        s.band(0, BRASS, 0.73, 0.025, 0.265, 0.185, 0.);
        s.band(0, LEATHER, 0.98, 0.085, 0.207, 0.155, 0.);
        s.band(0, BRASS, 0.99, 0.068, 0.058, 0.03, -0.151);
        s.piece(
            1,
            STEEL,
            &[
                (1.04, 0.175, 0.135, 0.),
                (1.29, 0.26, 0.177, -0.012),
                (1.40, 0.205, 0.135, 0.),
            ],
        );
        for i in 0..3 {
            s.band(
                1,
                DARK,
                1.08 + i as f32 * 0.052,
                0.018,
                0.20 + i as f32 * 0.018,
                0.151 + i as f32 * 0.008,
                0.,
            )
        }
        s.band(1, BRASS, 1.334, 0.031, 0.247, 0.177, 0.);
        s.band(1, TEAL, 1.38, 0.09, 0.17, 0.155, 0.);
        s.piece(
            2,
            DARK,
            &[(1.424, 0.104, 0.116, -0.018), (1.57, 0.133, 0.152, -0.016)],
        );
        s.piece(
            2,
            SILVER,
            &[
                (1.566, 0.15, 0.164, 0.),
                (1.644, 0.133, 0.14, 0.),
                (1.70, 0.055, 0.067, 0.),
            ],
        );
        s.band(2, BRASS, 1.56, 0.021, 0.155, 0.17, 0.);
        s.piece(
            2,
            STEEL,
            &[(1.443, 0.092, 0.13, -0.042), (1.528, 0.14, 0.163, -0.025)],
        );
        s.piece(
            2,
            TEAL,
            &[
                (1.64, 0.037, 0.052, 0.12),
                (1.71, 0.047, 0.125, 0.08),
                (1.758, 0.019, 0.10, 0.13),
            ],
        );
        s.piece(
            3,
            TEAL,
            &[
                (0.466, 0.30, 0.034, 0.24),
                (0.97, 0.25, 0.044, 0.195),
                (1.37, 0.218, 0.032, 0.151),
            ],
        );
        s.band(3, BRASS, 0.48, 0.031, 0.305, 0.041, 0.24);
        for k in [-1., 1.] {
            let a = Vec3::new(0., 1.26, 0.202);
            let b = Vec3::new(k * 0.119, 1.07, 0.236);
            let c = Vec3::new(0., 0.81, 0.26);
            let mid = Vec3::new(0., 1.054, 0.25);
            s.triangle(3, BRASS, [a, b, mid]);
            s.triangle(3, SILVER, [mid, b, c]);
        }
        for i in [4, 9] {
            s.band(i, DARK, 1.055, 0.31, 0.084, 0.085, 0.);
            s.piece(
                i,
                STEEL,
                &[
                    (1.242, 0.129, 0.135, 0.),
                    (1.381, 0.135, 0.137, 0.),
                    (1.453, 0.066, 0.08, 0.),
                ],
            );
            s.band(i, BRASS, 1.249, 0.032, 0.14, 0.143, 0.);
            s.piece(
                i + 1,
                DARK,
                &[
                    (0.675, 0.051, 0.052, 0.),
                    (0.737, 0.067, 0.076, 0.),
                    (1.116, 0.075, 0.084, 0.),
                ],
            );
            s.piece(
                i + 1,
                SILVER,
                &[(0.793, 0.071, 0.072, 0.), (1.008, 0.096, 0.094, 0.)],
            );
            s.band(i + 1, BRASS, 0.798, 0.032, 0.081, 0.08, 0.);
            s.piece(
                i + 2,
                DARK,
                &[(0.435, 0.081, 0.085, 0.), (0.84, 0.113, 0.123, 0.)],
            );
            s.piece(
                i + 3,
                LEATHER,
                &[
                    (0.075, 0.073, 0.08, 0.),
                    (0.34, 0.102, 0.102, 0.),
                    (0.52, 0.087, 0.09, 0.),
                ],
            );
            s.piece(
                i + 3,
                STEEL,
                &[
                    (0.16, 0.078, 0.066, -0.031),
                    (0.44, 0.105, 0.097, -0.037),
                    (0.527, 0.08, 0.065, -0.052),
                ],
            );
            s.band(i + 3, BRASS, 0.375, 0.026, 0.11, 0.121, -0.014);
            s.piece(
                i + 4,
                DARK,
                &[
                    (0., 0.092, 0.156, -0.064),
                    (0.088, 0.095, 0.158, -0.066),
                    (0.154, 0.074, 0.09, -0.01),
                ],
            );
        }
        s
    }
    fn mesh(self) -> Mesh {
        let n = self.positions.len();
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0f32; 2]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            VertexAttributeValues::Uint16x4(self.joints),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, self.weights)
        .with_generated_skinned_mesh_bounds()
        .expect("test armour joints")
    }
}

#[derive(SystemParam)]
pub(crate) struct RigAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    pub(super) materials: ResMut<'w, Assets<MeshFx>>,
    inverse: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
}
impl RigAssets<'_> {
    pub(super) fn spawn(&mut self, commands: &mut Commands, p: Vec3, facing: Quat) -> Entity {
        let mut joints = Vec::new();
        for (i, (_, parent, _)) in BONES.iter().enumerate() {
            let joint = Bone(i);
            let pose = joint.pose(p, facing, 0., 0., 0., true, (0., 0.));
            let id = commands.spawn((joint, pose, Visibility::default())).id();
            if i > 0 {
                commands.entity(joints[*parent]).add_child(id);
            }
            joints.push(id);
        }
        let root = joints[0];
        let inverse_bindposes = self.inverse.add(SkinnedMeshInverseBindposes::from(
            BONES
                .iter()
                .map(|(_, _, p)| Mat4::from_translation(-*p))
                .collect::<Vec<_>>(),
        ));
        let mesh = commands
            .spawn((
                Mesh3d(self.meshes.add(Skin::armour().mesh())),
                MeshMaterial3d(self.materials.add(crate::static_preview::plain_world(
                    StandardMaterial::default(),
                ))),
                SkinnedMesh {
                    inverse_bindposes,
                    joints,
                },
                DynamicSkinnedMeshBounds,
            ))
            .id();
        commands.entity(root).add_child(mesh);
        root
    }
}

#[test]
fn complete_skin_and_valid_parent_order() {
    let skin = Skin::armour();
    for (id, (_, parent, _)) in BONES.iter().enumerate().skip(1) {
        assert!(*parent < id)
    }
    assert_eq!(skin.positions.len(), skin.weights.len());
    assert!(skin.weights.iter().any(|w| w[1] > 0.));
    for (j, w) in skin.joints.iter().zip(&skin.weights) {
        assert!(j.iter().all(|i| (*i as usize) < BONES.len()));
        assert!((w.iter().sum::<f32>() - 1.).abs() < 1e-6)
    }
    assert!(skin.mesh().count_vertices() > 1000);
}
