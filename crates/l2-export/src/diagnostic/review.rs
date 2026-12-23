//! Explicit human decisions for BSP brush transforms and material bindings.
use super::*;
use l2_assets::hash;
use std::collections::BTreeSet;

pub fn template(report: &V, data: &[u8]) -> R<V> {
    check(geometry(report, None)? == data, "geometry mismatch")?;
    let mut refs = BTreeSet::new();
    let mut brushes = vec![];
    for b in rows(&report["brushes"])? {
        for p in rows(&b["polygons"])? {
            refs.insert(signed(&p["materialRef"])?);
        }
        let mut row = json!({"ref":b["ref"]});
        for (key, source) in [
            ("name", "name"),
            ("rawOperation", "csgOper"),
            ("sourceProperties", "sourceProperties"),
        ] {
            if let Some(v) = b.get(source) {
                row[key] = v.clone()
            }
        }
        row["operation"] = V::Null;
        row["affine"] = V::Null;
        brushes.push(row);
    }
    let materials = refs
        .into_iter()
        .map(|id| json!({"ref":id,"texture":null,"width":null,"height":null}))
        .collect::<Vec<_>>();
    Ok(
        json!({"geometrySha256":hash(data)?,"origin":[-81920,147456,0],"brushes":brushes,"materials":materials}),
    )
}
pub fn catalog(review: &V) -> R<Vec<u8>> {
    let materials = rows(&review["materials"])?;
    check(materials.len() <= 10000, "catalog limit")?;
    let mut seen = BTreeSet::new();
    let mut output = String::from("BMT1\n");
    for m in materials {
        let id = signed(&m["ref"])?;
        check(seen.insert(id), "duplicate material")?;
        if ["texture", "width", "height"]
            .iter()
            .all(|&k| m.get(k) == Some(&V::Null))
        {
            continue;
        }
        let (w, h) = (unsigned(&m["width"])?, unsigned(&m["height"])?);
        let path = m["texture"].as_str().ok_or("texture path")?;
        check(
            (1..=16384).contains(&w)
                && (1..=16384).contains(&h)
                && path.starts_with("world/bsp/textures/")
                && path.ends_with(".png")
                && path.split('/').all(|s| {
                    !matches!(s, "" | "." | "..")
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                }),
            "invalid material binding",
        )?;
        output.push_str(&format!("{id} {w} {h} {path}\n"));
    }
    Ok(output.into_bytes())
}
pub fn resolve(report: &V, data: &[u8], review: &V, experimental: bool) -> R<(Vec<u8>, Vec<u8>)> {
    check(
        experimental || review["experimental"] != true,
        "experimental review requires explicit opt-in",
    )?;
    check(geometry(report, None)? == data, "geometry mismatch")?;
    overlay(report, review, &hash(data)?)
}
pub(super) fn overlay(report: &V, review: &V, sha: &str) -> R<(Vec<u8>, Vec<u8>)> {
    check(review["geometrySha256"] == sha, "review digest mismatch")?;
    let source = rows(&report["brushes"])?;
    let brushes = rows(&review["brushes"])?;
    check(source.len() == brushes.len(), "incomplete review")?;
    let mut out = b"BSE1".to_vec();
    for i in (0..64).step_by(2) {
        out.push(u8::from_str_radix(&sha[i..i + 2], 16)?);
    }
    for x in vector::<3>(&review["origin"])? {
        out.extend(x.to_le_bytes())
    }
    out.extend((brushes.len() as u32).to_le_bytes());
    let mut ops = vec![];
    for (s, b) in source.iter().zip(brushes) {
        let id = signed(&b["ref"])?;
        check(s["ref"] == id, "brush order mismatch")?;
        let affine = vector::<12>(&b["affine"])?;
        let [a, c, d, e, f, g, h, j, k, ..] = affine;
        let det = a * (f * k - g * j) - c * (e * k - g * h) + d * (e * j - f * h);
        check(det.is_finite() && det != 0., "singular affine")?;
        ops.push(match b["operation"].as_str() {
            Some("union") => 0,
            Some("subtract") => 1,
            Some("intersect") => 2,
            _ => return Err("missing CSG decision".into()),
        });
        out.extend(id.to_le_bytes());
        for x in affine {
            out.extend(x.to_le_bytes())
        }
    }
    Ok((out, ops))
}

#[test]
fn explicit_order_transform_and_identity() -> R<()> {
    let mut report = fixture();
    report["brushes"].as_array_mut().unwrap().truncate(1);
    let data = geometry(&report, None)?;
    let mut r = template(&report, &data)?;
    assert!(resolve(&report, &data, &r, false).is_err());
    r["brushes"][0]["operation"] = json!("union");
    r["brushes"][0]["affine"] = json!([1, 0, 0, 0, 1, 0, 0, 0, 1, 10, 20, 30]);
    let (b, ops) = resolve(&report, &data, &r, false)?;
    assert_eq!(b.len(), 164);
    assert_eq!(f64::from_le_bytes(b[140..148].try_into()?), 10.);
    assert_eq!(ops, [0]);
    r["experimental"] = json!(true);
    assert!(resolve(&report, &data, &r, false).is_err());
    assert!(resolve(&report, &data, &r, true).is_ok());
    for (path, val) in [
        ("/geometrySha256", json!("0".repeat(64))),
        ("/brushes/0/ref", json!(8)),
        ("/brushes/0/affine/0", json!(0)),
        ("/brushes/0/operation", json!("unknown")),
    ] {
        let mut bad = r.clone();
        *bad.pointer_mut(path).unwrap() = val;
        assert!(resolve(&report, &data, &bad, true).is_err());
    }
    Ok(())
}
#[test]
fn reviewed_textures_stay_in_catalog() -> R<()> {
    let row = json!({"ref":-9,"width":4,"height":8,"texture":"world/bsp/textures/test.png"});
    let mut r = json!({"materials":[row]});
    assert_eq!(catalog(&r)?, b"BMT1\n-9 4 8 world/bsp/textures/test.png\n");
    assert!(catalog(&json!({"materials":[row,row]})).is_err());
    r["materials"][0]["texture"] = json!("world/bsp/textures/../other.png");
    assert!(catalog(&r).is_err());
    Ok(())
}
