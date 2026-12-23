//! Apply validated L2E1 edits for both editor and release.
use serde_json::Value;
type Failure = (u16, &'static str);
const IO: Failure = (500, "Ошибка чтения или записи освещения");
pub fn compile(mut data: Vec<u8>, changes: &Value) -> Result<Vec<u8>, Failure> {
    if data.len() < 8 || &data[..4] != b"L2E1" {
        return Err(IO);
    }
    let count = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if count > 4096 || data.len() != 8 + count * 28 {
        return Err(IO);
    }
    for (id, patch) in changes.as_object().ok_or((400, "Ожидались правки света"))?
    {
        let bad = (400, "Неизвестный источник");
        let i = id.parse::<usize>().map_err(|_| bad)?;
        if i >= count || i.to_string() != *id {
            return Err(bad);
        }
        let row = &mut data[8 + 28 * i..];
        for (key, v) in patch.as_object().ok_or(bad)? {
            let bad = (400, "Недопустимое свойство источника");
            let x = v.as_f64().ok_or(bad)?;
            let index = match key.as_str() {
                "x" if x.abs() < 100000. => 0,
                "y" if x.abs() < 100000. => 1,
                "z" if x.abs() < 100000. => 2,
                "radius" if (4.0..=96.).contains(&x) => 3,
                "brightness" if (0.0..=500.).contains(&x) => 4,
                "hue" | "saturation" if x.fract() == 0. && (0.0..=255.).contains(&x) => {
                    if key == "hue" { 5 } else { 6 }
                }
                "type" if x == 0. || x == 1. => 7,
                _ => return Err(bad),
            };
            if index < 5 {
                row[4 * index..4 * index + 4].copy_from_slice(&(x as f32).to_le_bytes())
            } else {
                row[15 + index] = x as u8
            }
        }
    }
    Ok(data)
}
