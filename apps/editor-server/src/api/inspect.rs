//! Resolve only entries in the active index, never a browser-provided filesystem path.
use super::*;
use tokio::io::AsyncWriteExt;

pub(super) async fn inspect(input: Value, preview: bool, editor: &Editor) -> Reply {
    let Ok(_guard) = editor.session.inspection.try_lock() else {
        return error(409, "Дождитесь завершения чтения пакета");
    };
    let Some(file) = input["file"].as_str() else {
        return empty(400);
    };
    let Some((_, ext)) = file.rsplit_once('.') else {
        return empty(400);
    };
    if !matches!(
        ext.to_ascii_lowercase().as_str(),
        "usx" | "utx" | "unr" | "ukx" | "uax" | "u"
    ) {
        return empty(400);
    }
    let lookup = match input.get("lookup") {
        None => &[][..],
        Some(Value::Array(v)) if matches!(v.len(), 0 | 2) => v.as_slice(),
        _ => return empty(400),
    };
    if !lookup.iter().all(|v| {
        v.as_str()
            .is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 2048 && !s.contains('\0'))
    }) {
        return empty(400);
    }
    let id = input["ref"].as_u64().unwrap_or(0);
    let level = input
        .get("level")
        .map_or(Some(0), Value::as_u64)
        .unwrap_or(16);
    if preview && (!(1..=1000000).contains(&id) || level > 15) {
        return empty(400);
    }
    let failed = || {
        error(
            422,
            if preview {
                "Предпросмотр недоступен. Проверьте формат, размер и уровень текстуры или свойства материала."
            } else {
                "Не удалось прочитать пакет. Проверьте версию, таблицы и границы объектов."
            },
        )
    };
    let Ok(root) = jobs::active().await else {
        return failed();
    };
    let Ok(rows) = index(&[]).await else {
        return failed();
    };
    if root.is_empty() || !rows.lines().any(|l| l.splitn(3, '\t').nth(2) == Some(file)) {
        return error(404, "Пакет отсутствует в выбранном клиенте");
    }
    if file
        .split('/')
        .any(|s| matches!(s, "" | "." | "..") || s.contains([':', '\\']))
    {
        return empty(404);
    }
    let path = Path::new(&root).join(file);
    let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
    if !fs::symlink_metadata(&path)
        .await
        .is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024 * 1024)
    {
        return error(413, "Для просмотра нужен обычный файл до 256 МиБ");
    }
    #[cfg(windows)]
    let Ok(Some((digest, bytes, _))) =
        tokio::task::spawn_blocking(move || l2_export::catalog::package(&path).ok()).await
    else {
        return failed();
    };
    #[cfg(not(windows))]
    let (digest, bytes) = (String::new(), Vec::<u8>::new());
    if preview && input.get("digest").is_some_and(|v| *v != digest) {
        return error(409, "Пакет изменился. Повторите импорт.");
    }
    let mut cmd = Command::new(".local/editor-tools/asset-index.exe");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    if preview && input["graph"] == true {
        let Some(t) = input["time"].as_u64().filter(|t| *t <= 60000) else {
            return empty(400);
        };
        if input.get("digest").is_none() {
            return empty(400);
        }
        cmd.args(["--graph-preview", &stem, &id.to_string(), &t.to_string()]);
    } else if preview {
        cmd.args(["--preview", &stem, &id.to_string(), &level.to_string()]);
    } else {
        cmd.args(["--tables", &stem])
            .args(lookup.iter().filter_map(Value::as_str));
    }
    let run = async {
        let mut child = cmd
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdin.take().unwrap();
        let write = async move { pipe.write_all(&bytes).await };
        let (out, _) = tokio::join!(child.wait_with_output(), write);
        out
    };
    let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(20), run).await else {
        return failed();
    };
    if !out.status.success()
        || out.stdout.len()
            > if preview {
                72 * 1024 * 1024
            } else {
                33 * 1024 * 1024
            }
    {
        return failed();
    }
    if jobs::active().await.ok() != Some(root) {
        return error(409, "Обновите список файлов");
    }
    operations::binary(
        200,
        out.stdout,
        if preview {
            "application/octet-stream"
        } else {
            "application/json"
        },
    )
}
