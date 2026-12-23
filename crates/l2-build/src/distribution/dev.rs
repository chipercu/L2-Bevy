//! Development HTTPS. One bounded blocking TLS connection per task.
// Hyper parses the requests, including the same HTTP/1 limits as the preview.
use super::*;
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::{
    collections::HashMap,
    net::TcpStream,
    pin::Pin,
    sync::{Mutex, OnceLock},
    task::{Context, Poll},
};
struct Tls(StreamOwned<ServerConnection, TcpStream>);
impl hyper::rt::Read for Tls {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        mut dst: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        let mut temp = [0; 8192];
        let n = dst.remaining().min(temp.len());
        let len = self.0.read(&mut temp[..n])?;
        dst.put_slice(&temp[..len]);
        Poll::Ready(Ok(()))
    }
}
impl hyper::rt::Write for Tls {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        b: &[u8],
    ) -> Poll<io::Result<usize>> {
        Poll::Ready(self.0.write(b))
    }
    fn poll_flush(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(self.0.flush())
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.0.conn.send_close_notify();
        Poll::Ready(self.0.flush())
    }
}
fn encode_wasm(b: &[u8], encoding: &str) -> R<Vec<u8>> {
    type Cache = HashMap<String, (String, Vec<u8>)>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    let id = hash(b)?;
    if let Some((digest, v)) = cache.get(encoding)
        && *digest == id
    {
        return Ok(v.clone());
    }
    let mut data = vec![];
    if encoding == "br" {
        brotli::CompressorReader::new(b, 65536, 4, 22).read_to_end(&mut data)?;
    } else {
        let mut writer = flate2::write::GzEncoder::new(&mut data, flate2::Compression::fast());
        writer.write_all(b)?;
        writer.finish()?;
    }
    cache.insert(encoding.to_owned(), (id, data.clone()));
    Ok(data)
}
pub(super) fn local(req: &Req, mut r: Reply, name: &str, mut data: Vec<u8>) -> R<Reply> {
    r.headers_mut().insert("cache-control", "no-cache".parse()?);
    if name.ends_with(".wasm") {
        r.headers_mut().insert("vary", "Accept-Encoding".parse()?);
        let header = req
            .headers()
            .get("accept-encoding")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        for kind in ["br", "gzip"] {
            if header.split(',').any(|part| {
                let mut fields = part.split(';').map(str::trim);
                fields.next().unwrap_or("").eq_ignore_ascii_case(kind)
                    && fields.all(|s| {
                        s.strip_prefix("q=")
                            .is_none_or(|q| q.parse::<f32>().is_ok_and(|n| n > 0.))
                    })
            }) {
                if let Ok(v) = encode_wasm(&data, kind) {
                    data = v;
                    r.headers_mut().insert("content-encoding", kind.parse()?);
                }
                break;
            }
        }
    }
    body(r, name, data, req.method() == "HEAD", false)
}
fn web_file(name: &str) -> Option<PathBuf> {
    let lower = name.to_lowercase();
    if lower.contains(':')
        || lower.split('/').any(|part| {
            matches!(part, "security-local" | "credentials" | "secrets")
                || part.ends_with([' ', '.'])
        })
        || matches!(
            lower.rsplit_once('.').map(|(_, ext)| ext),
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
    {
        return None;
    }

    let file = if name.starts_with("assets/") {
        PathBuf::from(name)
    } else {
        Path::new("web").join(name)
    };
    Some(file)
}
fn route(req: &Req) -> R<Reply> {
    if !matches!(req.method().as_str(), "GET" | "HEAD") {
        let mut r = reply(405);
        r.headers_mut().insert("allow", "GET, HEAD".parse()?);
        return Ok(r);
    }
    let Some(name) = decode_path(req.uri().path()) else {
        return Ok(reply(403));
    };
    if matches!(name.as_str(), "favicon.ico" | "favicon.png") {
        return Ok(reply(204));
    }
    let Some(file) = web_file(&name) else {
        return Ok(reply(403));
    };
    let Ok(data) = bytes(&file) else {
        return Ok(reply(404));
    };
    local(req, reply(200), &name, data)
}
pub(crate) fn dev() -> R<()> {
    let dir = PathBuf::from(
        env::var("VITE_SSL_DIR")
            .unwrap_or_else(|_| "C:/Users/chipe/Desktop/SSL-SERT/ssl-fuzzy-app".into()),
    );
    let mut certs = vec![];
    for name in ["certificate.crt", "certificate_ca.crt"] {
        for c in CertificateDer::pem_file_iter(dir.join(name))? {
            certs.push(c?)
        }
    }
    let key = PrivateKeyDer::from_pem_file(dir.join("certificate.key"))?;
    let config = Arc::new(
        ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, key)?,
    );
    let port = env::var("VITE_DEV_PORT")
        .or_else(|_| env::var("PORT"))
        .unwrap_or("8030".into())
        .parse::<u16>()?;
    let listener = std::net::TcpListener::bind(("0.0.0.0", port))?;
    fs::create_dir_all("assets")?;
    if let Ok(b) = bytes(Path::new("web/pkg/l2_bevy_bg.wasm")) {
        for kind in ["br", "gzip"] {
            let _ = encode_wasm(&b, kind);
        }
    }
    println!(
        "[l2-bevy] https://{}/",
        env::var("VITE_PUBLIC_HOST").unwrap_or("fuzzy-app.ru".into())
    );
    println!("[l2-bevy] listen {}", listener.local_addr()?);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .max_blocking_threads(32)
        .build()?;
    let permits = Arc::new(tokio::sync::Semaphore::new(32));
    loop {
        let guard = rt.block_on(permits.clone().acquire_owned())?;
        let (socket, _) = listener.accept()?;
        let tls = Tls(StreamOwned::new(
            ServerConnection::new(config.clone())?,
            socket,
        ));
        let handle = rt.handle().clone();
        rt.spawn_blocking(move || {
            let _guard = guard;
            let timeout = Some(Duration::from_secs(30));
            if tls.0.sock.set_read_timeout(timeout).is_err()
                || tls.0.sock.set_write_timeout(timeout).is_err()
            {
                return;
            }
            let service = service_fn(|req| async move {
                let mut res = if req.uri().to_string().len() > 8192 {
                    reply(414)
                } else {
                    route(&req).unwrap_or_else(|_| reply(503))
                };
                res.headers_mut().insert(
                    "strict-transport-security",
                    "max-age=31536000".parse().unwrap(),
                );
                Ok::<_, std::convert::Infallible>(res)
            });
            let _ = handle.block_on(
                hyper::server::conn::http1::Builder::new()
                    // The blocking TLS stream cannot probe for EOF while a response is pending.
                    .half_close(true)
                    .keep_alive(false)
                    .max_buf_size(16384)
                    .serve_connection(tls, service),
            );
        });
    }
}

