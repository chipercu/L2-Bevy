//! HTTP/1 backend behind the TLS proxy, and a separate loopback preview.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use http_body_util::Full;
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use ring::rand::{SecureRandom, SystemRandom};
use stage::{PREFIX, SIGNED, Snapshot};
use std::{
    sync::{Arc, RwLock},
    time::Duration,
};
type Reply = Response<Full<Bytes>>;
type Req = Request<Incoming>;
type Versions = Arc<RwLock<Vec<Arc<Snapshot>>>>;
struct Site {
    versions: Versions,
    identity: String,
    preview: bool,
    port: u16,
}
const CSP: &str = "object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'; connect-src 'self'; worker-src 'self'; img-src 'self' data: blob:; frame-src 'none'";
fn headers(res: &mut Reply, nonce: &str) {
    let h = res.headers_mut();
    let extra = if nonce.is_empty() {
        String::new()
    } else {
        format!(" 'nonce-{nonce}'")
    };
    let policy = if nonce.is_empty() {
        CSP.into()
    } else {
        format!("{CSP}; script-src 'self' 'wasm-unsafe-eval'{extra}; script-src-attr 'none'")
    };
    h.insert("content-security-policy", policy.parse().unwrap());
    h.insert("content-security-policy-report-only",format!("default-src 'self'; script-src 'self' 'wasm-unsafe-eval'{extra}; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; worker-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'").parse().unwrap());
}
fn reply(status: u16) -> Reply {
    let mut res = Response::builder()
        .status(status)
        .header("cache-control", "no-store")
        .header("x-content-type-options", "nosniff")
        .header("x-frame-options", "DENY")
        .header("referrer-policy", "no-referrer")
        .header("cross-origin-opener-policy", "same-origin")
        .header("cross-origin-embedder-policy", "require-corp")
        .header("cross-origin-resource-policy", "same-origin")
        .body(Full::new(Bytes::new()))
        .unwrap();
    headers(&mut res, "");
    res
}
fn body(mut res: Reply, name: &str, mut data: Vec<u8>, head: bool, nonce: bool) -> R<Reply> {
    if name == "index.html" && nonce {
        let mut b = [0; 24];
        SystemRandom::new().fill(&mut b).map_err(|_| "nonce")?;
        let token = STANDARD.encode(b);
        headers(&mut res, &token);
        data = String::from_utf8(data)?
            .replacen(
                r#"<script type="module" src="./bootstrap.mjs">"#,
                &format!(r#"<script type="module" nonce="{token}" src="./bootstrap.mjs">"#),
                1,
            )
            .into_bytes()
    }
    let mime = match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "mjs" | "js" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    res.headers_mut().insert("content-type", mime.parse()?);
    res.headers_mut()
        .insert("content-length", data.len().into());
    if !head {
        *res.body_mut() = Full::new(Bytes::from(data))
    }
    Ok(res)
}
fn number(s: &str) -> Option<u64> {
    s.parse::<u64>()
        .ok()
        .filter(|n| n.to_string() == s && *n > 0 && *n <= 9007199254740991)
}
fn decode_path(input: &str) -> Option<String> {
    let mut buf = vec![];
    let mut it = input.bytes();
    while let Some(c) = it.next() {
        buf.push(if c == b'%' {
            let a = [it.next()?, it.next()?];
            u8::from_str_radix(std::str::from_utf8(&a).ok()?, 16).ok()?
        } else {
            c
        })
    }
    let path = String::from_utf8(buf).ok()?;
    if path == "/" {
        return Some("index.html".into());
    }
    let name = path.strip_prefix('/')?;
    if name.split('/').any(|s| {
        s.is_empty() || s.starts_with('.') || s.contains('\\') || s.chars().any(char::is_control)
    }) {
        return None;
    }
    Some(name.to_owned())
}
fn serve(site: &Site, req: &Req) -> R<Reply> {
    let head = req.method() == "HEAD";
    if !head && req.method() != "GET" {
        let mut r = reply(405);
        r.headers_mut().insert("allow", "GET, HEAD".parse()?);
        return Ok(r);
    }
    let uri = req.uri();
    if uri.to_string().len() > 8192 {
        return Ok(reply(414));
    }
    let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok());
    let mut path = uri.path();
    let mut version = None;
    if !site.preview
        && let Some(rest) = path.strip_prefix("/client/")
    {
        let Some((id, _)) = rest.split_once('/') else {
            return Ok(reply(404));
        };
        version = number(id);
        if version.is_none() {
            return Ok(reply(400));
        }
        path = &rest[id.len()..]
    }
    let Some(name) = decode_path(path) else {
        return Ok(reply(404));
    };
    let mut r = reply(200);
    if site.preview {
        if header("host") != Some(&format!("127.0.0.1:{}", site.port))
            || header("sec-fetch-site") == Some("cross-site")
        {
            return Ok(reply(403));
        }
        let data = if name == "release-trust.mjs" {
            b"export const releaseTrustKey=null,productionMode=false,localMode='release';".to_vec()
        } else {
            let file = if stage::WEB.contains(&name.as_str()) {
                Path::new("web").join(&name)
            } else if name == "assets/distribution/release.json"
                || stage::asset_path(&name) && !name.starts_with("assets/distribution/packs/")
            {
                mode("preview")?.0.join(&name[PREFIX.len()..])
            } else {
                return Ok(reply(404));
            };
            let Ok(data) = bytes(&file) else {
                return Ok(reply(404));
            };
            data
        };
        return development::local(req, r, &name, data);
    }
    let expected = req.headers().get_all("x-l2-expected-sequence");
    let expected = if expected.iter().next().is_some() {
        let Some(n) = header("x-l2-expected-sequence").and_then(number) else {
            return Ok(reply(400));
        };
        if expected.iter().count() != 1 {
            return Ok(reply(400));
        }
        Some(n)
    } else {
        None
    };
    let all = site.versions.read().unwrap().clone();
    let t = now()?;
    let s = if let Some(n) = version {
        let Some(s) = all
            .iter()
            .find(|s| s.seq == n && s.memory.contains_key(&name))
        else {
            return Ok(reply(404));
        };
        s
    } else if stage::asset_path(&name) {
        if all[0].expires <= t {
            return Ok(reply(503));
        }
        let Some(s) = all
            .iter()
            .find(|s| s.expires > t && s.disk.contains_key(&name))
        else {
            return Ok(reply(404));
        };
        s
    } else {
        &all[0]
    };
    r.headers_mut()
        .insert("x-l2-release-sequence", s.seq.into());
    if t >= s.expires {
        *r.status_mut() = hyper::StatusCode::SERVICE_UNAVAILABLE;
        return Ok(r);
    }
    if expected.is_some_and(|n| n != s.seq) {
        *r.status_mut() = hyper::StatusCode::CONFLICT;
        return Ok(r);
    }
    if version.is_none() && name == "index.html" && header("sec-fetch-mode") == Some("navigate") {
        *r.status_mut() = hyper::StatusCode::FOUND;
        let q = uri.query().map_or(String::new(), |q| format!("?{q}"));
        r.headers_mut().insert(
            "location",
            format!("/client/{}/index.html{q}", s.seq).parse()?,
        );
        return Ok(r);
    }
    if let Some(b) = s.memory.get(&name) {
        return body(r, &name, b.clone(), head, name != SIGNED);
    }
    let Some((size, digest)) = s.disk.get(&name) else {
        return Ok(reply(404));
    };
    let p = s.root.join(&name);
    safe(&p)?;
    if fs::metadata(&p)?.len() != *size {
        return Ok(reply(503));
    }
    let b = bytes(&p)?;
    if hash(&b)? != *digest {
        return Ok(reply(503));
    }
    r.headers_mut().insert("cache-control", "no-cache".parse()?);
    body(r, &name, b, head, false)
}
fn snapshots(state: PathBuf, key: Vec<u8>) -> R<Versions> {
    let state = state.canonicalize()?;
    let path = state.join("active.json");
    let active = doc(&path)?;
    let s = stage::selected(&state, &active, &key)?;
    stage::accept(&state, &s)?;
    let mut items = vec![Arc::new(s)];
    for v in active["history"].as_array().into_iter().flatten().take(3) {
        if let Ok(old) = stage::selected(&state, v, &key)
            && old.seq < items[0].seq
            && items.iter().all(|s| s.seq != old.seq)
        {
            items.push(Arc::new(old))
        }
    }
    items.sort_by_key(|s| std::cmp::Reverse(s.seq));
    let versions = Arc::new(RwLock::new(items));
    let shared = versions.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let update = || -> R<()> {
                let active = doc(&path)?;
                if sequence(&active)? <= shared.read().unwrap()[0].seq {
                    return Ok(());
                }
                let next = stage::selected(&state, &active, &key)?;
                stage::accept(&state, &next)?;
                let mut all = shared.write().unwrap();
                println!("Production activated sequence {}", next.seq);
                all.insert(0, Arc::new(next));
                all.truncate(4);
                Ok(())
            };
            if let Err(e) = update() {
                eprintln!("Production refresh rejected: {e}")
            }
        }
    });
    Ok(versions)
}
fn owner() -> R<()> {
    let Ok(s) = env::var("L2_BACKEND_OWNER_PID") else {
        return Ok(());
    };
    let pid = s.parse::<u32>().unwrap_or_default();
    ensure(pid > 0, "Invalid backend owner PID")?;
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn OpenProcess(access: u32, inherit: i32, id: u32) -> isize;
            fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        }
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn NtQueryInformationProcess(
                h: isize,
                kind: u32,
                p: *mut usize,
                len: u32,
                written: *mut u32,
            ) -> i32;
        }
        let mut info = [0usize; 6];
        // SAFETY: PROCESS_BASIC_INFORMATION occupies six pointer-width fields on Windows.
        ensure(
            unsafe {
                NtQueryInformationProcess(
                    -1,
                    0,
                    info.as_mut_ptr(),
                    std::mem::size_of_val(&info) as u32,
                    std::ptr::null_mut(),
                )
            } == 0
                && info[5] == pid as usize,
            "Invalid backend owner PID",
        )?;
        // SAFETY: request SYNCHRONIZE only and hold the handle until exit.
        let handle = unsafe { OpenProcess(0x00100000, 0, pid) };
        ensure(handle != 0, "Invalid backend owner PID")?;
        std::thread::spawn(move || {
            unsafe { WaitForSingleObject(handle, u32::MAX) };
            std::process::exit(0)
        });
    }
    #[cfg(target_os = "linux")]
    {
        let parent = || {
            fs::read_to_string("/proc/self/status").ok().and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("PPid:")?.trim().parse::<u32>().ok())
            })
        };
        ensure(parent() == Some(pid), "Invalid backend owner PID")?;
        std::thread::spawn(move || {
            while parent() == Some(pid) {
                std::thread::sleep(Duration::from_secs(1))
            }
            std::process::exit(0)
        });
    }
    Ok(())
}
pub fn run(prod: Option<(PathBuf, PathBuf)>) -> R<()> {
    let preview = prod.is_none();
    let (versions, identity) = if let Some((state, file)) = prod {
        owner()?;
        let key = bytes(&file)?;
        let id = stage::identity(&state, &key)?;
        (snapshots(state, key)?, id)
    } else {
        (Default::default(), String::new())
    };
    let (host, port) = if preview {
        (
            "127.0.0.1".to_string(),
            env::var("VITE_DEV_PORT").unwrap_or("8030".into()),
        )
    } else {
        (
            env::var("L2_PRODUCTION_BIND").unwrap_or("127.0.0.1".into()),
            env::var("L2_PRODUCTION_PORT").unwrap_or("8032".into()),
        )
    };
    ensure(
        matches!(host.as_str(), "127.0.0.1" | "0.0.0.0"),
        "Invalid production bind address",
    )?;
    let port = port.parse::<u16>()?;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let listener = tokio::net::TcpListener::bind((host.as_str(), port))
                .await
                .map_err(|e| format!("Production port already occupied or unavailable: {e}"))?;
            let port = listener.local_addr()?.port();
            let site = Arc::new(Site {
                versions,
                identity,
                preview,
                port,
            });
            println!(
                "{} http://{host}:{port}/",
                if preview {
                    "[l2-bevy]"
                } else {
                    "Production backend:"
                }
            );
            let permits = Arc::new(tokio::sync::Semaphore::new(64));
            loop {
                let permit = permits.clone().acquire_owned().await?;
                let (socket, _) = listener.accept().await?;
                let site = site.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let service = service_fn(move |req| {
                        let site = site.clone();
                        async move {
                            let res = tokio::task::spawn_blocking(move || {
                                let mut r = serve(&site, &req).unwrap_or_else(|_| reply(503));
                                if !site.preview {
                                    r.headers_mut().insert(
                                        "x-l2-backend-identity",
                                        site.identity.parse().unwrap(),
                                    );
                                }
                                r
                            })
                            .await
                            .unwrap_or_else(|_| reply(503));
                            Ok::<_, std::convert::Infallible>(res)
                        }
                    });
                    let mut h = hyper::server::conn::http1::Builder::new();
                    h.max_buf_size(16384)
                        .timer(hyper_util::rt::TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(10));
                    let conn = h.serve_connection(hyper_util::rt::TokioIo::new(socket), service);
                    let _ = tokio::time::timeout(Duration::from_secs(30), conn).await;
                });
            }
        })
}

