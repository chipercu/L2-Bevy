//! Verify every signed file before marking or activating an external stage.
use super::*;
pub const PREFIX: &str = "assets/distribution/";
pub const SIGNED: &str = "assets/distribution/release.signed.json";
pub const WEB: &[&str] = &[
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
const PACK: &[&str] = &["l2pack.mjs", "l2pack-index.mjs", "l2pack-fetch.mjs"];
pub fn bootstrap(packs: bool) -> impl Iterator<Item = &'static str> {
    WEB.iter().chain(if packs { PACK } else { &[] }).copied()
}
pub fn trust(key: &[u8]) -> Vec<u8> {
    format!("export const productionMode = true;\nexport const releaseTrustKey = Uint8Array.from({});\n",json!(key)).into_bytes()
}
pub fn valid_engine(name: &str) -> bool {
    matches!(name, "l2_bevy.js" | "l2_bevy_bg.wasm")
        || (name.starts_with("snippets/")
            && (name.ends_with(".js") || name.ends_with(".mjs"))
            && name.split('/').all(|s| {
                !s.is_empty()
                    && !s.starts_with('.')
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            }))
}
pub fn asset_path(s: &str) -> bool {
    match s
        .strip_prefix(PREFIX)
        .unwrap_or("")
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["blobs", p, h] => hex(h, 64) && *p == &h[..2],
        ["packs", p] => p.strip_suffix(".l2pack").is_some_and(|s| hex(s, 64)),
        ["releases", id, rest @ ..] => hex(id, 64) && valid_engine(&rest.join("/")),
        _ => false,
    }
}
fn isolated(a: &Path, b: &Path) -> R<()> {
    ensure(
        !inside(a, b) && !inside(b, a),
        "Production root must be isolated",
    )
}
pub fn identity(state: &Path, key: &[u8]) -> R<String> {
    version(json!([display(&state.canonicalize()?), encode(key)]))
}
fn display(p: &Path) -> String {
    let raw = p.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_owned()
}
pub struct Snapshot {
    pub root: PathBuf,
    pub memory: HashMap<String, Vec<u8>>,
    pub disk: HashMap<String, (u64, String)>,
    pub seq: u64,
    pub release: String,
    pub expires: u64,
}
fn write(path: &Path, data: &[u8]) -> R<()> {
    safe(path)?;
    fs::create_dir_all(path.parent().ok_or("parent")?)?;
    fs::File::create_new(path)?.write_all(data)?;
    Ok(())
}
fn check_file(row: &V, data: &[u8], err: &str) -> R<()> {
    ensure(
        integer(&row["bytes"])? == data.len() as u64 && hash(data)? == row["sha256"],
        err,
    )
}
pub fn create(key: &Path, requested: &Path, production: bool) -> R<()> {
    let path = std::path::absolute(requested)?;
    safe(&path)?;
    let dest = path
        .parent()
        .ok_or("parent")?
        .canonicalize()?
        .join(path.file_name().ok_or("stage")?);
    isolated(&env::current_dir()?.canonicalize()?, &dest)?;
    let dist = mode(if production { "production" } else { "release" })?.0;
    let public = bytes(key)?;
    let signed = bytes(&dist.join("release.signed.json"))?;
    let envelope: V = serde_json::from_slice(&signed)?;
    signature::verify(&envelope, &public)?;
    fs::create_dir(&dest)?;
    let snap = verify(&dest, &public, serde_json::to_vec(&envelope)?, Some(&dist))?;
    write(&dest.join(SIGNED), &snap.memory[SIGNED])?;
    write(
        &dest.join(".production-ready"),
        &serde_json::to_vec(&json!({"schema":1,"releaseVersion":snap.release}))?,
    )?;
    println!("Staged verified release {}", snap.release);
    Ok(())
}

