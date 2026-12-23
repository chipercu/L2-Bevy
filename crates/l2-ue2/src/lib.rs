//! UE2 package tables for the local editor. Input is an in-memory package, never a filesystem path.
use std::fmt::Write as _;
use std::io::{self, Read, Write};

mod actor;
pub mod archive;
pub mod brush;
pub mod bsp;
pub mod environment;
pub mod fighter;
pub mod inventory;
pub mod lightmaps;
mod material_ir;
pub mod mesh;
pub mod registry;
pub mod terrain;
pub mod texture;

type Result<T> = std::result::Result<T, &'static str>;
const LIMIT: usize = 256 * 1024 * 1024;
const OUTPUT_LIMIT: usize = 32 * 1024 * 1024;
const HEADER: usize = 36;

pub struct Reader<'a> {
    data: &'a [u8],
}
impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }
    pub fn remaining(&self) -> usize {
        self.data.len()
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (value, rest) = self
            .data
            .split_at_checked(n)
            .ok_or("truncated package table")?;
        self.data = rest;
        Ok(value)
    }
    pub fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn peek_byte(&self) -> Option<u8> {
        self.data.first().copied()
    }
    pub fn compact(&mut self) -> Result<i32> {
        let first = self.take(1)?[0];
        let mut magnitude = i64::from(first & 63);
        if first & 64 != 0 {
            for i in 0..4 {
                let b = self.take(1)?[0];
                if i == 3 && b & 224 != 0 {
                    return Err("invalid compact index");
                }
                magnitude |= i64::from(b & 127) << (6 + 7 * i);
                if b & 128 == 0 {
                    break;
                }
            }
        }
        i32::try_from(if first & 128 != 0 {
            -magnitude
        } else {
            magnitude
        })
        .map_err(|_| "compact index overflow")
    }
    fn name(&mut self) -> Result<String> {
        let len = self.compact()?;
        let unit = if len < 0 { 2 } else { 1 };
        let n = len.unsigned_abs() as usize;
        if n == 0 || n > 65536 / unit {
            return Err("invalid name length");
        }
        let raw = self.take(n * unit)?;
        let (bytes, term) = raw.split_at(raw.len() - unit);
        if term.iter().any(|b| *b != 0) {
            return Err("unterminated name");
        }
        self.word()?;
        if unit == 1 {
            Ok(bytes.iter().map(|&b| char::from(b)).collect())
        } else {
            char::decode_utf16(
                bytes
                    .chunks_exact(2)
                    .map(|p| u16::from_le_bytes([p[0], p[1]])),
            )
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| "invalid UTF-16 name")
        }
    }
    fn id(&mut self, count: usize) -> Result<usize> {
        let n = self.compact()? as usize;
        if n >= count {
            return Err("invalid name index");
        }
        Ok(n)
    }
}

#[derive(Clone, Copy)]
struct Table {
    count: usize,
    start: usize,
}
pub struct Object {
    pub name: usize,
    pub outer: i32,
}
pub struct Import {
    pub object: Object,
    pub package: usize,
    pub class: usize,
}
pub struct Export {
    pub object: Object,
    pub class: i32,
    pub base: i32,
    pub flags: u32,
    pub size: i32,
    pub offset: i32,
}
pub struct Package {
    pub version: u32,
    pub flags: u32,
    pub names: Vec<String>,
    pub imports: Vec<Import>,
    pub exports: Vec<Export>,
}
use std::borrow::Cow;

// Buffered tools and the ranged reader share all table/extent validation.
pub fn parse(bytes: &[u8]) -> Result<Package> {
    parse_with(bytes.len(), |start, n| {
        Ok(Cow::Borrowed(&bytes[start..start + n]))
    })
}

