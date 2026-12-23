use super::*;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read},
    net::TcpStream,
    process::Child,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const HTML: &str = r#"production<script type="module" src="./bootstrap.mjs"></script>"#;
const DIST: &str = "assets/distribution";
const SIGNED: &str = "assets/distribution/release.signed.json";
const FILES: &[&str] = &[
    "index.html",
    "bootstrap.mjs",
    "release-trust.mjs",
    "startup-policy.mjs",
    "release-module-integrity.mjs",
    "release-integrity-probe.mjs",
    "release-signature.mjs",
    "release-freshness.mjs",
    "client-release.mjs",
    "client-launcher.mjs",
    "launcher-transfer.mjs",
    "launcher-aden.svg",
    "asset-fetch.mjs",
    "asset-manager.mjs",
    "asset-manifest.mjs",
    "asset-cache.mjs",
    "asset-worker.mjs",
    "asset-session.mjs",
    "asset-scheduler.mjs",
    "http-transfer.mjs",
    "startup.mjs",
];
fn put(file: impl AsRef<Path>, data: impl AsRef<[u8]>) {
    fs::create_dir_all(file.as_ref().parent().unwrap()).unwrap();
    fs::write(file, data).unwrap()
}
fn doc(path: impl AsRef<Path>) -> V {
    parse(&fs::read(path).unwrap())
}
fn canonical(path: &Path) -> String {
    let name = path.canonicalize().unwrap().to_str().unwrap().to_owned();
    name.strip_prefix(r"\\?\").unwrap_or(&name).to_owned()
}
fn key() -> Ed25519KeyPair {
    let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(der.as_ref()).unwrap()
}
fn public(k: &Ed25519KeyPair) -> Vec<u8> {
    [
        &[48, 42, 48, 5, 6, 3, 43, 101, 112, 3, 33, 0][..],
        k.public_key().as_ref(),
    ]
    .concat()
}
fn trust(k: &Ed25519KeyPair) -> String {
    format!(
        "export const productionMode = true;\nexport const releaseTrustKey = Uint8Array.from([{}]);\n",
        public(k)
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn sign(k: &Ed25519KeyPair, v: &V) -> V {
    let payload = v.to_string();
    json!({"schema":1,"payload":payload,"signature":hex(k.sign(payload.as_bytes()).as_ref())})
}
fn record(name: &str, b: &[u8]) -> V {
    json!({"name":name,"bytes":b.len(),"sha256":hash(b)})
}
fn fixture(root: &Path, k: &Ed25519KeyPair, n: u64) -> V {
    let asset = b"terrain";
    let sha = hash(asset);
    let assets = json!([{"path":"world/height.bin","bytes":asset.len(),"sha256":sha}]);
    let version = hash(assets.to_string().as_bytes());
    let dist = root.join(DIST);
    put(dist.join(format!("blobs/{}/{sha}", &sha[..2])), asset);
    let js = if n == 3 {
        "export default 3"
    } else {
        "export default 0"
    };
    let files = json!([
        record("l2_bevy.js", js.as_bytes()),
        record("l2_bevy_bg.wasm", b"\0asm")
    ]);
    let release = hash(
        json!({"contentVersion":version,"files":files})
            .to_string()
            .as_bytes(),
    );
    let engine = dist.join("releases").join(&release);
    put(engine.join("l2_bevy.js"), js);
    put(engine.join("l2_bevy_bg.wasm"), b"\0asm");
    let mut bootstrap = vec![];
    for &name in FILES {
        let data = match name {
            "release-trust.mjs" => trust(k),
            "index.html" => {
                if n == 1 {
                    HTML.to_string()
                } else {
                    "production v2".into()
                }
            }
            _ => format!("fixture {name}"),
        };
        put(root.join(name), &data);
        bootstrap.push(record(name, data.as_bytes()))
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let metadata = json!({"bootstrap":bootstrap,"schema":2,"manifest":{"schema":1,"contentVersion":version,"assets":assets},"contentVersion":version,"files":files,"releaseVersion":release,"sequence":n,"issuedAt":now,"expiresAt":now+120000});
    put(root.join(SIGNED), sign(k, &metadata).to_string());
    put(
        root.join(".production-ready"),
        json!({"schema":1,"releaseVersion":release}).to_string(),
    );
    json!({"schema":1,"sequence":n,"releaseVersion":release,"stage":canonical(root)})
}
struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn launch(cmd: &mut Command) -> (Server, u16) {
    let mut server = Server(cmd.stdout(Stdio::piped()).spawn().unwrap());
    let mut stream = BufReader::new(server.0.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        let _ = tx.send(line);
        let _ = std::io::copy(&mut stream, &mut std::io::sink());
    });
    let line = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let port = line
        .split_once("127.0.0.1:")
        .unwrap_or_else(|| panic!("{line}"))
        .1
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap()
        .parse()
        .unwrap();
    (server, port)
}
fn deny(cmd: &mut Command, reason: &str) {
    let mut server = Server(
        cmd.stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = server.0.try_wait().unwrap() {
            let mut err = String::new();
            server
                .0
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut err)
                .unwrap();
            assert!(
                !status.success() && reason.split('|').any(|s| err.contains(s)),
                "{reason}: {err}"
            );
            return;
        }
        assert!(Instant::now() < until, "unexpected running server");
        thread::sleep(Duration::from_millis(20))
    }
}
struct Response {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}
fn request(port: u16, method: &str, path: &str, extra: &str) -> Response {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{extra}\r\n"
    )
    .unwrap();
    let mut data = vec![];
    s.read_to_end(&mut data).unwrap();
    let i = data.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let mut lines = std::str::from_utf8(&data[..i]).unwrap().lines();
    let status = lines
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .map(|s| {
            let (k, v) = s.split_once(':').unwrap();
            (k.to_lowercase(), v.trim().to_owned())
        })
        .collect();
    Response {
        status,
        headers,
        body: data[i + 4..].to_vec(),
    }
}
#[track_caller]
fn wait_for(mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(100))
    }
}

