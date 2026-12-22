//! Ordered external mesh references for regional exports.
use super::{Reader, Result, actor, environment, parse};
use std::collections::{HashMap, HashSet};

pub struct Placement {
    pub target: Option<String>,
    pub resolved_local: bool,
    pub in_level: bool,
}

#[derive(Default, Debug)]
pub struct Properties {
    pub location: Option<[f64; 3]>,
    pub rotation: Option<[i32; 3]>,
    pub pivot: Option<[f64; 3]>,
    pub scale: Option<f64>,
    pub scale3: Option<[f64; 3]>,
    pub mesh: Option<i32>,
    pub instance: Option<i32>,
    pub level: Option<i32>,
    pub rotation_rate: bool,
    pub frame_bytes: usize,
}

fn properties(data: &[u8], names: &[String], class: i32) -> Result<Properties> {
    let mut r = Reader::new(data);
    if r.compact()? != class || r.compact()? != class {
        return Err("Unexpected actor frame class");
    }
    r.take(12)?;
    if r.compact()? != -1 {
        return Err("Unexpected actor frame suffix");
    }
    let mut a = Properties {
        frame_bytes: data.len() - r.remaining(),
        ..Default::default()
    };
    let mut seen = HashSet::new();
    let tail = actor::named_tags(r, names, true, |name, t| {
        let scalar = |bits| {
            let x = f32::from_bits(bits);
            if x.is_finite() {
                Ok(x as f64)
            } else {
                Err("non-finite actor value")
            }
        };
        let mut v = Reader::new(t.data);
        // Validate signed payloads even on fields outside the placement projection.
        if matches!(t.ty, 5 | 6) {
            let mut payload = Reader::new(t.data);
            let id = payload.compact()?;
            if payload.remaining() != 0 || (t.ty == 6 && names.get(id as usize).is_none()) {
                return Err("invalid actor reference payload");
            }
        }
        match name {
            "RotationRate" => {
                a.rotation_rate = true;
                return Ok(());
            }
            "StaticMesh" | "StaticMeshInstance" | "Level" => {
                if t.ty != 5 {
                    return Err("actor object type");
                }
                let id = Some(v.compact()?);
                match name {
                    "StaticMesh" => a.mesh = id,
                    "Level" => a.level = id,
                    _ => a.instance = id,
                }
            }
            "Location" | "DrawScale3D" | "PrePivot"
                if t.ty == 11 || t.structure == Some("Vector") =>
            {
                let xyz = Some([scalar(v.word()?)?, scalar(v.word()?)?, scalar(v.word()?)?]);
                match name {
                    "Location" => a.location = xyz,
                    "PrePivot" => a.pivot = xyz,
                    _ => a.scale3 = xyz,
                }
            }
            "Rotation" if t.ty == 12 || t.structure == Some("Rotator") => {
                a.rotation = Some([v.word()? as i32, v.word()? as i32, v.word()? as i32])
            }
            "DrawScale" if t.ty == 4 => a.scale = Some(scalar(v.word()?)?),
            "Location" | "DrawScale3D" | "PrePivot" | "Rotation" | "DrawScale" => {
                return Err("invalid actor property type");
            }
            _ => return Ok(()),
        }
        if t.flag || v.remaining() != 0 || !seen.insert(name.to_owned()) {
            return Err("invalid or duplicate actor tag");
        }
        Ok(())
    })?;
    if !tail.is_empty() {
        return Err("Unexpected actor tail");
    }
    a.location.ok_or("Missing Location")?;
    Ok(a)
}