fn parse_with<'a>(
    size: usize,
    mut read: impl FnMut(usize, usize) -> Result<Cow<'a, [u8]>>,
) -> Result<Package> {
    if !(HEADER..=LIMIT).contains(&size) {
        return Err("package size limit");
    }
    let package_size = size;
    let raw = read(0, HEADER)?;
    let mut header = Reader { data: &raw };
    if header.word()? != 0x9e2a83c1 {
        return Err("invalid package magic");
    }
    let version = header.word()?;
    if !(100..=150).contains(&(version & 65535)) {
        return Err("unsupported package version");
    }
    let flags = header.word()?;
    let mut tables = [Table { count: 0, start: 0 }; 3];
    for (t, error) in tables.iter_mut().zip([
        "invalid names table",
        "invalid exports table",
        "invalid imports table",
    ]) {
        t.count = header.word()? as usize;
        t.start = header.word()? as usize;
        if t.count > 1_000_000 || t.count != 0 && !(HEADER..size).contains(&t.start) {
            return Err(error);
        }
    }
    let mut table = |idx: usize| -> Result<Cow<'a, [u8]>> {
        let t = tables[idx];
        if t.count == 0 {
            return Ok(Cow::Borrowed(&[]));
        }
        let mut end = size;
        for (i, other) in tables.iter().enumerate() {
            if i == idx || other.count == 0 {
                continue;
            }
            if other.start == t.start {
                return Err("overlapping table starts");
            }
            if other.start > t.start {
                end = end.min(other.start);
            }
        }
        read(t.start, end - t.start)
    };
    let mut names = Vec::new();
    let block = table(0)?;
    let mut r = Reader { data: &block };
    for _ in 0..tables[0].count {
        names.push(r.name()?);
    }
    let mut imports = Vec::new();
    let block = table(2)?;
    let mut r = Reader { data: &block };
    for _ in 0..tables[2].count {
        let package = r.id(names.len())?;
        let class = r.id(names.len())?;
        let object = Object {
            outer: r.word()? as i32,
            name: r.id(names.len())?,
        };
        imports.push(Import {
            object,
            package,
            class,
        });
    }
    let mut exports = Vec::new();
    let block = table(1)?;
    let mut r = Reader { data: &block };
    for _ in 0..tables[1].count {
        let class = r.compact()?;
        let base = r.compact()?;
        let object = Object {
            outer: r.word()? as i32,
            name: r.id(names.len())?,
        };
        let flags = r.word()?;
        let size = r.compact()?;
        let offset = if size > 0 { r.compact()? } else { 0 };
        if size < 0
            || size > 0
                && (offset < HEADER as i32 || (offset as usize) + (size as usize) > package_size)
        {
            return Err("invalid export extent");
        }
        exports.push(Export {
            object,
            class,
            base,
            flags,
            size,
            offset,
        });
    }
    Ok(Package {
        version,
        flags,
        names,
        imports,
        exports,
    })
}

