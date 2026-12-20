//! V228 editor and local game chunks share an indexed f64 vertex table.
//! Records may arrive in cell order. V277 substitutes compiled Gludin walls
//! in rendering, picking and collision without renumbering existing edits.
use super::precision;
use crate::bsp::{
    collision::{CollisionMesh, Triangle},
    mixed::contacts::{decode_indexed, encode_indexed},
};
use bevy::prelude::*;
use std::{collections::BTreeMap, fmt::Write, sync::Arc};

pub struct Picker {
    pub mesh: CollisionMesh,
    pub ids: Vec<usize>,
    pub surfaces: String,
}
#[derive(Clone, Copy, Debug)]
pub struct Effect {
    pub tint: LinearRgba,
    pub motion: [Vec4; 2],
    pub profile: super::precision::Profile,
}

// The table precedes cell records so reordering chunks cannot change animation.
fn effects(
    bytes: &[u8],
    start: usize,
    modern: bool,
) -> Result<(usize, BTreeMap<i32, Effect>), &'static str> {
    let mut table = BTreeMap::new();
    if !modern {
        return Ok((start, table));
    }
    let data = bytes
        .get(start..)
        .filter(|d| d.len() >= 4)
        .ok_or("Missing BSP effects")?;
    let n = word(data, 0) as usize;
    let stride = if bytes.starts_with(b"BSPED254") || bytes.starts_with(b"BSPED277") {
        160
    } else {
        48
    };
    if n == 0 && bytes.starts_with(b"BSPED277") {
        return Ok((start + 4, table));
    }
    if !(1..=256).contains(&n) || data.len() < 4 + stride * n {
        return Err("Invalid BSP effects");
    }
    for record in data[4..4 + stride * n].chunks_exact(stride) {
        let id = word(record, 0) as i32;
        let mode = word(record, 4);
        if mode == 5 && stride == 160 && (0x10000000..0x20000000).contains(&id) {
            let profile = super::precision::read_profile(&record[48..])?;
            if table
                .insert(
                    id,
                    Effect {
                        tint: LinearRgba::WHITE,
                        motion: [
                            super::precision::read_clip(&record[8..24])?,
                            Vec4::new(0., 0., 5., 0.),
                        ],
                        profile,
                    },
                )
                .is_some()
            {
                return Err("Duplicate BSP effect");
            }
            continue;
        }
        let f = |i: usize| f32::from_bits(word(record, 8 + 4 * i));
        let rgba: [f32; 4] = std::array::from_fn(f);
        let uv: [f32; 6] = std::array::from_fn(|i| f(i + 4));
        if !(1..=4).contains(&mode)
            || (mode == 1) != (id == -316)
            || !rgba.iter().all(|c| (0.0..=1.0).contains(c))
            || !uv.iter().all(|v| v.is_finite() && v.abs() <= 64.)
            || (matches!(mode, 2 | 3) && uv != [0.; 6])
            || (mode == 4 && uv[2..] != [0.; 4])
        {
            return Err("Invalid BSP material parameters");
        }
        let [r, g, b, a] = rgba;
        let tint = if mode == 1 {
            LinearRgba::new(r, g, b, a)
        } else {
            LinearRgba::from(Srgba::new(r, g, b, a))
        };
        let motion = [
            Vec4::new(uv[0], uv[1], uv[2], uv[3]),
            Vec4::new(uv[4], uv[5], mode as f32, 0.),
        ];
        if table
            .insert(
                id,
                Effect {
                    tint,
                    motion,
                    profile: [Vec4::ZERO; 7],
                },
            )
            .is_some()
        {
            return Err("Duplicate BSP effect");
        }
    }
    Ok((start + 4 + stride * n, table))
}

#[test]
fn effect_table_is_bounded_and_preserves_old_cells() {
    let mut bytes = vec![0u8; 52];
    bytes[..4].copy_from_slice(&1u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&(-316i32).to_le_bytes());
    bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
    bytes[28..32].copy_from_slice(&0.1f32.to_le_bytes());
    assert_eq!(effects(&[], 0, false).unwrap().0, 0);
    let (offset, table) = effects(&bytes, 0, true).unwrap();
    assert_eq!(offset, 52);
    assert_eq!(table[&-316].motion[0].x, 0.1);
    assert!(effects(&bytes[..51], 0, true).is_err());
    let mut twice = bytes.clone();
    twice[0] = 2;
    twice.extend_from_slice(&bytes[4..]);
    assert!(effects(&twice, 0, true).is_err());
    bytes[28..32].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(effects(&bytes, 0, true).is_err());
}

pub struct Scene {
    pub effects: BTreeMap<i32, Effect>,
    pub batches: Vec<(Mesh, LinearRgba, Option<i32>)>,
    pub solids: Arc<CollisionMesh>,
    pub picker: Option<Picker>,
}
#[derive(Default)]
struct Batch {
    vertices: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
    uv: Vec<[f32; 2]>,
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

pub fn decode(base: &[u8], bytes: &[u8]) -> Result<Scene, &'static str> {
    decode_inner(base, bytes, true)
}

pub fn decode_game(base: &[u8], bytes: &[u8]) -> Result<Scene, &'static str> {
    decode_inner(base, bytes, false)
}

