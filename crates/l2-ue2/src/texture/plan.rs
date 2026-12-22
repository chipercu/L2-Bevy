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
    describe(parse(bytes)?, stem, "", |offset, n| {
        Ok(Cow::Borrowed(&bytes[offset..offset + n]))
    })
}

fn describe<'a>(
    p: Package,
    stem: &str,
    sha: &str,
    mut read: impl FnMut(usize, usize) -> Result<Cow<'a, [u8]>>,
) -> Result<String> {
    if stem.is_empty() || stem.len() > 512 {
        return Err("invalid package name");
    }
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
        if !sha.is_empty() {
            write!(
                out,
                r#","id":"{:016x}","scoped":"{:016x}""#,
                registry::asset_id(&path),
                registry::qualified_id(&path, sha, id)
            )
            .unwrap();
        }
        if kind == "texture" {
            let end = e.offset as usize + e.size as usize;
            let object = read(e.offset as usize, e.size as usize)?;
            let r = Reader { data: &object };
            match source_levels(r, &p, end).and_then(|(fmt, m)| {
                if let Format::Indexed(id) = fmt
                    && id < 0
                {
                    let path = batch::palette_path(&p, stem, id)?;
                    write!(out, r#","palette":{}"#, quoted(&path)).unwrap();
                } else {
                    palette(fmt, &p, stem, &mut read)?;
                }
                if matches!(fmt, Format::G16) {
                    // Data maps have no generated colour mip tail.
                    let bytes = m.iter().map(|level| level.data.len()).sum();
                    Ok((bytes, bytes))
                } else {
                    payloads(&m)
                }
            }) {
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

pub fn inspect_stream(stem: &str, size: &str, sha: &str) -> io::Result<()> {
    let n = size.parse().map_err(|_| io::Error::other("invalid size"))?;
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let p = streamed(&mut input, &mut out, n).map_err(io::Error::other)?;
    let result = describe(p, stem, sha, |start, n| {
        request(&mut input, &mut out, start, n).map(Cow::Owned)
    })
    .map_err(io::Error::other)?;
    writeln!(out, "{result}")
}
pub fn describe_bytes(data: &[u8], stem: &str, sha: &str) -> io::Result<String> {
    let p = parse(data).map_err(io::Error::other)?;
    describe(p, stem, sha, |offset, n| {
        Ok(Cow::Borrowed(
            data.get(offset..offset + n).ok_or("invalid range")?,
        ))
    })
    .map_err(io::Error::other)
}
pub fn inspect_hashed(stem: &str, sha: &str) -> io::Result<()> {
    io::stdout()
        .lock()
        .write_all(describe_bytes(&read_input()?, stem, sha)?.as_bytes())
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
