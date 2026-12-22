//! Encode MAT1 metadata. The caller interleaves image bytes without a JSON round trip.
use super::{R, V, invalid, json, list, text};
use std::collections::HashMap;
const CODES: [&str; 12] = [
    "color", "texture", "checker", "multiply", "add", "mix", "channel", "output", "subtract",
    "combine", "cube", "fire",
];
fn hex(s: &str) -> R<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return Err(invalid());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| invalid()))
        .collect()
}
pub(super) fn encode(size: &V, nodes: &V) -> R<V> {
    let size = u32::try_from(size.as_u64().ok_or_else(invalid)?).map_err(|_| invalid())?;
    let nodes = list(nodes)?;
    if nodes.is_empty() || nodes.len() > 255 {
        return Err(invalid());
    }
    let mut parts = vec![json!(
        [
            b"MAT1".as_slice(),
            &size.to_le_bytes(),
            &(nodes.len() as u32).to_le_bytes()
        ]
        .concat()
    )];
    let mut indices = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        let kind = text(&node["type"])?;
        let mut row = [0u8; 32];
        row[0] = CODES.iter().position(|&k| k == kind).ok_or_else(invalid)? as u8;
        row[1..4].fill(255);
        let slots = if kind == "cube" {
            &mut row[24..30]
        } else {
            &mut row[1..4]
        };
        for (k, id) in list(&node["inputs"])?.iter().enumerate() {
            if !id.is_null() {
                *slots.get_mut(k).ok_or_else(invalid)? = *indices.get(id).ok_or_else(invalid)?;
            }
        }
        indices.insert(&node["id"], i as u8);
        let (mut p, mut c) = (4, 24);
        for v in list(&node["values"])? {
            if let Some(color) = v.as_str() {
                let rgb = hex(color.strip_prefix('#').ok_or_else(invalid)?)?;
                if rgb.len() != 3 || c > 28 {
                    return Err(invalid());
                }
                row[c..c + 3].copy_from_slice(&rgb);
                row[c + 3] = 255;
                c += 4;
            } else {
                let number = v.as_f64().ok_or_else(invalid)? as f32;
                if !number.is_finite() || p > 28 {
                    return Err(invalid());
                }
                row[p..p + 4].copy_from_slice(&number.to_le_bytes());
                p += 4;
            }
        }
        if kind == "color" {
            row[27] = (node["values"][1].as_f64().ok_or_else(invalid)? * 255.).round() as u8;
        }
        let mut bytes = row.to_vec();
        if kind == "fire" {
            if let Some(ramp) = node["ramp"].as_str() {
                if ramp.len() != 2048 {
                    return Err(invalid());
                }
                bytes.extend(hex(ramp)?);
            } else {
                for t in 0i32..256 {
                    bytes.extend(
                        [t * 3, t * 2 - 160, t * 4 - 768, 255].map(|x| x.clamp(0, 255) as u8),
                    )
                }
            }
        }
        parts.push(json!(bytes));
    }
    Ok(V::Array(parts))
}
#[test]
fn packed_color_and_edge() {
    let nodes = json!([{"type":"color","inputs":[],"id":"a","values":["#11aa22",0.5]},
 {"type":"output","inputs":["a"],"values":[],"id":"b"}]);
    let parts = encode(&json!(32), &nodes).unwrap();
    assert_eq!(parts[0], json!([77, 65, 84, 49, 32, 0, 0, 0, 2, 0, 0, 0]));
    assert_eq!(&parts[1].as_array().unwrap()[24..28], &[17, 170, 34, 128]);
    assert_eq!(parts[2][1], 0);
    assert!(encode(&json!(32), &json!([nodes[1]])).is_err());
}
