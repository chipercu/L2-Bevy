//! Opt-in diagnostics for a fresh native compile with a reviewed cap.
//! Rebuild each classifier with an independent budget. Never alter the CSG groups.
use super::super::{brush::ResolvedBrush, polygon::Polygon, tree};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::Path,
};

type Loops = Vec<Vec<[f64; 3]>>;

pub(super) struct Trace {
    points: Vec<[f64; 3]>,
    last: BTreeMap<(i32, u32), Loops>,
    file: File,
    budget: usize,
    bytes: usize,
}

fn parse(data: &str) -> Result<(Vec<[f64; 3]>, BTreeMap<(i32, u32), Loops>), &'static str> {
    let mut points = Vec::new();
    let mut faces = BTreeMap::new();
    for line in data.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        match fields.as_slice() {
            ["point", x, y, z] if points.len() < 64 => {
                let mut p = [0.; 3];
                for (slot, value) in p.iter_mut().zip([x, y, z]) {
                    *slot = value.parse::<f64>().map_err(|_| "trace coordinate")?;
                    if !slot.is_finite() {
                        return Err("nonfinite trace coordinate");
                    }
                }
                points.push(p);
            }
            ["face", id, face] if faces.len() < 32 => {
                let key = (
                    id.parse::<i32>().map_err(|_| "trace brush")?,
                    face.parse::<u32>().map_err(|_| "trace face")?,
                );
                if key.0 <= 0 || faces.insert(key, Vec::new()).is_some() {
                    return Err("invalid trace key");
                }
            }
            _ => return Err("invalid trace request"),
        }
    }
    if points.is_empty() || faces.is_empty() {
        return Err("empty trace request");
    }
    Ok((points, faces))
}

impl Trace {
    pub(super) fn open(path: &Path) -> Result<Self, &'static str> {
        if fs::metadata(path).map_err(|_| "trace metadata")?.len() > 16384 {
            return Err("trace request too large");
        }
        let (points, last) = parse(&fs::read_to_string(path).map_err(|_| "trace read")?)?;
        let file = File::create_new(path.with_extension("jsonl")).map_err(|_| "trace create")?;
        Ok(Self {
            points,
            last,
            file,
            budget: 10_000_000,
            bytes: 16 * 1024 * 1024,
        })
    }

    pub(super) fn step(
        &mut self,
        b: &ResolvedBrush<'_>,
        groups: &[Vec<Polygon>],
        epsilon: f64,
    ) -> Result<(), &'static str> {
        let input = b.brush.transformed(b.transform, epsilon)?;
        let tree = tree::build(input.clone(), epsilon, 128, &mut self.budget)?
            .ok_or("empty trace tree")?;
        let mut hits = Vec::new();
        for &p in &self.points {
            hits.push(match tree.contains_point(p, epsilon, &mut self.budget)? {
                Some(true) => 1,
                Some(false) => 0,
                None => -1,
            });
        }
        let mut prepared = Vec::new();
        let mut changed = Vec::new();
        for (&(id, face), old) in &mut self.last {
            let matches =
                |p: &&Polygon| p.surface.brush_ref == id && p.surface.polygon_index == face;
            if b.brush.source_ref == id {
                let loops: Loops = input
                    .iter()
                    .filter(matches)
                    .map(|p| p.vertices.clone())
                    .collect();
                prepared.push(format!("[{id},{face},{loops:?}]"));
            }
            let loops: Loops = groups
                .iter()
                .flatten()
                .filter(matches)
                .map(|p| p.vertices.clone())
                .collect();
            if loops != *old {
                *old = loops;
                changed.push(format!("[{id},{face},{old:?}]"));
            }
        }
        let line = format!(
            r#"{{"order":{},"ref":{},"hits":{:?},"prepared":[{}],"changed":[{}]}}"#,
            b.brush.order_index,
            b.brush.source_ref,
            hits,
            prepared.join(","),
            changed.join(",")
        );
        self.bytes = self
            .bytes
            .checked_sub(line.len() + 1)
            .ok_or("trace output limit")?;
        writeln!(self.file, "{line}").map_err(|_| "trace write")
    }
}

#[test]
fn bounded_trace_request() {
    let (p, k) = parse("point 1 -2 3.5\r\nface 7 0\r\n").unwrap();
    assert_eq!(p, [[1., -2., 3.5]]);
    assert!(k.contains_key(&(7, 0)));
    for bad in [
        "",
        "point 1 2 3",
        "face 1 0\npoint NaN 1 2",
        "face 1 0\nface 1 0\npoint 1 2 3",
    ] {
        assert!(parse(bad).is_err());
    }
    assert!(parse(&("point 0 0 0\n".repeat(65) + "face 1 0")).is_err());
}
