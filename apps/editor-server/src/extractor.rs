//! Isolated loopback interface for the archive extractor. No editor session shared.
use super::{
    Arc, BodyExt, Bytes, Duration, Error, Full, Incoming, Infallible, Reply, Request, Response,
    TcpListener, TokioIo, TokioTimer, allowed, isolated, service_fn, small,
};
use serde_json::{Value as V, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
type R<T> = Result<T, Error>;
mod files;
mod jobs;
mod logs;
mod metrics;

#[derive(Default)]
struct State {
    job: V,
    diagnostics: V,
    logs: logs::Logs,
}
struct Studio {
    key: String,
    config: PathBuf,
    state: Mutex<State>,
    metrics: Mutex<metrics::Sample>,
    settings: Mutex<()>,
}
impl Studio {
    fn new(config: PathBuf) -> R<Self> {
        let mut buf = [0u8; 32];
        getrandom::fill(&mut buf).map_err(|_| "session randomness unavailable")?;
        Ok(Self {
            key: buf.iter().map(|x| format!("{x:02x}")).collect(),
            config,
            state: Mutex::default(),
            metrics: Mutex::default(),
            settings: Mutex::new(()),
        })
    }
    fn load(&self) -> R<V> {
        let _lock = self.settings.lock().unwrap();
        match fs::read(&self.config) {
            Ok(b) => files::normalize(&serde_json::from_slice(&b)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(V::Null),
            Err(e) => Err(e.into()),
        }
    }
}
fn reply(status: u16, kind: &str, b: Vec<u8>) -> Reply {
    Response::builder()
        .status(status)
        .header("Content-Type", kind)
        .header("Cache-Control", "no-store")
        .body(
            Full::new(Bytes::from(b))
                .map_err(|never| match never {})
                .boxed_unsync(),
        )
        .unwrap()
}
fn send(status: u16, v: V) -> Reply {
    reply(
        status,
        "application/json; charset=utf-8",
        serde_json::to_vec(&v).unwrap(),
    )
}
fn query<'a>(q: &'a str, name: &str) -> String {
    q.split('&')
        .filter_map(|x| x.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| {
            percent_encoding::percent_decode_str(&v.replace('+', " "))
                .decode_utf8_lossy()
                .into_owned()
        })
        .unwrap_or_default()
}
fn get(ctx: &Studio, path: &str, q: &str) -> R<Reply> {
    let v = match path {
        "/settings" => ctx.load()?,
        "/status" => ctx.state.lock().unwrap().job.clone(),
        "/metrics" => ctx.metrics.lock().unwrap().read()?,
        "/performance" => json!({"workers":jobs::workers(),"memoryBudgetGB":12}),
        "/logs" => {
            let after = query(q, "after");
            ctx.state
                .lock()
                .unwrap()
                .logs
                .read(if after.is_empty() { 0 } else { after.parse()? })
        }
        "/diagnostics" => logs::page(&ctx.state.lock().unwrap().diagnostics, q),
        "/packages" => files::packages(&ctx.load()?)?,
        "/regions" => json!(files::regions(&ctx.load()?)?),
        "/textures" | "/summary" => {
            let v = files::registry(&ctx.load()?)?;
            if path == "/summary" {
                let rows = v.as_array().ok_or("invalid registry")?;
                json!({"total":rows.len(),"success":rows.iter().filter(|v|v["error"].is_null()).count(),"version":"0.2.12","decoder":5})
            } else {
                v
            }
        }
        _ if path.starts_with("/preview/") => {
            return Ok(reply(
                200,
                "image/png",
                files::preview(&ctx.load()?, path[9..].parse()?)?,
            ));
        }
        _ if path.starts_with("/terrain/") => files::terrain(&ctx.load()?, &path[9..])?,
        _ => return Ok(send(404, json!({}))),
    };
    Ok(send(200, v))
}
async fn route(req: Request<Incoming>, ctx: Arc<Studio>) -> R<Reply> {
    let path = req.uri().path().to_owned();
    let q = req.uri().query().unwrap_or("").to_owned();
    if req.method() == "GET" {
        let public = match path.as_str() {
            "/" => Some(("text/html; charset=utf-8", "web/index.html".to_owned())),
            "/log-summary.mjs" => {
                Some(("text/javascript; charset=utf-8", "log-summary.mjs".into()))
            }
            "/app.js" | "/views/textures.js" | "/views/studio.js" => {
                Some(("text/javascript; charset=utf-8", format!("web{path}")))
            }
            "/styles/theme.css" => Some(("text/css; charset=utf-8", "web/styles/theme.css".into())),
            _ => None,
        };
        if let Some((kind, file)) = public {
            let mut data =
                tokio::fs::read_to_string(Path::new("tools/l2-world-extractor").join(file)).await?;
            if path == "/" {
                data = data.replace("__TOKEN__", &ctx.key)
            }
            return Ok(reply(200, kind, data.into_bytes()));
        }
    }
    if req
        .headers()
        .get("x-token")
        .is_none_or(|v| v.as_bytes() != ctx.key.as_bytes())
    {
        return Ok(small(403, ""));
    }
    if req.method() == "GET" {
        return tokio::task::spawn_blocking(move || get(&ctx, &path, &q)).await?;
    }
    if req.method() != "POST" {
        return Ok(send(404, json!({})));
    }
    let mut bytes = vec![];
    let mut body = req.into_body();
    while let Some(frame) = body.frame().await {
        if let Ok(data) = frame?.into_data() {
            if bytes.len() + data.len() > 65536 {
                return Ok(small(413, ""));
            }
            bytes.extend_from_slice(&data)
        }
    }
    let args: V = serde_json::from_slice(&bytes)?;
    tokio::task::spawn_blocking(move || match path.as_str() {
        "/settings" => {
            let _lock = ctx.settings.lock().unwrap();
            Ok(send(200, files::save(&ctx.config, &args)?))
        }
        "/scan" => Ok(send(200, json!(files::maps(&args)?))),
        "/run" | "/bsp/run" | "/bsp/install" => jobs::submit(ctx, &path, args),
        _ => Ok(send(404, json!({}))),
    })
    .await?
}
pub async fn serve() -> R<()> {
    let config = files::config()?;
    let ctx = Arc::new(Studio::new(config)?);
    let host = "127.0.0.1:8787";
    let listener = TcpListener::bind(host).await?;
    println!("http://{host}");
    let limit = Arc::new(tokio::sync::Semaphore::new(64));
    loop {
        let (socket, _) = listener.accept().await?;
        let Ok(permit) = limit.clone().try_acquire_owned() else {
            continue;
        };
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let service = service_fn(move |req: Request<Incoming>| {
                let ctx = ctx.clone();
                async move {
                    let res = if !allowed(req.headers(), host) || req.uri().authority().is_some() {
                        small(403, "")
                    } else {
                        match route(req, ctx).await {
                            Ok(r) => r,
                            Err(e) => send(400, json!({"error":e.to_string()})),
                        }
                    };
                    Ok::<_, Infallible>(isolated(res))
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
