//! Measured TerrainInfo layouts for the two starting regions.
use super::{Export, Package, Reader, Result, parse, texture};
use l2_textures::Mip;

pub struct Terrain<'a> {
    pub location: [u8; 12],
    pub scale: [u8; 12],
    pub yaw: [u8; 4],
    pub visibility: &'a [u8],
    pub edge_turn: &'a [u8],
    pub height: Mip<'a>,
}

fn body<'a>(data: &'a [u8], e: &Export) -> Result<&'a [u8]> {
    data.get(e.offset as usize..)
        .and_then(|b| b.get(..e.size as usize))
        .ok_or("invalid terrain export extent")
}

fn bitmap(mut r: Reader<'_>) -> Result<&[u8]> {
    let count = r.compact()?;
    if count <= 0 || count as usize * 4 != r.data.len() {
        return Err("terrain bitmap length");
    }
    Ok(r.data)
}

fn properties<'a>(
    mut r: Reader<'a>,
    p: &Package,
) -> Result<std::collections::HashMap<String, &'a [u8]>> {
    r.compact()?;
    r.compact()?;
    r.take(12)?;
    r.compact()?;
    let mut values = std::collections::HashMap::new();
    for _ in 0..4096 {
        let name = p.names[r.id(p.names.len())?].as_str();
        if name == "None" {
            return Ok(values);
        }
        let tag = r.take(1)?[0];
        let ty = tag & 15;
        if ty == 10 {
            r.id(p.names.len())?;
        }
        let size = match (tag >> 4) & 7 {
            n @ 0..=4 => [1, 2, 4, 12, 16][n as usize],
            5 => r.take(1)?[0] as usize,
            6 => u16::from_le_bytes(r.take(2)?.try_into().unwrap()) as usize,
            _ => r.word()? as usize,
        };
        if ty != 3 && tag & 128 != 0 {
            r.take(1)?;
        }
        let data = r.take(size)?;
        let expected = match name {
            "MapX" | "MapY" => 2,
            "TerrainMap" => 5,
            "QuadVisibilityBitmap" | "EdgeTurnBitmap" => 9,
            "TerrainScale" | "Location" | "Rotation" => 10,
            "Inverted" => return Err("unverified Inverted property"),
            _ => continue,
        };
        if ty != expected || tag & 128 != 0 || values.insert(name.to_owned(), data).is_some() {
            return Err("invalid or repeated terrain property");
        }
    }
    Err("terrain property limit")
}

pub fn read<'a>(map: &'a [u8], utx: &'a [u8], tile: [u32; 2]) -> Result<Terrain<'a>> {
    let p = parse(map)?;
    let textures = parse(utx)?;
    if !matches!(p.version, 0x0025_007b | 0x0017_007b) || textures.version != 0x0025_007b {
        return Err("unsupported terrain package version");
    }
    let mut actor = None;
    for e in &p.exports {
        if e.class != 0
            && p.path("", e.class)? == "Engine.TerrainInfo"
            && actor.replace(e).is_some()
        {
            return Err("ambiguous TerrainInfo");
        }
    }
    let data = body(map, actor.ok_or("missing TerrainInfo")?)?;
    let fields = properties(Reader { data }, &p)?;
    let get = |name: &str| fields.get(name).copied().ok_or("missing terrain property");
    if get("MapX")? != tile[0].to_le_bytes() || get("MapY")? != tile[1].to_le_bytes() {
        return Err("terrain region mismatch");
    }
    let mut reference = Reader {
        data: get("TerrainMap")?,
    };
    let id = reference.compact()?;
    let stem = format!("T_{}_{}", tile[0], tile[1]);
    let path = format!("{stem}.Height.{}_{}", tile[0], tile[1]);
    if id >= 0 || !reference.data.is_empty() || p.path("", id)? != path {
        return Err("unexpected terrain map reference");
    }
    let mut found = None;
    for (index, e) in textures.exports.iter().enumerate() {
        if textures.path(&stem, index as i32 + 1)? == path {
            if textures.path(&stem, e.class)? != "Engine.Texture" || found.replace(e).is_some() {
                return Err("invalid or ambiguous terrain map");
            }
        }
    }
    let e = found.ok_or("no matching height texture")?;
    let height = texture::height_mip(
        body(utx, e)?,
        &textures,
        e.offset as usize + e.size as usize,
    )?;
    let vector =
        |name| -> Result<[u8; 12]> { get(name)?.try_into().map_err(|_| "terrain vector length") };
    let yaw = if fields.contains_key("Rotation") {
        vector("Rotation")?[4..8].try_into().unwrap()
    } else {
        [0; 4]
    };
    Ok(Terrain {
        location: vector("Location")?,
        scale: vector("TerrainScale")?,
        yaw,
        visibility: bitmap(Reader {
            data: get("QuadVisibilityBitmap")?,
        })?,
        edge_turn: bitmap(Reader {
            data: get("EdgeTurnBitmap")?,
        })?,
        height,
    })
}

#[test]
fn bitmap_words_must_match_the_serialized_length() {
    assert_eq!(
        bitmap(Reader {
            data: &[1, 1, 2, 3, 4]
        }),
        Ok(&[1, 2, 3, 4][..])
    );
    assert!(
        bitmap(Reader {
            data: &[2, 1, 2, 3, 4]
        })
        .is_err()
    );
    assert!(
        bitmap(Reader {
            data: &[1, 1, 2, 3, 4, 5]
        })
        .is_err()
    );
}
