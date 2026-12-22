//! Read the saved Level actor order. Export table order is not draw order.
use super::actor::{Tag, body, fields, frame};
use super::{Package, Reader, Result, parse};
use std::collections::{HashMap, HashSet};

pub fn check_sky(data: &[u8]) -> Result<()> {
    let p = parse(data)?;
    let mut required = HashSet::from([
        "L2_Skies.Shaders.Cloud_Final",
        "L2_Skies.Shaders.StarField_Final02",
        "L2_Skies.moon.Default_Moon",
    ]);
    for i in 1..=p.imports.len() {
        required.remove(p.path("", -(i as i32))?.as_str());
    }
    if !required.is_empty() {
        return Err("missing SkyLevel imports");
    }
    Ok(())
}

pub(crate) fn refs(r: &mut Reader<'_>, exports: usize) -> Result<Vec<usize>> {
    let n = r.word()? as usize;
    if n != r.word()? as usize || n > r.data.len() || n > 1_000_000 {
        return Err("invalid Level count");
    }
    (0..n)
        .map(|_| {
            let id = r.compact()? as usize;
            if !(1..=exports).contains(&id) {
                return Err("invalid Level actor");
            }
            Ok(id)
        })
        .collect()
}

fn scalar<const N: usize>(tag: &Tag<'_, '_>, ty: u8) -> Result<[u8; N]> {
    if tag.ty != ty || tag.flag {
        return Err("invalid light property");
    }
    tag.data.try_into().map_err(|_| "light property size")
}

fn number(bytes: [u8; 4]) -> Result<f64> {
    let n = f32::from_le_bytes(bytes);
    if !n.is_finite() {
        return Err("non-finite light property");
    }
    Ok(if n == 0.0 { 0.0 } else { f64::from(n) })
}

