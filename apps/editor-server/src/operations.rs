//! Private, length-prefixed requests to the remaining JS asset operations.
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
    worker: tokio::sync::OnceCell<mpsc::Sender<Call>>,
}
impl Operations {
    pub fn new(port: u16) -> Self {
        Self {
            port,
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
async fn material_files(action: &str, payload: &[u8]) -> Result<Reply, Error> {
    let mut cmd = Command::new(std::env::current_exe()?.with_file_name("asset-index.exe"));
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .args(["--material-file", action, "-"])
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
        return Ok(api::error(
            422,
            "Проверьте данные материала и файлы библиотеки",
        ));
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
        let mut child = Command::new("node")
            .arg("scripts/asset-tools.mjs")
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
        if op == "materials" {
            let task = if args.get("action").is_none() {
                Some((
                    "state",
                    include_bytes!("../../../scripts/terrain-reference.json").as_slice(),
                ))
            } else if args["action"] == "image" && args["json"] == false {
                Some(("image", payload.as_ref()))
            } else {
                None
            };
            if let Some((action, data)) = task {
                return material_files(action, data)
                    .await
                    .unwrap_or_else(|_| api::error(422, "Ошибка библиотеки материалов"));
            }
        }
        #[cfg(windows)]
        if op == "catalog"
            && let Some(revision) = args.as_str()
        {
            let revision = revision.to_owned();
            // Historical views carry no live assignments or generated overrides.
            let result = tokio::task::spawn_blocking(move || {
                let root = std::env::current_dir().ok()?;
                let raw = l2_assets::pointer(&root).ok()?;
                let index = l2_assets::history(raw.as_deref()).ok()?;
                if index["current"] == revision {
                    return None;
                }
                Some(l2_export::catalog::editor_view(&root, "editor-models", &revision).ok())
            })
            .await;
            match result {
                Ok(Some(Some(bytes))) => return binary(200, bytes, kind),
                Ok(Some(None)) => {
                    return api::error(404, "Проверьте реестр или пересоберите модели");
                }
                _ => {}
            }
        }
        let native = matches!(op, "sync" | "reload" | "content" | "move" | "refresh");
        if native {
            let reply = match self.content(op, &args).await {
                Ok(v) => v,
                Err(e) => return api::error(409, &e.to_string()),
            };
            if !reply.status().is_success() || self.worker.get().is_none() || op == "content" {
                return reply;
            }
        }
        if op == "source" && self.worker.get().is_none() {
            return small(204, "");
        }
        let op = if native { "invalidate" } else { op };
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
pub fn binary(code: u16, data: Vec<u8>, kind: &'static str) -> Reply {
    let mut res = uncached(kind, "");
    *res.status_mut() = hyper::StatusCode::from_u16(code).unwrap();
    if code != 204 {
        *res.body_mut() = Full::new(Bytes::from(data))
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
