//! Experimental brush data for Salvation 123/37. No CSG or transform decisions.
use super::{Package, Reader, Result, actor, environment, parse};
use std::collections::HashSet;
type Point = [f64; 3];
pub struct Polygon {
    pub axes: [Point; 4],
    pub vertices: Vec<Point>,
    pub flags: u32,
    pub indexes: [i32; 5],
    pub tail_float: f64,
    pub tail_int: i32,
}
pub struct Property {
    pub name: String,
    pub ty: u8,
    pub structure: Option<String>,
    pub data: Vec<u8>,
    pub reference: Option<i32>,
    pub info: u8,
}
pub struct Scale {
    pub factors: Point,
    pub shear: f64,
    pub axis: u8,
}
pub struct Brush {
    pub id: usize,
    pub name: String,
    pub model: usize,
    pub polys: usize,
    pub polygons: Vec<Polygon>,
    pub frame: Vec<u8>,
    pub tags: Vec<Property>,
    pub location: Option<Point>,
    pub pivot: Option<Point>,
    pub main: Option<Scale>,
    pub post: Option<Scale>,
    pub csg: Option<u8>,
}
fn require(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or("invalid brush layout")
}
fn float(r: &mut Reader) -> Result<f64> {
    let f = f32::from_bits(r.word()?);
    require(f.is_finite())?;
    Ok(f.into())
}
fn point(r: &mut Reader) -> Result<Point> {
    Ok([float(r)?, float(r)?, float(r)?])
}
fn name<'a>(r: &mut Reader, p: &'a Package) -> Result<&'a str> {
    Ok(&p.names[r.id(p.names.len())?])
}
fn scale(p: &Package, t: &Property) -> Result<Scale> {
    require(t.ty == 10 && t.structure.as_deref() == Some("Scale"))?;
    let mut r = Reader::new(&t.data);
    require(name(&mut r, p)? == "Scale" && r.take(1)? == [0x3a] && name(&mut r, p)? == "Vector")?;
    let factors = point(&mut r)?;
    require(name(&mut r, p)? == "SheerRate" && r.take(1)? == [0x24])?;
    let shear = float(&mut r)?;
    require(name(&mut r, p)? == "SheerAxis" && r.take(1)? == [1])?;
    let axis = r.take(1)?[0];
    require(name(&mut r, p)? == "None" && r.remaining() == 0)?;
    Ok(Scale {
        factors,
        shear,
        axis,
    })
}
fn polys(p: &Package, mut r: Reader, budget: &mut usize) -> Result<Vec<Polygon>> {
    require(name(&mut r, p)? == "None")?;
    let n = r.word()? as usize;
    require(n == r.word()? as usize && (1..=100000).contains(&n) && n <= r.remaining() / 62)?;
    let mut rows = vec![];
    for _ in 0..n {
        let count = r.compact()? as usize;
        require((3..=4096).contains(&count))?;
        *budget = budget
            .checked_sub(12 + 24 * (4 + count))
            .ok_or("geometry limit")?;
        let axes = [
            point(&mut r)?,
            point(&mut r)?,
            point(&mut r)?,
            point(&mut r)?,
        ];
        let vertices = (0..count).map(|_| point(&mut r)).collect::<Result<_>>()?;
        let flags = r.word()?;
        let mut indexes = [0; 5];
        for v in &mut indexes {
            *v = r.compact()?;
        }
        rows.push(Polygon {
            axes,
            vertices,
            flags,
            indexes,
            tail_float: float(&mut r)?,
            tail_int: r.word()? as i32,
        });
    }
    require(r.remaining() == 0)?;
    Ok(rows)
}
fn export<'a>(p: &Package, data: &'a [u8], id: usize, class: &str) -> Result<&'a [u8]> {
    let e = p
        .exports
        .get(id.wrapping_sub(1))
        .ok_or("missing brush export")?;
    require(p.path("", e.class)? == class)?;
    actor::body(data, e)
}
fn read(p: &Package, data: &[u8], id: usize, budget: &mut usize) -> Result<Brush> {
    let body = export(p, data, id, "Engine.Brush")?;
    let r = actor::frame(Reader::new(body))?;
    let frame = body[..body.len() - r.remaining()].to_vec();
    let mut tags = vec![];
    let tail = actor::fields(r, p, |key, t| {
        require(t.index.is_none())?;
        let reference = if t.ty == 5 {
            let mut r = Reader::new(t.data);
            let x = r.compact()?;
            require(
                r.remaining() == 0 && x >= -(p.imports.len() as i32) && x <= p.exports.len() as i32,
            )?;
            Some(x)
        } else {
            None
        };
        tags.push(Property {
            name: key.to_owned(),
            ty: t.ty,
            info: t.info,
            structure: t.structure.map(str::to_owned),
            data: t.data.to_vec(),
            reference,
        });
        Ok(())
    })?;
    require(tail.is_empty())?;
    let one = |key: &str| -> Result<Option<&Property>> {
        let mut iter = tags.iter().filter(|t| t.name == key);
        let row = iter.next();
        require(iter.next().is_none())?;
        Ok(row)
    };
    let xyz = |k: &str| {
        one(k)?
            .map(|t| {
                require(
                    (t.ty == 11 || t.structure.as_deref() == Some("Vector")) && t.data.len() == 12,
                )?;
                point(&mut Reader::new(&t.data))
            })
            .transpose()
    };
    let location = xyz("Location")?;
    let pivot = xyz("PrePivot")?;
    one("Rotation")?;
    let main = one("MainScale")?.map(|t| scale(p, t)).transpose()?;
    let post = one("PostScale")?.map(|t| scale(p, t)).transpose()?;
    let csg = one("CsgOper")?
        .map(|t| -> Result<u8> {
            require(t.ty == 1 && t.data.len() == 1)?;
            Ok(t.data[0])
        })
        .transpose()?;
    let model = one("Brush")?
        .and_then(|t| t.reference)
        .ok_or("no brush model")? as usize;
    let m = export(p, data, model, "Engine.Model")?;
    require(m.len() == 72)?;
    let link = Reader::new(&m[55..]).compact()? as usize;
    let polygons = polys(
        p,
        Reader::new(export(p, data, link, "Engine.Polys")?),
        budget,
    )?;
    Ok(Brush {
        id,
        name: p.names[p.exports[id - 1].object.name].clone(),
        model,
        polys: link,
        polygons,
        frame,
        tags,
        location,
        pivot,
        main,
        post,
        csg,
    })
}
pub fn ordered(data: &[u8]) -> Result<Vec<Brush>> {
    let p = parse(data)?;
    ordered_package(&p, data)
}
fn ordered_package(p: &Package, data: &[u8]) -> Result<Vec<Brush>> {
    require(p.version == 123 | (37 << 16))?;
    let mut level = None;
    for e in &p.exports {
        if e.class != 0 && p.path("", e.class)? == "Engine.Level" {
            require(level.replace(e).is_none())?;
        }
    }
    let mut r = Reader::new(actor::body(data, level.ok_or("missing Level")?)?);
    require(name(&mut r, p)? == "None")?;
    environment::refs(&mut r, p.exports.len())?;
    let mut seen = HashSet::new();
    let mut models = HashSet::new();
    let mut out = vec![];
    let mut budget = 64usize << 20;
    for id in environment::refs(&mut r, p.exports.len())? {
        let e = &p.exports[id - 1];
        if e.class == 0 || p.path("", e.class)? != "Engine.Brush" {
            continue;
        }
        require(seen.insert(id) && out.len() < 10000)?;
        let b = read(p, data, id, &mut budget)?;
        require(models.insert(b.model))?;
        out.push(b);
    }
    require(!out.is_empty())?;
    Ok(out)
}
#[test]
fn invalid_coordinate_and_truncated_vector() {
    assert!(point(&mut Reader::new(&[0; 11])).is_err());
    assert!(float(&mut Reader::new(&f32::NAN.to_le_bytes())).is_err());
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Export, Import, Object};
    fn package() -> (Package, Vec<u8>) {
        let mut p = Package {
            version: 123 | (37 << 16),
            flags: 0,
            names: [
                "None",
                "Engine",
                "Level",
                "Brush",
                "Model",
                "Polys",
                "Flag",
                "Scale",
                "Vector",
                "SheerRate",
                "SheerAxis",
            ]
            .map(String::from)
            .to_vec(),
            imports: vec![],
            exports: vec![],
        };
        for name in 1..=5 {
            p.imports.push(Import {
                object: Object {
                    name,
                    outer: if name == 1 { 0 } else { -1 },
                },
                package: 1,
                class: 1,
            })
        }
        let mut data = vec![];
        let mut add = |class: i32, bytes: &[u8]| {
            p.exports.push(Export {
                object: Object {
                    name: (-class) as usize,
                    outer: 0,
                },
                class,
                base: 0,
                flags: 0,
                size: bytes.len() as i32,
                offset: data.len() as i32,
            });
            data.extend_from_slice(bytes)
        };
        let mut level = vec![0; 9];
        level.extend(2u32.to_le_bytes());
        level.extend(2u32.to_le_bytes());
        level.extend([3, 2]);
        add(-2, &level);
        for id in [4, 5] {
            let mut bytes = vec![0; 15];
            bytes.extend([3, 5, id, 6, 0x83, 0, 0]);
            add(-3, &bytes)
        }
        let mut model = [0; 72];
        model[55] = 6;
        add(-4, &model);
        add(-4, &model);
        let mut poly = vec![0];
        poly.extend(1u32.to_le_bytes());
        poly.extend(1u32.to_le_bytes());
        poly.push(3);
        poly.extend([0; 88]);
        poly.extend([0, 129, 0, 0, 129]);
        poly.extend([0; 8]);
        add(-5, &poly);
        (p, data)
    }
    #[test]
    fn signed_material_model_links_and_level_order() {
        let (mut p, mut data) = package();
        let brushes = ordered_package(&p, &data).unwrap();
        assert_eq!(brushes.iter().map(|b| b.id).collect::<Vec<_>>(), [3, 2]);
        let b = &brushes[0];
        assert_eq!((b.model, b.polys), (5, 6));
        assert_eq!(b.polygons[0].vertices.len(), 3);
        assert_eq!(b.polygons[0].indexes[1], -1);
        assert_eq!(b.tags[0].reference, Some(5));
        assert_eq!(b.tags[1].info, 0x83);
        data[18] = 3;
        assert!(ordered_package(&p, &data).is_err());
        data[18] = 2;
        let at = p.exports[4].offset as usize + 55;
        data[at] = 5;
        assert!(ordered_package(&p, &data).is_err());
        data[at] = 6;
        p.exports[5].size -= 1;
        assert!(ordered_package(&p, &data).is_err());
        data.push(0);
        p.exports[5].size += 2;
        assert!(ordered_package(&p, &data).is_err());
        p.exports[5].size -= 1;
        p.version = 123 | (23 << 16);
        assert!(ordered_package(&p, &data).is_err());
    }
    #[test]
    fn boolean_sizes_do_not_shift_model_reference() {
        for (info, body) in [
            (0x83, &[7][..]),
            (0x93, &[1, 2]),
            (0x23, &[1, 2, 3, 4]),
            (0xd3, &[3, 7, 8, 9]),
            (0xd3, &[0]),
        ] {
            let (mut p, mut data) = package();
            let offset = data.len();
            data.extend([0; 15]);
            data.extend([6, info]);
            data.extend(body);
            data.extend([3, 5, 4, 0]);
            p.exports[1].offset = offset as i32;
            let size = (data.len() - offset) as i32;
            p.exports[1].size = size;
            let b = read(&p, &data, 2, &mut 4096).unwrap();
            assert_eq!(b.tags[0].info, info);
            assert_eq!(b.tags[0].data, &body[usize::from(info == 0xd3)..]);
            assert_eq!(b.tags[1].reference, Some(4));
            for n in 1..size {
                p.exports[1].size = n;
                assert!(read(&p, &data, 2, &mut 4096).is_err())
            }
        }
    }
    #[test]
    fn exact_nested_scale() {
        let (p, _) = package();
        let mut bytes = vec![7, 0x3a, 8];
        for _ in 0..3 {
            bytes.extend(1f32.to_le_bytes())
        }
        bytes.extend([9, 0x24, 0, 0, 0, 0, 10, 1, 5, 0]);
        let mut prop = Property {
            name: "MainScale".into(),
            ty: 10,
            structure: Some("Scale".into()),
            data: bytes,
            reference: None,
            info: 10,
        };
        let s = scale(&p, &prop).unwrap();
        assert_eq!(s.factors, [1.; 3]);
        assert_eq!((s.shear, s.axis), (0., 5));
        prop.data.push(0);
        assert!(scale(&p, &prop).is_err())
    }
}
