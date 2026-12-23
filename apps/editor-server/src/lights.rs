//! L2E1 lighting overrides shared on disk with the offline publisher.
use super::*;
use l2_assets::{hash, safe};
use serde_json::{Value, json};
use std::{fs, io::Write, path::PathBuf};
type Failure = (u16, &'static str);
const IO: Failure = (500, "Ошибка чтения или записи освещения");
use l2_assets::lighting::compile;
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
