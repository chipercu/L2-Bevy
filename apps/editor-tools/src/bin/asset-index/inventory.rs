//! Editor import preview, confined to the selected source.
use super::*;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(
        path: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
}
pub(super) fn available() -> io::Result<u64> {
    let mut value = 0;
    // SAFETY: a null directory queries the working volume. Only available is requested.
    if unsafe {
        GetDiskFreeSpaceExW(
            std::ptr::null(),
            &mut value,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(value)
}
pub(super) fn plan(source: &Path) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::{Value as V, json};
    let root = env::current_dir()?;
    let rows = client_sources(source)?
        .into_iter()
        .filter(|l| l.starts_with("mesh\t") || l.starts_with("texture\t"))
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return Err("В источнике нет USX или UTX".into());
    }
    let mut packages = vec![];
    for (i, line) in rows.iter().enumerate() {
        let mut fields = line.splitn(3, '\t');
        fields.next();
        let size = fields.next().ok_or("size")?.parse::<u64>()?;
        let file = fields.next().ok_or("path")?;
        if i % 10 == 0 || i + 1 == rows.len() {
            eprintln!("{} / {} · {file}", i + 1, rows.len())
        }
        let mut entry = json!({"file":file,"bytes":size});
        let path = source.join(file);
        let stem = path
            .file_stem()
            .and_then(|v| v.to_str())
            .ok_or("package name")?;
        if size > 256 << 20 {
            entry["error"] = json!("Не удалось прочитать пакет")
        } else {
            let result = (|| -> Result<V, Box<dyn std::error::Error>> {
                let (hash, data, n) = l2_export::catalog::package(&path)?;
                if n as u64 != size {
                    return Err("source changed".into());
                }
                entry["hash"] = json!(hash);
                Ok(serde_json::from_str(
                    &asset_package::texture::plan::describe_bytes(&data, stem, &hash)?,
                )?)
            })();
            match result {
                Ok(V::Object(values)) => entry.as_object_mut().unwrap().extend(values),
                Err(e)
                    if e.downcast_ref::<io::Error>().is_some_and(|e| {
                        matches!(
                            e.kind(),
                            io::ErrorKind::PermissionDenied
                                | io::ErrorKind::OutOfMemory
                                | io::ErrorKind::StorageFull
                        )
                    }) =>
                {
                    return Err(e);
                }
                _ => entry["error"] = json!("Не удалось прочитать пакет"),
            }
        }
        packages.push(entry);
    }
    if !packages.iter().any(|p| p["objects"].is_array()) {
        return Err("Нет прочитанных пакетов. Проверьте источник".into());
    }
    let rev = l2_assets::history(l2_assets::pointer(&root)?.as_deref())?["current"].clone();
    let mut query = json!({"revision":rev,"free":available()?});
    query["packages"] = V::Array(packages);
    let result = l2_export::import_plan::report(query)?;
    let input = env::var("L2_EDITOR_IMPORT_ROOT")?;
    if saved_roots(Path::new(".local/editor-settings.ini"))?.first() != Some(&input) {
        return Err("Источник изменился. Повторите расчёт.".into());
    }
    eprintln!(
        "План импорта · {} пакетов · моделей {} · материалов {} · текстур {} · требуют проверки {}",
        rows.len(),
        result["total"]["mesh"],
        result["total"]["material"],
        result["total"]["texture"],
        result["review"]
    );
    if result["total"]["runtime"].as_u64() > result["free"].as_u64() {
        eprintln!(
            "Рабочие текстуры до сжатия превышают свободное место. Требуется выборочная подготовка."
        )
    }
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}

pub(super) fn diagnostics(
    config: &Path,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    use l2_export::catalog::maps;
    use std::io::Write;
    if args.len() > 1 {
        return Err("Ожидается один путь отчёта".into());
    }
    let roots = saved_roots(config)?;
    let source = local_path(
        roots
            .first()
            .ok_or("Выберите клиент в настройках редактора")?,
    )?;
    let report = maps::inventory(source, maps::View::Diagnostic)?;
    let mut failed = false;
    for r in report["regions"].as_array().unwrap() {
        let s = &r["summary"];
        println!("{} {}", r["map"]["file"], s);
        failed |= s["invalid"] != 0
            || s["inLevel"] != s["actors"]
            || r["issues"] != serde_json::json!([]);
    }
    for w in report["warnings"].as_array().unwrap() {
        eprintln!("{w}");
        failed = true
    }
    if let Some(path) = args.first() {
        let mut out = io::BufWriter::new(fs::File::create_new(path)?);
        serde_json::to_writer(&mut out, &report)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    if failed {
        return Err("Проверьте предупреждения карт".into());
    }
    Ok(())
}