#[path = "../support/links.rs"]
mod links;

#[test]
fn http_boundary_and_history() {
    let p = Project::new();
    let state = p.path("../state");
    let pointer = state.join("active.json");
    let root = p.path("../one");
    let k = key();
    p.put("../public.der", public(&k));
    let active = fixture(&root, &k, 1);
    let select = |v: &V| {
        let tmp = state.join("pointer.tmp");
        put(&tmp, v.to_string());
        fs::rename(tmp, &pointer).unwrap()
    };
    select(&active);
    let serve = || {
        let mut c = p.command(&["serve", "../state", "../public.der"]);
        c.env("L2_PRODUCTION_PORT", "0");
        c
    };
    let signed = root.join(SIGNED);
    let envelope = doc(&signed);
    let meta: V = serde_json::from_str(envelope["payload"].as_str().unwrap()).unwrap();
    let ready = root.join(".production-ready");
    let saved = fs::read(&ready).unwrap();
    fs::remove_file(&ready).unwrap();
    deny(&mut serve(), "");
    put(ready, saved);
    let mut invalid = envelope.clone();
    invalid["signature"] = json!("00".repeat(64));
    put(&signed, invalid.to_string());
    deny(&mut serve(), "");
    let mut expired = meta.clone();
    expired["issuedAt"] = json!(1);
    expired["expiresAt"] = json!(2);
    put(&signed, sign(&k, &expired).to_string());
    deny(&mut serve(), "");
    let wrong = trust(&key());
    let mut bad = meta.clone();
    bad["bootstrap"][2] = record("release-trust.mjs", wrong.as_bytes());
    put(root.join("release-trust.mjs"), wrong);
    put(&signed, sign(&k, &bad).to_string());
    deny(&mut serve(), "Production bootstrap trust key mismatch");
    put(root.join("release-trust.mjs"), trust(&k));
    put(&signed, envelope.to_string());
    for (field, value) in [
        ("sequence", json!(2)),
        ("releaseVersion", json!("cd".repeat(32))),
        ("schema", json!(2)),
    ] {
        let mut bad = active.clone();
        bad[field] = value;
        select(&bad);
        deny(&mut serve(), "")
    }
    select(&active);
    let sha = hash(b"terrain");
    let blob_path = format!("{DIST}/blobs/{}/{sha}", &sha[..2]);
    let blob = root.join(&blob_path);
    put(&blob, [0; 7]);
    deny(&mut serve(), "");
    put(&blob, b"terrain");
    let engine = format!(
        "{DIST}/releases/{}",
        active["releaseVersion"].as_str().unwrap()
    );
    let wasm = root.join(&engine).join("l2_bevy_bg.wasm");
    fs::remove_file(&wasm).unwrap();
    deny(&mut serve(), "");
    put(wasm, b"\0asm");
    let bootstrap = root.join("bootstrap.mjs");
    let private = root.join("editor.mjs");
    // Keep the signed contents valid so a digest mismatch cannot mask link traversal.
    fs::copy(&bootstrap, &private).unwrap();
    fs::remove_file(&bootstrap).unwrap();
    links::with_link(&private, &bootstrap, || {
        deny(&mut serve(), "Unexpected symlink")
    });
    put(bootstrap, "fixture bootstrap.mjs");
    let index = root.join("index.html");
    put(&index, "bad");
    deny(&mut serve(), "");
    put(&index, HTML);
    let log = p.path("log");
    let (server, port) = launch(serve().stderr(fs::File::create(&log).unwrap()));
    let get = |path: &str| request(port, "GET", path, "");
    let health = |n: &str| {
        p.command(&["health", n])
            .env("L2_PRODUCTION_PORT", port.to_string())
            .output()
            .unwrap()
    };
    success(health("1"));
    rejected(health("2"), "Unhealthy release");
    let nav = request(port, "GET", "/?test=1", "Sec-Fetch-Mode: navigate\r\n");
    assert_eq!(nav.status, 302);
    assert_eq!(nav.headers["location"], "/client/1/index.html?test=1");
    let home = get("/");
    assert_eq!(home.status, 200);
    let h = &home.headers;
    let identity = hash(
        json!([canonical(&state), hex(&public(&k))])
            .to_string()
            .as_bytes(),
    );
    assert_eq!(h["x-l2-release-sequence"], "1");
    assert_eq!(h["x-l2-backend-identity"], identity);
    deny(
        serve().env("L2_BACKEND_OWNER_PID", "0"),
        "Invalid backend owner PID",
    );
    deny(
        serve()
            .env("L2_BACKEND_OWNER_PID", std::process::id().to_string())
            .env("L2_PRODUCTION_PORT", port.to_string()),
        "Production port already occupied",
    );
    let head = request(port, "HEAD", "/", "");
    assert_eq!(head.status, 200);
    assert_eq!(head.headers["x-l2-backend-identity"], identity);
    let expected = |seq: &str| {
        request(
            port,
            "GET",
            "/",
            &format!("X-L2-Expected-Sequence: {seq}\r\n"),
        )
        .status
    };
    assert_eq!(
        [expected("1"), expected("2"), expected("invalid")],
        [200, 409, 400]
    );
    let policy = "content-security-policy-report-only";
    let html = |r: Response| {
        let nonce = r.headers[policy]
            .split_once("'nonce-")
            .unwrap()
            .1
            .split('\'')
            .next()
            .unwrap();
        assert!(
            !nonce.is_empty()
                && nonce
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
        );
        assert!(r.headers["content-security-policy"].contains(&format!("'nonce-{nonce}'")));
        assert_eq!(
            r.body,
            HTML.replace(
                "<script type=\"module\"",
                &format!("<script type=\"module\" nonce=\"{nonce}\"")
            )
            .as_bytes()
        )
    };
    assert_eq!(h["content-length"], home.body.len().to_string());
    assert_eq!(h["x-content-type-options"], "nosniff");
    for d in [
        "object-src 'none'",
        "connect-src 'self'",
        "worker-src 'self'",
        "img-src 'self' data: blob:",
        "frame-src 'none'",
        "script-src-attr 'none'",
        "wasm-unsafe-eval",
    ] {
        assert!(h["content-security-policy"].contains(d))
    }
    assert!(h[policy].contains("wasm-unsafe-eval"));
    assert_ne!(get("/").headers[policy], h[policy]);
    html(home);
    put(&index, "bad");
    html(get("/"));
    put(&index, HTML);
    put(&signed, "bad");
    let pinned = get(&format!("/{SIGNED}"));
    assert_eq!(parse(&pinned.body), envelope);
    assert_eq!(pinned.headers["cache-control"], "no-store");
    put(&signed, envelope.to_string());
    for url in [
        "/editor.mjs",
        "/.production-ready",
        "/assets/distribution/release.json",
        "/pkg/l2_bevy.js",
    ] {
        assert_eq!(get(url).status, 404)
    }
    assert_eq!(request(port, "POST", "/", "").status, 405);
    let url = format!("/{blob_path}");
    assert_eq!(get(&url).body, b"terrain");
    put(&blob, [0; 7]);
    for method in ["GET", "HEAD"] {
        assert_eq!(request(port, method, &url, "").status, 503)
    }
    put(&blob, b"terrain");
    let next = fixture(&p.path("../two"), &k, 2);
    p.put("../two/index.html", HTML);
    select(&next);
    wait_for(|| {
        fs::read_to_string(&log)
            .unwrap()
            .contains("Production refresh rejected:")
    });
    html(get("/"));
    p.put("../two/index.html", "production v2");
    wait_for(|| get("/").body == b"production v2");
    html(get("/client/1/index.html"));
    assert_eq!(get("/client/2/index.html").body, b"production v2");
    assert_eq!(parse(&get(&format!("/client/1/{SIGNED}")).body), envelope);
    for url in ["/client/999/index.html", "/client/1/editor.mjs"] {
        assert_eq!(get(url).status, 404)
    }
    assert_eq!(expected("1"), 409);
    let seq = |port| request(port, "HEAD", "/", "").headers["x-l2-release-sequence"].clone();
    assert_eq!(seq(port), "2");
    let third = fixture(&p.path("../three"), &k, 3);
    select(&third);
    wait_for(|| seq(port) == "3");
    let old = |port| {
        let r = request(port, "GET", &format!("/{engine}/l2_bevy.js"), "");
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"export default 0");
        assert_eq!(r.headers["x-l2-release-sequence"], "2")
    };
    old(port);
    let mut history = third.clone();
    history["history"] = json!([next, active]);
    select(&history);
    drop(server);
    let (restarted, port) = launch(&mut serve());
    assert_eq!(seq(port), "3");
    old(port);
    select(&active);
    thread::sleep(Duration::from_millis(1200));
    assert_eq!(seq(port), "3");
    drop(restarted);
    let path = state.join("accepted.json");
    let floor = json!({"schema":1,"sequence":3,"releaseVersion":third["releaseVersion"]});
    assert_eq!(doc(&path), floor);
    deny(&mut serve(), "Accepted release rollback detected");
    assert_eq!(doc(&path), floor);
    select(&third);
    for bad in [
        V::Null,
        json!({"schema":1,"sequence":0,"releaseVersion":third["releaseVersion"]}),
        json!({"schema":1,"sequence":3,"releaseVersion":"00".repeat(32)}),
    ] {
        put(&path, bad.to_string());
        deny(
            &mut serve(),
            "Invalid accepted release state|Accepted release rollback detected",
        )
    }
    put(path, floor.to_string());
    select(&active);
    rejected(
        p.run(&["activate", "../state", "../public.der", "../two"]),
        "Activation sequence must exceed accepted release",
    );
    assert_eq!(doc(pointer), active)
}

