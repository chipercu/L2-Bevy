//! Resolve USX mesh exports and signed material references within one package.
use super::actor::{body, tags};
use super::{Package, Reader, Result, parse};

pub struct Source<'a> {
    data: &'a [u8],
    table: Package,
    stem: &'a str,
}

pub struct Material {
    pub reference: Option<i32>,
    pub path: Option<String>,
}

pub struct Mesh<'a> {
    pub path: String,
    pub slots: Vec<Material>,
    pub size: usize,
    pub native: &'a [u8],
}

fn supported(version: u32) -> bool {
    matches!(
        (version & 65535, version >> 16),
        (118, 0 | 11)
            | (123, 12 | 14..=16 | 18..=20 | 22 | 23 | 25 | 28 | 31 | 33 | 35..=37)
            | (125, 38 | 39)
            | (127 | 128, 39)
            | (130..=132, 40)
    )
}

impl<'a> Source<'a> {
    pub fn new(data: &'a [u8], stem: &'a str) -> Result<Self> {
        Ok(Self {
            data,
            table: parse(data)?,
            stem,
        })
    }

    fn slots(&self, data: &[u8]) -> Result<Vec<Material>> {
        let p = &self.table;
        let mut r = Reader::new(data);
        let count = r.compact()?;
        if !(1..=1024).contains(&count) {
            return Err("material count");
        }
        let mut slots = Vec::new();
        for _ in 0..count {
            let mut reference = None;
            r.data = tags(Reader::new(r.data), p, true, |name, tag| {
                if name == "Material" {
                    let mut value = Reader::new(tag.data);
                    if tag.ty != 5
                        || reference.replace(value.compact()?).is_some()
                        || value.remaining() != 0
                    {
                        return Err("material link");
                    }
                }
                Ok(())
            })?;
            let path = match reference {
                Some(id) if id != 0 => Some(p.path(self.stem, id)?),
                _ => None,
            };
            slots.push(Material { reference, path });
        }
        if r.remaining() != 0 {
            return Err("material extent");
        }
        Ok(slots)
    }

    pub fn references(&self) -> Result<Vec<i32>> {
        let mut result = vec![];
        for (i, e) in self.table.exports.iter().enumerate() {
            if e.class != 0 && self.table.path(self.stem, e.class)? == "Engine.StaticMesh" {
                result.push((i + 1) as i32);
            }
        }
        Ok(result)
    }

    pub fn check_model(&self, id: i32) -> Result<()> {
        if id == 0 {
            return Ok(());
        }
        let export = self
            .table
            .exports
            .get((id as usize).wrapping_sub(1))
            .ok_or("model reference")?;
        if self.table.path(self.stem, export.class)? != "Engine.Model" {
            return Err("model reference class");
        }
        Ok(())
    }

    pub fn mesh(&self, reference: i32) -> Result<Mesh<'a>> {
        let p = &self.table;
        if !supported(p.version) {
            return Err("version");
        }
        let e = p
            .exports
            .get((reference as usize).wrapping_sub(1))
            .ok_or("export")?;
        if e.size > 64 * 1024 * 1024 || p.path(self.stem, e.class)? != "Engine.StaticMesh" {
            return Err("export");
        }
        let data = body(self.data, e)?;
        let mut materials = None;
        let native = tags(Reader::new(data), p, true, |name, tag| {
            if name == "Materials" && (tag.ty != 9 || materials.replace(tag.data).is_some()) {
                return Err("Materials");
            }
            Ok(())
        })?;
        Ok(Mesh {
            path: p.path(self.stem, reference)?,
            slots: self.slots(materials.ok_or("Materials")?)?,
            size: data.len(),
            native,
        })
    }
}

#[test]
fn only_measured_version_pairs() {
    assert!(supported(123 | 37 << 16));
    assert!(!supported(123));
    assert!(!supported(129 | 40 << 16));
}
