use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{
    rand::SystemRandom,
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
const WASM: &[u8] = b"\0asm\x01\0\0\0";
const PKG: &str = "target/release-web/pkg";
const PROD: &str = "target/release-web/distribution";
const PREVIEW: &str = "target/release-preview/distribution";
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}
fn parse(bytes: &[u8]) -> V {
    serde_json::from_slice(bytes).unwrap()
}
fn success(out: Output) -> Vec<u8> {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn rejected(out: Output, reason: &str) {
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && err.contains(reason),
        "expected {reason}, got {err}"
    )
}
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "l2-distribution-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let dir = root.join("project");
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }
    fn put(&self, path: &str, data: impl AsRef<[u8]>) {
        let file = self.path(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap()
    }
    fn engine(&self) {
        self.put(&format!("{PKG}/l2_bevy.js"), "export {};");
        self.put(&format!("{PKG}/l2_bevy_bg.wasm"), WASM)
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_l2-build"));
        cmd.current_dir(&self.0)
            .args(args)
            .env("PATH", self.path("empty"))
            .env_remove("L2_PRODUCTION_STATE")
            .env_remove("L2_PRODUCTION_STAGE")
            .env_remove("L2_RELEASE_PUBLIC_KEY")
            .env_remove("L2_PRODUCTION_BIND")
            .env_remove("L2_PRODUCTION_PORT")
            .env_remove("L2_BACKEND_OWNER_PID")
            .env_remove("L2_KTX_CLI")
            .env_remove("L2_RELEASE_SEQUENCE")
            .env_remove("L2_RELEASE_SIGNING_KEY");
        cmd
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
    fn pipe(&self, args: &[&str], data: &[u8]) -> Output {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(data).unwrap();
        child.wait_with_output().unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}
fn audit(sections: &[&str]) -> V {
    let mut bytes = WASM.to_vec();
    for name in sections {
        bytes.extend([0, name.len() as u8 + 1, name.len() as u8]);
        bytes.extend(name.as_bytes())
    }
    let out = Project::new().pipe(&["audit-wasm", "-"], &bytes);
    let report = parse(&out.stdout);
    assert_eq!(report["passed"], out.status.success());
    report
}
#[test]
fn wasm_without_forbidden_metadata() {
    assert_eq!(audit(&[])["passed"], true);
    assert_eq!(audit(&["other"])["passed"], true)
}
#[test]
fn wasm_metadata_rejected() {
    let v = audit(&["name", "producers"]);
    assert_eq!(v["passed"], false);
    assert_eq!(v["forbiddenSections"], json!(["name", "producers"]))
}
#[test]
fn malformed_wasm_rejected() {
    rejected(
        Project::new().pipe(&["audit-wasm", "-"], b"\0as"),
        "Invalid WASM",
    )
}
fn verified(out: &Path, key: &Ed25519KeyPair) -> V {
    let envelope = parse(&fs::read(out.join("release.signed.json")).unwrap());
    let payload = envelope["payload"].as_str().unwrap().as_bytes();
    let sig = envelope["signature"].as_str().unwrap();
    let bytes: Vec<_> = (0..sig.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&sig[i..i + 2], 16).unwrap())
        .collect();
    UnparsedPublicKey::new(&ED25519, key.public_key())
        .verify(payload, &bytes)
        .unwrap();
    let desc = parse(payload);
    assert_eq!(
        parse(&fs::read(out.join("manifest.json")).unwrap()),
        desc["manifest"]
    );
    desc
}
#[test]
fn production_preflight_and_signed_updates() {
    let p = Project::new();
    let out = p.path(PROD);
    let lock = p.path("target/release-web/.publish.lock");
    let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(der.as_ref()).unwrap();
    let pem = p.0.parent().unwrap().join("fixture.pem");
    fs::write(
        &pem,
        format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(der.as_ref())
        ),
    )
    .unwrap();
    let payload = json!({"sequence":1}).to_string();
    let envelope=json!({"schema":1,"payload":payload,"signature":hex(key.sign(payload.as_bytes()).as_ref())}).to_string();
    p.put(&format!("{PROD}/release.signed.json"), &envelope);
    p.put(&format!("{PROD}/manifest.json"), "previous manifest");
    p.put("assets/manifest.json", "{}");
    fs::create_dir(p.path(PKG)).unwrap();
    let publish = |sequence: u32, packed: bool| {
        let mut cmd = p.command(&["publish", "production"]);
        if packed {
            cmd.arg("--l2pack");
        }
        cmd.env("L2_RELEASE_SEQUENCE", sequence.to_string())
            .env("L2_RELEASE_SIGNING_KEY", &pem)
            .output()
            .unwrap()
    };
    let read = |name: &str| fs::read_to_string(out.join(name)).unwrap();
    let reject = |reason: &str, late: bool| {
        rejected(publish(2, false), reason);
        assert_eq!(read("release.signed.json"), envelope);
        assert_eq!(read("manifest.json"), "previous manifest");
        assert!(!out.join("release.json").exists());
        if !late {
            assert_eq!(fs::read_dir(&out).unwrap().count(), 2)
        }
    };
    fs::write(&lock, "existing publisher").unwrap();
    reject("EEXIST", false);
    assert_eq!(fs::read_to_string(&lock).unwrap(), "existing publisher");
    fs::remove_file(&lock).unwrap();
    let wasm = p.path(PKG).join("l2_bevy_bg.wasm");
    #[cfg(unix)]
    let js = p.path(PKG).join("l2_bevy.js");
    fs::write(&wasm, [0]).unwrap();
    reject("Invalid WASM", false);
    assert!(!lock.exists());
    fs::write(&wasm, [WASM, b"\0\x05\x04name"].concat()).unwrap();
    reject("Production WASM audit failed", false);
    fs::write(&wasm, WASM).unwrap();
    reject("ENOENT", false);
    p.engine();
    let snippets = p.path(PKG).join("snippets");
    fs::create_dir(&snippets).unwrap();
    let map = snippets.join("debug.js.map");
    fs::write(&map, "{}").unwrap();
    reject("Unexpected production engine file", false);
    fs::remove_file(map).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let external = p.0.parent().unwrap().join("external.js");
        fs::write(&external, "export {};").unwrap();
        let linked = snippets.join("linked.js");
        symlink(&external, &linked).unwrap();
        reject("Unexpected symlink", false);
        fs::remove_file(linked).unwrap();
        fs::remove_dir(&snippets).unwrap();
        symlink(p.0.parent().unwrap(), &snippets).unwrap();
        reject("Invalid snippets directory", false);
        fs::remove_file(&snippets).unwrap();
        fs::remove_file(&js).unwrap();
        symlink(&external, &js).unwrap();
        reject("Unexpected production engine link", false);
        fs::remove_file(js).unwrap();
        p.engine();
    }
    reject("index.html", true);
    assert!(out.join("releases").is_dir());
    assert!(!lock.exists());
    for file in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web")).unwrap() {
        let file = file.unwrap();
        if file.file_type().unwrap().is_file() {
            p.put(
                &format!("web/{}", file.file_name().to_str().unwrap()),
                "fixture",
            )
        }
    }
    success(publish(2, false));
    let desc = verified(&out, &key);
    assert_eq!(desc["sequence"], 2);
    let names = ["release.signed.json", "manifest.json", "release.json"];
    let prior = names.map(read);
    for seq in [1, 2] {
        rejected(publish(seq, false), "Production sequence must increase");
        assert_eq!(names.map(read), prior)
    }
    p.put("assets/manifest.json", br#"{"changed":true}"#);
    success(publish(3, true));
    let next = verified(&out, &key);
    assert_eq!(next["sequence"], 3);
    assert_ne!(next["contentVersion"], desc["contentVersion"]);
    let packs = next["transport"]["packs"].as_array().unwrap();
    assert!(!packs.is_empty());
    for pack in packs {
        let sha = pack["sha256"].as_str().unwrap();
        let bytes = fs::read(out.join(format!("packs/{sha}.l2pack"))).unwrap();
        assert_eq!(pack["bytes"], bytes.len());
        assert_eq!(hash(&bytes), sha)
    }
    assert!(!lock.exists())
}
#[test]
fn preview_stream_failure_preserves_release() {
    let p = Project::new();
    p.engine();
    p.put("content/Maps/placements.json", "{}");
    p.put("assets/shaders/bsp_split.wgsl", "shader");
    let files = ["l2_bevy.js", "l2_bevy_bg.wasm"].map(|name| {
        let data = fs::read(p.path(PKG).join(name)).unwrap();
        json!({"name":name,"bytes":data.len(),"sha256":hash(&data)})
    });
    let stream = |rows: &[(&str, &str)]| {
        let mut input = vec![];
        let mut frame = |s: &str| {
            input.extend((s.len() as u32).to_le_bytes());
            input.extend(s.as_bytes())
        };
        frame(&json!(files).to_string());
        for (name, data) in rows {
            frame(name);
            frame(data)
        }
        frame("");
        p.pipe(&["publish-stream", "preview"], &input)
    };
    let model = "world/meshes/0123456789abcdef.l2s";
    let shader = ("shaders/bsp_split.wgsl", "shader");
    let doc = parse(&success(stream(&[
        shader,
        ("world/static.l2s", "index"),
        (model, "mesh"),
    ])));
    let manifest = &doc["manifest"];
    let paths: Vec<_> = manifest["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| &v["paths"])
        .collect();
    assert_eq!(
        json!(paths),
        json!([[shader.0], ["world/static.l2s"], [model]])
    );
    let release=json!({"schema":2,"contentVersion":manifest["contentVersion"],"files":files,"manifest":manifest,"releaseVersion":doc["releaseVersion"]}).to_string();
    let out = p.path(PREVIEW);
    fs::write(out.join("manifest.json"), manifest.to_string()).unwrap();
    fs::write(out.join("release.json"), &release).unwrap();
    success(p.run(&["verify", "preview"]));
    for name in ["../private", "textures/draft.ktx2", model] {
        assert!(
            !stream(&[shader, (model, "new"), (name, "bad")])
                .status
                .success()
        );
        assert!(!p.run(&["publish", "preview"]).status.success());
        assert_eq!(
            fs::read_to_string(out.join("release.json")).unwrap(),
            release
        );
        assert_eq!(
            fs::read_to_string(out.join("manifest.json")).unwrap(),
            manifest.to_string()
        );
    }
}
#[test]
fn unsigned_preview_without_external_tools() {
    let p = Project::new();
    p.engine();
    let height = "world/regions/17_22/terrain/height.bin";
    p.put(&format!("assets/{height}"), "terrain");
    for cmd in ["publish", "verify"] {
        success(
            p.command(&[cmd, "preview"])
                .env("L2_RELEASE_SIGNING_KEY", p.path("unused.pem"))
                .output()
                .unwrap(),
        );
    }
    let out = p.path(PREVIEW);
    let doc = parse(&fs::read(out.join("release.json")).unwrap());
    assert_eq!(doc["manifest"]["assets"].as_array().unwrap().len(), 1);
    assert_eq!(doc["manifest"]["assets"][0]["path"], height);
    assert!(!out.join("release.signed.json").exists())
}
mod benchmark;
mod packs;

mod production;
mod publication;

#[test]
fn incomplete_startup_and_failed_preflight_keep_outputs() {
    let p = Project::new();
    let lights = "assets/world/environment/lights.l2e";
    p.put(lights, b"previous");
    success(p.run(&["build", "--if-missing"]));
    rejected(p.run(&["build"]), "Missing Content input");
    let needs = || parse(&success(p.run(&["needs-build"])));
    for name in [
        "Maps/placements.json",
        "Maps/17_22/Terrain/height.bin",
        "Maps/17_23/Terrain/height.bin",
    ] {
        p.put(&format!("content/{name}"), "input");
    }
    assert_eq!(needs(), false);
    p.put("content/Maps/environment.json", "{}");
    p.put("content/.registry/registry.json", "{}");
    assert_eq!(needs(), true);
    rejected(p.run(&["build", "--if-missing"]), "zones.bzp1");
    assert_eq!(fs::read(p.path(lights)).unwrap(), b"previous");
}
