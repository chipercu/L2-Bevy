//! Measured TerrainInfo layouts for the two starting regions.
use super::actor::{body, fields, frame};
use super::{Package, Reader, Result, parse, texture};
use l2_textures::Mip;

pub struct Terrain<'a> {
    pub location: [u8; 12],
    pub scale: [u8; 12],
    pub yaw: [u8; 4],
    pub visibility: &'a [u8],
    pub edge_turn: &'a [u8],
    pub height: Mip<'a>,
}

fn bitmap(mut r: Reader<'_>) -> Result<&[u8]> {
    let count = r.compact()?;
    if count <= 0 || count as usize * 4 != r.data.len() {
        return Err("terrain bitmap length");
    }
    Ok(r.data)
}

fn properties<'a>(
    r: Reader<'a>,
    p: &Package,
) -> Result<std::collections::HashMap<String, &'a [u8]>> {
    let mut values = std::collections::HashMap::new();
    fields(frame(r)?, p, |name, tag| {
        let expected = match name {
            "MapX" | "MapY" => 2,
            "TerrainMap" => 5,
            "QuadVisibilityBitmap" | "EdgeTurnBitmap" => 9,
            "TerrainScale" | "Location" | "Rotation" => 10,
            "Inverted" => return Err("unverified Inverted property"),
            _ => return Ok(()),
        };
        if tag.ty != expected || tag.flag || values.insert(name.to_owned(), tag.data).is_some() {
            return Err("invalid or repeated terrain property");
        }
        Ok(())
    })?;
    Ok(values)
}

pub fn read<'a>(map: &'a [u8], utx: &'a [u8], tile: [u32; 2]) -> Result<Terrain<'a>> {
    let p = parse(map)?;
    let textures = parse(utx)?;
    if !matches!(p.version, 0x0025_007b | 0x0017_007b) || textures.version != 0x0025_007b {
        return Err("unsupported terrain package version");
    }
    let fields = region_fields(map, &p, tile)?;
    let get = |name: &str| fields.get(name).copied().ok_or("missing terrain property");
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
    assemble(get, height)
}
fn assemble<'a>(get: impl Fn(&str) -> Result<&'a [u8]>, height: Mip<'a>) -> Result<Terrain<'a>> {
    let vector =
        |name| -> Result<[u8; 12]> { get(name)?.try_into().map_err(|_| "terrain vector length") };
    let yaw = if get("Rotation").is_ok() {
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

pub(super) fn region_fields<'a>(
    map: &'a [u8],
    p: &Package,
    tile: [u32; 2],
) -> Result<std::collections::HashMap<String, &'a [u8]>> {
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
    let fields = properties(Reader { data }, p)?;
    let get = |name: &str| fields.get(name).copied().ok_or("missing terrain property");
    if get("MapX")? != tile[0].to_le_bytes() || get("MapY")? != tile[1].to_le_bytes() {
        return Err("terrain region mismatch");
    }
    Ok(fields)
}

/// Archive selection follows the historical extractor. Runtime import keeps
/// its stricter package version, tile identity and unique actor requirements.
pub struct ArchiveTerrain<'a> {
    pub terrain: Terrain<'a>,
    pub index: usize,
    pub layers: Vec<&'a [u8]>,
}
pub fn archive<'a>(
    map: &'a [u8],
    p: &Package,
    utx: &'a [u8],
    tile: &str,
) -> Result<ArchiveTerrain<'a>> {
    let (x, y) = tile.split_once('_').ok_or("invalid tile")?;
    let center = |s: &str, offset: f64| -> Result<f64> {
        Ok((s.parse::<u16>().map_err(|_| "invalid tile")? as f64 - offset + 0.5) * 32768.)
    };
    let origin = [center(x, 20.)?, center(y, 18.)?];
    let mut candidates = vec![];
    for (i, e) in p.exports.iter().enumerate() {
        if e.class == 0 || super::archive::object_name(p, e.class) != "Engine.TerrainInfo" {
            continue;
        }
        let raw = body(map, e)?;
        let values = properties(Reader::new(raw), p)?;
        let Some(location) = values.get("Location").filter(|b| b.len() == 12) else {
            continue;
        };
        if !values.contains_key("TerrainScale") {
            continue;
        }
        let mut zone = 1 << 30;
        let mut layers = vec![];
        fields(frame(Reader::new(raw))?, p, |name, tag| {
            match name {
                "Region" if tag.data.len() >= 12 => zone = tag.data[tag.data.len() - 2] as i32,
                "Layers" if tag.data.len() > 16 => layers.push(tag.data),
                _ => {}
            }
            Ok(())
        })?;
        let coord = |i| f32::from_le_bytes(location[i..i + 4].try_into().unwrap()) as f64;
        let dist = (coord(0) - origin[0]).hypot(coord(4) - origin[1]);
        candidates.push((zone, dist, i + 1, values, layers));
    }
    let (_, _, index, values, layers) = candidates
        .into_iter()
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)))
        .ok_or("no usable TerrainInfo")?;
    let get = |name: &str| values.get(name).copied().ok_or("missing terrain property");
    let id = Reader::new(get("TerrainMap")?).compact()?;
    let path = super::archive::object_name(p, id);
    let short = path.rsplit('.').next().unwrap_or_default();
    let textures = parse(utx)?;
    let find = |name: &str| {
        textures
            .exports
            .iter()
            .find(|e| textures.names[e.object.name] == name)
    };
    let e = find(short)
        .or_else(|| find(tile))
        .ok_or("missing height export")?;
    if super::archive::object_name(&textures, e.class) != "Engine.Texture" {
        return Err("invalid height class");
    }
    let height = texture::height_mip(
        body(utx, e)?,
        &textures,
        e.offset as usize + e.size as usize,
    )?;
    Ok(ArchiveTerrain {
        terrain: assemble(get, height)?,
        index,
        layers,
    })
}
