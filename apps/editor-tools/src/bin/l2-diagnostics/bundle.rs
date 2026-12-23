use super::*;
use l2_assets::hash;

// JSON.stringify writes integral coordinates without a decimal suffix and
// normalizes -0. Preserve signed zero in the binary geometry, before this pass.
fn normalize(value: &mut V) {
    match value {
        V::Array(v) => v.iter_mut().for_each(normalize),
        V::Object(v) => v.values_mut().for_each(normalize),
        V::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap();
            if x.fract() == 0. && x.abs() < 9.0e18 {
                *value = json!(x as i64);
            }
        }
        _ => {}
    }
}
pub fn pretty(mut value: V) -> R<Vec<u8>> {
    normalize(&mut value);
    // A pretty-printed array has one coordinate per line. ECMAScript uses
    // decimal notation down to 1e-6 inclusive, which affects manifest hashes.
    let mut result = String::new();
    for line in serde_json::to_string_pretty(&value)?.lines() {
        let token = line.trim().trim_end_matches(',');
        if token.contains("e-")
            && let Ok(x) = token.parse::<f64>()
            && x.abs() >= 1e-6
        {
            result.push_str(&line.replace(token, &x.to_string()));
        } else {
            result.push_str(line)
        }
        result.push('\n');
    }
    Ok(result.into_bytes())
}
pub fn prepare(map: &Path, policy: &V, out: &Path) -> R<()> {
    if out.try_exists()? {
        return Err("Destination exists".into());
    }
    let (sha, data, _) = l2_export::catalog::package(map)?;
    let b = bsp::bundle(
        &data,
        &sha,
        policy,
        map.file_stem().is_some_and(|s| s == "17_22"),
    )?;
    if hash(&fs::read(map)?)? != sha {
        return Err("Source changed".into());
    }
    let mut files = json!({});
    fs::create_dir(out)?;
    for (name, bytes) in [
        ("topology.json", pretty(b.topology)?),
        ("editable.json", pretty(b.report)?),
        ("audit.json", pretty(b.audit)?),
        ("geometry.bsp1", b.geometry),
        ("candidate.json", pretty(b.review)?),
        ("reviewed.bse1", b.overlay),
        ("operations.bin", b.ops),
        ("roles.review.json", pretty(b.roles)?),
    ] {
        put(out.join(name), &bytes)?;
        files[name] = json!({"sha256":hash(&bytes)?,"bytes":bytes.len()});
    }
    put(
        out.join("manifest.json"),
        &pretty(json!({"experimental":true,"sourceSha256":sha,"files":files}))?,
    )
}

#[test]
fn refuses_existing_destination_before_reading_source() {
    let existing = Path::new(env!("CARGO_MANIFEST_DIR"));
    let err = prepare(Path::new("missing.unr"), &V::Null, existing).unwrap_err();
    assert_eq!(err.to_string(), "Destination exists");
}
