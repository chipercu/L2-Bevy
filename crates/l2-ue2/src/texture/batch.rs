//! Stream a batch through one native worker. The plan and package bytes arrive via stdin.
//! Read bounded table ranges and one selected object at a time.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Id = u64;
const PLAN_LIMIT: usize = 16 * 1024 * 1024;
const MAX_RECORDS: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Texture,
    Image,
    Shader(Id, i32),
    Unsupported,
}
struct Entry<'a> {
    path: &'a str,
    hash: &'a str,
    reference: i32,
    kind: Kind,
    cached: bool,
    has_alpha: bool,
    preview_alpha: bool,
}
#[derive(Default)]
struct Plan<'a> {
    assets: BTreeMap<Id, Entry<'a>>,
    models: BTreeMap<Id, Vec<Id>>,
}

fn id(text: &str) -> Result<Id> {
    if text.len() != 16 {
        return Err("bad asset ID");
    }
    u64::from_str_radix(text, 16).map_err(|_| "bad asset ID")
}

impl<'a> Plan<'a> {
    fn parse(input: &'a str) -> Result<Self> {
        let mut plan = Self::default();
        for (n, line) in input.lines().enumerate() {
            if n >= MAX_RECORDS {
                return Err("batch record limit");
            }
            let mut fields = line.split('\t');
            let code = fields.next().ok_or("no record type")?;
            let key = id(fields.next().ok_or("no record ID")?)?;
            if code == "M" {
                let slots = fields
                    .next()
                    .ok_or("missing slots")?
                    .split(',')
                    .take(1025)
                    .map(id)
                    .collect::<Result<Vec<_>>>()?;
                if slots.len() > 1024 || plan.models.insert(key, slots).is_some() {
                    return Err("invalid model slots");
                }
            } else {
                let path = fields.next().ok_or("missing asset path")?;
                let hash = fields.next().ok_or("missing package hash")?;
                let reference = fields
                    .next()
                    .and_then(|v| v.parse::<i32>().ok())
                    .ok_or("invalid package index")?;
                let (cached, has_alpha) = match fields.next() {
                    Some("0") => (false, false),
                    Some("1") => (true, false),
                    Some("2") => (true, true),
                    _ => return Err("invalid cache flag"),
                };
                if path.len() > 2048
                    || !path.contains('.')
                    || (registry::asset_id(path) != key
                        && registry::qualified_id(path, hash, reference) != key)
                    || hash.len() != 64
                    || !hash.bytes().all(|v| v.is_ascii_hexdigit())
                    || reference <= 0
                {
                    return Err("invalid asset identity");
                }
                let preview_alpha = code == "T"
                    && match fields.next() {
                        Some("rgb" | "blend" | "cutout") => true,
                        Some("mask" | "unresolved") | None => false,
                        _ => return Err("bad direct profile"),
                    };
                let kind = match code {
                    "T" => Kind::Texture,
                    "I" if !cached => Kind::Image,
                    "S" => Kind::Shader(
                        id(fields.next().ok_or("missing shader input")?)?,
                        fields
                            .next()
                            .and_then(|v| v.parse().ok())
                            .ok_or("invalid shader reference")?,
                    ),
                    "X" => Kind::Unsupported,
                    _ => return Err("invalid batch record"),
                };
                if plan
                    .assets
                    .insert(
                        key,
                        Entry {
                            path,
                            hash,
                            reference,
                            kind,
                            cached,
                            has_alpha,
                            preview_alpha,
                        },
                    )
                    .is_some()
                {
                    return Err("duplicate asset");
                }
            }
            if fields.next().is_some() {
                return Err("unexpected batch field");
            }
        }
        Ok(plan)
    }