#[path = "dev.rs"]
mod development;
pub(super) use development::dev;
pub(super) fn health(expected: Option<&String>) -> R<()> {
    let port = env::var("L2_PRODUCTION_PORT")
        .unwrap_or("8032".into())
        .parse::<u16>()?;
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(4)))?;
    write!(
        stream,
        "HEAD / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )?;
    let mut response = String::new();
    stream.take(16384).read_to_string(&mut response)?;
    let seq = response
        .lines()
        .filter_map(|s| s.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("x-l2-release-sequence"))
        .map(|(_, v)| v.trim())
        .ok_or("Missing release sequence")?;
    ensure(
        response.starts_with("HTTP/1.1 200 ")
            && number(seq).is_some()
            && expected.is_none_or(|n| n == seq),
        "Unhealthy release",
    )?;
    println!("{seq}");
    Ok(())
}

#[test]
fn public_release_routes() {
    let hash = "ab".repeat(32);
    let allowed = |url: &str| {
        decode_path(url.split('?').next().unwrap()).is_some_and(|v| {
            v == SIGNED || stage::asset_path(&v) || stage::bootstrap(true).any(|n| n == v)
        })
    };
    for path in [
        "/",
        "/index.html?v=1",
        "/bootstrap.mjs",
        "/assets/distribution/release.signed.json",
        "/assets/distribution/blobs/ab/HASH",
        "/assets/distribution/releases/HASH/l2_bevy.js",
        "/assets/distribution/releases/HASH/snippets/example/inline0.js",
        "/assets/distribution/releases/HASH/snippets/a.js",
    ] {
        assert!(allowed(&path.replace("HASH", &hash)), "{path}");
    }
    for path in [
        "/editor.mjs",
        "/pkg/l2_bevy.js",
        "/assets/world/height.bin",
        "/assets/distribution/release.json",
        "/assets/distribution/manifest.json",
        "/.env",
        "/scripts/serve.mjs",
        "/assets/distribution/blobs/ff/HASH",
        "/%",
        "/%FF",
        "/index.html%00",
        "/index.html%0a",
        "/../index.html",
        "/%2e%2e/index.html",
        "/scripts/publish-assets.mjs",
    ] {
        assert!(!allowed(&path.replace("HASH", &hash)), "{path}");
    }
    for path in [
        "../secret.js",
        "debug.js.map",
        "%2e%2e/l2_bevy.js",
        "a%5cb.js",
    ] {
        assert!(
            !allowed(&format!(
                "/assets/distribution/releases/{hash}/snippets/{path}"
            )),
            "{path}"
        );
    }
}
