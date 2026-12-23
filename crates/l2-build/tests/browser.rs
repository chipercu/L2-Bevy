//! Explicit browser integration run. Never reuse an owner's browser profile.
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
struct Session(PathBuf, Child);
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.1.kill();
        let _ = self.1.wait();
        for _ in 0..20 {
            if !self.0.exists() || fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100))
        }
        eprintln!("Chrome profile remains at {}", self.0.display())
    }
}
fn browser() -> PathBuf {
    if let Some(path) = env::var_os("L2_CHROME") {
        return path.into();
    }
    for dir in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = env::var_os(dir) {
            for name in [
                "Google/Chrome/Application/chrome.exe",
                "Microsoft/Edge/Application/msedge.exe",
            ] {
                let path = Path::new(&base).join(name);
                if path.is_file() {
                    return path;
                }
            }
        }
    }
    "google-chrome".into()
}
fn allowed(file: &str) -> bool {
    file.split('/').all(|p| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
    }) && ((file.starts_with("tests/browser/")
        && (file.ends_with(".js") || file == "tests/browser/index.html"))
        || (file.starts_with("web/") && file.ends_with(".mjs") && !file[4..].contains('/'))
        || matches!(
            file,
            "tools/bsp-webgpu-precision.mjs"
                | "crates/l2-materials/src/editor/nodes.json"
                | "tools/l2-world-extractor/log-summary.mjs"
                | "tools/l2-world-extractor/legacy/bsp-visibility-math.mjs"
                | "tools/l2-world-extractor/web/app.js"
                | "tools/bsp-worker/overlay-store.mjs"
                | "crates/l2-build/tests/two-blobs.hex"
        ))
}
#[path = "browser/maps.rs"]
mod maps;
#[path = "browser/release.rs"]
mod release;
fn module_sources(
    root: &Path,
    dir: &Path,
    sources: &mut Vec<(String, String)>,
) -> std::io::Result<()> {
    for item in fs::read_dir(dir)? {
        let entry = item?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            module_sources(root, &path, sources)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "mjs") {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            sources.push((name, fs::read_to_string(path)?));
        }
    }
    Ok(())
}

fn syntax_inputs() -> R<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut sources = Vec::new();
    for dir in ["web", "scripts"] {
        module_sources(&root, &root.join(dir), &mut sources)?;
    }
    sources.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(serde_json::to_vec(&sources)?)
}

fn installed_mesh() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let base = root.join("content/Maps/17_22/BSP/base");
    let dir = if base.exists() {
        base
    } else {
        root.join("assets/world/bsp/visual-preview")
    };
    dir.join("diagnostic-collision.bci1")
}

async fn serve(
    fixture: Bytes,
    maps: Bytes,
    req: Request<Incoming>,
    prefix: &str,
    tx: mpsc::Sender<Value>,
) -> Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let file = req.uri().path().strip_prefix(prefix).unwrap_or("");
    let response = |code, kind, data: Vec<u8>| {
        Response::builder()
            .status(code)
            .header("Content-Type", kind)
            .header("Cache-Control", "no-store")
            .body(Full::new(Bytes::from(data)))
            .unwrap()
    };
    if req.method() == "GET" && file == "tests/browser/installed.bci1" {
        return Ok(match fs::read(installed_mesh()) {
            Ok(data) => response(200, "application/octet-stream", data),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                response(204, "text/plain", vec![])
            }
            Err(e) => response(500, "text/plain", e.to_string().into_bytes()),
        });
    }
    if req.method() == "GET" && file == "tests/browser/modules.json" {
        return Ok(match syntax_inputs() {
            Ok(data) => response(200, "application/json", data),
            Err(e) => response(500, "text/plain", e.to_string().into_bytes()),
        });
    }
    if req.method() == "GET" && file == "tests/browser/maps.json" {
        return Ok(response(200, "application/json", maps.to_vec()));
    }
    if req.method() == "GET" && file == "tests/browser/release.json" {
        return Ok(response(200, "application/json", fixture.to_vec()));
    }
    if req.method() == "POST" && file == "tests/browser/result" {
        if let Ok(body) = Limited::new(req.into_body(), 65536).collect().await
            && let Ok(result) = serde_json::from_slice(&body.to_bytes())
        {
            let _ = tx.send(result);
            return Ok(response(200, "text/plain", vec![]));
        }
    } else if req.method() == "GET" && allowed(file) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if let Ok(data) = fs::read(root.join(file)) {
            return Ok(response(
                200,
                if file.ends_with(".html") {
                    "text/html; charset=utf-8"
                } else {
                    "text/javascript; charset=utf-8"
                },
                data,
            ));
        }
    }
    Ok(response(404, "text/plain", vec![]))
}
#[test]
fn restricted_files() {
    assert!(allowed("web/l2pack.mjs"));
    assert!(!allowed("web/../Cargo.toml"));
    assert!(!allowed("web/pkg/a.mjs"));
    assert!(!allowed("assets/a.js"))
}
#[tokio::test]
#[ignore = "requires a desktop browser or Linux CI"]
async fn browser_modules() -> R<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let mut nonce = [0; 16];
    SystemRandom::new().fill(&mut nonce).unwrap();
    let id = format!("{:032x}", u128::from_le_bytes(nonce));
    let fixture = release::fixture(&id)?;
    let (maps, map_count) = maps::fixture(&id)?;
    let prefix = format!("/{id}/");
    let url = format!(
        "http://{}{prefix}tests/browser/index.html",
        listener.local_addr()?
    );
    let profile = env::temp_dir().join(format!("l2-browser-{id}"));
    fs::create_dir(&profile)?;
    let mut cmd = Command::new(browser());
    cmd.args([
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-background-networking",
        "--disable-extensions",
        "--disable-sync",
        "--disable-dev-shm-usage",
    ]);
    if cfg!(target_os = "linux") && env::var_os("GITHUB_ACTIONS").is_some() {
        cmd.arg("--headless=new").arg(&url);
    } else {
        cmd.arg(format!("--app={url}"));
    }
    let child = cmd
        .arg(format!("--user-data-dir={}", profile.display()))
        .stdout(Stdio::null())
        .spawn()
        .inspect_err(|_| {
            let _ = fs::remove_dir(&profile);
        })?;
    let mut session = Session(profile, child);
    let (tx, rx) = mpsc::channel();
    let report = tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            if let Ok(result) = rx.try_recv() {
                return Ok::<Value, std::io::Error>(result);
            }
            if let Some(status) = session.1.try_wait()? {
                return Err(std::io::Error::other(format!("browser exited {status}")));
            }
            if let Ok(accepted) =
                tokio::time::timeout(Duration::from_millis(100), listener.accept()).await
            {
                let (socket, _) = accepted?;
                let prefix = prefix.clone();
                let tx = tx.clone();
                let fixture = fixture.clone();
                let maps = maps.clone();
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .serve_connection(
                            TokioIo::new(socket),
                            service_fn(move |req| {
                                let path = prefix.clone();
                                let tx = tx.clone();
                                let fixture = fixture.clone();
                                let maps = maps.clone();
                                async move { serve(fixture, maps, req, &path, tx).await }
                            }),
                        )
                        .await;
                });
            }
        }
    })
    .await??;
    println!("{report}");
    assert_eq!(report["failures"], serde_json::json!([]));
    let installed = installed_mesh().try_exists()?;
    if !installed {
        eprintln!("No installed BSP collision mesh, skipping V188 coverage");
    }
    assert_eq!(report["count"], 97 + map_count + usize::from(installed));
    Ok(())
}
