//! Offline export planning, conversion and Windows catalog publication.
#[cfg(windows)]
pub mod bsp;
#[cfg(windows)]
pub mod catalog;
#[cfg(windows)]
pub mod content;
pub mod diagnostic;
pub mod environment;
pub mod fighter;
pub mod import_plan;
pub mod interchange;
pub mod mesh_plan;
pub mod scene_lights;
#[cfg(windows)]
pub mod static_scene;
pub mod usx;
#[cfg(windows)]
pub mod world;

use l2_world::terrain::{
    format::{FLAG_EDGE_TURN, FLAG_VISIBILITY, Heightfield},
    layers::START_REGIONS,
};
use std::io::{self, Error, Read, Write};

fn pack(source: &[u8], width: usize, height: usize, default: bool) -> io::Result<Vec<u8>> {
    if source.len() != (width * height).div_ceil(32) * 4 {
        return Err(Error::other("terrain bitmap extent"));
    }
    let mut changed = false;
    let mut out = vec![0; ((width - 1) * (height - 1)).div_ceil(8)];
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            let src = y * width + x;
            let dst = y * (width - 1) + x;
            let bit = (source[src / 8] >> (src % 8)) & 1;
            changed |= (bit != 0) != default;
            out[dst / 8] |= bit << (dst % 8);
        }
    }
    if !changed {
        out.clear();
    }
    Ok(out)
}

pub fn height(region: &str, map: &[u8], texture: &[u8]) -> io::Result<Vec<u8>> {
    let tile = START_REGIONS
        .into_iter()
        .find(|[x, y]| format!("{x}_{y}") == region)
        .ok_or_else(|| Error::other("unsupported starting region"))?;
    let terrain =
        l2_ue2::terrain::read(map, texture, tile.map(|v| v as u32)).map_err(Error::other)?;
    encode_height(&terrain)
}
pub fn encode_height(terrain: &l2_ue2::terrain::Terrain) -> io::Result<Vec<u8>> {
    let (w, h) = (terrain.height.w, terrain.height.h);
    if (w, h) != (256, 256) {
        return Err(Error::other("unexpected starting region dimensions"));
    }
    let visibility = pack(terrain.visibility, w, h, true)?;
    let turns = pack(terrain.edge_turn, w, h, false)?;
    let mut flags = 0u16;
    if !visibility.is_empty() {
        flags |= FLAG_VISIBILITY;
    }
    if !turns.is_empty() {
        flags |= FLAG_EDGE_TURN;
    }
    let mut bytes = b"L2H1".to_vec();
    for value in [2, w as u16, h as u16, flags] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(terrain.location);
    bytes.extend(terrain.scale);
    bytes.extend(terrain.yaw);
    bytes.extend_from_slice(terrain.height.data);
    bytes.extend(visibility);
    bytes.extend(turns);
    Heightfield::decode(&bytes).map_err(|_| Error::other("invalid L2H1 output"))?;
    Ok(bytes)
}

fn package(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut size = [0; 4];
    reader.read_exact(&mut size)?;
    let n = u32::from_le_bytes(size) as usize;
    if !(36..=256 * 1024 * 1024).contains(&n) {
        return Err(Error::other("invalid package length"));
    }
    let mut data = vec![0; n];
    reader.read_exact(&mut data)?;
    Ok(data)
}

pub fn export_height(region: &str, mut input: impl Read, mut out: impl Write) -> io::Result<()> {
    let map = package(&mut input)?;
    let texture = package(&mut input)?;
    if input.read(&mut [0])? != 0 {
        return Err(Error::other("unexpected terrain input tail"));
    }
    out.write_all(&height(region, &map, &texture)?)
}

#[test]
fn drops_row_padding_and_omits_default_masks() {
    assert_eq!(pack(&[0b0011_1101, 0, 0, 0], 3, 3, false).unwrap(), [13]);
    assert!(pack(&[255; 4], 3, 3, true).unwrap().is_empty());
    assert!(pack(&[0; 4], 3, 3, false).unwrap().is_empty());
    assert!(pack(&[0; 3], 3, 3, false).is_err());
}

#[test]
fn rejects_wrong_region_and_incomplete_or_trailing_input() {
    assert!(height("17_24", &[], &[]).is_err());
    let mut frame = 36u32.to_le_bytes().to_vec();
    frame.extend([0; 36]);
    let mut bytes = frame.repeat(2);
    bytes.push(1);
    for n in 0..=bytes.len() {
        let mut out = Vec::new();
        assert!(export_height("17_22", &bytes[..n], &mut out).is_err());
        assert!(out.is_empty());
    }
}
