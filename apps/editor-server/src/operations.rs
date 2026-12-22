//! Private, length-prefixed requests to the native BSP and terrain tools.
//! One owner drains each response even if the HTTP client has disconnected.
use super::*;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{mpsc, oneshot},
};
type Answer = (u16, Vec<u8>);
pub struct Operations {
    port: u16,
    renders: tokio::sync::Semaphore,
    drafts: tokio::sync::Mutex<Vec<(Value, Bytes, Bytes)>>,
    inventory: tokio::sync::Mutex<Option<(String, Bytes)>>,
    worker: tokio::sync::OnceCell<mpsc::Sender<Call>>,
}
impl Operations {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            renders: tokio::sync::Semaphore::new(3),
            drafts: Default::default(),
            inventory: Default::default(),
            worker: tokio::sync::OnceCell::new(),
        }
    }
    async fn content(&self, op: &str, args: &Value) -> Result<Reply, Error> {
        let initial = matches!(op, "content" | "reload");
        if !(initial && std::env::var_os("L2_BSP_PROJECT_DIR").is_some()) {
            let change = if op == "move" { args } else { &Value::Null };
            let request = json!({"layoutRequest":true,"initial":initial,"change":change});
            let mut command =
                Command::new(std::env::current_exe()?.with_file_name("asset-index.exe"));
            #[cfg(windows)]
            command.creation_flags(0x08000000);
            let mut child = command
                .arg("--sync-content")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;
            child
                .stdin
                .take()
                .ok_or("missing stdin")?
                .write_all(&serde_json::to_vec(&request)?)
                .await?;
            let result = child.wait_with_output().await?;
            if !result.status.success() {
                return Ok(api::error(
                    409,
                    String::from_utf8_lossy(&result.stderr).trim(),
                ));
            }
        }
        Ok(small(204, ""))
    }
}