    // Reject unsupported graphs before asking for their other inputs.
    fn requirements(&self, slots: &[Id]) -> std::result::Result<BTreeSet<Id>, (Id, &'static str)> {
        let mut needed = BTreeSet::new();
        for &key in slots {
            match self.assets.get(&key).map(|a| a.kind) {
                Some(Kind::Texture) => {}
                Some(Kind::Shader(texture, _))
                    if matches!(
                        self.assets.get(&texture).map(|a| a.kind),
                        Some(Kind::Texture)
                    ) =>
                {
                    needed.insert(texture);
                }
                None => return Err((key, "missing slot")),
                _ => return Err((key, "unsupported graph")),
            }
            needed.insert(key);
        }
        Ok(needed)
    }
    fn groups(&self) -> BTreeMap<&str, BTreeSet<Id>> {
        let mut groups = BTreeMap::new();
        for (&key, asset) in &self.assets {
            if asset.kind == Kind::Image {
                groups
                    .entry(asset.hash)
                    .or_insert_with(BTreeSet::new)
                    .insert(key);
            }
        }
        for slots in self.models.values() {
            if let Ok(ids) = self.requirements(slots) {
                for key in ids {
                    let asset = &self.assets[&key];
                    if !asset.cached {
                        groups
                            .entry(asset.hash)
                            .or_insert_with(BTreeSet::new)
                            .insert(key);
                    }
                }
            }
        }
        groups
    }
}

