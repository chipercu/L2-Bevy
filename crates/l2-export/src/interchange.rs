//! Stable JSON numbers shared between audit catalogs and editable files.
use serde_json::Value as V;
type R<T> = Result<T, Box<dyn std::error::Error>>;
pub fn compact_json(value: &V) -> R<String> {
    normalize_json(serde_json::to_string(value)?)
}
pub(crate) fn normalize_json(mut s: String) -> R<String> {
    if !s.contains('.') && !s.contains("e-") && !s.contains("e+") {
        return Ok(s);
    }
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let (mut i, mut start) = (0, 0);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1
                    }
                    i += 1
                }
                i += 1
            }
            b'-' | b'0'..=b'9' => {
                let at = i;
                while i < b.len() && (b[i].is_ascii_digit() || b".eE-+".contains(&b[i])) {
                    i += 1
                }
                let v = &s[at..i];
                if v.contains(['.', 'e', 'E']) {
                    let x = v.parse::<f64>()?;
                    out.push_str(&s[start..at]);
                    if x == 0. {
                        out.push('0')
                    } else if (1e-6..1e21).contains(&x.abs()) {
                        if v.contains(['e', 'E']) {
                            out.push_str(&x.to_string())
                        } else {
                            out.push_str(v.strip_suffix(".0").unwrap_or(v))
                        }
                    } else {
                        let mut num = format!("{x:e}");
                        if x.abs() >= 1e21 {
                            num = num.replace('e', "e+")
                        }
                        out.push_str(&num)
                    }
                    start = i;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&s[start..]);
    s.clear();
    Ok(out)
}
pub fn decode_package(path: &std::path::Path, data: &mut Vec<u8>) -> R<()> {
    if !data.starts_with(&0x9e2a83c1u32.to_le_bytes()) {
        let header = data.get(..28).ok_or("short wrapper")?;
        let wrapper = String::from_utf16(
            &header
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )?;
        let key = match wrapper.as_str() {
            "Lineage2Ver111" => 0xac,
            "Lineage2Ver121" => path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_lowercase()
                .encode_utf16()
                .fold(0u8, |a, b| a.wrapping_add(b as u8)),
            _ => return Err("unsupported package wrapper".into()),
        };
        data.drain(..28);
        for b in data.iter_mut() {
            *b ^= key
        }
    }
    Ok(())
}