pub use actor::Tag;
/// Visit raw fields only for the explicit offline diagnostic export.
pub fn diagnostic_tags(
    data: &[u8],
    names: &[String],
    visit: impl FnMut(&str, Tag<'_, '_>) -> Result<()>,
) -> Result<()> {
    let tail = actor::named_tags(Reader::new(data), names, true, visit)?;
    if !tail.is_empty() {
        return Err("unexpected diagnostic tail");
    }
    Ok(())
}
pub struct Actor {
    pub id: usize,
    pub index: Option<usize>,
    pub fields: Result<Properties>,
}
pub struct Map {
    pub names: Vec<String>,
    pub tables: String,
    pub level: usize,
    pub actors: Vec<Actor>,
}
pub fn tables(data: &[u8], stem: &str) -> Result<String> {
    parse(data)?.json(stem)
}
pub fn scan(data: &[u8], stem: &str) -> Result<Map> {
    let p = parse(data)?;
    let (level, actors) = ordered(&p, data)?;
    Ok(Map {
        tables: p.json(stem)?,
        names: p.names,
        level,
        actors,
    })
}
fn ordered(p: &super::Package, data: &[u8]) -> Result<(usize, Vec<Actor>)> {
    if p.version & 65535 != 123 || !matches!(p.version >> 16, 23 | 37) {
        return Err("Unsupported actor array version");
    }
    let mut level = None;
    let mut actors = Vec::new();
    for (i, e) in p.exports.iter().enumerate() {
        if e.class == 0 {
            continue;
        }
        match p.path("", e.class)?.as_str() {
            "Engine.Level" => {
                if level.replace(i + 1).is_some() {
                    return Err("ambiguous Level");
                }
            }
            "Engine.StaticMeshActor" => actors.push((i + 1, e)),
            _ => (),
        }
    }
    let level = level.ok_or("missing Level")?;
    let mut r = Reader::new(actor::body(data, &p.exports[level - 1])?);
    if p.names[r.id(p.names.len())?] != "None" {
        return Err("Level properties");
    }
    environment::refs(&mut r, p.exports.len())?;
    let mut order = HashMap::new();
    for (i, id) in environment::refs(&mut r, p.exports.len())?
        .into_iter()
        .enumerate()
    {
        if order.insert(id, i).is_some() {
            return Err("duplicate actor");
        }
    }
    actors.sort_by_key(|(id, _)| order.get(id).copied().unwrap_or(usize::MAX));
    let mut rows = vec![];
    for (id, e) in actors {
        let fields = (|| {
            let a = properties(actor::body(data, e)?, &p.names, e.class)?;
            let info = a
                .level
                .filter(|id| *id > 0)
                .and_then(|id| p.exports.get(id as usize - 1))
                .ok_or("Invalid LevelInfo reference")?;
            if p.path("", info.class)? != "Engine.LevelInfo" {
                return Err("Invalid LevelInfo reference");
            }
            Ok(a)
        })();
        rows.push(Actor {
            id,
            index: order.get(&id).copied(),
            fields,
        })
    }
    Ok((level, rows))
}
pub fn actors(data: &[u8]) -> Result<Vec<Placement>> {
    let p = parse(data)?;
    let mut rows = vec![];
    for a in ordered(&p, data)?.1 {
        let reference = a.fields.ok().and_then(|a| a.mesh).unwrap_or_default();
        let mut row = Placement {
            target: None,
            resolved_local: false,
            in_level: a.index.is_some(),
        };
        if reference < 0 {
            if let Some(imp) = p.imports.get((!reference) as usize)
                && p.names[imp.package].eq_ignore_ascii_case("Engine")
                && p.names[imp.class].eq_ignore_ascii_case("StaticMesh")
            {
                row.target = Some(p.path("", reference)?.to_lowercase());
            }
        } else if reference > 0
            && let Some(local) = p.exports.get(reference as usize - 1)
        {
            row.resolved_local = p.path("", local.class)? == "Engine.StaticMesh";
        }
        rows.push(row)
    }
    Ok(rows)
}

pub fn meshes(data: &[u8], stem: &str) -> Result<Vec<(i32, String)>> {
    let p = parse(data)?;
    let mut out = vec![];
    for (i, e) in p.exports.iter().enumerate() {
        if e.class != 0 && p.path(stem, e.class)? == "Engine.StaticMesh" {
            let id = i as i32 + 1;
            out.push((id, p.path(stem, id)?));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse_actor(data: &[u8]) -> Result<Properties> {
        let names = [
            "None",
            "StaticMesh",
            "Location",
            "Vector",
            "Rotation",
            "Rotator",
            "DrawScale",
            "Unknown",
        ]
        .map(String::from);
        properties(data, &names, -2)
    }
    fn sample() -> Vec<u8> {
        let mut b = vec![130, 130];
        b.extend([0; 12]);
        b.extend([129, 2, 0x3a, 3]);
        for x in [1f32, -2., 3.] {
            b.extend(x.to_le_bytes())
        }
        b
    }
    #[test]
    fn signed_absent_and_zero_are_distinct() {
        let mut b = sample();
        assert_eq!(parse_actor(&[&b[..], &[0]].concat()).unwrap().mesh, None);
        assert_eq!(
            parse_actor(&[&b[..], &[1, 5, 0, 0]].concat()).unwrap().mesh,
            Some(0)
        );
        b.extend([1, 5, 129, 7, 9, 42, 4, 0x3a, 5]);
        for n in [0i32, -12345, 0] {
            b.extend(n.to_le_bytes())
        }
        b.extend([6, 0x24]);
        b.extend(0.5f32.to_le_bytes());
        b.push(0);
        let a = parse_actor(&b).unwrap();
        assert_eq!(a.mesh, Some(-1));
        assert_eq!(a.location, Some([1., -2., 3.]));
        assert_eq!(a.rotation, Some([0, -12345, 0]));
        assert_eq!(a.scale, Some(0.5));
        assert!(a.scale3.is_none());
    }
    #[test]
    fn malformed_frames_and_ambiguous_tags_fail() {
        let mut b = sample();
        let mut nan = vec![6, 0x24];
        nan.extend(f32::NAN.to_le_bytes());
        nan.push(0);
        for i in 0..=b.len() {
            assert!(parse_actor(&b[..i]).is_err())
        }
        for extra in [
            vec![0, 0],
            nan,
            vec![1, 0x15, 1, 1, 0],
            [&b[15..], &[0]].concat(),
            vec![6, 0x24, 0, 0, 0, 0, 6, 0x24, 0, 0, 0, 0, 0],
        ] {
            assert!(parse_actor(&[&b[..], &extra].concat()).is_err())
        }
        assert!(parse_actor(&[&b[..15], &[0]].concat()).is_err());
        b[0] = 0;
        b.push(0);
        assert!(parse_actor(&b).is_err());
        assert!(scan(&[0; 100], "bad").is_err());
    }
}