fn frame(input: &mut impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let n = u32::from_le_bytes(length) as usize;
    if n == 0 || n > limit {
        return Err(io::Error::other("batch frame limit"));
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    Ok(data)
}

pub(super) fn palette_path(p: &Package, stem: &str, id: i32) -> Result<String> {
    if id >= 0 {
        return Err("invalid palette import");
    }
    let link = p
        .imports
        .get(id.unsigned_abs() as usize - 1)
        .ok_or("unknown palette import")?;
    if p.names[link.package] != "Engine" || p.names[link.class] != "Palette" {
        return Err("incorrect palette import class");
    }
    p.path(stem, id)
}

// The outer package is opened by the bridge from the verified source catalog.
fn linked_palette(
    input: &mut impl Read,
    out: &mut impl Write,
    p: &Package,
    stem: &str,
    id: i32,
) -> Result<Option<[u8; 1024]>> {
    let path = palette_path(p, stem, id)?;
    let (outer, _) = path.split_once('.').ok_or("missing palette package")?;
    writeln!(out, r#"{{"palette":{}}}"#, quoted(&path)).map_err(|_| "palette request")?;
    out.flush().map_err(|_| "palette flush")?;
    let mut size = [0; 4];
    input.read_exact(&mut size).map_err(|_| "palette source")?;
    let target = streamed(input, out, u32::from_le_bytes(size) as usize)?;
    let mut found = None;
    for (i, e) in target.exports.iter().enumerate() {
        let reference = i as i32 + 1;
        if e.class != 0
            && target.path(outer, e.class)? == "Engine.Palette"
            && target.path(outer, reference)? == path
            && found.replace(reference).is_some()
        {
            return Err("ambiguous external palette");
        }
    }
    let fmt = Format::Indexed(found.ok_or("missing external palette")?);
    let table = palette(fmt, &target, outer, |offset, n| {
        request(input, out, offset, n).map(Cow::Owned)
    })?;
    writeln!(out, r#"{{"resume":true}}"#).map_err(|_| "palette resume")?;
    Ok(table)
}

pub fn run(mut input: impl Read, mut out: impl Write) -> io::Result<()> {
    let text = String::from_utf8(frame(&mut input, PLAN_LIMIT)?).map_err(io::Error::other)?;
    let plan = Plan::parse(&text).map_err(io::Error::other)?;
    let mut errors = BTreeMap::new();
    let mut transparent: BTreeSet<_> = plan
        .assets
        .iter()
        .filter_map(|(&id, a)| a.has_alpha.then_some(id))
        .collect();
    let groups = plan.groups();
    for (hash, keys) in &groups {
        writeln!(out, r#"{{"package":"{hash}","total":{}}}"#, groups.len())?;
        out.flush()?;
        let mut size = [0; 4];
        input.read_exact(&mut size)?;
        let package = streamed(&mut input, &mut out, u32::from_le_bytes(size) as usize)
            .map_err(io::Error::other)?;
        for &key in keys {
            let entry = &plan.assets[&key];
            let stem = entry.path.split_once('.').unwrap().0;
            let path = package
                .path(stem, entry.reference)
                .map_err(io::Error::other)?;
            if path != entry.path {
                return Err(io::Error::other("source identity mismatch"));
            }
            let e = package
                .exports
                .get(entry.reference as usize - 1)
                .ok_or_else(|| io::Error::other("invalid export"))?;
            let object = request(&mut input, &mut out, e.offset as usize, e.size as usize)
                .map_err(io::Error::other)?;
            let record = match extract_object(&object, &package, stem, entry.reference, |fmt| {
                if entry.kind == Kind::Image {
                    if let Format::Indexed(id) = fmt {
                        if id < 0 {
                            return linked_palette(&mut input, &mut out, &package, stem, id);
                        }
                    }
                } else if matches!(fmt, Format::G16) {
                    return Err("data texture in colour slot");
                }
                palette(fmt, &package, stem, |offset, n| {
                    request(&mut input, &mut out, offset, n).map(Cow::Owned)
                })
            }) {
                Ok(record) => record,
                Err(message) if entry.kind == Kind::Image => {
                    return Err(io::Error::other(format!("{path}: {message}")));
                }
                Err(message) => {
                    errors.insert(key, message);
                    continue;
                }
            };
            match (entry.kind, record.input) {
                (Kind::Image, None) => {}
                (Kind::Texture, None) => {
                    if record.pixels.chunks_exact(4).any(|p| p[3] != 255) {
                        transparent.insert(key);
                    }
                }
                (Kind::Shader(_, expected), Some(actual)) if expected == actual => {}
                _ => return Err(io::Error::other("changed shader input")),
            }
            writeln!(
                out,
                r#"{{"asset":"{key:016x}","record":{}}}"#,
                record.header
            )?;
            out.write_all(&record.pixels)?;
        }
    }
    for (mesh, slots) in &plan.models {
        let result = plan.requirements(slots).and_then(|needed| {
            for key in needed {
                if let Some(&why) = errors.get(&key) {
                    return Err((key, why));
                }
            }
            for &key in slots {
                if transparent.contains(&key) && !plan.assets[&key].preview_alpha {
                    return Err((key, "direct alpha"));
                }
            }
            Ok(())
        });
        match result {
            Ok(()) => writeln!(out, r#"{{"model":"{mesh:016x}"}}"#)?,
            Err((key, why)) => writeln!(
                out,
                r#"{{"model":"{mesh:016x}","asset":"{key:016x}","error":{}}}"#,
                quoted(why)
            )?,
        }
    }
    out.flush()
}
pub fn export() -> io::Result<()> {
    run(io::stdin().lock(), io::stdout().lock())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_inputs_once_across_packages() {
        let t = registry::asset_id("B.Image");
        let s = registry::asset_id("A.Mask");
        let text = format!(
            "T\t{t:016x}\tB.Image\t{}\t1\t0\nS\t{s:016x}\tA.Mask\t{}\t2\t0\t{t:016x}\t-1\nM\t0000000000000003\t{s:016x},{s:016x}\nM\t0000000000000004\t{t:016x}",
            "a".repeat(64),
            "b".repeat(64)
        );
        let mut plan = Plan::parse(&text).unwrap();
        assert_eq!(plan.groups().len(), 2);
        assert_eq!(plan.groups().values().map(BTreeSet::len).sum::<usize>(), 2);
        plan.assets.get_mut(&t).unwrap().cached = true;
        assert_eq!(plan.groups().len(), 1);
        assert!(Plan::parse(&text.replace("B.Image", "B.Other")).is_err());
        assert!(Plan::parse(&format!("{text}\n{text}")).is_err());
    }
    #[test]
    fn unsupported_and_incomplete_models_never_request_a_package() {
        let t = registry::asset_id("B.Image");
        let text = format!(
            "T\t{t:016x}\tB.Image\t{}\t1\t0\nM\t0000000000000001\t{t:016x},0000000000000022",
            "b".repeat(64)
        );
        let mut data = (text.len() as u32).to_le_bytes().to_vec();
        data.extend(text.as_bytes());
        let mut out = Vec::new();
        run(&data[..], &mut out).unwrap();
        assert!(String::from_utf8(out).unwrap().contains("missing slot"));
        assert!(run(&[0xff; 4][..], Vec::new()).is_err());
        assert!(run(&data[..data.len() - 1], Vec::new()).is_err());
    }
}
