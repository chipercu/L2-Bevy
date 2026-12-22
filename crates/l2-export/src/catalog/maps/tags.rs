//! Offline-only source evidence. Unknown payloads remain available verbatim.
use super::*;
use l2_ue2::Reader;
pub(super) fn hex(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        write!(s, "{b:02x}").unwrap()
    }
    s
}
fn payload(t: &inventory::Tag, names: &[String]) -> V {
    let raw = t.data;
    let unknown = || json!({"kind":"unsupported","reason":"unverified property layout"});
    let number = |x: f64| {
        if x.is_finite() {
            json!({"kind":"number","value":x})
        } else {
            json!({"kind":"unsupported","reason":"nonfinite number"})
        }
    };
    match (t.ty, raw.len()) {
        (1, 1) => json!({"kind":"byte","value":raw[0]}),
        (2, 4) => number(i32::from_le_bytes(raw.try_into().unwrap()) as f64),
        (3, 0) => json!({"kind":"boolean","value":t.flag}),
        (4, 4) => number(f32::from_le_bytes(raw.try_into().unwrap()) as f64),
        (5 | 6, _) => {
            let mut r = Reader::new(raw);
            match r.compact() {
                Ok(id) if r.remaining() == 0 && t.ty == 5 => json!({"kind":"object","ref":id}),
                Ok(id) if r.remaining() == 0 && id >= 0 && (id as usize) < names.len() => {
                    json!({"kind":"name","index":id,"value":names[id as usize]})
                }
                _ => unknown(),
            }
        }
        (10, _) if t.structure == Some("Matrix") => matrix(raw, names)
            .unwrap_or_else(|_| json!({"kind":"unsupported","reason":"unverified Matrix layout"})),
        (10, 4) if t.structure == Some("Color") => {
            json!({"kind":"color","b":raw[0],"g":raw[1],"r":raw[2],"a":raw[3]})
        }
        (10..=12, 12) if t.ty != 10 || matches!(t.structure, Some("Vector" | "Rotator")) => {
            let rot = t.ty == 12 || t.structure == Some("Rotator");
            let value = raw
                .chunks_exact(4)
                .map(|b| {
                    if rot {
                        i32::from_le_bytes(b.try_into().unwrap()) as f64
                    } else {
                        f32::from_le_bytes(b.try_into().unwrap()) as f64
                    }
                })
                .collect::<Vec<_>>();
            if value.iter().all(|x| x.is_finite()) {
                json!({"kind":if rot{"rotator"}else{"vector"},"value":value})
            } else {
                json!({"kind":"unsupported","reason":"nonfinite vector"})
            }
        }
        _ => unknown(),
    }
}
pub(super) fn decode(data: &[u8], frame: usize, names: &[String]) -> R<V> {
    let mut tags = vec![];
    inventory::diagnostic_tags(&data[frame..], names, |name, t| {
        tags.push(json!({"name":name,"type":t.ty,"info":t.info,"index":t.index,"structName":t.structure,"offset":t.offset,"rawHex":hex(t.data),"decoded":payload(&t,names)}));
        Ok(())
    })?;
    Ok(json!({"tags":tags,"frameHex":hex(&data[..frame])}))
}

// Only the four tagged planes are verified. Do not infer a transform convention.
fn matrix(raw: &[u8], names: &[String]) -> Result<V, &'static str> {
    let mut planes = json!({});
    inventory::diagnostic_tags(raw, names, |name, t| {
        if !matches!(name, "XPlane" | "YPlane" | "ZPlane" | "WPlane")
            || !planes[name].is_null()
            || t.structure != Some("Plane")
            || t.index.is_some()
        {
            return Err("matrix plane");
        }
        let mut plane = json!({});
        inventory::diagnostic_tags(t.data, names, |key, v| {
            if !matches!(key, "X" | "Y" | "Z" | "W")
                || !plane[key].is_null()
                || v.ty != 4
                || v.index.is_some()
            {
                return Err("plane component");
            }
            let n = f32::from_le_bytes(v.data.try_into().map_err(|_| "float extent")?);
            if !n.is_finite() {
                return Err("plane component");
            }
            plane[key] = json!(n as f64);
            Ok(())
        })?;
        if plane.as_object().unwrap().len() != 4 {
            return Err("plane extent");
        }
        planes[name] = plane;
        Ok(())
    })?;
    if planes.as_object().unwrap().len() != 4 {
        return Err("matrix extent");
    }
    Ok(json!({"kind":"matrix","planes":planes,"semantics":"source-components-only"}))
}
#[test]
fn raw_evidence_preserves_unknown_and_limits_nested_matrices() {
    let names = [
        "None", "Unknown", "Matrix", "Plane", "XPlane", "YPlane", "ZPlane", "WPlane", "X", "Y",
        "Z", "W",
    ]
    .map(String::from);
    let v = decode(&[129, 1, 9, 42, 0], 1, &names).unwrap();
    assert_eq!(v["tags"][0]["rawHex"], "2a");
    assert_eq!(v["tags"][0]["decoded"]["kind"], "unsupported");
    let mut data = vec![];
    for p in 4..8 {
        data.extend([p, 0x5a, 3, 25]);
        for k in 8..12 {
            data.extend([k, 0x24]);
            data.extend((k as f32).to_le_bytes())
        }
        data.push(0)
    }
    data.push(0);
    assert_eq!(
        matrix(&data, &names).unwrap()["planes"]["WPlane"]["W"],
        11.0
    );
    data[0] = 5;
    assert!(matrix(&data, &names).is_err());
}
