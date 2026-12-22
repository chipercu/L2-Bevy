//! Package-local properties from MaterialSequence, Fire and Wet textures.
use super::{Reader, Result, actor::named_tags};
use std::collections::HashMap;

pub fn sequence(data: &[u8], names: &[String]) -> Result<Vec<(i32, f32, u8)>> {
    let mut r = Reader::new(data);
    let count = r.compact()?;
    if !(2..=4).contains(&count) {
        return Ok(vec![]);
    }
    let mut result = vec![];
    for _ in 0..count {
        let (mut material, mut time, mut action) = (None, None, None);
        let mut n = 0;
        let tail = named_tags(r, names, true, |key, t| {
            n += 1;
            match (key, t.ty, t.data.len()) {
                ("Material", 5, _) => {
                    let mut value = Reader::new(t.data);
                    let id = value.compact()?;
                    if value.remaining() == 0 {
                        material = Some(id)
                    }
                }
                ("Time", 4, 4) => time = Some(f32::from_le_bytes(t.data.try_into().unwrap())),
                ("Action", 1, 1) => action = Some(t.data[0]),
                _ => (),
            }
            Ok(())
        })?;
        let (Some(id), Some(seconds), Some(op)) = (material, time, action) else {
            return Ok(vec![]);
        };
        if n != 3 || !(0.0..=360.0).contains(&seconds) || op > 1 {
            return Ok(vec![]);
        }
        result.push((id, seconds, op));
        r = Reader::new(tail);
    }
    if r.remaining() != 0 {
        result.clear()
    }
    Ok(result)
}

pub fn ramp<'a>(data: &'a [u8], names: &[String]) -> Result<Option<&'a [u8]>> {
    let tail = named_tags(Reader::new(data), names, true, |_, _| Ok(()))?;
    let mut r = Reader::new(tail);
    if r.compact()? != 256 || r.remaining() != 1024 {
        return Ok(None);
    }
    Ok(Some(r.take(1024)?))
}

pub fn effects(data: &[u8], names: &[String]) -> Result<HashMap<String, i32>> {
    let mut fields = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    named_tags(Reader::new(data), names, true, |key, t| {
        if !seen.insert(key.to_owned()) {
            fields.remove(key);
            return Ok(());
        }
        let value = match (key, t.ty, t.data.len()) {
            ("Palette" | "SourceTexture", 5, _) => {
                let mut r = Reader::new(t.data);
                let id = r.compact()?;
                if r.remaining() != 0 {
                    return Ok(());
                }
                id
            }
            (
                "RenderHeat" | "FX_Heat" | "FX_Area" | "FX_Frequency" | "FX_Phase" | "SparkType",
                1,
                1,
            ) => t.data[0] as i32,
            _ => return Ok(()),
        };
        fields.insert(key.to_string(), value);
        Ok(())
    })?;
    Ok(fields)
}

#[test]
fn properties_preserve_signed_refs_and_reject_duplicate_parameters() {
    let names = ["None", "SourceTexture", "FX_Heat"].map(String::from);
    let data = [1, 5, 0x81, 2, 1, 42, 2, 1, 43, 0];
    let values = effects(&data, &names).unwrap();
    assert_eq!(values["SourceTexture"], -1);
    assert!(!values.contains_key("FX_Heat"));
    assert!(effects(&data[..9], &names).is_err());
}
