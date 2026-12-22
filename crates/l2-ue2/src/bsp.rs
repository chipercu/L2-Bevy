//! Verified Salvation level models. Offsets belong only to the pinned UNR revisions.
use super::{Package, Reader, Result, actor, parse};
use std::collections::{HashMap, HashSet};
type Point = [f64; 3];
pub struct Surface {
    pub key: String,
    pub material: i32,
    pub flags: u32,
    pub origin: Point,
    pub axes: [Point; 2],
}
pub struct Node {
    pub plane: [f64; 4],
    pub pair: [u8; 2],
    pub surface: usize,
    pub points: Vec<Point>,
    pub uv: Vec<[f64; 2]>,
}
pub struct Model {
    pub name: &'static str,
    pub nodes: Vec<Node>,
    pub surfaces: Vec<Surface>,
    pub names: Vec<String>,
}
fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or("unexpected BSP model layout")
}
fn scalar(r: &mut Reader) -> Result<f64> {
    let x = f32::from_bits(r.word()?);
    check(x.is_finite())?;
    Ok(x.into())
}
fn xyz(r: &mut Reader) -> Result<Point> {
    Ok([scalar(r)?, scalar(r)?, scalar(r)?])
}
fn plane(r: &mut Reader) -> Result<[f64; 4]> {
    let [x, y, z] = xyz(r)?;
    check(((x * x + y * y + z * z).sqrt() - 1.).abs() <= 1e-5)?;
    Ok([x, y, z, scalar(r)?])
}
fn table(r: &mut Reader, count: usize) -> Result<Vec<Point>> {
    check(r.compact()? == count as i32)?;
    (0..count).map(|_| xyz(r)).collect()
}
struct Section<'a> {
    vertices: &'a [u8],
    material: i32,
    nodes: u32,
}
pub fn model(bytes: &[u8], region: &str) -> Result<Model> {
    let (name, id, len, license, nv, np, nn, ns, pool_count, pool_end, section_start, count, end) =
        match region {
            "17_22" => (
                "Model400", 1133, 2663180, 37, 285, 4398, 2666, 1067, 58490, 527067, 610910, 59,
                1120687,
            ),
            "17_23" => (
                "Model5", 1681, 1351518, 23, 61, 93, 61, 39, 1010, 11288, 12906, 7, 21599,
            ),
            _ => return Err("unsupported BSP region"),
        };
    let pkg = parse(bytes)?;
    let e = pkg.exports.get(id - 1).ok_or("missing BSP model")?;
    check(
        pkg.version == 123 | (license << 16)
            && e.size == len
            && pkg.names[e.object.name] == name
            && pkg.path("", e.class)? == "Engine.Model",
    )?;
    let data = actor::body(bytes, e)?;
    let mut r = Reader::new(&data[42..]);
    let vectors = table(&mut r, nv)?;
    let positions = table(&mut r, np)?;
    check(r.compact()? == nn)?;
    let mut ranges = vec![];
    for _ in 0..nn {
        let p = plane(&mut r)?;
        r.take(9)?;
        let first = r.compact()? as usize;
        let surface = r.id(ns)?;
        for _ in 0..5 {
            r.compact()?;
        }
        r.take(32)?;
        let pair = r.take(2)?.try_into().unwrap();
        let size = r.take(1)?[0] as usize;
        r.take(8)?;
        let section = r.word()? as usize;
        let start = r.word()? as usize;
        r.take(4)?;
        ranges.push((p, first, surface, pair, size, section, start));
    }
    check(r.compact()? == ns as i32)?;
    let mut surfaces = vec![];
    let mut normals = vec![];
    for _ in 0..ns {
        let material = r.compact()?;
        let flags = r.word()?;
        let origin = positions[r.id(np)?];
        r.id(nv)?;
        let axes = [vectors[r.id(nv)?], vectors[r.id(nv)?]];
        let face = r.compact()?;
        let brush = r.compact()?;
        check(
            face >= 0
                && brush > 0
                && pkg.path(
                    "",
                    pkg.exports.get(brush as usize - 1).ok_or("brush")?.class,
                )? == "Engine.Brush",
        )?;
        normals.push(plane(&mut r)?);
        r.take(8)?;
        surfaces.push(Surface {
            key: format!("{brush}/{face}"),
            material,
            flags,
            origin,
            axes,
        });
    }
    check(r.compact()? == pool_count)?;
    let mut pool = vec![];
    for _ in 0..pool_count {
        pool.push(r.compact()? as usize);
        r.compact()?;
    }
    check(data.len() - r.remaining() == pool_end)?;
    let mut r = Reader::new(&data[section_start..end]);
    check(r.compact()? == count)?;
    let mut sections = vec![];
    for _ in 0..count {
        let n = r.compact()?;
        check(n > 0)?;
        let vertices = r.take(n as usize * 40)?;
        r.word()?;
        let material = r.compact()?;
        let nodes = r.word()?;
        r.take(8)?;
        sections.push(Section {
            vertices,
            material,
            nodes,
        })
    }
    check(r.remaining() == 0)?;
    let mut nodes = vec![];
    let mut live = HashSet::new();
    let mut used = vec![0; sections.len()];
    for (p, first, surface, pair, size, section, start) in ranges {
        let s = sections.get_mut(section).ok_or("invalid section")?;
        check(
            used[section] == start
                && s.nodes > 0
                && s.material == surfaces[surface].material
                && (0..3).map(|i| p[i] * normals[surface][i]).sum::<f64>() >= 0.99999,
        )?;
        s.nodes -= 1;
        used[section] += size;
        let mut points = vec![];
        let mut uv = vec![];
        for slot in first..first + size {
            check(live.insert(slot))?;
            let point = *positions
                .get(*pool.get(slot).ok_or("pool")?)
                .ok_or("point")?;
            let mut v = Reader::new(s.vertices.get(..40).ok_or("section extent")?);
            check(xyz(&mut v)? == point)?;
            v.take(8)?;
            // Uncharted surfaces contain non-finite UV data. Validate only selected charts.
            uv.push([
                f32::from_bits(v.word()?) as f64 * 512.,
                f32::from_bits(v.word()?) as f64 * 512.,
            ]);
            check(xyz(&mut v)? == p[..3])?;
            s.vertices = &s.vertices[40..];
            points.push(point);
        }
        nodes.push(Node {
            plane: p,
            pair,
            surface,
            points,
            uv,
        });
    }
    check(
        sections
            .iter()
            .all(|s| s.nodes == 0 && s.vertices.is_empty()),
    )?;
    let names = pkg
        .exports
        .iter()
        .map(|e| pkg.names[e.object.name].clone())
        .collect();
    Ok(Model {
        name,
        nodes,
        surfaces,
        names,
    })
}