#[test]
fn verified_stage_and_atomic_activation() {
    let p = Project::new();
    p.engine();
    for &name in FILES
        .iter()
        .chain(&["l2pack.mjs", "l2pack-index.mjs", "l2pack-fetch.mjs"])
    {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web")
            .join(name);
        p.put(&format!("web/{name}"), fs::read(src).unwrap())
    }
    p.put("web/editor.mjs", "excluded");
    let asset = b"fixture terrain";
    p.put("assets/world/regions/17_22/terrain/height.bin", asset);
    let keys = p.path("../keys");
    let dir = keys.to_str().unwrap();
    assert!(!p.run(&["keygen", "web/keys"]).status.success());
    success(p.run(&["keygen", dir]));
    let private = keys.join("release-private.pem");
    let original = fs::read(&private).unwrap();
    assert!(!p.run(&["keygen", dir]).status.success());
    assert_eq!(fs::read(&private).unwrap(), original);
    let public = "../keys/release-public.der";
    let publish = |seq: &str| {
        let mut c = p.command(&["publish", "production"]);
        if seq == "2" {
            c.arg("--l2pack");
        }
        c.env("L2_RELEASE_SIGNING_KEY", &private)
            .env("L2_RELEASE_SEQUENCE", seq)
            .output()
            .unwrap()
    };
    success(publish("1"));
    rejected(publish("1"), "Production sequence must increase");
    let stage = |dest: &str| p.run(&["stage", public, dest, "--production"]);
    success(stage("../first"));
    success(p.run(&["verify-stage", "../first", public]));
    let first = p.path("../first");
    assert!(!p.path(DIST).exists());
    assert!(
        fs::read_to_string(first.join("release-trust.mjs"))
            .unwrap()
            .contains("productionMode = true")
    );
    assert!(first.join(".production-ready").exists());
    for f in [
        "editor.mjs",
        "workspace.css",
        "workspace.mjs",
        "pkg",
        "assets/world",
        "assets/distribution/release.json",
    ] {
        assert!(!first.join(f).exists())
    }
    assert!(!stage("../first").status.success());
    let state = p.path("../state");
    fs::create_dir(&state).unwrap();
    let activate = |dest: &str| p.run(&["activate", "../state", public, dest]);
    success(activate("../first"));
    let pointer = state.join("active.json");
    let initial = doc(&pointer);
    assert_eq!(initial["sequence"], 1);
    rejected(activate("../first"), "Activation sequence must increase");
    let lock = state.join("activation.lock");
    fs::create_dir(&lock).unwrap();
    rejected(activate("../first"), "EEXIST");
    fs::remove_dir(lock).unwrap();
    assert_eq!(doc(&pointer), initial);
    success(publish("2"));
    success(stage("../next"));
    let next = p.path("../next");
    let envelope = doc(next.join(SIGNED));
    let meta: V = serde_json::from_str(envelope["payload"].as_str().unwrap()).unwrap();
    let packs = meta["transport"]["packs"].as_array().unwrap();
    assert_eq!(packs.len(), 1);
    let pack = next.join(DIST).join(format!(
        "packs/{}.l2pack",
        packs[0]["sha256"].as_str().unwrap()
    ));
    for path in [pack, next.join("index.html")] {
        let bytes = fs::read(&path).unwrap();
        put(&path, vec![0; bytes.len()]);
        rejected(activate("../next"), "Invalid production file");
        assert_eq!(doc(&pointer), initial);
        put(path, bytes)
    }
    success(activate("../next"));
    let active = doc(&pointer);
    assert_eq!(active["sequence"], 2);
    assert_eq!(
        active["history"],
        json!([{"schema":1,"sequence":1,"releaseVersion":initial["releaseVersion"],"stage":canonical(&first)}])
    );
    rejected(activate("../first"), "Activation sequence must increase");
    let sha = hash(asset);
    let rel = format!("blobs/{}/{sha}", &sha[..2]);
    put(p.path(PROD).join(&rel), "corrupt");
    rejected(stage("../broken"), "Invalid distribution file");
    assert!(!p.path("../broken/.production-ready").exists());
    assert_eq!(fs::read(first.join(DIST).join(rel)).unwrap(), asset)
}
