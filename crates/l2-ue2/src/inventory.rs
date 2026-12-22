//! Ordered external mesh references for regional exports.
use super::{Reader, Result, actor, environment, parse};
use std::collections::{HashMap, HashSet};

pub struct Placement {
    pub target: Option<String>,
    pub resolved_local: bool,
    pub in_level: bool,
}

pub fn actors(data: &[u8]) -> Result<Vec<Placement>> {
    let p = parse(data)?;
    let mut level = None;
    let mut actors = Vec::new();
    for (i, e) in p.exports.iter().enumerate() {
        if e.class == 0 {
            continue;
        }
        match p.path("", e.class)?.as_str() {
            "Engine.Level" => {
                if level.replace(e).is_some() {
                    return Err("ambiguous Level");
                }
            }
            "Engine.StaticMeshActor" => actors.push((i + 1, e)),
            _ => (),
        }
    }
    let mut r = Reader::new(actor::body(data, level.ok_or("missing Level")?)?);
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
        let read = || -> Result<i32> {
            let mut r = Reader::new(actor::body(data, e)?);
            if r.compact()? != e.class || r.compact()? != e.class {
                return Err("actor class");
            }
            r.take(12)?;
            if r.compact()? != -1 {
                return Err("actor frame");
            }
            let mut mesh = 0;
            let mut level = 0;
            let mut seen = HashSet::new();
            let tail = actor::fields(r, &p, |name, t| {
                match name {
                    "StaticMesh" | "StaticMeshInstance" | "Level" => {
                        if t.ty != 5 || t.flag {
                            return Err("object type");
                        }
                        let mut value = Reader::new(t.data);
                        let reference = value.compact()?;
                        if value.remaining() != 0 {
                            return Err("object extent");
                        }
                        if name == "StaticMesh" {
                            mesh = reference
                        }
                        if name == "Level" {
                            level = reference
                        }
                    }
                    "Location" | "PrePivot" | "DrawScale3D" | "Rotation" => {
                        if t.flag || t.data.len() != 12 || !(t.ty == 10 || t.ty == 11 || t.ty == 12)
                        {
                            return Err("actor vector");
                        }
                    }
                    "DrawScale" => {
                        if t.ty != 4 || t.flag || t.data.len() != 4 {
                            return Err("scale");
                        }
                    }
                    _ => return Ok(()),
                }
                if !seen.insert(name.to_owned()) {
                    return Err("duplicate tag");
                }
                Ok(())
            })?;
            if !tail.is_empty()
                || !seen.contains("Location")
                || level <= 0
                || p.path("", p.exports.get(level as usize - 1).ok_or("level")?.class)?
                    != "Engine.LevelInfo"
            {
                return Err("actor");
            }
            Ok(mesh)
        };
        let reference = read().unwrap_or_default();
        let mut row = Placement {
            target: None,
            resolved_local: false,
            in_level: order.contains_key(&id),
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