#[cfg(windows)]
async fn material_files(owner: &Operations, action: &str, payload: &[u8]) -> Result<Reply, Error> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "uuid")?;
    random[6] = random[6] & 15 | 64;
    random[8] = random[8] & 63 | 128;
    let hex = format!("{:032x}", u128::from_be_bytes(random));
    let uuid = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    let mut cmd = Command::new(std::env::current_exe()?.with_file_name("asset-index.exe"));
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .args(["--material-file", action, &uuid])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("missing stdin")?
        .write_all(payload)
        .await?;
    let result = child.wait_with_output().await?;
    if !result.status.success() {
        let err = String::from_utf8_lossy(&result.stderr);
        let status = if err.contains("Библиотека изменилась") || action == "editor-placements"
        {
            409
        } else if action == "editor-catalog" {
            if payload == b"null" { 503 } else { 404 }
        } else {
            422
        };
        return Ok(api::error(
            status,
            err.trim().strip_prefix("Error: ").unwrap_or(err.trim()),
        ));
    }
    if action == "editor-preview" {
        return Ok(binary(200, result.stdout, "application/octet-stream"));
    }
    if action == "editor-draft" {
        let (header, data) = result
            .stdout
            .split_at(result.stdout.iter().position(|&b| b == 10).ok_or("draft")?);
        let (entry, n): (Value, usize) = serde_json::from_slice(header)?;
        let (color, detail) = data[1..].split_at_checked(n).ok_or("draft size")?;
        let mut cache = owner.drafts.lock().await;
        cache.retain(|(old, _, _)| old["ref"] != entry["ref"]);
        if cache.len() >= 32 {
            cache.remove(0);
        }
        cache.push((
            entry.clone(),
            Bytes::copy_from_slice(color),
            Bytes::copy_from_slice(detail),
        ));
        return Ok(api::json_reply(200, entry));
    }
    let bytes = if action == "image" {
        serde_json::to_vec(&json!({"image":std::str::from_utf8(&result.stdout)?}))?
    } else {
        result.stdout
    };
    Ok(binary(200, bytes, "application/json"))
}
struct Call {
    header: Vec<u8>,
    payload: Bytes,
    reply: oneshot::Sender<Answer>,
}
impl Operations {
    async fn start(port: u16) -> Result<mpsc::Sender<Call>, Error> {
        let mut child = Command::new(std::env::current_exe()?.with_file_name("asset-index.exe"))
            .arg("--editor-operations")
            .env("VITE_DEV_PORT", port.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let mut ready = [0; 4];
        tokio::time::timeout(Duration::from_secs(30), output.read_exact(&mut ready)).await??;
        if ready != *b"L2OP" {
            return Err("Invalid asset worker".into());
        }
        let (tx, mut rx) = mpsc::channel::<Call>(16);
        tokio::spawn(async move {
            let _child = child;
            let drain = async {
                while let Some(call) = rx.recv().await {
                    input.write_u32_le(call.header.len() as u32).await?;
                    input.write_all(&call.header).await?;
                    input.write_all(&call.payload).await?;
                    let status = output.read_u32_le().await?;
                    let size = output.read_u32_le().await?;
                    if !(200..=599).contains(&status) || size > 512 * 1024 * 1024 {
                        return Err(std::io::Error::other("Invalid asset response"));
                    }
                    let mut bytes = vec![0; size as usize];
                    output.read_exact(&mut bytes).await?;
                    let _ = call.reply.send((status as u16, bytes));
                }
                Ok(())
            };
            if let Err(e) = drain.await {
                eprintln!("asset operations: {e}")
            }
        });
        Ok(tx)
    }
    pub async fn call(&self, op: &str, args: Value, payload: Bytes, kind: &'static str) -> Reply {
        #[cfg(windows)]
        if matches!(op, "materials" | "catalog" | "placements") {
            let _slot = if op == "materials"
                && matches!(args["action"].as_str(), Some("draft" | "preview" | "save"))
            {
                let Ok(p) = self.renders.try_acquire() else {
                    return api::error(422, "Дождитесь завершения расчёта");
                };
                Some(p)
            } else {
                None
            };
            let (action, data) = match op {
                "catalog" => ("editor-catalog".to_string(), Bytes::from(args.to_string())),
                "placements" => ("editor-placements".to_string(), Bytes::new()),
                _ => match args["action"].as_str() {
                    None => (
                        "state".into(),
                        Bytes::from_static(include_bytes!(
                            "../../../scripts/terrain-reference.json"
                        )),
                    ),
                    Some("image") if args["json"] == false => ("image".into(), payload),
                    Some("image") => ("editor-asset".into(), payload),
                    Some(a) => (format!("editor-{a}"), payload),
                },
            };
            return material_files(self, &action, &data)
                .await
                .unwrap_or_else(|_| api::error(422, "Ошибка библиотеки материалов"));
        }
        #[cfg(windows)]
        let (args, payload) = if matches!(op, "image" | "ktx2" | "terrain") {
            let cached = self.drafts.lock().await;
            let mut pair = (args, payload);
            for (entry, color, detail) in cached.iter().rev() {
                if op == "terrain" {
                    if pair.0["draft"].as_str().and_then(|s| s.parse::<u64>().ok())
                        == entry["ref"].as_u64()
                    {
                        pair.0["sample"] = entry.clone();
                        pair.0["split"] = json!(color.len());
                        pair.1 = Bytes::from([color.as_ref(), detail.as_ref()].concat());
                        break;
                    }
                } else if pair.0 == entry["digest"] || pair.0 == entry["ref"] {
                    return binary(200, color.to_vec(), kind);
                } else if !detail.is_empty()
                    && (pair.0 == entry["normal"]
                        || pair.0.as_u64() == entry["ref"].as_u64().map(|x| x + 0x10000000))
                {
                    return binary(200, detail.to_vec(), kind);
                }
            }
            drop(cached);
            if op == "image" {
                let id = pair.0.as_str().unwrap_or_default().to_owned();
                return tokio::task::spawn_blocking(move || {
                    let Ok(root) = std::env::current_dir() else {
                        return small(500, "");
                    };
                    let folder = std::env::var_os("L2_BSP_PROJECT_DIR")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| root.join("content/.registry"));
                    match l2_export::catalog::material_file(&root, &root, &folder, "map", &id, &[])
                    {
                        Ok(bytes) if bytes.is_empty() => small(204, ""),
                        Ok(bytes) => binary(200, bytes, kind),
                        Err(_) => small(422, ""),
                    }
                })
                .await
                .unwrap_or_else(|_| small(500, ""));
            }
            pair
        } else {
            (args, payload)
        };
        if op == "inventory" {
            let mut cache = self.inventory.lock().await;
            let Ok(source) = api::index(&["--roots"]).await else {
                return small(422, "");
            };
            if let Some((key, data)) = cache.as_ref()
                && key == &source
            {
                return binary(200, data.clone(), kind);
            }
            let Ok(data) = api::index_with_limits(&["--map-inventory"], 120, 128 << 20).await
            else {
                return small(422, "");
            };
            let data = Bytes::from(data);
            *cache = Some((source, data.clone()));
            return binary(200, data, kind);
        }
        if op == "source" {
            self.inventory.lock().await.take();
            return small(204, "");
        }
        if matches!(op, "sync" | "reload" | "content" | "move" | "refresh") {
            let reply = match self.content(op, &args).await {
                Ok(v) => v,
                Err(e) => return api::error(409, &e.to_string()),
            };
            if op != "content" && reply.status().is_success() {
                self.inventory.lock().await.take();
            }
            return reply;
        }
        let Ok(tx) = self.worker.get_or_try_init(|| Self::start(self.port)).await else {
            return api::error(503, "Не удалось запустить обработчик редактора");
        };
        let header = json!({"op":op,"args":args,"length":payload.len()})
            .to_string()
            .into_bytes();
        if header.len() > 32 * 1024 * 1024 {
            return small(413, "");
        }
        let (reply, rx) = oneshot::channel();
        if tx
            .send(Call {
                header,
                payload,
                reply,
            })
            .await
            .is_err()
        {
            return small(502, "");
        }
        let Ok((code, data)) = rx.await else {
            return small(502, "");
        };
        let mime = if code >= 400 && op != "terrain" {
            "application/json"
        } else {
            kind
        };
        binary(code, data, mime)
    }
}
pub fn binary(code: u16, data: impl Into<Bytes>, kind: &'static str) -> Reply {
    let mut res = uncached(kind, "");
    *res.status_mut() = hyper::StatusCode::from_u16(code).unwrap();
    if code != 204 {
        *res.body_mut() = Full::new(data.into())
            .map_err(|never| match never {})
            .boxed_unsync()
    }
    res
}
pub async fn body(req: Request<Incoming>, limit: usize) -> Result<Bytes, u16> {
    http_body_util::Limited::new(req.into_body(), limit)
        .collect()
        .await
        .map(|b| b.to_bytes())
        .map_err(|e| {
            if e.is::<http_body_util::LengthLimitError>() {
                413
            } else {
                400
            }
        })
}
fn param(url: &str, key: &str) -> Value {
    let Some((_, q)) = url.split_once('?') else {
        return Value::Null;
    };
    for field in q.split('&') {
        let (k, v) = field.split_once('=').unwrap_or((field, ""));
        if k == key {
            return json!(
                percent_encoding::percent_decode_str(&v.replace('+', " ")).decode_utf8_lossy()
            );
        }
    }
    Value::Null
}
pub async fn dynamic(req: Request<Incoming>, editor: &Editor) -> Reply {
    let url = req.uri().path_and_query().unwrap().as_str().to_owned();
    let path = url.split('?').next().unwrap();
    let get = req.method() == "GET";
    let post = req.method() == "POST";
    let origin = format!("http://{}", editor.host);
    let local = req.headers().get_all(ORIGIN).iter().count() == 1
        && req
            .headers()
            .get(ORIGIN)
            .is_some_and(|o| o == origin.as_str());
    let content = req
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let json_type = "application/json";
    let bin = "application/octet-stream";
    let worker = &editor.operations;
    let mut args = Value::Null;
    let mut kind = "application/json; charset=utf-8";
    let op = match url.as_str() {
        "/bsp-local/lights" | "/assets/world/environment/lights.l2e" => {
            kind = json_type;
            if get {
                if path.starts_with("/assets/") {
                    kind = bin;
                    "lightBytes"
                } else {
                    "lights"
                }
            } else {
                if !post || path != "/bsp-local/lights" {
                    return api::error(405, "Метод недоступен");
                }
                if !local || content.split(';').next() != Some("application/json") {
                    return api::error(403, "Локальный редактор");
                }
                let Ok(bytes) = body(req, 1048576).await else {
                    return api::error(413, "Слишком большой запрос");
                };
                let Ok(doc) = serde_json::from_slice(&bytes) else {
                    return api::error(400, "Ошибка JSON");
                };
                args = doc;
                "saveLights"
            }
        }
        "/static-mesh/inventory" => {
            if !get && req.method() != "HEAD" {
                return small(405, "");
            }
            "inventory"
        }
        _ if get
            && (path == "/bsp-local/terrain"
                || matches!(
                    url.as_str(),
                    "/assets/textures/terrain/diffuse.ktx2"
                        | "/assets/world/regions/17_22/terrain/layers.l2t"
                        | "/assets/world/regions/17_23/terrain/layers.l2t"
                )) =>
        {
            args = json!({"path":path.strip_prefix("/assets/"),"slot":param(&url,"slot"),"draft":param(&url,"draft")});
            kind = bin;
            "terrain"
        }
        _ if path.starts_with("/assets/textures/") => {
            let id = path
                .trim_start_matches("/assets/textures/")
                .trim_end_matches(".ktx2");
            if !get && req.method() != "HEAD" {
                return small(405, "");
            }
            if url != path || !api::hex(id, 64) {
                return static_file(path, req.method() == "HEAD").await;
            }
            args = json!(id);
            kind = "image/ktx2";
            "image"
        }
        _ if !get => {
            if !post
                || !local
                || content != json_type
                || !matches!(path, "/bsp-project" | "/bsp-local/draft")
            {
                return small(403, "{}");
            }
            let Ok(bytes) = body(req, 3 * 1024 * 1024).await else {
                return small(413, "{}");
            };
            let Ok(doc) = serde_json::from_slice(&bytes) else {
                return api::error(400, "Ошибка JSON");
            };
            args = doc;
            if path == "/bsp-project" {
                "save"
            } else {
                "draft"
            }
        }
        _ => match path {
            "/bsp-project" => "project",
            "/bsp-local/lightmaps" => "lightmaps",
            "/bsp-local/graphs" => "graphs",
            "/bsp-local/catalog" => "bspCatalog",
            "/bsp-local/game" => {
                kind = bin;
                args = param(&url, "version");
                "game"
            }
            _ => {
                let Some((id, ext)) = path
                    .strip_prefix("/assets/bsp-local/")
                    .and_then(|s| s.rsplit_once('.'))
                else {
                    return small(404, "{}");
                };
                let Ok(id) = id.parse::<i64>() else {
                    return small(404, "{}");
                };
                args = json!(id);
                match ext {
                    "png" => {
                        kind = "image/png";
                        "png"
                    }
                    "ktx2" => {
                        kind = "image/ktx2";
                        "ktx2"
                    }
                    _ => return small(404, "{}"),
                }
            }
        },
    };
    #[cfg(windows)]
    if matches!(op, "lights" | "saveLights" | "lightBytes") {
        return lights::handle(op, args).await;
    }
    #[cfg(windows)]
    if op == "project" {
        return match tokio::task::spawn_blocking(|| {
            l2_export::bsp::Project::local()
                .and_then(|p| p.state(true))
                .map_err(|_| ())
        })
        .await
        {
            Ok(Ok(state)) => api::json_reply(200, state),
            _ => api::error(400, "Проверьте файлы локального проекта BSP"),
        };
    }
    let res = worker.call(op, args.clone(), Bytes::new(), kind).await;
    #[cfg(windows)]
    if op == "image" && res.status() == 204 {
        let bytes = tokio::task::spawn_blocking(move || {
            let root = std::env::current_dir().map_err(|_| ())?;
            l2_export::content::image(&root, args.as_str().ok_or(())?).map_err(|_| ())
        })
        .await;
        match bytes {
            Ok(Ok(Some(data))) => return binary(200, data, kind),
            Ok(Ok(None)) => (),
            _ => return small(500, ""),
        }
    }
    if op == "image" && res.status() == 205 {
        return static_file(path, false).await;
    }
    if res.status() == 204 && matches!(op, "image" | "terrain") {
        return static_file(path, false).await;
    }
    res
}
