//! Read-only inventory for the local import planner. Uses the same package
//! and mip validation as the batch compiler, without decoding pixels.
use super::*;

fn kind(class: &str) -> Option<&'static str> {
    match class {
        "Engine.Texture" => Some("texture"),
        "Engine.StaticMesh" => Some("mesh"),
        s if material_ir::is_material(s) => Some("material"),
        _ => None,
    }
}

// The working file retains the supplied levels. The KTX2 encoder generates
// any missing tail before compressing the levels individually.
fn payloads(levels: &[Mip<'_>]) -> Result<(usize, usize)> {
    let mut w = levels[0].w;
    let mut h = levels[0].h;
    let mut runtime = 0;
    let mut count = 0;
    loop {
        runtime += w * h * 4;
        count += 1;
        if w == 1 && h == 1 {
            break;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    if levels.len() > count {
        return Err("extra mip levels");
    }
    Ok((levels.iter().map(|m| m.w * m.h * 4).sum(), runtime))
}

fn summary(bytes: &[u8], stem: &str) -> Result<String> {
    if stem.is_empty() || stem.len() > 512 {
        return Err("invalid package name");
    }
    let p = parse(bytes)?;
    let mut out = String::from(r#"{"objects":["#);
    let mut first = true;
    let mut other = 0;
    for (i, e) in p.exports.iter().enumerate() {
        if e.class == 0 {
            other += 1;
            continue;
        }
        let class = p.path(stem, e.class)?;
        let Some(kind) = kind(&class) else {
            other += 1;
            continue;
        };
        let id = i as i32 + 1;
        let path = p.path(stem, id)?;
        if !first {
            out.push(',');
        }
        first = false;
        write!(
            out,
            r#"{{"ref":{id},"path":{},"classPath":{},"kind":"{kind}","bytes":{}"#,
            quoted(&path),
            quoted(&class),
            e.size
        )
        .unwrap();
        if kind == "texture" {
            let end = e.offset as usize + e.size as usize;
            let r = Reader {
                data: &bytes[e.offset as usize..end],
            };
            match source_levels(r, &p, end).and_then(|(_, m)| payloads(&m)) {
                Ok((working, runtime)) => {
                    write!(out, r#","working":{working},"runtime":{runtime}"#).unwrap()
                }
                Err(reason) => write!(out, r#","problem":{}"#, quoted(reason)).unwrap(),
            }
        }
        out.push('}');
        if out.len() > OUTPUT_LIMIT {
            return Err("inventory limit");
        }
    }
    write!(out, r#"],"other":{other},"imports":["#).unwrap();
    first = true;
    for (i, e) in p.imports.iter().enumerate() {
        let class = format!("{}.{}", p.names[e.package], p.names[e.class]);
        if kind(&class).is_none() {
            continue;
        }
        if !first {
            out.push(',');
        }
        first = false;
        let path = p.path(stem, -1 - i as i32)?;
        write!(out, r#"[{},{}]"#, quoted(&path), quoted(&class)).unwrap();
        if out.len() > OUTPUT_LIMIT {
            return Err("inventory limit");
        }
    }
    out.push_str("]}");
    Ok(out)
}

pub fn inspect(stem: &str) -> io::Result<()> {
    let report = summary(&read_input()?, stem).map_err(io::Error::other)?;
    io::stdout().lock().write_all(report.as_bytes())
}

#[test]
fn inventory_sizes_include_generated_tail() {
    let m = |w, h| Mip { w, h, data: &[] };
    assert_eq!(payloads(&[m(4, 2)]), Ok((32, 44)));
    assert_eq!(payloads(&[m(4, 2), m(2, 1), m(1, 1)]), Ok((44, 44)));
    assert!(payloads(&[m(1, 1), m(1, 1)]).is_err());
    assert_eq!(kind("Engine.Combiner"), Some("material"));
    assert_eq!(kind("Other.Texture"), None);
    assert!(summary(&[], "Empty").is_err());
}
