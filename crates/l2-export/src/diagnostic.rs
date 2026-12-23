//! Offline BSP1 interchange. Coordinates are source units, never renderer axes.
use serde_json::{Value as V, json};
use std::collections::{HashMap, HashSet};
#[cfg(windows)]
mod prepare;
#[cfg(windows)]
pub mod review;
#[cfg(windows)]
pub use prepare::{bundle, role_candidate, roles};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn check(ok: bool, err: &str) -> R<()> {
    if !ok {
        return Err(err.to_owned().into());
    }
    Ok(())
}
fn rows(v: &V) -> R<&Vec<V>> {
    v.as_array().ok_or("expected array".into())
}
fn signed(v: &V) -> R<i32> {
    Ok(v.as_i64().ok_or("integer")?.try_into()?)
}
fn unsigned(v: &V) -> R<u32> {
    Ok(v.as_u64().ok_or("unsigned integer")?.try_into()?)
}
fn vector<const N: usize>(v: &V) -> R<[f64; N]> {
    let values = rows(v)?;
    check(values.len() == N, "invalid vector")?;
    let mut result = [0.; N];
    for (x, v) in result.iter_mut().zip(values) {
        *x = v.as_f64().ok_or("non-numeric coordinate")?;
    }
    Ok(result)
}
pub fn geometry(doc: &V, reference: Option<&[u8]>) -> R<Vec<u8>> {
    let brushes = rows(&doc["brushes"])?;
    check(
        doc["schemaVersion"] == 1
            && doc["complete"] == true
            && doc["coordinateSystem"] == "UE source units"
            && (1..=10000).contains(&brushes.len()),
        "Invalid BSP report",
    )?;
    let mut bytes = b"BSP1".to_vec();
    bytes.extend((brushes.len() as u32).to_le_bytes());
    let mut seen = HashSet::new();
    let mut previous = None;
    for b in brushes {
        let id = signed(&b["ref"])?;
        let index = unsigned(&b["orderIndex"])?;
        let polygons = rows(&b["polygons"])?;
        check(
            id > 0
                && seen.insert(id)
                && previous.is_none_or(|v| index > v)
                && (1..=100000).contains(&polygons.len()),
            "invalid brush",
        )?;
        previous = Some(index);
        let op = b.get("csgOper").ok_or("missing CSG")?;
        bytes.extend(id.to_le_bytes());
        bytes.extend(index.to_le_bytes());
        bytes.extend(u32::from(!op.is_null()).to_le_bytes());
        bytes.extend(if op.is_null() { 0 } else { signed(op)? }.to_le_bytes());
        bytes.extend((polygons.len() as u32).to_le_bytes());
        for p in polygons {
            let vertices = rows(&p["vertices"])?;
            check((3..=4096).contains(&vertices.len()), "invalid polygon")?;
            bytes.extend(signed(&p["materialRef"])?.to_le_bytes());
            bytes.extend(unsigned(&p["flags"])?.to_le_bytes());
            bytes.extend((vertices.len() as u32).to_le_bytes());
            for v in ["base", "normal", "textureU", "textureV"]
                .map(|k| &p[k])
                .into_iter()
                .chain(vertices)
            {
                for mut x in vector::<3>(v)? {
                    // JSON loses negative zero. Preserve its sign only at known coordinate offsets.
                    if x == 0.
                        && reference.is_some_and(|data| {
                            data.get(bytes.len()..bytes.len() + 8) == Some(&(-0.0f64).to_le_bytes())
                        })
                    {
                        x = -0.;
                    }
                    bytes.extend(x.to_le_bytes());
                }
            }
            check(bytes.len() <= 64 << 20, "geometry limit")?;
        }
    }
    check(reference.is_none_or(|r| r == bytes), "geometry mismatch")?;
    Ok(bytes)
}
pub fn topology(brushes: &[V]) -> R<V> {
    let mut counts = json!({});
    let mut result = vec![];
    for b in brushes {
        let mut edges = HashMap::new();
        let mut degenerate = 0;
        let polygons = rows(&b["polygons"])?;
        for p in polygons {
            let vs = rows(&p["vertices"])?
                .iter()
                .map(|v| Ok(vector::<3>(v)?.map(|x| if x == 0. { 0 } else { x.to_bits() })))
                .collect::<R<Vec<_>>>()?;
            check(vs.len() >= 3, "invalid polygon")?;
            for (&a, &b) in vs.iter().zip(vs.iter().cycle().skip(1)) {
                if a == b {
                    degenerate += 1
                }
                *edges.entry((a, b)).or_insert(0) += 1;
            }
        }
        let mut duplicate = 0;
        let mut unmatched = 0;
        for (&(a, b), n) in &edges {
            if *n != 1 {
                duplicate += 1
            }
            if edges.get(&(b, a)) != Some(n) {
                unmatched += 1
            }
        }
        let class = if polygons.len() == 1 {
            "single-surface"
        } else if !edges.is_empty() && degenerate + unmatched + duplicate == 0 {
            "closed-edge-candidate"
        } else {
            "requires-review"
        };
        counts[class] = json!(counts[class].as_u64().unwrap_or(0) + 1);
        result.push(json!({"ref":b["ref"],"orderIndex":b["orderIndex"],"rawOperation":b["csgOper"],"polygonCount":polygons.len(),"degenerate":degenerate,"unmatched":unmatched,"duplicate":duplicate,"classification":class}));
    }
    Ok(json!({"exactEdges":true,"solidValidityVerified":false,"counts":counts,"rows":result}))
}
pub fn fixture() -> V {
    let polygon = |id: i32| json!({"materialRef":id,"flags":4,"base":[0,0,0],"normal":[0,0,1],"textureU":[1,0,0],"textureV":[0,1,0],"vertices":[[0,0,0],[1,0,0],[0,1,0]]});
    json!({"schemaVersion":1,"complete":true,"coordinateSystem":"UE source units","brushes":[{"ref":7,"orderIndex":0,"csgOper":2,"polygons":[polygon(-9)]},{"ref":8,"orderIndex":3,"csgOper":null,"polygons":[polygon(-10)]}]})
}
#[test]
fn strict_geometry_except_signed_zero() {
    let mut doc = fixture();
    let mut b = geometry(&doc, None).unwrap();
    assert_eq!(b.len(), 408);
    b[47] = 128;
    assert!(geometry(&doc, Some(&b)).is_ok());
    b[46] = 1;
    assert!(geometry(&doc, Some(&b)).is_err());
    doc["brushes"][1]["ref"] = json!(7);
    assert!(geometry(&doc, None).is_err());
}
#[test]
fn counts_directed_edges() {
    let doc = fixture();
    let rows = topology(rows(&doc["brushes"]).unwrap()).unwrap();
    assert_eq!(rows["counts"]["single-surface"], 2);
    assert_eq!(rows["rows"][0]["unmatched"], 3);
}

#[test]
fn topology_distinguishes_open_duplicate_and_closed_shells() {
    let points = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]];
    let mut faces: Vec<_> = [[0usize, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]]
        .map(|ids| json!({"vertices":ids.map(|i|points[i])}))
        .to_vec();
    let classify = |faces: &[V]| topology(&[json!({"ref":1,"polygons":faces})]).unwrap();
    assert_eq!(classify(&faces)["counts"]["closed-edge-candidate"], 1);
    assert_eq!(
        classify(&faces[..3])["rows"][0]["classification"],
        "requires-review"
    );
    assert_eq!(
        classify(&faces[..1])["rows"][0]["classification"],
        "single-surface"
    );
    faces.push(faces[0].clone());
    assert_eq!(
        classify(&faces)["rows"][0]["classification"],
        "requires-review"
    )
}