pub fn load(dir: &Path, key: &[u8]) -> R<Snapshot> {
    // Canonicalization would hide a junction replacing the selected release.
    safe(dir)?;
    let root = dir.canonicalize()?;
    isolated(&env::current_dir()?.canonicalize()?, &root)?;
    let ready = doc(&root.join(".production-ready"))?;
    let snap = verify(&root, key, bytes(&root.join(SIGNED))?, None)?;
    ensure(
        ready["schema"] == 1 && ready["releaseVersion"] == snap.release,
        "Incomplete production stage",
    )?;
    Ok(snap)
}
fn verify(root: &Path, key: &[u8], signed: Vec<u8>, source: Option<&Path>) -> R<Snapshot> {
    let release = signature::verify(&serde_json::from_slice(&signed)?, key)?;
    let seq = sequence(&release)?;
    let issued = integer(&release["issuedAt"])?;
    let expires = integer(&release["expiresAt"])?;
    let t = now()?;
    ensure(
        expires > issued
            && expires - issued <= 30 * 86400000
            && issued <= t + 300000
            && expires > t,
        "Invalid signed release freshness",
    )?;
    let m = &release["manifest"];
    let version_id = stored_content(m)?;
    let files = list(&release["files"])?;
    let mut names = HashSet::new();
    let mut normalized = vec![];
    for (i, f) in files.iter().enumerate() {
        let name = field(f, "name")?;
        ensure(
            match i {
                0 => name == "l2_bevy.js",
                1 => name == "l2_bevy_bg.wasm",
                _ => valid_engine(name),
            } && names.insert(name)
                && integer(&f["bytes"])? > 0
                && hex(field(f, "sha256")?, 64),
            "Invalid release file",
        )?;
        normalized.push(json!({"name":name,"bytes":f["bytes"],"sha256":f["sha256"]}));
    }
    let id = version(json!({"contentVersion":version_id,"files":normalized}))?;
    ensure(
        files.len() >= 2
            && release["schema"] == 2
            && release["releaseVersion"] == id
            && m["contentVersion"] == version_id
            && release["contentVersion"] == version_id,
        "Release mismatch",
    )?;
    let mut memory = HashMap::new();
    memory.insert(SIGNED.into(), signed);
    let boot = list(&release["bootstrap"])?;
    let expected = bootstrap(release.get("transport").is_some()).collect::<Vec<_>>();
    ensure(
        boot.len() == expected.len(),
        "Missing signed bootstrap records",
    )?;
    for (row, name) in boot.iter().zip(expected) {
        ensure(row["name"] == name, "Invalid bootstrap record")?;
        let data = if source.is_some() {
            if name == "release-trust.mjs" {
                trust(key)
            } else {
                bytes(&Path::new("web").join(name))?
            }
        } else {
            bytes(&root.join(name))?
        };
        check_file(row, &data, "Invalid production file")?;
        ensure(
            name != "release-trust.mjs" || data == trust(key),
            "Production bootstrap trust key mismatch",
        )?;
        if source.is_some() {
            write(&root.join(name), &data)?
        }
        memory.insert(name.into(), data);
    }
    let mut disk = HashMap::new();
    let mut add = |name: String, row: &V| -> R<Vec<u8>> {
        ensure(asset_path(&name), "Forbidden production file")?;
        let src = if let Some(dir) = source {
            dir.join(&name[PREFIX.len()..])
        } else {
            root.join(&name)
        };
        let error = if source.is_some() {
            "Invalid distribution file"
        } else {
            "Invalid production file"
        };
        let data = bytes(&src).map_err(|_| format!("{error}: {name}"))?;
        check_file(row, &data, error)?;
        if source.is_some() {
            write(&root.join(&name), &data)?
        }
        disk.insert(name, (data.len() as u64, field(row, "sha256")?.to_string()));
        Ok(data)
    };
    let mut seen = HashSet::new();
    for row in list(&m["assets"])? {
        let h = field(row, "sha256")?;
        if seen.insert(h) {
            add(format!("{PREFIX}blobs/{}/{h}", &h[..2]), row)?;
        }
    }
    if let Some(index) = release.get("transport") {
        packs::validate(m, index, |p| {
            add(format!("{PREFIX}packs/{}.l2pack", field(p, "sha256")?), p)
        })?;
    }
    for f in files {
        add(format!("{PREFIX}releases/{id}/{}", field(f, "name")?), f)?;
    }
    ensure(now()? < expires, "Signed release expired")?;
    Ok(Snapshot {
        root: root.to_owned(),
        memory,
        disk,
        seq,
        release: id,
        expires,
    })
}

fn floor(state: &Path) -> R<Option<V>> {
    let path = state.join("accepted.json");
    if !path.try_exists()? {
        return Ok(None);
    }
    let v = doc(&path)?;
    ensure(
        v["schema"] == 1
            && sequence(&v).is_ok()
            && v["releaseVersion"].as_str().is_some_and(|s| hex(s, 64)),
        "Invalid accepted release state",
    )?;
    Ok(Some(v))
}
pub fn activate(state: &Path, key: &Path, dir: &Path) -> R<()> {
    let state = state.canonicalize()?;
    isolated(&state, &env::current_dir()?.canonicalize()?)?;
    isolated(&state, &dir.canonicalize()?)?;
    let _lock = Lock::take(state.join("activation.lock"), true)?;
    let snap = load(dir, &bytes(key)?)?;
    if let Some(v) = floor(&state)? {
        ensure(
            snap.seq > sequence(&v)?,
            "Activation sequence must exceed accepted release",
        )?
    }
    let path = state.join("active.json");
    let mut history = vec![];
    if path.try_exists()? {
        let old = doc(&path)?;
        ensure(
            old["schema"] == 1 && snap.seq > sequence(&old)?,
            "Activation sequence must increase",
        )?;
        for v in std::iter::once(&old)
            .chain(old["history"].as_array().into_iter().flatten())
            .take(3)
        {
            history.push(json!({"schema":v["schema"],"sequence":v["sequence"],"releaseVersion":v["releaseVersion"],"stage":v["stage"]}))
        }
    }
    save(
        &path,
        &json!({"schema":1,"sequence":snap.seq,"releaseVersion":snap.release,"stage":display(&snap.root),"history":history}),
        false,
    )
}
fn same(active: &V, s: &Snapshot) -> R<()> {
    ensure(
        active["schema"] == 1
            && sequence(active)? == s.seq
            && active["releaseVersion"] == s.release
            && Path::new(field(active, "stage")?).canonicalize()? == s.root,
        "Active release mismatch",
    )
}
pub fn selected(state: &Path, v: &V, key: &[u8]) -> R<Snapshot> {
    let dir = Path::new(field(v, "stage")?);
    ensure(dir.is_absolute(), "Invalid stage")?;
    isolated(state, &dir.canonicalize()?)?;
    isolated(state, &env::current_dir()?.canonicalize()?)?;
    let s = load(dir, key)?;
    same(v, &s)?;
    Ok(s)
}
pub fn accept(state: &Path, s: &Snapshot) -> R<()> {
    let _lock = Lock::take(state.join("activation.lock"), true)?;
    same(&doc(&state.join("active.json"))?, s)?;
    if let Some(v) = floor(state)? {
        let n = sequence(&v)?;
        ensure(
            n < s.seq || (n == s.seq && v["releaseVersion"] == s.release),
            "Accepted release rollback detected",
        )?;
        if n == s.seq {
            return Ok(());
        }
    }
    save(
        &state.join("accepted.json"),
        &json!({"schema":1,"sequence":s.seq,"releaseVersion":s.release}),
        false,
    )
}
