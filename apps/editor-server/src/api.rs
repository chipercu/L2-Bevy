//! Public API for the editor. Only stateful operations still use the worker.
use super::*;
use serde_json::{Value, json};
use tokio::sync::RwLock;

mod inspect;
mod jobs;
pub struct Session {
    inspection: tokio::sync::Mutex<()>,
    jobs: jobs::Jobs,
    token: String,
    catalog: RwLock<String>,
}
pub(super) fn nonce(len: usize) -> Result<String, Error> {
    let mut bytes = vec![0; len];
    getrandom::fill(&mut bytes).map_err(|_| "session randomness unavailable")?;
    Ok(bytes.iter().map(|v| format!("{v:02x}")).collect())
}
impl Session {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            jobs: Default::default(),
            inspection: Default::default(),
            token: nonce(32)?,
            catalog: RwLock::new(nonce(16)?),
        })
    }
    fn authorized(&self, req: &HeaderMap, host: &str, post: bool) -> bool {
        let origin = format!("http://{host}");
        let single = |name: &str, value: &str, required: bool| {
            let mut fields = req.get_all(name).iter();
            fields.next().map_or(!required, |v| v == value) && fields.next().is_none()
        };
        single("origin", &origin, post)
            && single("sec-fetch-site", "same-origin", false)
            && (!post || single("x-l2-token", &self.token, true))
    }
}
pub(super) fn json_reply(code: u16, data: Value) -> Reply {
    let mut res = uncached("application/json", "");
    *res.status_mut() = hyper::StatusCode::from_u16(code).unwrap();
    *res.body_mut() = Full::new(Bytes::from(data.to_string()))
        .map_err(|never| match never {})
        .boxed_unsync();
    res
}
fn empty(code: u16) -> Reply {
    json_reply(code, json!({}))
}
pub(super) fn error(code: u16, msg: &str) -> Reply {
    json_reply(code, json!({"error":msg}))
}
pub(super) fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub(super) async fn index(args: &[&str]) -> Result<String, Error> {
    index_with_limits(args, 15, 4 << 20).await
}
pub(super) async fn index_with_limits(
    args: &[&str],
    seconds: u64,
    limit: usize,
) -> Result<String, Error> {
    let mut cmd = Command::new(".local/editor-tools/asset-index.exe");
    cmd.args(args).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let result = tokio::time::timeout(Duration::from_secs(seconds), cmd.output()).await??;
    if !result.status.success() || result.stdout.len() > limit {
        return Err("index failed".into());
    }
    Ok(String::from_utf8(result.stdout)?)
}
fn sources(text: &str) -> Result<Value, Error> {
    let mut rows = vec![];
    for line in text.lines().filter(|l| !l.is_empty()) {
        let mut parts = line.splitn(3, '\t');
        let kind = parts.next().ok_or("kind")?;
        let size = parts.next().ok_or("size")?.parse::<u64>()?;
        let name = parts.next().ok_or("name")?;
        rows.push(json!({"kind":kind,"name":name,"bytes":size}));
    }
    Ok(Value::Array(rows))
}

