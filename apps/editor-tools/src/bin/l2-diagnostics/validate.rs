//! Validate all four staged files before starting the diagnostic compiler.
use super::{R, V, bsp, hash, json};
use std::io::{BufRead, Read};
pub(super) const NAMES: [&str; 4] = [
    "editable.json",
    "geometry.bsp1",
    "reviewed.bse1",
    "operations.bin",
];
pub(super) fn check(files: [&[u8]; 4], manifest: &V) -> R<V> {
    let [editable, geometry, reviewed, ops] = files;
    if files.iter().any(|data| data.is_empty()) {
        return Err("Missing or empty BSP member".into());
    }
    let report: V = serde_json::from_slice(editable)?;
    bsp::geometry(&report, Some(geometry))?;
    let brushes = report["brushes"].as_array().ok_or("invalid brush list")?;
    let count = brushes.len();
    if reviewed.len() != 64 + 100 * count
        || !reviewed.starts_with(b"BSE1")
        || reviewed[60..64] != (count as u32).to_le_bytes()
    {
        return Err("Invalid BSE1 overlay layout/count".into());
    }
    let digest = hash(geometry)?;
    let actual = reviewed[4..36]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if actual != digest {
        return Err("BSE1 geometry digest mismatch".into());
    }
    if ops.len() != count {
        return Err("CSG operation count mismatch".into());
    }
    for (i, b) in brushes.iter().enumerate() {
        let at = 64 + i * 100;
        if b["ref"] != i32::from_le_bytes(reviewed[at..at + 4].try_into()?) {
            return Err(format!("BSE1 brush order mismatch at {i}").into());
        }
        if ops[i] > 2 {
            return Err(format!("Unsupported CSG operation at {i}").into());
        }
    }
    if !manifest.is_null() {
        if manifest["experimental"] != true || manifest["sourceSha256"] != report["sourceSha256"] {
            return Err("BSP manifest source mismatch".into());
        }
        for (name, data) in NAMES.into_iter().zip(files) {
            let entry = &manifest["files"][name];
            if entry["bytes"] != data.len() || entry["sha256"] != hash(data)? {
                return Err(format!("BSP manifest member mismatch: {name}").into());
            }
        }
    }
    Ok(json!({"brushes":count,"geometrySha256":digest,"experimental":!manifest.is_null()}))
}
pub fn run() -> R<()> {
    let mut input = std::io::stdin().lock();
    let mut header = String::new();
    input.read_line(&mut header)?;
    let (manifest, sizes): (V, [usize; 4]) = serde_json::from_str(&header)?;
    let mut data: [Vec<u8>; 4] = Default::default();
    for (chunk, size) in data.iter_mut().zip(sizes) {
        if size > 128 << 20 {
            return Err("BSP member size limit".into());
        }
        chunk.resize(size, 0);
        input.read_exact(chunk)?;
    }
    if input.read(&mut [0])? != 0 {
        return Err("unexpected BSP bytes".into());
    }
    println!("{}", check(data.each_ref().map(Vec::as_slice), &manifest)?);
    Ok(())
}

#[cfg(test)]
fn test_overlay(doc: &V, geometry: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let brushes = doc["brushes"].as_array().unwrap();
    let mut reviewed = vec![0; 64 + 100 * brushes.len()];
    reviewed[..4].copy_from_slice(b"BSE1");
    reviewed[60..64].copy_from_slice(&(brushes.len() as u32).to_le_bytes());
    let digest = hash(geometry).unwrap();
    for i in 0..32 {
        reviewed[i + 4] = u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16).unwrap()
    }
    for (i, b) in brushes.iter().enumerate() {
        let offset = 64 + 100 * i;
        reviewed[offset..offset + 4]
            .copy_from_slice(&(b["ref"].as_i64().unwrap() as i32).to_le_bytes())
    }
    let ops = vec![1; brushes.len()];
    (reviewed, ops)
}

#[test]
fn check_manifest_and_csg() {
    let doc = bsp::fixture();
    let editable = serde_json::to_vec(&doc).unwrap();
    let geometry = bsp::geometry(&doc, None).unwrap();
    let (reviewed, ops) = test_overlay(&doc, &geometry);
    let files: [&[u8]; 4] = [&editable, &geometry, &reviewed, &ops];
    assert!(check(files, &V::Null).is_ok());
    assert!(check(files, &json!({})).is_err());
    let invalid = vec![3; ops.len()];
    assert!(check([&editable, &geometry, &reviewed, &invalid], &V::Null).is_err());
}

#[test]
fn member_integrity() -> R<()> {
    let mut doc = bsp::fixture();
    doc["brushes"].as_array_mut().unwrap().truncate(1);
    doc["sourceSha256"] = json!(hash(b"synthetic UNR")?);
    let editable = serde_json::to_vec(&doc)?;
    let geometry = bsp::geometry(&doc, None)?;
    let (reviewed, ops) = test_overlay(&doc, &geometry);
    let files: [&[u8]; 4] = [&editable, &geometry, &reviewed, &ops];
    let mut manifest = json!({"experimental":true,"sourceSha256":doc["sourceSha256"],"files":{}});
    for (n, b) in NAMES.into_iter().zip(files) {
        manifest["files"][n] = json!({"bytes":b.len(),"sha256":hash(b)?})
    }
    assert_eq!(
        check(files, &manifest)?,
        json!({"brushes":1,"geometrySha256":hash(&geometry)?,"experimental":true})
    );
    assert_eq!(check(files, &V::Null)?["experimental"], false);
    for (i, offset) in [(1, 46), (2, 64), (2, 4), (3, 0)] {
        let mut changed = files[i].to_vec();
        changed[offset] ^= 5;
        let mut bad = files;
        bad[i] = &changed;
        assert!(check(bad, &V::Null).is_err())
    }
    let spaced = [editable.as_slice(), b" "].concat();
    assert!(check([&spaced, &geometry, &reviewed, &ops], &manifest).is_err());
    assert!(check([&editable, &geometry, &reviewed, &[]], &manifest).is_err());
    manifest["sourceSha256"] = json!(hash(b"changed")?);
    assert!(check(files, &manifest).is_err());
    Ok(())
}

#[cfg(windows)]
#[test]
fn review_origin_binding() -> R<()> {
    let mut doc = bsp::fixture();
    doc["brushes"].as_array_mut().unwrap().truncate(1);
    doc["sourceSha256"] = json!(hash(b"synthetic UNR")?);
    let geometry = bsp::geometry(&doc, None)?;
    let mut review = bsp::review::template(&doc, &geometry)?;
    review["origin"] = json!([2000, 3000, 4000]);
    review["brushes"][0]["affine"] = json!([1, 0, 0, 0, 1, 0, 0, 0, 1, 10, 20, 30]);
    assert!(bsp::review::resolve(&doc, &geometry, &review, false).is_err());
    review["brushes"][0]["operation"] = json!("union");
    let (reviewed, _) = bsp::review::resolve(&doc, &geometry, &review, false)?;
    for (i, n) in [2000f64, 3000., 4000.].iter().enumerate() {
        assert_eq!(reviewed[36 + i * 8..44 + i * 8], n.to_le_bytes())
    }
    for origin in [json!([1, 2]), json!([1, null, 3])] {
        review["origin"] = origin;
        assert!(bsp::review::resolve(&doc, &geometry, &review, false).is_err())
    }
    Ok(())
}
