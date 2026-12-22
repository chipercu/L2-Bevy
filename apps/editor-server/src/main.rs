//! Loopback editor endpoint. The legacy tools share one stateful worker over a private pipe.
use http_body_util::{BodyExt, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    Request, Response,
    body::{Bytes, Frame, Incoming},
    header::*,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{convert::Infallible, path::Path, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    fs,
    io::{AsyncBufReadExt, BufReader},
    net::TcpListener,
    process::Command,
};
use tokio_util::io::ReaderStream;

type Error = Box<dyn std::error::Error + Send + Sync>;
type Body = UnsyncBoxBody<Bytes, Error>;
type Reply = Response<Body>;
mod api;
struct Editor {
    session: api::Session,
    worker_key: HeaderValue,
    host: String,
    pipe: String,
}

fn small(status: u16, bytes: &'static str) -> Reply {
    Response::builder()
        .status(status)
        .body(
            Full::new(Bytes::from_static(bytes.as_bytes()))
                .map_err(|never| match never {})
                .boxed_unsync(),
        )
        .unwrap()
}

fn allowed(headers: &HeaderMap, host: &str) -> bool {
    headers.get_all(HOST).iter().count() == 1
        && headers.get(HOST).is_some_and(|v| v == host)
        && !headers
            .get_all("sec-fetch-site")
            .iter()
            .any(|v| v.as_bytes().eq_ignore_ascii_case(b"cross-site"))
}

fn isolated(mut res: Reply) -> Reply {
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        (
            "content-security-policy-report-only",
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
        ),
        ("referrer-policy", "no-referrer"),
        ("strict-transport-security", "max-age=86400"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-embedder-policy", "require-corp"),
        ("cross-origin-resource-policy", "same-origin"),
    ] {
        res.headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    res
}

fn worker_route(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or_default();
    url.starts_with("/bsp-local/")
        || url.starts_with("/assets/bsp-local/")
        || matches!(
            url,
            "/bsp-project"
                | "/static-mesh/inventory"
                | "/assets/world/environment/lights.l2e"
                | "/assets/textures/terrain/diffuse.ktx2"
                | "/assets/world/regions/17_22/terrain/layers.l2t"
                | "/assets/world/regions/17_23/terrain/layers.l2t"
        )
        || (path.starts_with("/assets/textures/") && path.ends_with(".ktx2"))
        || path.ends_with(".wasm")
}

#[cfg(windows)]
async fn forward(
    mut req: Request<UnsyncBoxBody<Bytes, hyper::Error>>,
    editor: &Editor,
) -> Result<Reply, Error> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let stream = loop {
        match ClientOptions::new().open(&editor.pipe) {
            Ok(s) => break s,
            Err(e) if e.raw_os_error() == Some(231) => {
                tokio::time::sleep(Duration::from_millis(2)).await
            }
            Err(e) => return Err(e.into()),
        }
    };
    let (mut tx, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(async move {
        let _ = conn.await;
    });
    req.headers_mut()
        .insert("x-l2-worker", editor.worker_key.clone());
    req.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("close"));
    let mut res = tx.send_request(req).await?;
    res.headers_mut().remove(CONNECTION);
    Ok(res.map(|b| b.map_err(Error::from).boxed_unsync()))
}

#[cfg(not(windows))]
async fn forward(
    _: Request<UnsyncBoxBody<Bytes, hyper::Error>>,
    _: &Editor,
) -> Result<Reply, Error> {
    Err("Editor worker requires Windows".into())
}

async fn route(req: Request<Incoming>, editor: &Arc<Editor>) -> Reply {
    let url = req.uri().path_and_query().map_or("/", |v| v.as_str());
    if url.len() > 8192 {
        return small(414, "");
    }
    if req.method() == "GET" && url == "/bsp-local/environment" {
        let ready = Path::new("assets/world/environment");
        let yes = ready.join("sky.ktx2").exists() && ready.join("lights.l2e").exists();
        return uncached("application/json", if yes { "true" } else { "false" });
    }
    if url.starts_with("/asset-compiler/") {
        return api::handle(req, editor).await;
    }
    if worker_route(url) {
        return forward(req.map(|b| b.boxed_unsync()), editor)
            .await
            .unwrap_or_else(|e| {
                eprintln!("editor worker: {e}");
                small(502, "")
            });
    }
    if req.method() != "GET" && req.method() != "HEAD" {
        let mut r = small(405, "");
        r.headers_mut()
            .insert(ALLOW, HeaderValue::from_static("GET, HEAD"));
        return r;
    }
    if req.method() == "GET" && matches!(url, "/favicon.ico" | "/favicon.png") {
        return small(204, "");
    }
    if req.uri().path() == "/release-trust.mjs" {
        return uncached(
            "text/javascript",
            "export const releaseTrustKey=null,productionMode=false,localMode='editor';",
        );
    }
    static_file(req.uri().path(), req.method() == "HEAD").await
}

fn uncached(kind: &'static str, bytes: &'static str) -> Reply {
    let mut r = small(200, bytes);
    r.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    r.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn safe(path: &str) -> bool {
    !path.contains(['\\', ':'])
        && !path.bytes().any(|c| c < 32 || c == 127)
        && !path.split('/').any(|part| {
            part.starts_with('.')
                || part.ends_with(['.', ' '])
                || matches!(
                    part.to_ascii_lowercase().as_str(),
                    "credentials" | "security-local" | "secrets"
                )
        })
        && !matches!(
            path.rsplit_once('.')
                .map(|(_, ext)| ext.to_ascii_lowercase())
                .as_deref(),
            Some(
                "pem"
                    | "key"
                    | "p12"
                    | "pfx"
                    | "crt"
                    | "cer"
                    | "sql"
                    | "sqlite"
                    | "sqlite3"
                    | "db"
                    | "bak"
                    | "log"
                    | "map"
                    | "tmp"
            )
        )
}

fn mime(path: &str) -> &'static str {
    match path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}
// Only explicit aliases may resolve outside web/ and assets/.
fn alias(raw: &str) -> Option<(&'static str, &str)> {
    if raw == "/assets/characters/MFighter.glb" {
        return Some(("content/characters", "MFighter.glb"));
    }
    let bsp = raw.strip_prefix("/assets/world/bsp/")?;
    if let Some(name) = bsp.strip_prefix("visual-preview/") {
        if !matches!(
            name,
            "visual-solids.bsv1"
                | "visual-surfaces.bsv1"
                | "diagnostic-collision.bci1"
                | "surface-triangles.bscsv"
                | "zones.bzp1"
        ) {
            return None;
        }
        let base = "content/Maps/17_22/BSP/base";
        return Some((
            if Path::new(base).exists() {
                base
            } else {
                "assets/world/bsp/visual-preview"
            },
            name,
        ));
    }
    let name = bsp.strip_prefix("chunks/")?;
    if name != "index.bsi1" {
        let stem = name
            .strip_suffix(".bsm1")
            .or_else(|| name.strip_suffix(".bcol"))?;
        let (x, y) = stem.split_once('_')?;
        for part in [x, y] {
            let digits = part.strip_prefix('-').unwrap_or(part);
            if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
    }
    let base = "target/diagnostics/bsp/17_22/chunks";
    Some((
        if Path::new(base).exists() {
            base
        } else {
            "assets/world/bsp/chunks"
        },
        name,
    ))
}

async fn static_file(raw: &str, head: bool) -> Reply {
    for (i, c) in raw.bytes().enumerate() {
        if c == b'%'
            && !raw
                .as_bytes()
                .get(i + 1..i + 3)
                .is_some_and(|v| v.iter().all(u8::is_ascii_hexdigit))
        {
            return small(400, "");
        }
    }
    let Ok(path) = percent_encoding::percent_decode_str(raw).decode_utf8() else {
        return small(400, "");
    };
    if !path.starts_with('/') || !safe(&path) {
        return small(403, "");
    }
    let (base, tail) = alias(raw).unwrap_or_else(|| match path.as_ref() {
        "/" => ("web", "index.html"),
        "/assets" => ("assets", ""),
        p if p.starts_with("/assets/") => ("assets", &p[8..]),
        p => ("web", &p[1..]),
    });
    let Ok(root) = fs::canonicalize(base).await else {
        return small(404, "");
    };
    let Ok(file) = fs::canonicalize(root.join(tail.trim_start_matches('/'))).await else {
        return small(404, "");
    };
    let Ok(rel) = file.strip_prefix(&root) else {
        return small(403, "");
    };
    if !safe(&rel.to_string_lossy().replace('\\', "/")) {
        return small(403, "");
    }
    let Ok(data) = fs::File::open(&file).await else {
        return small(404, "");
    };
    let Ok(info) = data.metadata().await else {
        return small(404, "");
    };
    if !info.is_file() {
        return small(404, "not found");
    }
    let body = if head {
        small(200, "").into_body()
    } else {
        file_body(data)
    };
    Response::builder()
        .header(CONTENT_TYPE, mime(&file.to_string_lossy()))
        .header(CONTENT_LENGTH, info.len())
        .header(CACHE_CONTROL, "no-cache")
        .body(body)
        .unwrap()
}

fn file_body(data: fs::File) -> Body {
    let stream = ReaderStream::with_capacity(data, 65536);
    StreamBody::new(futures_util::TryStreamExt::map_ok(stream, Frame::data))
        .map_err(Error::from)
        .boxed_unsync()
}
#[tokio::main]
async fn main() -> Result<(), Error> {
    if !cfg!(windows) {
        return Err("Editor requires Windows".into());
    }
    let port = std::env::var("VITE_DEV_PORT")
        .or_else(|_| std::env::var("PORT"))
        .unwrap_or_else(|_| "8030".into())
        .parse::<u16>()?;
    if port == 0 {
        return Err("Invalid port".into());
    }
    let host = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&host).await?;
    let mut child = Command::new("node")
        .args(["scripts/serve.mjs", "--editor-worker"])
        .env("VITE_DEV_PORT", port.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let pipe = tokio::time::timeout(Duration::from_secs(30), output.next_line())
        .await??
        .ok_or("Editor worker failed")?;
    if !pipe.starts_with(r"\\.\pipe\l2-editor-") {
        return Err("Invalid worker endpoint".into());
    }
    tokio::spawn(async move {
        while let Ok(Some(line)) = output.next_line().await {
            println!("{line}")
        }
    });
    let (pipe, key) = pipe.split_once(' ').ok_or("Invalid worker handshake")?;
    let editor = Arc::new(Editor {
        host,
        pipe: pipe.to_owned(),
        worker_key: key.parse()?,
        session: api::Session::new()?,
    });
    println!("[l2-bevy] listen {}", editor.host);
    let limit = Arc::new(tokio::sync::Semaphore::new(128));
    // Hold stdin until shutdown. Child::wait closes its stdin when it owns it.
    let _lifetime = child.stdin.take();
    loop {
        let (socket, _) = tokio::select! {
        status=child.wait()=>return Err(format!("Editor worker exited: {}",status?).into()),
        incoming=listener.accept()=>incoming?
        };
        let Ok(permit) = limit.clone().try_acquire_owned() else {
            continue;
        };
        let editor = editor.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let service = service_fn(move |req: Request<Incoming>| {
                let editor = editor.clone();
                async move {
                    let res = if !allowed(req.headers(), &editor.host)
                        || req.uri().authority().is_some()
                    {
                        small(403, "")
                    } else {
                        isolated(route(req, &editor).await)
                    };
                    Ok::<_, Infallible>(res)
                }
            });
            let _ = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(15))
                .serve_connection(TokioIo::new(socket), service)
                .await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_and_site() {
        let mut h = HeaderMap::new();
        let host = "127.0.0.1:8030";
        assert!(!allowed(&h, host));
        h.insert(HOST, HeaderValue::from_static(host));
        assert!(allowed(&h, host));
        h.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(!allowed(&h, host));
        h.remove("sec-fetch-site");
        h.append(HOST, HeaderValue::from_static(host));
        assert!(!allowed(&h, host));
    }
    #[tokio::test]
    async fn blocked_paths() {
        for path in [
            "/%2e%2e/file",
            "/a%5cb",
            "/a%00b",
            "/seCrets/file",
            "/a.DB",
            "/.git/config",
            "/file:stream",
            "/dir./file",
        ] {
            assert_eq!(static_file(path, false).await.status(), 403);
        }
        for path in ["/%ff", "/a%", "/%GG"] {
            assert_eq!(static_file(path, false).await.status(), 400)
        }
    }
    #[test]
    fn aliases_are_explicit() {
        assert_eq!(
            alias("/assets/characters/MFighter.glb"),
            Some(("content/characters", "MFighter.glb"))
        );
        assert!(alias("/assets/characters/other.glb").is_none());
        for endpoint in [
            "visual-preview/zones.bzp1",
            "chunks/-1_2.bcol",
            "chunks/index.bsi1",
            "chunks/1_-3.bsm1",
        ] {
            assert!(alias(&format!("/assets/world/bsp/{endpoint}")).is_some());
        }
        for endpoint in [
            "visual-preview/../draft.json",
            "visual-preview/manifest.json",
            "chunks/other.txt",
            "chunks/../../private",
            "chunks/-_1.bcol",
            "chunks/1_2_3.bcol",
        ] {
            assert!(alias(&format!("/assets/world/bsp/{endpoint}")).is_none());
        }
    }
    #[test]
    fn routes() {
        for path in [
            "/bsp-local/terrain?slot=1",
            "/bsp-project",
            "/pkg/x.wasm",
            "/static-mesh/inventory",
        ] {
            assert!(worker_route(path))
        }
        for path in [
            "/",
            "/editor.mjs",
            "/assets/meshes/test.l2m",
            "/asset-compiler.mjs",
        ] {
            assert!(!worker_route(path))
        }
    }
}