async fn settings(req: Request<Incoming>, editor: &Arc<Editor>) -> Reply {
    if !req
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| {
            s.split(';')
                .next()
                .unwrap_or("")
                .eq_ignore_ascii_case("application/json")
        })
    {
        return empty(415);
    }
    let bytes = match http_body_util::Limited::new(req.into_body(), 16384)
        .collect()
        .await
    {
        Ok(b) => b.to_bytes(),
        Err(e) if e.is::<http_body_util::LengthLimitError>() => return empty(413),
        Err(_) => return empty(400),
    };
    let Ok(Value::Object(input)) = serde_json::from_slice(&bytes) else {
        return empty(400);
    };
    let Some(path) = input.get("path") else {
        let Ok(_guard) = editor.session.catalog.try_read() else {
            return error(409, "Дождитесь окончания переключения");
        };
        return match index(&["--roots"]).await {
            Ok(paths) => json_reply(
                200,
                json!({"paths":paths.lines().filter(|l|!l.is_empty()).collect::<Vec<_>>()}),
            ),
            Err(_) => error(
                503,
                "Не удалось прочитать параметры источника. Проверьте сборку каталога Rust.",
            ),
        };
    };
    let name = path.as_str().unwrap_or("").trim();
    if name.is_empty() || name.bytes().any(|b| b < 32) {
        return error(400, "Укажите путь к папке клиента");
    }
    let action = if input.get("remove") == Some(&Value::Bool(true)) {
        "--remove-root"
    } else {
        "--set-root"
    };
    let name = name.to_owned();
    let editor = editor.clone();
    // Finish invalidating source-dependent state even if the browser disconnects.
    tokio::spawn(async move {
        let Ok(_permit)=editor.session.jobs.writer.try_lock() else{return error(409,"Дождитесь завершения текущей операции")};
        let Ok(mut generation)=editor.session.catalog.try_write() else{return error(409,"Дождитесь завершения текущей операции")};
        let Ok(next)=nonce(16) else{return empty(503)};
        let Ok(paths)=index(&[action,&name]).await else{return error(422,"Проверьте путь. Нужна локальная папка клиента с пакетами в Maps, StaticMeshes, Textures или других папках ресурсов.")};
        *generation=next;
        editor.session.jobs.reset_source().await;
        if !notify(&editor,"/asset-compiler/internal/source").await{return error(502,"Источник изменён. Перезапустите редактор для обновления кэша.")}
        json_reply(200,json!({"paths":paths.lines().filter(|s|!s.is_empty()).collect::<Vec<_>>()}))
    })
    .await
    .unwrap_or_else(|_| empty(502))
}

async fn notify(editor: &Editor, path: &str) -> bool {
    let op = match path.rsplit('/').next() {
        Some(op @ ("source" | "sync" | "reload")) => op,
        _ => return false,
    };
    editor
        .operations
        .call(op, Value::Null, Bytes::new(), "application/json")
        .await
        .status()
        .is_success()
}
async fn glb(name: &str) -> Reply {
    let Ok(base) = fs::canonicalize("content/.registry/meshes").await else {
        return empty(404);
    };
    let Ok(file) = fs::canonicalize(base.join(name)).await else {
        return empty(404);
    };
    if file.parent() != Some(base.as_path()) || file.file_name() != Some(name.as_ref()) {
        return empty(403);
    }
    let Ok(data) = fs::File::open(file).await else {
        return empty(404);
    };
    let mut reply = uncached("model/gltf-binary", "");
    *reply.body_mut() = file_body(data);
    reply
}

fn get_route(name: &str) -> bool {
    match name {
        "status" | "content.json" | "catalog.json" | "placements.json" | "plan-report"
        | "materials" => true,
        _ if name.starts_with("catalog.json?revision=") => {
            hex(&name["catalog.json?revision=".len()..], 64)
        }
        _ => match name.split('/').collect::<Vec<_>>().as_slice() {
            ["colors", digest] => hex(digest, 64),
            ["swatch", id] => hex(id, 16),
            ["texture", id, digest] => hex(id, 16) && hex(digest, 64),
            _ => false,
        },
    }
}

