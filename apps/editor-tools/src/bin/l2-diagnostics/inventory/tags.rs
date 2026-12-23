use super::*;
use l2_ue2::Reader;
pub fn hex(raw: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(raw.len() * 2);
    for b in raw {
        write!(s, "{b:02x}").unwrap();
    }
    s
}
pub fn unhex(v: &V) -> R<Vec<u8>> {
    let s = v.as_str().ok_or("missing hex")?;
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return Err("invalid hex".into());
    }
    Ok((0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16))
        .collect::<Result<_, _>>()?)
}
fn byte(r: &mut Reader) -> R<u8> {
    Ok(r.take(1)?[0])
}
fn compact(r: &mut Reader) -> R<i32> {
    let signed = r.peek_byte().is_some_and(|b| b & 128 != 0);
    let x = r.compact()?;
    if x == 0 && signed {
        return Err("invalid compact magnitude".into());
    }
    Ok(x)
}
fn name<'a>(r: &mut Reader, names: &'a [String]) -> R<&'a str> {
    names
        .get(compact(r)? as usize)
        .map(String::as_str)
        .ok_or("invalid tag name".into())
}
fn decode(raw: &[u8], kind: u8, st: &str, names: &[String], matrix: bool) -> R<V> {
    let mut r = Reader::new(raw);
    Ok(match (kind, raw.len()) {
        (1, 1) => json!({"kind":"byte","value":raw[0]}),
        (2, 4) => json!({"kind":"number","value":r.word()? as i32}),
        (4, 4) => {
            let v = f32::from_bits(r.word()?) as f64;
            if v.is_finite() {
                json!({"kind":"number","value":v})
            } else {
                json!({"kind":"unsupported","reason":"nonfinite number"})
            }
        }
        (5, _) => {
            let id = compact(&mut r)?;
            if r.remaining() != 0 {
                return Err("object reference payload size mismatch".into());
            }
            json!({"kind":"object","ref":id})
        }
        (6, _) => {
            let index = compact(&mut r)?;
            if r.remaining() != 0 || names.get(index as usize).is_none() {
                return Err("invalid name property".into());
            }
            json!({"kind":"name","index":index,"value":names[index as usize]})
        }
        (10, _) if st == "Matrix" && matrix => matrix_payload(raw, names)
            .unwrap_or_else(|_| json!({"kind":"unsupported","reason":"unverified Matrix layout"})),
        (10, 4) if st == "Color" => {
            json!({"kind":"color","b":raw[0],"g":raw[1],"r":raw[2],"a":raw[3]})
        }
        (10..=12, 12) if kind != 10 || matches!(st, "Rotator" | "Vector") => {
            let rot = kind == 12 || st == "Rotator";
            let mut values = vec![];
            for _ in 0..3 {
                let n = r.word()?;
                values.push(if rot {
                    n as i32 as f64
                } else {
                    f32::from_bits(n) as f64
                })
            }
            if values.iter().all(|v| v.is_finite()) {
                json!({"kind":if rot{"rotator"}else{"vector"},"value":values})
            } else {
                json!({"kind":"unsupported","reason":"nonfinite vector"})
            }
        }
        _ => json!({"kind":"unsupported","reason":"unverified property layout"}),
    })
}
fn matrix_payload(raw: &[u8], names: &[String]) -> R<V> {
    let parse = |data: &[u8]| -> R<V> {
        let v = properties(data, names, false)?;
        if v["nativeBytes"] != 0 || list(&v["tags"]).len() != 4 {
            return Err("matrix extent".into());
        }
        Ok(v)
    };
    let outer = parse(raw)?;
    let mut planes = json!({});
    for plane in ["XPlane", "YPlane", "ZPlane", "WPlane"] {
        let tag = list(&outer["tags"])
            .iter()
            .find(|t| {
                t["name"] == plane
                    && t["type"] == 10
                    && t["structName"] == "Plane"
                    && t["index"].is_null()
            })
            .ok_or("matrix plane")?;
        let inner = parse(&unhex(&tag["rawHex"])?)?;
        for axis in ["X", "Y", "Z", "W"] {
            let field = list(&inner["tags"])
                .iter()
                .find(|t| {
                    t["name"] == axis
                        && t["type"] == 4
                        && t["index"].is_null()
                        && t["decoded"]["kind"] == "number"
                })
                .ok_or("plane component")?;
            planes[plane][axis] = field["decoded"]["value"].clone();
        }
    }
    Ok(json!({"kind":"matrix","planes":planes,"semantics":"source-components-only"}))
}
pub fn properties(data: &[u8], names: &[String], matrix: bool) -> R<V> {
    let mut r = Reader::new(data);
    let mut tags = vec![];
    for _ in 0..4096 {
        let offset = data.len() - r.remaining();
        if offset > 4 << 20 {
            return Err("property block limit".into());
        }
        let k = name(&mut r, names)?;
        if k == "None" {
            return Ok(
                json!({"tags":tags,"tagBytes":data.len()-r.remaining(),"nativeBytes":r.remaining(),"defaultsStatus":"not-decoded"}),
            );
        }
        let info = byte(&mut r)?;
        let kind = info & 15;
        let code = (info >> 4) & 7;
        let flag = info & 128 != 0;
        let st = if kind == 10 {
            Some(name(&mut r, names)?)
        } else {
            None
        };
        let mut index = None;
        let (raw, decoded) = if kind == 3 {
            if code == 5 && byte(&mut r)? != 0 {
                return Err("unsupported bool extended size".into());
            }
            if code > 5 {
                return Err("unsupported bool size code".into());
            }
            (&[][..], json!({"kind":"boolean","value":flag}))
        } else {
            let len = match code {
                0..=4 => [1, 2, 4, 12, 16][code as usize],
                5 => byte(&mut r)? as usize,
                6 => u16::from_le_bytes(r.take(2)?.try_into()?) as usize,
                _ => r.word()? as usize,
            };
            if flag {
                let i = byte(&mut r)?;
                if i >= 128 {
                    return Err("unsupported extended property index".into());
                }
                index = Some(i)
            }
            if len > 1 << 20 || data.len() - r.remaining() + len > 4 << 20 {
                return Err("property size limit".into());
            }
            let raw = r.take(len)?;
            (raw, decode(raw, kind, st.unwrap_or(""), names, matrix)?)
        };
        tags.push(json!({"name":k,"type":kind,"info":info,"index":index,"structName":st,"offset":offset,"rawHex":hex(raw),"decoded":decoded}));
    }
    Err("property tag count limit".into())
}
pub fn expected(f: i64, w: i64, h: i64) -> Option<i64> {
    match f {
        3 | 7 | 8 => Some(((w + 3) / 4) * ((h + 3) / 4) * if f == 3 { 8 } else { 16 }),
        0 | 5 | 10 => Some(
            w * h
                * match f {
                    10 => 2,
                    5 => 4,
                    _ => 1,
                },
        ),
        _ => None,
    }
}
pub fn texture(data: &[u8], names: &[String], version: u32, offset: usize) -> R<V> {
    let props = properties(data, names, true)?;
    let mut tags = json!({});
    for t in list(&props["tags"]) {
        let k = text(&t["name"]);
        let v = &t["decoded"]["value"];
        match k {
            "bMasked" | "bAlphaTexture" | "bTwoSided" | "bGammaCorrection" if t["type"] == 3 => (),
            "Format" | "USize" | "VSize" => {
                if !t["index"].is_null() {
                    return Err(format!("unexpected indexed scalar texture tag {k}").into());
                }
                if k == "Format" {
                    if t["type"] != 1 || !v.is_u64() {
                        return Err("unsupported Format tag".into());
                    }
                } else if t["type"] != 2 || !v.is_i64() {
                    return Err("unsupported dimension tag".into());
                }
            }
            _ => continue,
        }
        if !tags[k].is_null() {
            return Err(format!("duplicate texture tag {k}").into());
        }
        tags[k] = v.clone()
    }
    let mut r = Reader::new(&data[uint(&props["tagBytes"])..]);
    let string = |r: &mut Reader| -> R<()> {
        let n = r.compact()?;
        let bytes = n.unsigned_abs() as usize * if n < 0 { 2 } else { 1 };
        if bytes > 65536 {
            return Err("texture service string limit".into());
        }
        r.take(bytes)?;
        Ok(())
    };
    let ver = version & 65535;
    let license = version >> 16;
    if license != 0 {
        if !matches!(ver, 123 | 125 | 131 | 132) {
            return Err(format!("unsupported texture serialization {ver}/{license}").into());
        }
        r.take(if ver >= 131 { 92 } else { 36 })?;
        let count = r.compact()?;
        if !(0..=64).contains(&count) {
            return Err("invalid texture service block".into());
        }
        for _ in 0..count {
            string(&mut r)?;
            for _ in 0..byte(&mut r)? {
                string(&mut r)?
            }
        }
        string(&mut r)?;
        r.word()?;
    }
    let count = r.compact()?;
    if !(1..=16).contains(&count) {
        return Err("invalid mip count".into());
    }
    let f = tags["Format"].as_i64().unwrap_or(-1);
    let mut mips: Vec<V> = vec![];
    for _ in 0..count {
        let stop = r.word()? as usize;
        let bytes = r.compact()? as i64;
        if bytes < 1 || stop != offset + data.len() - r.remaining() + bytes as usize {
            return Err("invalid mip extent".into());
        }
        r.take(bytes as usize)?;
        let w = r.word()? as i64;
        let h = r.word()? as i64;
        r.take(2)?;
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
            return Err("invalid mip dimensions".into());
        }
        if let Some(prev) = mips.last()
            && (w != (num(&prev["width"]) / 2).max(1) || h != (num(&prev["height"]) / 2).max(1))
        {
            return Err("mip chain dimension mismatch".into());
        }
        if expected(f, w, h).is_some_and(|n| n != bytes) {
            return Err("mip byte count mismatch".into());
        }
        mips.push(json!({"width":w,"height":h,"bytes":bytes}));
    }
    if r.remaining() != 0 {
        return Err("unparsed texture tail".into());
    }
    for (k, axis) in [("USize", "width"), ("VSize", "height")] {
        if !tags[k].is_null() && tags[k] != mips[0][axis] {
            return Err("tag/mip dimension mismatch".into());
        }
    }
    Ok(
        json!({"tags":tags,"format":tags["Format"],"formatSizeChecked":expected(f,1,1).is_some(),"mips":mips}),
    )
}