#[test]
fn development_paths() {
    let file = |s: &str| decode_path(s.split('?').next().unwrap()).and_then(|name| web_file(&name));
    for (url, path) in [
        ("/", "web/index.html"),
        ("/assets/world/a.bin?v=1", "assets/world/a.bin"),
        ("/assets/world/height.bin", "assets/world/height.bin"),
        ("/pkg/l2_bevy.js", "web/pkg/l2_bevy.js"),
    ] {
        assert_eq!(file(url).as_deref(), Some(Path::new(path)));
    }
    for url in [
        "/../secret",
        "/%2e%2e/secret",
        "/.env",
        "/assets/.git/config",
        "/a%5cb",
        "/a%00b",
        "/a:b",
        "/a%20",
        "/a.",
        "/%zz",
        "/certificate.key",
        "/assets/backup.SQL",
        "/pkg/client.js.map",
        "/secrets/config.json",
        "/assets/release.tmp",
        "/credentials/token.json",
    ] {
        assert!(file(url).is_none(), "{url}");
    }
}
#[cfg(test)]
#[path = "../../tests/support/links.rs"]
mod links;

#[test]
fn reject_public_symlink() {
    let root = std::env::temp_dir().join(format!("l2-dev-link-{}", std::process::id()));
    let web = root.join("web");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&web).unwrap();
    let file = root.join("secret");
    let link = web.join("link");
    fs::write(&file, b"fixture").unwrap();
    links::with_link(&file, &link, || {
        assert_eq!(bytes(&link).unwrap_err().to_string(), "Unexpected symlink");
    });
    fs::write(web.join("index.html"), b"fixture").unwrap();
    assert_eq!(bytes(&web.join("index.html")).unwrap(), b"fixture");
    fs::remove_dir_all(root).unwrap();
}