pub async fn handle(req: Request<Incoming>, editor: &Arc<Editor>) -> Reply {
    let post = req.method() == "POST";
    if !editor.session.authorized(req.headers(), &editor.host, post) {
        return empty(403);
    }
    let name = &req.uri().path_and_query().unwrap().as_str()["/asset-compiler/".len()..];
    if post && name == "source-root" {
        return settings(req, editor).await;
    }
    // Polling status or streaming an unrelated asset must not block a source change.
    // Keep the guard through the worker response for package inspections.
    let generation = if matches!(name, "tables" | "preview" | "sources") {
        let Ok(generation) = editor.session.catalog.try_read() else {
            return error(409, "Дождитесь окончания переключения");
        };
        Some(generation)
    } else {
        None
    };
    if post {
        if matches!(name, "tables" | "preview")
            && !req
                .headers()
                .get("x-l2-catalog")
                .is_some_and(|v| generation.as_ref().is_some_and(|id| v == id.as_str()))
        {
            return error(409, "Источник изменился. Обновите список файлов.");
        }
        if !matches!(
            name,
            "tables"
                | "preview"
                | "content"
                | "terrain"
                | "glb"
                | "rebuild"
                | "surfaces"
                | "batch"
                | "textures"
                | "animations"
                | "attributes"
                | "placements"
                | "plan"
                | "trial"
        ) && !name.starts_with("materials/")
        {
            return empty(404);
        }
    } else if req.method() == "GET" {
        if name == "sources"
            && let Some(generation) = generation
        {
            let mut res = match index(&[]).await.and_then(|s| sources(&s)) {
                Ok(rows) => json_reply(200, rows),
                Err(_) => error(503, "Запустите L2 - Run Client для сборки каталога Rust"),
            };
            res.headers_mut()
                .insert("x-l2-catalog", generation.parse().unwrap());
            return res;
        }
        if name.strip_suffix(".glb").is_some_and(|s| hex(s, 64)) {
            return glb(name).await;
        }
        if !get_route(name) {
            return empty(404);
        }
    } else {
        return empty(405);
    }
    #[cfg(windows)]
    if let Some(id) = name.strip_prefix("colors/") {
        let file = Path::new("content/.registry/attributes").join(format!("{id}.bgra"));
        if l2_assets::safe(&file).is_ok()
            && fs::metadata(&file).await.is_ok_and(|m| m.len() <= 262144)
            && let Ok(data) = fs::read(file).await
            && l2_assets::hash(&data).is_ok_and(|hash| hash == id)
        {
            return operations::binary(200, data, "application/octet-stream");
        }
        return empty(404);
    }
    let jobs = &editor.session.jobs;
    if name == "status" {
        return jobs.status(&editor.session.token).await;
    }
    if name == "plan-report" {
        return jobs.report().await;
    }
    let _permit = if post && !matches!(name, "tables" | "preview") {
        if name != "content" && !name.starts_with("materials/") {
            return jobs.start(name, req.headers(), editor.clone()).await;
        }
        let Ok(guard) = jobs.writer.try_lock() else {
            return error(409, "Дождитесь завершения импорта");
        };
        Some(guard)
    } else {
        None
    };
    let name = name.to_owned();
    let worker = &editor.operations;
    let mut kind = "application/json";
    let mut args = Value::Null;
    let mut payload = Bytes::new();
    let op = match name.as_str() {
        "tables" | "preview" | "content" => {
            if !req
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| {
                    v.split(';')
                        .next()
                        .unwrap_or("")
                        .eq_ignore_ascii_case("application/json")
                })
            {
                return empty(415);
            }
            let bytes = match operations::body(req, 16384).await {
                Ok(b) => b,
                Err(code) => return empty(code),
            };
            let Ok(input @ Value::Object(_)) = serde_json::from_slice(&bytes) else {
                return empty(400);
            };
            if name != "content" {
                return inspect::inspect(input, name == "preview", editor).await;
            }
            args = input;
            match args["action"].as_str() {
                Some("show") => "show",
                Some("move") => "move",
                Some("refresh") => "refresh",
                _ => return empty(400),
            }
        }
        "content.json" => "content",
        "placements.json" => "placements",
        "materials" => "materials",
        _ if name.starts_with("materials/") => {
            let action = &name["materials/".len()..];
            if !matches!(
                action,
                "draft" | "image" | "preview" | "animation" | "save" | "revert" | "assign"
            ) {
                return empty(404);
            }
            args = json!({"action":action,"json":req.headers().get(CONTENT_TYPE).is_some_and(|v|v=="application/json")});
            if action == "preview" {
                kind = "application/octet-stream"
            }
            let limit = if action == "image" {
                8 + 2048 * 2048 * 4
            } else {
                262144
            };
            payload = match operations::body(req, limit).await {
                Ok(b) => b,
                Err(_) => return error(422, "Слишком большой запрос"),
            };
            "materials"
        }
        _ if name.starts_with("catalog.json") => {
            args = json!(name.strip_prefix("catalog.json?revision="));
            "catalog"
        }
        _ => {
            let parts: Vec<_> = name.split('/').collect();
            kind = "application/octet-stream";
            match parts.as_slice() {
                ["texture", id, digest] => {
                    args = json!([id, digest]);
                    "texture"
                }
                ["swatch", id] => {
                    args = json!(id);
                    "swatch"
                }
                _ => return empty(404),
            }
        }
    };
    let args = if name == "materials" { json!({}) } else { args };
    #[cfg(windows)]
    {
        if matches!(op, "texture" | "swatch") {
            return tokio::task::spawn_blocking(move || {
                let (id, digest) = if op == "texture" {
                    (&args[0], args[1].as_str())
                } else {
                    (&args, None)
                };
                let Ok(root) = std::env::current_dir() else {
                    return empty(404);
                };
                match l2_export::content::pixels(&root, id.as_str().unwrap_or_default(), digest) {
                    Ok(data) => operations::binary(200, data, "application/octet-stream"),
                    Err(code) => empty(code),
                }
            })
            .await
            .unwrap_or_else(|_| empty(500));
        }
        if matches!(op, "content" | "refresh" | "move" | "show") {
            if op != "show" {
                let status = worker.call(op, args.clone(), payload, kind).await;
                if status.status() != 204 {
                    return status;
                }
            }
            return tokio::task::spawn_blocking(move || {
                let Ok(root) = std::env::current_dir() else {
                    return empty(409);
                };
                if op == "show" {
                    let (Some(id), Some(generation)) =
                        (args["id"].as_str(), args["generation"].as_str())
                    else {
                        return empty(409);
                    };
                    if l2_export::content::reveal(&root, id, generation).is_err() {
                        return error(409, "Обновите каталог и проверьте файл Content");
                    }
                }
                match l2_export::content::tree(&root) {
                    Ok(data) => operations::binary(200, data, "application/json"),
                    Err(_) => error(409, "Проверьте каталог Content"),
                }
            })
            .await
            .unwrap_or_else(|_| empty(500));
        }
    }
    worker.call(op, args, payload, kind).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_requires_one_origin_and_token_for_writes() {
        let s = Session::new().unwrap();
        let mut h = HeaderMap::new();
        let host = "127.0.0.1:8030";
        assert!(s.authorized(&h, host, false));
        assert!(!s.authorized(&h, host, true));
        h.insert(ORIGIN, "http://127.0.0.1:8030".parse().unwrap());
        h.insert("x-l2-token", s.token.parse().unwrap());
        assert!(s.authorized(&h, host, true));
        assert!(!Session::new().unwrap().authorized(&h, host, true));
        h.append(ORIGIN, "null".parse().unwrap());
        assert!(!s.authorized(&h, host, false));
    }
    #[test]
    fn exact_catalog_paths() {
        let hash = "a".repeat(64);
        assert!(get_route(&format!("catalog.json?revision={hash}")));
        assert!(!get_route("catalog.json?revision=../file"));
        assert!(!get_route("status?file=x"));
        assert!(get_route(&format!("texture/{}/{hash}", "0".repeat(16))));
    }
    #[test]
    fn source_rows_preserve_unicode_and_size() {
        assert_eq!(
            sources("mesh\t4294967296\tПапка/Тест.usx\r\n").unwrap()[0]["bytes"],
            4294967296u64
        );
        assert!(sources("mesh\tnan\tfile").is_err());
    }
}
