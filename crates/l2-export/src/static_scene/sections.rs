//! Resolve SUR1/2/3 records using only populated L2M1 ranges.
use super::*;
fn put_hash(dst: &mut [u8], s: &str) -> R<()> {
    for (i, b) in dst.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16)?
    }
    Ok(())
}
fn floats(dst: &mut [u8], v: &V) -> R<()> {
    let values = array(v)?;
    check(values.len() * 4 == dst.len())?;
    for (p, f) in dst.chunks_exact_mut(4).zip(values) {
        let n = f.as_f64().ok_or("profile")? as f32;
        check(n.is_finite())?;
        p.copy_from_slice(&n.to_le_bytes())
    }
    Ok(())
}
fn mode(root: &Path, s: &V, record: &mut [u8]) -> R<u32> {
    let preview = s["preview"].as_str();
    if s["material"].is_null() {
        check(s["id"] == s["texture"])?;
        return match preview {
            None | Some("textureRgb") => Ok(0),
            Some("textureAlpha") => Ok(257),
            Some("textureCutout") => Ok(1 + if s["alphaRef"].is_null() {
                128
            } else {
                u8::try_from(num(&s["alphaRef"])?)? as u32
            }),
            _ => Err("texture preview".into()),
        };
    }
    let d: V = serde_json::from_slice(&read(
        root,
        "materials",
        hex(&s["material"], 64)?,
        "json",
        4096,
    )?)?;
    check(d["schema"] == 1 && d["texture"] == s["texture"])?;
    let kind = d["type"].as_str().ok_or("type")?;
    if kind == "mask" {
        check(preview.is_none() && d["doubleSided"] == true)?;
        return Ok(u8::try_from(num(&d["alphaRef"])?)? as u32 + 1);
    }
    check(preview == Some(kind))?;
    if kind == "layerPreview" {
        check(s["mode"] == d["mode"])?;
        if d["mode"] == "glow" {
            let fallback = serde_json::json!([1, 1, 1, 0, 1, 1, 1, 0]);
            let fade = d.get("fade").unwrap_or(&fallback);
            for (i, f) in array(fade)?.iter().enumerate() {
                let f = f.as_f64().ok_or("fade")?;
                check(if i == 7 {
                    f.abs() <= 64.
                } else {
                    f >= 0. && f <= if i == 3 { 50. } else { 1. }
                })?
            }
            let effect = if d.get("fade").is_some() { 2 } else { 1 };
            floats(
                &mut record[44..92],
                &serde_json::json!([0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0]),
            )?;
            floats(&mut record[92..124], fade)?;
            floats(
                &mut record[124..156],
                &serde_json::json!([1, 0, effect, 0, 0, 0, 3, 0.5]),
            )?;
            return Ok(258);
        }
        check(d.get("fade").is_none())?;
        return match d["mode"].as_str() {
            Some("opaque") => Ok(0),
            Some("blend") => Ok(257),
            Some("cutout") => Ok(129),
            _ => Err("layer preview".into()),
        };
    }
    check(d["twoSided"].is_boolean() || d["twoSided"].is_null())?;
    if kind == "finalBlend" {
        return match (num(&d["frame"])?, d["mode"].as_str()) {
            (0, Some("opaque")) => Ok(0),
            (2, Some("alpha")) => Ok(257),
            (8, Some("add")) => Ok(258),
            _ => Err("frame blend".into()),
        };
    }
    check(
        matches!(
            kind,
            "diffusePreview" | "litDiffusePreview" | "opacityPreview"
        ) && (d["outputBlending"].is_null() || d["outputBlending"] == 1),
    )?;
    Ok(if d["outputBlending"] == 1 {
        129
    } else if kind == "opacityPreview" {
        257
    } else {
        0
    })
}
fn channel(local: &V, sets: usize) -> R<u8> {
    let [a, b, m] = ["uvChannel", "secondaryUV", "maskUV"].map(|k| &local[k]);
    let n = |v: &V| -> R<u8> {
        if v.is_null() {
            return Ok(0);
        }
        let x = num(v)?;
        check(x < sets)?;
        Ok(x as u8)
    };
    let kind = local["layers"][0].as_i64();
    check(
        !b.is_null() == matches!(kind, Some(-8 | -9 | -10 | -17 | -18 | -22))
            && (b.is_null() || n(a)? != n(b)? || !m.is_null()),
    )?;
    check(!m.is_null() == (kind == Some(-9) && local["layers"][3] == 2))?;
    Ok(n(a)? + 4 * n(b)? + 16 * n(m)?)
}
pub(super) fn packet(
    root: &Path,
    m: &V,
    data: &[u8],
    maps: &mut BTreeMap<String, &'static str>,
    colors: impl FnOnce(&str) -> R<Vec<u8>>,
) -> R<Vec<u8>> {
    let game = &m["game"];
    check(data.len() >= 48 && data.len() == num(&game["bytes"])? && data.starts_with(b"L2M1"))?;
    let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    let id = |i: usize| {
        format!(
            "{:016x}",
            u64::from_le_bytes(data[i..i + 8].try_into().unwrap())
        )
    };
    let (n, count, slots) = (word(12), word(16), word(20));
    let sets = m.get("uvSets").map(num).transpose()?.unwrap_or(1);
    check(
        id(4) == m["assetId"]
            && n == num(&m["vertices"])?
            && Some(count) == num(&m["triangles"])?.checked_mul(3)
            && (1..=1024).contains(&slots)
            && (1..=4).contains(&sets),
    )?;
    let bin = 48 + 24 * slots;
    let end = bin + 32 * n + count.div_ceil(2) * 4;
    check(end + (sets - 1) * 8 * n == data.len())?;
    for i in [24, 28, 32] {
        let a = f32::from_bits(word(i) as u32);
        let b = f32::from_bits(word(i + 12) as u32);
        check(a.is_finite() && b.is_finite() && a <= b)?
    }
    let mut out = data[12..20].to_vec();
    out.resize(20, 0);
    out.extend(&data[bin..end]);
    if game["billboard"] == true {
        out.extend(b"BB01")
    }
    let overrides = &m["overrides"];
    let custom = overrides.is_object() || game["partial"] == true;
    let mut saved = HashMap::new();
    if let Some(surfaces) = game["surfaces"].as_array() {
        for s in surfaces {
            check(saved.insert(num(&s["slot"])?, s).is_none())?
        }
    }
    let mut ranges = vec![];
    let mut total = 0;
    for i in 0..slots {
        let at = 48 + 24 * i;
        let length = word(at + 8);
        check(word(at) == i && word(at + 12) <= 1 && length % 3 == 0)?;
        if length == 0 {
            continue;
        }
        check(word(at + 4) == total)?;
        total += length;
        let local = &overrides[i.to_string()];
        let s = if local.is_null() {
            saved.remove(&i).unwrap_or(&V::Null)
        } else {
            &V::Null
        };
        ranges.push((at, s, local));
    }
    check(total == count)?;
    if !custom && game["surfaces"].is_null() {
        return Ok(out);
    }
    check(!ranges.is_empty() && (custom || saved.is_empty()))?;
    if overrides.as_object().is_some_and(|o| {
        o.values().any(|s| {
            matches!(
                s["layers"][0].as_i64(),
                Some(-4 | -7 | -10 | -15 | -16 | -17)
            )
        })
    }) {
        let digest = hex(&game["colors"], 64)?;
        let bgra = colors(digest)?;
        check(bgra.len() == 4 * n && hash(&bgra)? == digest)?;
        out.extend(b"VC01");
        out.extend(bgra);
    }
    let mut used = BTreeSet::new();
    let mut channels = vec![];
    let mut stride = 44;
    for (_, s, local) in &ranges {
        let c = channel(local, sets)?;
        used.extend(
            [c & 3, (c >> 2) & 3, c >> 4]
                .into_iter()
                .filter(|v| *v != 0),
        );
        channels.push(c);
        if !s["animation"].is_null() || !local["animation"].is_null() || !local["layers"].is_null()
        {
            stride = 204
        } else if !local["profile"].is_null() || s["mode"] == "glow" {
            stride = stride.max(188)
        }
    }
    if !used.is_empty() {
        out.extend(b"UV01");
        out.extend((channels.len() as u16).to_le_bytes());
        out.extend(channels);
        for k in used {
            let from = end + (k as usize - 1) * 8 * n;
            out.extend(&data[from..from + 8 * n])
        }
    }
    out.extend(match stride {
        44 => b"SUR1",
        188 => b"SUR2",
        _ => b"SUR3",
    });
    for (at, s, local) in ranges {
        let pos = out.len();
        out.resize(pos + stride, 0);
        let record = &mut out[pos..];
        record[..8].copy_from_slice(&data[at + 4..at + 12]);
        let custom_slot = !local.is_null();
        let v = if custom_slot { local } else { s };
        if s["preview"] == "unassigned" {
            check(
                s["empty"] == true
                    && s["digest"].is_null()
                    && word(at + 12) == 0
                    && id(at + 16) == "0000000000000000",
            )?
        }
        if !custom_slot && (s.is_null() || s["empty"] == true) {
            check(custom || s["preview"] == "unassigned")?;
            record[8..12].copy_from_slice(&65535u32.to_le_bytes());
            continue;
        }
        let key = hex(&v["digest"], 64)?;
        maps.insert(key.to_owned(), "color");
        put_hash(&mut record[12..44], key)?;
        let blend = if custom_slot {
            if !local["sourceId"].is_null() {
                check(word(at + 12) == 1 && id(at + 16) == local["sourceId"])?
            }
            if local["alpha"].as_bool().ok_or("alpha")? {
                257
            } else {
                0
            }
        } else {
            check(word(at + 12) == 1 && id(at + 16) == s["id"])?;
            mode(root, s, record)?
        };
        record[8..12].copy_from_slice(&blend.to_le_bytes());
        let clip = &v["animation"];
        if custom_slot {
            let fx = &v["profile"];
            if fx.is_null() {
                continue;
            }
            floats(&mut record[44..156], fx)?;
            if fx[23].as_f64().ok_or("profile")? > 0. {
                let normal = hex(&v["normal"], 64)?;
                maps.entry(normal.to_owned()).or_insert("normal");
                put_hash(&mut record[156..188], normal)?
            }
            if !v["layers"].is_null() {
                floats(&mut record[188..204], &v["layers"])?;
                continue;
            }
        } else if !clip.is_null() && s["mode"] != "glow" {
            let b = match blend {
                258 => 3,
                257 => 2,
                0 => 0,
                _ => 1,
            };
            let cut = if b == 1 {
                (blend - 1) as f64 / 255.
            } else {
                0.5
            };
            floats(
                &mut record[44..156],
                &serde_json::json!([
                    0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 1, 1, 1, 0, 1, 1, 1, 0, 0.8, 0, 0, 0, 0, 0,
                    b, cut
                ]),
            )?;
        }
        if !clip.is_null() {
            floats(
                &mut record[188..200],
                &serde_json::json!([clip["fps"], clip["loopStart"], clip["count"]]),
            )?
        }
    }
    Ok(out)
}
#[test]
fn channel_bounds() {
    let q = serde_json::json!({"layers":[-9,0,0,2],"secondaryUV":1,"maskUV":2});
    assert_eq!(channel(&q, 3).unwrap(), 36);
    assert!(channel(&q, 2).is_err());
}