fn decode_inner(base: &[u8], bytes: &[u8], picking: bool) -> Result<Scene, &'static str> {
    let walls = bytes.starts_with(b"BSPED277");
    let modern = walls || bytes.starts_with(b"BSPED252") || bytes.starts_with(b"BSPED254");
    if bytes.len() < 12 || (!modern && !bytes.starts_with(b"BSPED228")) {
        return Err("Invalid scene header");
    }
    let (original, indices) = decode_indexed(base, 1_000_000, 250_000)?;
    let n = word(bytes, 8) as usize;
    let sheet_end = indices.len() + 266;
    let count = sheet_end + if walls { 381 } else { 0 };
    let wall_start = original.len() + 289;
    if walls && (indices.len() != 9540 || original.len() != 4818 || n != wall_start + 453) {
        return Err("Invalid Gludin wall table");
    }
    if !walls && (n < original.len() || n > original.len() + 798) {
        return Err("Invalid vertex count");
    }
    let (offset, effects) = effects(bytes, 12 + n * 24, modern)?;
    if bytes.len() != offset + 56 * count {
        return Err("Invalid scene size");
    }
    let vertices: Vec<[f64; 3]> = bytes[12..12 + n * 24]
        .chunks_exact(24)
        .map(|p| {
            std::array::from_fn(|k| f64::from_le_bytes(p[8 * k..8 * k + 8].try_into().unwrap()))
        })
        .collect();
    if vertices
        .iter()
        .flatten()
        .any(|x| !x.is_finite() || x.abs() > 100000.)
    {
        return Err("Invalid scene coordinates");
    }
    let mut seen = vec![false; count];
    let mut batches = BTreeMap::new();
    let mut corrected = if walls { vec![None; count] } else { Vec::new() };
    let mut visible = Vec::new();
    let mut ids = Vec::new();
    let mut surfaces =
        String::from("brush_ref,polygon_index,material_ref,flags_hex,ax,ay,az,bx,by,bz,cx,cy,cz\n");
    for record in bytes[offset..].chunks_exact(56) {
        let id = word(record, 0) as usize;
        if id >= count || seen[id] {
            return Err("Invalid scene triangle");
        }
        seen[id] = true;
        let material = word(record, 4) as i32;
        let flags = word(record, 8);
        let draw = word(record, 12);
        let custom = (0x10000000..0x20000000).contains(&draw);
        let style = if custom { 4 } else { draw };
        let corners = std::array::from_fn(|k| word(record, 16 + 4 * k) as usize);
        if id < indices.len() {
            if indices[id] != corners {
                return Err("Changed solid topology");
            }
        } else if id >= sheet_end {
            if corners.iter().any(|i| *i < wall_start || *i >= n) {
                return Err("Invalid Gludin wall index");
            }
        } else if corners
            .iter()
            .any(|i| *i < original.len() || *i >= if walls { wall_start } else { n })
        {
            return Err("Invalid sheet index");
        }
        let tri = Triangle {
            vertices: corners.map(|i| vertices[i]),
            material,
        };
        // Style 7 retires an original solid, unlike hiding a triangle in
        // the editor (style 0), which must never disable its collision.
        if walls && style == 7 && id < indices.len() {
            continue;
        }
        if walls && (id < indices.len() || id >= sheet_end) {
            corrected[id] = Some(tri);
        }
        if picking && (indices.len()..sheet_end).contains(&id) {
            // U consumes only material, flags and positions. No synthetic brush ownership.
            write!(surfaces, ",,{material},{flags:08x}").unwrap();
            for v in tri.vertices.iter().flatten() {
                write!(surfaces, ",{v}").unwrap();
            }
            surfaces.push('\n');
        }
        if style == 0 {
            continue;
        }
        if style > 6 || (style == 6 && material != -316) {
            return Err("Unknown BSP style");
        }
        if picking {
            visible.push(tri);
            ids.push(id);
        }
        let cell = word(record, 52);
        let key = (
            cell,
            style,
            if custom {
                draw as i32
            } else if matches!(style, 4 | 6) {
                material
            } else {
                0
            },
        );
        let batch = batches.entry(key).or_insert_with(Batch::default);
        let start = batch.vertices.len();
        batch.vertices.extend(tri.vertices);
        batch.triangles.push([start, start + 1, start + 2]);
        for k in 0..3 {
            let uv = [28, 32].map(|j| f32::from_bits(word(record, j + 8 * k)));
            if !uv.iter().all(|v| v.is_finite()) {
                return Err("Invalid UV");
            }
            batch.uv.push(uv);
        }
        if batches.len() > 4096 {
            return Err("Too many batches");
        }
    }
    let solid_bytes = encode_indexed(&vertices[..original.len()], &indices)?;
    // Keep validation of the original closed topology even when the
    // replacement walls are a separate, open set of compiled triangles.
    let canonical = CollisionMesh::from_canonical_bytes(&solid_bytes, 250_000)?;
    let solids = Arc::new(if walls {
        let corrected: Vec<_> = corrected.into_iter().flatten().collect();
        if corrected.len() != 9540 - 1760 + 381 {
            return Err("Invalid Gludin wall replacement count");
        }
        CollisionMesh::from_open_triangles(corrected, count)?
    } else {
        canonical
    });
    let picker = if picking {
        Some(Picker {
            mesh: CollisionMesh::from_open_triangles(visible, count)?,
            ids,
            surfaces,
        })
    } else {
        None
    };
    let mut result = Vec::new();
    for ((_, style, material), batch) in batches {
        let color = match style {
            1 => LinearRgba::rgb(0.55, 0.58, 0.60),
            2 => LinearRgba::rgb(0.12, 0.45, 0.95),
            3 => LinearRgba::new(0.04, 0.43, 0.76, 0.58),
            4 => LinearRgba::WHITE,
            // Legacy BSPED228 default. New packets carry the sampled mask in Effect.
            6 => LinearRgba::new(0.35, 0.85, 1., 150. / 255.),
            _ => LinearRgba::new(0.17, 0.36, 1., 0.43),
        };
        let mesh = precision::build(&batch.vertices, &batch.triangles, batch.uv)?;
        result.push((mesh, color, matches!(style, 4 | 6).then_some(material)));
    }
    Ok(Scene {
        effects,
        batches: result,
        solids,
        picker,
    })
}
