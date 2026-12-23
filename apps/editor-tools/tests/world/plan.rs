use serde_json::Value as V;
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

pub(super) struct Server {
    child: Child,
    port: u16,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    pub(super) fn start(dir: &Path) -> Self {
        Self::launch(dir, dir, false)
    }
    fn launch(dir: &Path, sandbox: &Path, release: bool) -> Self {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut s = Self {
            port,
            child: Command::new(Path::new(env!("CARGO_MANIFEST_DIR")).join(if release {
                "../../.local/editor-tools/l2-build.exe"
            } else {
                "../../.local/editor-tools/l2-editor-server.exe"
            }))
            .args(release.then_some("preview"))
            .envs((dir != sandbox).then(|| ("L2_BSP_PROJECT_DIR", sandbox.to_path_buf())))
            .current_dir(dir)
            .env("VITE_DEV_PORT", port.to_string())
            .env(
                "PATH",
                std::env::var_os("SystemRoot")
                    .map(|p| PathBuf::from(p).join("System32"))
                    .unwrap_or_default(),
            )
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
        };
        for _ in 0..200 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return s;
            }
            assert!(s.child.try_wait().unwrap().is_none(), "server stopped");
            thread::sleep(Duration::from_millis(25));
        }
        panic!("editor did not start")
    }
    pub(super) fn api(
        &self,
        name: &str,
        auth: Option<(&str, &str)>,
        body: &[u8],
        expected: u16,
    ) -> V {
        serde_json::from_slice(&self.bytes(name, auth, body, expected)).unwrap()
    }
    pub(super) fn bytes(
        &self,
        name: &str,
        auth: Option<(&str, &str)>,
        body: &[u8],
        expected: u16,
    ) -> Vec<u8> {
        let host = format!("127.0.0.1:{}", self.port);
        let (method, mut extra) = match auth {
            Some((token, path)) => {
                let source = path
                    .bytes()
                    .map(|b| format!("%{b:02X}"))
                    .collect::<String>();
                (
                    "POST",
                    format!(
                        "Origin: http://{host}\r\nx-l2-token: {token}\r\nx-l2-source: {source}\r\nContent-Type: application/octet-stream\r\n"
                    ),
                )
            }
            None => ("GET", String::new()),
        };
        if name == "content" {
            extra = extra.replace("application/octet-stream", "application/json");
        }
        self.request(
            method,
            &format!("asset-compiler/{name}"),
            &extra,
            body,
            expected,
        )
        .1
    }
    fn request(
        &self,
        method: &str,
        name: &str,
        extra: &str,
        body: &[u8],
        expected: u16,
    ) -> (String, Vec<u8>) {
        let host = format!("127.0.0.1:{}", self.port);
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        write!(stream,"{method} /{name} HTTP/1.1\r\nHost: {host}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
        stream.write_all(body).unwrap();
        let mut response = vec![];
        stream.read_to_end(&mut response).unwrap();
        let end = response.windows(4).position(|x| x == b"\r\n\r\n").unwrap();
        let headers = std::str::from_utf8(&response[..end]).unwrap();
        let payload = &response[end + 4..];
        assert_eq!(
            headers.split_whitespace().nth(1).unwrap(),
            expected.to_string(),
            "{name}: {}",
            String::from_utf8_lossy(&payload[..payload.len().min(400)])
        );
        (headers.to_ascii_lowercase(), payload.to_vec())
    }
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
#[ignore = "requires the staged editor server executable"]
fn plan_trial_and_ephemeral_reports() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!(
        "l2-editor-plan-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let temp = Temp(dir);
    let root = &temp.0;
    let source = root.to_str().unwrap();
    let exe = ".local/editor-tools/asset-index.exe";
    fs::create_dir_all(root.join(".local/editor-tools")).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_asset-index"), root.join(exe)).unwrap();
    fs::write(
        root.join(".local/editor-settings.ini"),
        format!("[sources]\nroot={source}\n"),
    )
    .unwrap();
    fs::create_dir(root.join("StaticMeshes")).unwrap();
    let dest = root.join("StaticMeshes/A.usx");
    let real = l2_editor_tools::saved_roots(&project.join(".local/editor-settings.ini"))
        .unwrap()
        .first()
        .map(|p| Path::new(p).join("StaticMeshes/FX_E_S.usx"))
        .filter(|p| p.is_file());
    if let Some(path) = &real {
        fs::copy(path, &dest).unwrap();
    } else {
        let mut header = [0u8; 128];
        header[..4].copy_from_slice(&0x9e2a83c1u32.to_le_bytes());
        header[4] = 120;
        fs::write(&dest, header).unwrap();
    }
    let s = Server::start(root);
    let status = s.api("status", None, &[], 200);
    let token = status["token"].as_str().unwrap();
    let materials = s.api("materials", None, &[], 200);
    assert!(materials["targets"].as_object().unwrap().is_empty());
    assert!(!materials["terrainSlots"].as_array().unwrap().is_empty());
    let packet = [1, 0, 0, 0, 1, 0, 0, 0, 255, 0, 0, 255];
    let image = s.api("materials/image", Some((token, source)), &packet, 200);

    assert_eq!(image["image"], l2_assets::hash(&packet).unwrap());
    for kind in ["plan", "trial"] {
        let auth = Some((token, source));
        s.api(kind, auth, &[], 202);
        if kind == "plan" {
            s.api(kind, auth, &[], 409);
        }
        let mut state = V::Null;
        for _ in 0..300 {
            state = s.api("status", None, &[], 200);
            if state["state"] != "running" {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let log = state["log"].as_str().unwrap();
        if kind == "trial" && real.is_none() {
            assert!(log.contains("нет моделей USX"), "{log}");
            continue;
        }
        assert!(
            state["state"] == "done" || kind == "trial" && state["state"] == "partial",
            "{log}"
        );
        if kind == "plan" {
            assert!(log.contains("План импорта"))
        }
        let report = s.api("plan-report", None, &[], 200);
        assert_eq!(report["packages"][0]["file"], "StaticMeshes/A.usx");
        if kind == "trial" {
            let t = &report["trial"];
            assert_eq!(t["rows"].as_array().unwrap().len(), 1);
            assert!(t["totals"]["models"].as_u64().unwrap() > 0);
            assert_eq!(t["totals"]["failed"], 0);
            assert!(!root.join("content/.registry/registry.json").exists());
        }
    }
    drop(s);
    Server::start(root).api("plan-report", None, &[], 404);
    assert!(!root.join("target").exists() && !root.join("data").exists());
}

#[test]
#[ignore = "requires staged editor server and preview"]
fn editor_and_preview_are_isolated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tmp = super::Project::new();
    let editor = Server::launch(&root, &tmp.0, false);
    let preview = Server::launch(&root, &tmp.0, true);
    for (server, mode) in [(&editor, "editor"), (&preview, "release")] {
        server.request("GET", "", "", &[], 200);
        let trust = server.request("GET", "release-trust.mjs", "", &[], 200).1;
        assert!(
            String::from_utf8(trust)
                .unwrap()
                .contains(&format!("localMode='{mode}'"))
        );
    }
    for route in [
        "editor.mjs",
        "static-world.mjs",
        "model-studio.mjs",
        "material-graph.mjs",
        "material-studio.mjs",
        "material-preview.mjs",
        "material-import.mjs",
        "asset-compiler/materials",
        "asset-compiler/status",
        "bsp-project",
        "bsp-local/catalog",
        "static-mesh/inventory",
        "workspace.css",
        "content-browser.mjs",
        "assets/characters/MFighter.glb",
    ] {
        preview.request("GET", route, "", &[], 404);
    }
    for route in [
        "editor.mjs",
        "workspace.mjs",
        "workspace.css",
        "static-glb.mjs",
        "static-mesh.mjs",
        "material-graph.mjs",
        "content-browser.mjs",
    ] {
        editor.request("GET", route, "", &[], 200);
    }
    let (headers, body) = editor.request("HEAD", "editor.mjs?v=1", "", &[], 200);
    assert!(body.is_empty());
    for key in [
        "cross-origin-opener-policy: same-origin",
        "cross-origin-embedder-policy: require-corp",
    ] {
        assert!(headers.contains(key))
    }
    editor.request(
        "GET",
        "editor.mjs",
        "Sec-Fetch-Site: cross-site\r\n",
        &[],
        403,
    );
    editor.request("GET", "%2e%2e%2fCargo.toml", "", &[], 403);
    editor.request("GET", "bad%xx", "", &[], 400);
    editor.request("GET", "Cargo.toml", "", &[], 404);
    for headers in ["", "Origin: null\r\n", "Origin: https://example.org\r\n"] {
        editor.request("POST", "bsp-project", headers, b"{}", 403);
        editor.request("POST", "asset-compiler/plan", headers, b"{}", 403);
    }
}

#[test]
#[ignore = "requires staged editor and local BSP data"]
fn local_bsp_roundtrip() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tmp = super::Project::new();
    let s = Server::launch(&root, &tmp.0, false);
    let get = |key: &str| s.request("GET", key, "", &[], 200).1;
    let parse = |v: Vec<u8>| serde_json::from_slice::<V>(&v).unwrap();
    if super::original(&["Maps/17_22.unr", "Maps/17_23.unr"]).is_some() {
        let bytes = get("static-mesh/inventory");
        assert!(get("static-mesh/inventory") == bytes);
        let doc = parse(bytes);
        assert_eq!(doc["regions"][0]["summary"]["actors"], 1933);
        assert_eq!(doc["regions"][1]["summary"]["actors"], 473);
    }
    if !root
        .join("content/Maps/17_22/BSP/base/surfaces.json")
        .exists()
        || !root.join(super::INDEX).exists()
    {
        return;
    }
    assert!(!parse(get("bsp-local/catalog"))["172/0"]["wall"].is_null());
    assert!(!parse(get("bsp-local/graphs"))["roots"]["-316"].is_null());
    assert_eq!(&get("assets/bsp-local/-316.png")[1..4], b"PNG");
    let state = parse(get("bsp-project"));
    let post = |key: &str, token: &V, status| {
        let headers = format!(
            "Origin: http://127.0.0.1:{}\r\nContent-Type: application/json\r\n",
            s.port
        );
        let data =
            serde_json::json!({"draft":state["draft"],"previous":state["version"],"token":token});
        s.request("POST", key, &headers, data.to_string().as_bytes(), status)
            .1
    };
    let draft = parse(post("bsp-local/draft", &V::Null, 200));
    post("bsp-project", &V::Null, 400);
    let saved = parse(post("bsp-project", &draft["token"], 200));
    let version = saved["version"].as_str().unwrap();
    assert_eq!(
        &get(&format!("bsp-local/game?version={version}"))[..8],
        b"L2BSP001"
    );
}