pub struct Polygon {
    pub material: i32,
    pub name: String,
    pub flags: u32,
    pub origin: Option<Point>,
    pub axes: [Point; 2],
}
fn export<'a>(pkg: &Package, data: &'a [u8], id: i32, class: &str) -> Result<&'a [u8]> {
    let e = pkg
        .exports
        .get((id as usize).wrapping_sub(1))
        .ok_or("missing brush export")?;
    check(pkg.path("", e.class)? == class)?;
    actor::body(data, e)
}
fn brush_origin(base: Point, location: Option<Point>, pivot: Option<Point>) -> Option<Point> {
    location
        .zip(pivot)
        .map(|(a, b)| std::array::from_fn(|i| base[i] + (a[i] - b[i])))
}
#[test]
fn brush_translation_applies_pivot_once() {
    assert_eq!(
        brush_origin([7., 8., 9.], Some([-50., 30., 4.]), Some([1., -2., 4.])),
        Some([-44., 40., 9.])
    );
    assert_eq!(brush_origin([0.; 3], None, None), None);
}
pub fn polygons(
    bytes: &[u8],
    brushes: &HashSet<i32>,
    cap: &[f64],
) -> Result<HashMap<String, Polygon>> {
    let pkg = parse(bytes)?;
    check(pkg.version == 123 | (37 << 16))?;
    let mut result = HashMap::new();
    for &id in brushes {
        let body = export(&pkg, bytes, id, "Engine.Brush")?;
        let mut model = 0;
        let mut loc = None;
        let mut pivot = None;
        actor::tags(actor::frame(Reader::new(body))?, &pkg, true, |name, t| {
            let mut v = Reader::new(t.data);
            match name {
                "Location" => loc = Some(xyz(&mut v)?),
                "PrePivot" => pivot = Some(xyz(&mut v)?),
                "Brush" => model = v.compact()?,
                _ => (),
            }
            Ok(())
        })?;
        let m = export(&pkg, bytes, model, "Engine.Model")?;
        check(m.len() == 72)?;
        let polys = Reader::new(&m[55..]).compact()?;
        let mut r = Reader::new(export(&pkg, bytes, polys, "Engine.Polys")?);
        check(pkg.names[r.id(pkg.names.len())?] == "None")?;
        let n = r.word()?;
        check(n == r.word()? && n as usize <= r.remaining() / 62)?;
        for i in 0..n {
            let count = r.compact()?;
            check(count >= 3)?;
            let base = xyz(&mut r)?;
            xyz(&mut r)?;
            let axes = [xyz(&mut r)?, xyz(&mut r)?];
            for _ in 0..count {
                xyz(&mut r)?;
            }
            let flags = r.word()?;
            r.compact()?;
            let material = r.compact()?;
            for _ in 0..3 {
                r.compact()?;
            }
            scalar(&mut r)?;
            r.word()?;
            let name = if material == 0 {
                String::new()
            } else {
                pkg.path("", material)?
            };
            let origin = brush_origin(base, loc, pivot);
            result.insert(
                format!("{id}/{i}"),
                Polygon {
                    material,
                    flags,
                    name,
                    origin,
                    axes,
                },
            );
        }
        check(r.remaining() == 0)?;
        if id == 78 && n == 54 {
            check(cap.len() == 13 && cap[..2] == [78., 54.])?;
            let (a, b) = loc.zip(pivot).ok_or("missing cap transform")?;
            let material = cap[2] as i32;
            result.insert(
                "78/54".into(),
                Polygon {
                    material,
                    name: pkg.path("", material)?,
                    flags: cap[3] as u32,
                    origin: Some(std::array::from_fn(|i| cap[4 + i] + (a[i] - b[i]))),
                    axes: [
                        cap[7..10].try_into().unwrap(),
                        cap[10..].try_into().unwrap(),
                    ],
                },
            );
        }
    }
    Ok(result)
}
#[cfg(test)]
#[test]
fn invalid_model_and_truncated_vectors_fail() {
    assert!(model(&[], "17_22").is_err());
    assert!(model(&[], "23_17").is_err());
    assert!(xyz(&mut Reader::new(&[0; 11])).is_err());
    assert!(scalar(&mut Reader::new(&f32::NAN.to_le_bytes())).is_err());
}