fn region(tag: Tag<'_, '_>, p: &Package) -> Result<(usize, u8)> {
    if tag.ty != 10 || tag.structure != Some("PointRegion") || tag.flag {
        return Err("invalid PointRegion");
    }
    let mut zone = None;
    let mut index = None;
    let tail = fields(Reader { data: tag.data }, p, |name, field| {
        match name {
            "Zone" => {
                let mut r = Reader { data: field.data };
                let id = r.compact()? as usize;
                if field.ty != 5
                    || field.flag
                    || !r.data.is_empty()
                    || !(1..=p.exports.len()).contains(&id)
                    || zone.replace(id).is_some()
                {
                    return Err("invalid Zone reference");
                }
            }
            "ZoneNumber" => {
                if index.replace(scalar::<1>(&field, 1)?[0]).is_some() {
                    return Err("duplicate ZoneNumber");
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    if !tail.is_empty() {
        return Err("trailing PointRegion data");
    }
    Ok((
        zone.ok_or("missing Zone")?,
        index.ok_or("missing ZoneNumber")?,
    ))
}

#[derive(Default)]
struct Actor {
    region: Option<(usize, u8)>,
    location: Option<[f64; 3]>,
    radius: Option<f64>,
    brightness: Option<f64>,
    hue: Option<u8>,
    saturation: Option<u8>,
    kind: Option<u8>,
    ambient: Option<u8>,
    corona: bool,
}

fn actor(data: &[u8], p: &Package) -> Result<Actor> {
    let mut a = Actor::default();
    let mut seen = HashSet::new();
    fields(frame(Reader { data })?, p, |name, t| {
        match name {
            "Region" => a.region = Some(region(t, p)?),
            "Location" => {
                if t.structure != Some("Vector") {
                    return Err("invalid light vector");
                }
                let xyz = scalar::<12>(&t, 10)?;
                let mut coords = [0.0; 3];
                for (c, bytes) in coords.iter_mut().zip(xyz.chunks_exact(4)) {
                    *c = number(bytes.try_into().unwrap())?;
                }
                a.location = Some(coords);
            }
            "LightRadius" => a.radius = Some(number(scalar(&t, 4)?)?),
            "LightBrightness" => a.brightness = Some(number(scalar(&t, 4)?)?),
            "LightHue" => a.hue = Some(scalar::<1>(&t, 1)?[0]),
            "LightSaturation" => a.saturation = Some(scalar::<1>(&t, 1)?[0]),
            "LightType" => a.kind = Some(scalar::<1>(&t, 1)?[0]),
            "AmbientBrightness" => a.ambient = Some(scalar::<1>(&t, 1)?[0]),
            "bCorona" if t.ty == 3 && t.data.is_empty() => a.corona = t.flag,
            "bCorona" => return Err("invalid corona flag"),
            _ => return Ok(()),
        }
        if !seen.insert(name.to_owned()) {
            return Err("duplicate light property");
        }
        Ok(())
    })?;
    Ok(a)
}

pub struct Light {
    pub reference: usize,
    pub location: [f64; 3],
    pub radius: f64,
    pub brightness: f64,
    pub hue: u8,
    pub saturation: u8,
    pub kind: u8,
    pub zone: u8,
    pub ambient: u8,
    pub corona: bool,
}

fn resolve(reference: usize, a: Actor, zones: &HashMap<usize, Actor>) -> Result<Light> {
    let (id, zone) = a.region.ok_or("missing light region")?;
    let z = zones.get(&id).ok_or("unknown light zone")?;
    if z.region != a.region {
        return Err("light and zone disagree");
    }
    // Light.uc defaults, including explicitly serialized LT_None.
    Ok(Light {
        reference,
        location: a.location.ok_or("missing light location")?,
        radius: a.radius.unwrap_or(64.0),
        brightness: a.brightness.unwrap_or(64.0),
        hue: a.hue.unwrap_or(0),
        saturation: a.saturation.unwrap_or(255),
        kind: a.kind.unwrap_or(1),
        zone,
        ambient: z.ambient.unwrap_or(0),
        corona: a.corona,
    })
}

pub fn lights(data: &[u8], tile: Option<[u32; 2]>) -> Result<Vec<Light>> {
    let p = parse(data)?;
    if !matches!(p.version, 0x0025_007b | 0x0017_007b) {
        return Err("unsupported Level version");
    }
    if let Some(tile) = tile {
        super::terrain::region_fields(data, &p, tile)?;
    }
    let mut level = None;
    for e in &p.exports {
        if e.class != 0 && p.path("", e.class)? == "Engine.Level" && level.replace(e).is_some() {
            return Err("ambiguous Level");
        }
    }
    let mut r = Reader {
        data: body(data, level.ok_or("missing Level")?)?,
    };
    if p.names[r.id(p.names.len())?] != "None" {
        return Err("unsupported Level properties");
    }
    refs(&mut r, p.exports.len())?;
    let mut zones = HashMap::new();
    let mut lamps = Vec::new();
    let mut seen = HashSet::new();
    for id in refs(&mut r, p.exports.len())? {
        let e = &p.exports[id - 1];
        let class = p.path("", e.class)?;
        if !matches!(
            class.as_str(),
            "Engine.ZoneInfo" | "Engine.Light" | "Engine.Brush"
        ) {
            continue;
        }
        if !seen.insert(id) {
            return Err("repeated Level actor");
        }
        if class == "Engine.ZoneInfo" {
            zones.insert(id, actor(body(data, e)?, &p)?);
        } else if class == "Engine.Light" {
            if lamps.len() >= 4096 {
                return Err("light limit");
            }
            lamps.push((id, actor(body(data, e)?, &p)?));
        }
    }
    lamps
        .into_iter()
        .map(|(id, a)| resolve(id, a, &zones))
        .collect()
}

#[test]
fn zone_references_and_light_defaults() {
    let mut z = Actor::default();
    z.region = Some((2, 7));
    z.ambient = Some(80);
    let zones = HashMap::from([(2, z)]);
    let lamp = |id, zone| Actor {
        region: Some((id, zone)),
        location: Some([1., 2., 3.]),
        kind: Some(0),
        ..Actor::default()
    };
    let l = resolve(9, lamp(2, 7), &zones).unwrap();
    assert_eq!(
        (l.kind, l.ambient, l.saturation, l.radius),
        (0, 80, 255, 64.)
    );
    assert!(resolve(9, lamp(2, 8), &zones).is_err());
    assert!(resolve(9, lamp(1, 7), &zones).is_err());
    assert!(number(f32::NAN.to_le_bytes()).is_err());
}

#[test]
fn level_array_rejects_invalid_references_and_duplicate_count_mismatch() {
    let mut bytes = [1, 0, 0, 0, 1, 0, 0, 0, 2];
    assert!(refs(&mut Reader { data: &bytes }, 1).is_err());
    assert_eq!(refs(&mut Reader { data: &bytes }, 2).unwrap(), [2]);
    bytes[4] = 2;
    assert!(refs(&mut Reader { data: &bytes }, 2).is_err());
}
