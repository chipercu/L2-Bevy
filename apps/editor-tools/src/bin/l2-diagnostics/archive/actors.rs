//! Legacy actor report, preserving the archive extractor's display conventions.
use super::*;
use l2_ue2::{Package, Reader, archive::object_name};
fn byte(r: &mut Reader) -> R<u8> {
    Ok(r.take(1)?[0])
}
fn frame(name: &str) -> bool {
    let c = name.to_ascii_lowercase();
    !c.contains("ambientsound")
        && (c == "emitter"
            || !c.ends_with("emitter")
                && [
                    "actor",
                    "brush",
                    "mover",
                    "light",
                    "camera",
                    "playerstart",
                    "volume",
                    "info",
                    "sun",
                    "moon",
                ]
                .iter()
                .any(|s| c.ends_with(s)))
}
fn skip(r: &mut Reader) -> R<()> {
    r.compact()?;
    r.compact()?;
    r.take(12)?;
    r.compact()?;
    Ok(())
}
fn string(r: &mut Reader) -> R<String> {
    let n = r.compact()?;
    if n >= 0 {
        Ok(r.take((n as usize).saturating_sub(1))?
            .iter()
            .map(|&v| v as char)
            .collect())
    } else {
        Ok(String::from_utf16_lossy(
            &r.take((n.unsigned_abs() as usize - 1) * 2)?
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        ))
    }
}
fn fields(p: &Package, r: &mut Reader, depth: u32) -> R<V> {
    if depth > 32 {
        return Err("nested properties limit".into());
    }
    let mut out = json!({});
    while r.remaining() > 0 {
        let Some(name) = p.names.get(r.compact()? as usize) else {
            break;
        };
        if name == "None" || name.is_empty() {
            break;
        }
        let info = byte(r)?;
        let ty = info & 15;
        let flag = info & 128 != 0;
        let st = if ty == 10 {
            p.names
                .get(r.compact()? as usize)
                .map(String::as_str)
                .unwrap_or("")
        } else {
            ""
        };
        let size = match (info >> 4) & 7 {
            0 => 1,
            1 => 2,
            2 => 4,
            3 => 12,
            4 => 16,
            5 => byte(r)? as usize,
            6 => u16::from_le_bytes(r.take(2)?.try_into()?) as usize,
            _ => r.word()? as usize,
        };
        let index = if flag && ty != 3 {
            Some(byte(r)? as usize)
        } else {
            None
        };
        let data = r.take(size.min(r.remaining()))?;
        let mut c = Reader::new(data);
        let float = |r: &mut Reader| -> R<f64> { Ok(f32::from_bits(r.word()?) as f64) };
        let val = match ty {
            3 => json!(flag),
            4 if size >= 4 => json!(float(&mut c)?),
            2 if size >= 4 => json!(c.word()? as i32),
            1 if size > 1 => json!(c.word()? as i32),
            0 | 1 if size >= 1 => json!(data.first()),
            5 => json!(
                c.compact()
                    .ok()
                    .map(|id| object_name(p, id))
                    .filter(|s| !s.is_empty())
            ),
            6 => json!(c.compact().ok().and_then(|i| p.names.get(i as usize))),
            10 | 11 if size >= 12 && (ty == 11 || st == "Vector") => {
                json!({"x":float(&mut c)?,"y":float(&mut c)?,"z":float(&mut c)?})
            }
            10 | 12 if size >= 12 && (ty == 12 || st == "Rotator") => {
                json!({"pitch":c.word()? as i32,"yaw":c.word()? as i32,"roll":c.word()? as i32})
            }
            13 => json!(string(&mut c).ok()),
            10 if st == "Color" && data.len() >= 4 => {
                json!({"b":data[0],"g":data[1],"r":data[2],"a":data[3]})
            }
            10 => match fields(p, &mut c, depth + 1) {
                Ok(x) if st == "Range" => {
                    let min = x.get("Min").cloned().unwrap_or(json!(0));
                    json!({"min":min,"max":x.get("Max").unwrap_or(&min)})
                }
                Ok(x) if st == "RangeVector" => {
                    let mut val = json!({});
                    for axis in ["X", "Y", "Z"] {
                        if let Some(v) = x.get(axis) {
                            val[axis.to_lowercase()] = v.clone()
                        }
                    }
                    val
                }
                Ok(x) => x,
                Err(_) => json!({"structName":st,"size":size}),
            },
            9 => array(p, data, name, depth)?,
            _ => json!({"type":ty,"size":size,"hex":hex(&data[..24.min(data.len())])}),
        };
        if let Some(i) = index {
            if !out[name].is_array() {
                out[name] = json!([])
            }
            let v = out[name].as_array_mut().unwrap();
            if v.len() <= i {
                v.resize(i + 1, V::Null)
            }
            v[i] = val
        } else {
            out[name] = val
        }
    }
    Ok(out)
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
// The old display report interprets arbitrary array bytes (even visibility
// bitmaps) as up to five-byte signed refs. Keep this permissive read local.
fn display_ref(c: &mut Reader) -> R<i32> {
    let first = byte(c)?;
    let mut value = i32::from(first & 63);
    if first & 64 != 0 {
        for shift in [6, 13, 20, 27] {
            let b = byte(c)?;
            value |= i32::from(b & 127) << shift;
            if b & 128 == 0 {
                break;
            }
        }
    }
    Ok(if first & 128 == 0 {
        value
    } else if value == 0 {
        i32::MIN
    } else {
        value.wrapping_neg()
    })
}
fn array(p: &Package, data: &[u8], name: &str, depth: u32) -> R<V> {
    let mut c = Reader::new(data);
    let count = byte(&mut c)? as usize;
    if count > 0
        && matches!(
            name,
            "ColorScale"
                | "SizeScale"
                | "WeatherRangeTime"
                | "AmbientSoundRangeTime"
                | "FadeOutFactor"
                | "SizeScaleRepeats"
                | "SequenceItems"
                | "DecoLayers"
        )
    {
        let mut items = vec![];
        for _ in 0..count {
            if c.remaining() == 0 {
                break;
            }
            let Ok(v) = fields(p, &mut c, depth + 1) else {
                break;
            };
            items.push(v)
        }
        if items.len() == count {
            return Ok(V::Array(items));
        }
    }
    let mut c = Reader::new(&data[1..]);
    let mut refs = vec![];
    for _ in 0..count {
        let Ok(id) = display_ref(&mut c) else { break };
        let name = object_name(p, id);
        refs.push(if name.is_empty() {
            format!("ref({id})")
        } else {
            name
        })
    }
    if refs.len() == count {
        Ok(json!({"count":count,"refs":refs}))
    } else {
        Ok(json!({"count":count,"size":data.len(),"hex":hex(&data[..data.len().min(32)])}))
    }
}
pub(super) fn objects(p: &Package, data: &[u8], all: bool) -> Vec<V> {
    let mut objects = vec![];
    for (i, e) in p.exports.iter().enumerate() {
        if e.size == 0 {
            continue;
        }
        let mut class = object_name(p, e.class);
        if !all && !class.to_ascii_lowercase().ends_with("terraininfo") {
            continue;
        }
        if class.is_empty() {
            class = "(null)".into()
        }
        let short = class.rsplit('.').next().unwrap();
        let outer = object_name(p, e.object.outer);
        let raw = &data[e.offset as usize..][..e.size as usize];
        let mut r = Reader::new(raw);
        let skipped = frame(short) && skip(&mut r).is_ok();
        if !skipped {
            r = Reader::new(raw)
        }
        let mut row = json!({"index":i+1,"name":p.names[e.object.name],"className":class,"shortClass":short,"outer":(!outer.is_empty()).then_some(outer),"size":e.size,"flags":e.flags,"frameSkipped":skipped,"props":{}});
        match fields(p, &mut r, 0) {
            Ok(v) => row["props"] = v,
            Err(e) => row["error"] = json!(e.to_string()),
        }
        objects.push(row)
    }
    objects
}

#[test]
fn display_refs_preserve_legacy_bitmap_values() {
    let mut r = Reader::new(&[255, 255, 255, 255, 255, 128, 0x41, 1, 0]);
    for expected in [1, i32::MIN, 65, 0] {
        assert_eq!(display_ref(&mut r).unwrap(), expected)
    }
    assert!(display_ref(&mut r).is_err());
}
