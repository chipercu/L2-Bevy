//! L2E1 lighting overrides shared on disk with the offline publisher.
use super::*;
use l2_assets::{hash, safe};
use serde_json::{Value, json};
use std::{fs, io::Write, path::PathBuf};
type Failure = (u16, &'static str);
const IO: Failure = (500, "Ошибка чтения или записи освещения");
fn compile(mut data: Vec<u8>, changes: &Value) -> Result<Vec<u8>, Failure> {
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
fn transaction(op: &str, input: Value) -> Result<Reply, Failure> {
    let base = Path::new("assets/world/environment/lights.l2e");
    let file = std::env::var_os("L2_BSP_PROJECT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "content/Maps/17_22".into())
        .join("Lighting/lights.json");
    safe(base).map_err(|_| IO)?;
    safe(&file).map_err(|_| IO)?;
    if !base.exists() {
        return Err((404, "Подготовьте окружение карты"));
    }
    let bytes = fs::read(base).map_err(|_| IO)?;
    let source = hash(&bytes).map_err(|_| IO)?;
    let (raw, changes) = if file.try_exists().map_err(|_| IO)? {
        let raw = fs::read_to_string(&file).map_err(|_| IO)?;
        let mut doc: Value = serde_json::from_str(&raw).map_err(|_| IO)?;
        if doc["schema"] != 1 || doc["source"] != source {
            return Err((
                409,
                "Изменился исходный набор света. Проверьте привязки в Lighting/lights.json",
            ));
        }
        (raw, doc["changes"].take())
    } else {
        (String::new(), json!({}))
    };
    let revision = |s: &str| hash(format!("{source}{s}").as_bytes()).map_err(|_| IO);
    let rev = revision(&raw)?;
    let data = compile(bytes.clone(), &changes).map_err(|_| IO)?;
    if op == "lightBytes" {
        return Ok(operations::binary(200, data, "application/octet-stream"));
    }
    if op == "lights" {
        return Ok(api::json_reply(
            200,
            json!({"base":bytes,"changes":changes,"revision":rev}),
        ));
    }
    if input["revision"] != rev {
        return Err((409, "Освещение изменено в другом окне. Обновите страницу"));
    }
    compile(bytes, &input["changes"])?;
    let raw = format!(
        "{}\n",
        json!({"schema":1,"source":source,"changes":input["changes"]})
    );
    let rev = revision(&raw)?;
    fs::create_dir_all(file.parent().unwrap()).map_err(|_| IO)?;
    let temp = file.with_extension(format!("{}.tmp", api::nonce(16).map_err(|_| IO)?));
    let mut out = fs::File::create_new(&temp).map_err(|_| IO)?;
    let result = out.write_all(raw.as_bytes()).and_then(|_| out.sync_all());
    drop(out);
    if result.and_then(|_| fs::rename(&temp, &file)).is_err() {
        let _ = fs::remove_file(temp);
        return Err(IO);
    }
    Ok(api::json_reply(200, json!({"revision":rev})))
}
pub async fn handle(op: &'static str, input: Value) -> Reply {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    tokio::task::spawn_blocking(move || {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        transaction(op, input).unwrap_or_else(|(status, msg)| api::error(status, msg))
    })
    .await
    .unwrap_or_else(|_| small(500, ""))
}

#[test]
fn light_patch_preserves_metadata() {
    let mut base = vec![0; 36];
    base[..8].copy_from_slice(b"L2E1\x01\0\0\0");
    base[31] = 14;
    base[33] = 1;
    let patch = compile(base.clone(), &json!({"0":{"brightness":110,"hue":255}})).unwrap();
    assert_eq!(patch[28], 255);
    assert_eq!(patch[31..], base[31..]);
    for bad in [
        json!({"00":{}}),
        json!({"0":{"zone":0}}),
        json!({"0":{"brightness":501}}),
    ] {
        assert!(compile(base.clone(), &bad).is_err())
    }
}
