//! V228 editor and local game chunks share an indexed f64 vertex table.
//! Records may arrive in cell order. Only the immutable solid prefix blocks K.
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
pub struct Scene {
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
    if bytes.len() < 12 || &bytes[..8] != b"BSPED228" {
        return Err("Invalid scene header");
    }
    let (original, indices) = decode_indexed(base, 1_000_000, 250_000)?;
    let n = word(bytes, 8) as usize;
    let count = indices.len() + 266;
    if n < original.len() || n > original.len() + 798 || bytes.len() != 12 + n * 24 + 56 * count {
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
    let mut visible = Vec::new();
    let mut ids = Vec::new();
    let mut surfaces =
        String::from("brush_ref,polygon_index,material_ref,flags_hex,ax,ay,az,bx,by,bz,cx,cy,cz\n");
    for record in bytes[12 + n * 24..].chunks_exact(56) {
        let id = word(record, 0) as usize;
        if id >= count || seen[id] {
            return Err("Invalid scene triangle");
        }
        seen[id] = true;
        let material = word(record, 4) as i32;
        let flags = word(record, 8);
        let style = word(record, 12);
        let corners = std::array::from_fn(|k| word(record, 16 + 4 * k) as usize);
        if id < indices.len() {
            if indices[id] != corners {
                return Err("Changed solid topology");
            }
        } else if corners.iter().any(|i| *i < original.len() || *i >= n) {
            return Err("Invalid sheet index");
        }
        let tri = Triangle {
            vertices: corners.map(|i| vertices[i]),
            material,
        };
        if picking && id >= indices.len() {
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
            if matches!(style, 4 | 6) { material } else { 0 },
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
    let solids = Arc::new(CollisionMesh::from_canonical_bytes(&solid_bytes, 250_000)?);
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
            // Static ocean011 preview. The server checks base1's uniform alpha.
            6 => LinearRgba::new(0.35, 0.85, 1., 150. / 255.),
            _ => LinearRgba::new(0.17, 0.36, 1., 0.43),
        };
        let mesh = precision::build(&batch.vertices, &batch.triangles, batch.uv)?;
        result.push((mesh, color, matches!(style, 4 | 6).then_some(material)));
    }
    Ok(Scene {
        batches: result,
        solids,
        picker,
    })
}
