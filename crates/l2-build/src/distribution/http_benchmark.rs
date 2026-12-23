//! Loopback-only synthetic HTTP/1.1 test. Count actual bytes sent and verify each response.
use super::*;
use http_body_util::Full;
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use std::{
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
#[derive(Default)]
struct Counters {
    requests: AtomicUsize,
    bytes: AtomicUsize,
}
fn get(addr: SocketAddr, path: &str, digest: &str) -> io::Result<Vec<u8>> {
    let timeout = Some(Duration::from_secs(30));
    let mut stream = TcpStream::connect_timeout(&addr, timeout.unwrap())?;
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    write!(
        stream,
        "GET /{path}/{digest} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )?;
    let mut response = vec![];
    stream.take(17 << 20).read_to_end(&mut response)?;
    let at = response
        .windows(4)
        .position(|s| s == b"\r\n\r\n")
        .ok_or(io::Error::other("HTTP response"))?;
    let data = response.split_off(at + 4);
    if !response.starts_with(b"HTTP/1.1 200 ") || hash(&data).as_deref().ok() != Some(digest) {
        return Err(io::Error::other("HTTP integrity"));
    }
    Ok(data)
}
pub fn run(options: &[String]) -> R<()> {
    let values = match options {
        [] => [128, 4096, 5, 3, 6],
        [a, b, c, d, e] => [
            a.parse::<usize>()?,
            b.parse()?,
            c.parse()?,
            d.parse()?,
            e.parse()?,
        ],
        _ => return Err("Invalid benchmark arguments".into()),
    };
    let [count, size, delay, rounds, parallelism] = values;
    ensure(
        (1..=4096).contains(&count)
            && (4..=16 << 20).contains(&size)
            && count * (size + 48) + 16 <= 16 << 20
            && delay <= 1000
            && (1..=20).contains(&rounds)
            && (1..=32).contains(&parallelism),
        "Invalid benchmark configuration",
    )?;
    let mut files = HashMap::new();
    let mut digests = vec![];
    let mut rows = vec![];
    for i in 0..count {
        let mut b = vec![0; size];
        b[..4].copy_from_slice(&(i as u32).to_be_bytes());
        let id = hash(&b)?;
        files.insert(format!("/blob/{id}"), Bytes::from(b));
        rows.push(json!({"sha256":id,"bytes":size}));
        digests.push(id);
    }
    let (pack, names) = packs::encode(rows.iter().collect(), |id, _| {
        Ok(files[&format!("/blob/{id}")].to_vec())
    })?;
    let digest = hash(&pack)?;
    let index = json!({"schema":1,"contentVersion":"fixture","packs":[{"sha256":digest,"bytes":pack.len(),"blobs":names}],"loose":[]});
    let manifest = json!({"assets":rows,"contentVersion":"fixture"});
    files.insert(format!("/pack/{digest}"), Bytes::from(pack));
    let files = Arc::new(files);
    let counters = Arc::new(Counters::default());
    let stats = counters.clone();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let listener = rt.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let addr = listener.local_addr()?;
    rt.spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let files = files.clone();
            let stats = stats.clone();
            tokio::spawn(async move {
                let service = service_fn(move |req: Request<Incoming>| {
                    let data = files.get(req.uri().path()).cloned();
                    let stats = stats.clone();
                    async move {
                        let response = if let Some(data) = data
                            && req.method() == "GET"
                        {
                            tokio::time::sleep(Duration::from_millis(delay as u64)).await;
                            stats.requests.fetch_add(1, Relaxed);
                            stats.bytes.fetch_add(data.len(), Relaxed);
                            Response::new(Full::new(data))
                        } else {
                            Response::builder()
                                .status(404)
                                .body(Full::new(Bytes::new()))
                                .unwrap()
                        };
                        Ok::<_, std::convert::Infallible>(response)
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(socket), service)
                    .await;
            });
        }
    });
    let mut samples = vec![];
    for i in 0..rounds {
        for j in 0..3 {
            let mode = ["blobs", "parallel-blobs", "pack"][(i + j) % 3];
            let start = Instant::now();
            match mode {
                "pack" => packs::validate(&manifest, &index, |_| Ok(get(addr, "pack", &digest)?))?,
                "blobs" => {
                    for id in &digests {
                        get(addr, "blob", id)?;
                    }
                }
                _ => std::thread::scope(|scope| -> io::Result<()> {
                    let mut workers = vec![];
                    let ids = &digests;
                    for k in 0..count.min(parallelism) {
                        workers.push(scope.spawn(move || -> io::Result<()> {
                            for id in ids.iter().skip(k).step_by(parallelism) {
                                get(addr, "blob", id)?;
                            }
                            Ok(())
                        }));
                    }
                    for worker in workers {
                        worker
                            .join()
                            .map_err(|_| io::Error::other("worker failed"))??;
                    }
                    Ok(())
                })?,
            }
            samples.push(json!({"mode":mode,"requests":counters.requests.swap(0,Relaxed),"payloadBytes":counters.bytes.swap(0,Relaxed),"elapsedMs":start.elapsed().as_secs_f64()*1000.}));
        }
    }
    println!(
        "{}",
        json!({"schema":1,"environment":"loopback HTTP/1.1, one connection per request, sequential and bounded parallel requests, synthetic delay, SHA-256 verification, no OPFS or browser","count":count,"bytes":size,"latencyMs":delay,"rounds":rounds,"parallelism":parallelism,"samples":samples})
    );
    Ok(())
}
#[test]
fn invalid_limits_are_rejected() {
    assert!(run(&["0", "32", "0", "2", "6"].map(str::to_owned)).is_err());
}