// The parent holds the verified file. No source path or file handle comes
// from the browser. Each request consumes exactly the announced byte count.
fn request(input: &mut impl Read, out: &mut impl Write, start: usize, n: usize) -> Result<Vec<u8>> {
    if n > 32 * 1024 * 1024 || start.checked_add(n).is_none_or(|v| v > LIMIT) {
        return Err("range limit");
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    writeln!(out, r#"{{"range":[{start},{n}]}}"#)
        .and_then(|_| out.flush())
        .map_err(|_| "range request")?;
    let mut data = vec![0; n];
    input.read_exact(&mut data).map_err(|_| "short range")?;
    Ok(data)
}

fn streamed(input: &mut impl Read, out: &mut impl Write, size: usize) -> Result<Package> {
    parse_with(size, |offset, n| {
        request(input, out, offset, n.min(4 * 1024 * 1024)).map(Cow::Owned)
    })
}
#[test]
fn ranges_reject_short_and_oversized_frames() {
    assert!(request(&mut &[0u8; 4][..], &mut Vec::new(), 0, 5).is_err());
    assert!(request(&mut io::empty(), &mut Vec::new(), 0, 33 * 1024 * 1024).is_err());
}

impl Package {
    pub fn path(&self, package: &str, mut id: i32) -> Result<String> {
        let mut seen = [0; 64];
        let mut nodes = [0; 64];
        let mut n = 0;
        let mut length = 0;
        loop {
            if n >= seen.len() || seen[..n].contains(&id) {
                return Err("outer cycle/depth");
            }
            let obj = if id > 0 {
                self.exports.get(id as usize - 1).map(|e| &e.object)
            } else if id < 0 {
                self.imports
                    .get(id.unsigned_abs() as usize - 1)
                    .map(|i| &i.object)
            } else {
                None
            }
            .ok_or("invalid object reference")?;
            seen[n] = id;
            nodes[n] = obj.name;
            n += 1;
            length += self.names.get(obj.name).ok_or("invalid name index")?.len() + 1;
            if length > 65536 {
                return Err("object path limit");
            }
            if obj.outer == 0 {
                break;
            }
            id = obj.outer;
        }
        let mut out = if id > 0 {
            package.to_owned()
        } else {
            String::new()
        };
        for &idx in nodes[..n].iter().rev() {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(&self.names[idx]);
        }
        Ok(out)
    }
}

/// Quote a package name for the editor JSON formats.
pub fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0'..='\u{1f}' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}
impl Package {
    fn json(&self, stem: &str) -> Result<String> {
        if stem.is_empty() || stem.len() > 512 {
            return Err("invalid package name");
        }
        let mut out = format!(
            r#"{{"version":{},"license":{},"flags":{},"nameCount":{},"imports":["#,
            self.version & 65535,
            self.version >> 16,
            self.flags,
            self.names.len()
        );
        for (index, row) in self.imports.iter().enumerate() {
            let id = -(index as i32) - 1;
            if index != 0 {
                out.push(',');
            }
            write!(
                out,
                r#"{{"ref":{id},"name":{},"outer":{},"classPackage":{},"className":{},"path":{}}}"#,
                quoted(&self.names[row.object.name]),
                row.object.outer,
                quoted(&self.names[row.package]),
                quoted(&self.names[row.class]),
                quoted(&self.path(stem, id)?)
            )
            .unwrap();
            if out.len() > OUTPUT_LIMIT {
                return Err("package report limit");
            }
        }
        out.push_str("],\"exports\":[");
        for (index, row) in self.exports.iter().enumerate() {
            let id = index as i32 + 1;
            if index != 0 {
                out.push(',');
            }
            let class = if row.class == 0 {
                quoted("Core.Class")
            } else {
                quoted(&self.path(stem, row.class)?)
            };
            let base = if row.base == 0 {
                String::from("null")
            } else {
                quoted(&self.path(stem, row.base)?)
            };
            write!(out,concat!(r#"{{"ref":{},"name":{},"outer":{},"classRef":{},"superRef":{},"flags":{},"size":{},"offset":{},"#,
                r#""path":{},"classPath":{},"superPath":{}}}"#),
                id,quoted(&self.names[row.object.name]),row.object.outer,row.class,row.base,row.flags,
                row.size,row.offset,quoted(&self.path(stem,id)?),class,base).unwrap();
            if out.len() > OUTPUT_LIMIT {
                return Err("package report limit");
            }
        }
        out.push_str("]}");
        Ok(out)
    }
}

impl Package {
    // Only resolve exact class matches. An inheritance claim requires the class registry.
    fn lookup(&self, stem: &str, path: &str, class: &str) -> Result<String> {
        let path = path.to_lowercase();
        let class = class.to_lowercase();
        let mut found = None;
        let mut matching_name = false;
        for (i, e) in self.exports.iter().enumerate() {
            let id = i as i32 + 1;
            if self.path(stem, id)?.to_lowercase() != path {
                continue;
            }
            matching_name = true;
            let actual = if e.class == 0 {
                "Core.Class".to_owned()
            } else {
                self.path(stem, e.class)?
            };
            if actual.to_lowercase() == class && found.replace(id).is_some() {
                return Ok(quoted("ambiguous-object"));
            }
        }
        let Some(id) = found else {
            return Ok(quoted(if matching_name {
                "unverified-class"
            } else {
                "missing-object"
            }));
        };
        Ok(id.to_string())
    }
}
fn read_input() -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}
pub fn inspect(stem: &str, lookup: &[String]) -> io::Result<()> {
    let bytes = read_input()?;
    let package = parse(&bytes).map_err(io::Error::other)?;
    let mut report = package.json(stem).map_err(io::Error::other)?;
    match lookup {
        [] => {}
        [path, class] => {
            let result = package
                .lookup(stem, path, class)
                .map_err(io::Error::other)?;
            report.pop();
            write!(report, ",\"lookup\":{result}}}").unwrap();
        }
        _ => return Err(io::Error::other("Unexpected lookup arguments")),
    }
    io::stdout().lock().write_all(report.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut b = vec![0; HEADER];
        for (i, v) in [0x9e2a83c1u32, 123 | (37 << 16), 0, 2, 36, 1, 60, 1, 53]
            .into_iter()
            .enumerate()
        {
            b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        // Two names in different encodings, one import, one export.
        b.extend([
            3, b'A', b'B', 0, 0, 0, 0, 0, 0x82, 0x14, 0x04, 0, 0, 0, 0, 0, 0,
        ]);
        b.extend([0, 1, 0, 0, 0, 0, 0]);
        b.extend([0x81, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]);
        b
    }

    #[test]
    fn paths_are_signed_and_output_is_escaped() {
        let bytes = sample();
        let pkg = parse(&bytes).unwrap();
        assert_eq!(pkg.path("P", -1).unwrap(), "AB");
        assert_eq!(pkg.path("P", 1).unwrap(), "P.Д");
        assert!(pkg.json("P").unwrap().contains(r#""classPath":"AB""#));
        assert_eq!(quoted("a\t\"\\b"), r#""a\u0009\"\\b""#);
        for end in 0..bytes.len() {
            assert!(parse(&bytes[..end]).is_err());
        }
    }
    #[test]
    fn invalid_extents_names_and_references_fail() {
        let mut b = sample();
        b[24] = 53;
        assert_eq!(parse(&b).err(), Some("overlapping table starts"));
        let mut b = sample();
        b[39] = 1;
        assert_eq!(parse(&b).err(), Some("unterminated name"));
        let mut b = sample();
        b[66] = 2;
        assert_eq!(parse(&b).err(), Some("invalid name index"));
        let mut b = sample();
        b[71] = 1;
        b.push(1);
        assert_eq!(parse(&b).err(), Some("invalid export extent"));
        let mut b = sample();
        b[62] = 1;
        assert_eq!(
            parse(&b).unwrap().json("P").err(),
            Some("outer cycle/depth")
        );
        let mut b = sample();
        b[60] = 0x82;
        assert_eq!(
            parse(&b).unwrap().json("P").err(),
            Some("invalid object reference")
        );
    }
    #[test]
    fn lookup_is_exact_and_unambiguous() {
        let bytes = sample();
        let mut pkg = parse(&bytes).unwrap();
        assert_eq!(pkg.lookup("P", "p.д", "ab").unwrap(), "1");
        assert_eq!(
            pkg.lookup("P", "p.д", "Other").unwrap(),
            quoted("unverified-class")
        );
        assert_eq!(
            pkg.lookup("P", "p.unknown", "AB").unwrap(),
            quoted("missing-object")
        );
        let mut other = parse(&bytes).unwrap();
        pkg.exports.append(&mut other.exports);
        assert_eq!(
            pkg.lookup("P", "p.д", "AB").unwrap(),
            quoted("ambiguous-object")
        );
        pkg.exports[1].class = 0;
        assert_eq!(pkg.lookup("P", "P.Д", "AB").unwrap(), "1");
        assert_eq!(pkg.lookup("P", "P.Д", "Core.Class").unwrap(), "2");
    }
    #[test]
    fn compact_limits() {
        assert_eq!(
            Reader {
                data: &[0xc0, 0x80, 0x80, 0x80, 16]
            }
            .compact(),
            Ok(i32::MIN)
        );
        assert_eq!(
            Reader {
                data: &[0x40, 0x80, 0x80, 0x80, 16]
            }
            .compact()
            .err(),
            Some("compact index overflow")
        );
        assert!(
            Reader {
                data: &[0x40, 0x80, 0x80, 0x80, 32]
            }
            .compact()
            .is_err()
        );
    }
}

pub mod material_attributes;
