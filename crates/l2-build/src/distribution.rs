//! Immutable payloads are verified before the publisher switches descriptors.
use super::*;
pub fn mode(name: &str) -> R<(PathBuf, PathBuf, bool)> {
    let (base, pkg) = match name {
        "production" => ("target/release-web/distribution", "target/release-web/pkg"),
        "preview" => (
            "target/release-preview/distribution",
            "target/release-web/pkg",
        ),
        "release" | "assets" => ("assets/distribution", "web/pkg"),
        _ => return Err("Invalid distribution mode".into()),
    };
    Ok((
        base.into(),
        pkg.into(),
        name == "preview" && Path::new("content/Maps/placements.json").is_file(),
    ))
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
fn texture(name: &str) -> bool {
    name.strip_prefix("textures/")
        .and_then(|n| n.strip_suffix(".ktx2"))
        .is_some_and(|n| hex(n, 64))
}
fn allowed(name: &str, bsp: bool, scene: bool) -> bool {
    let mut base = name;
    for prefix in [
        "desktop/bc/",
        "desktop/bc5/",
        "mobile/astc/",
        "mobile/etc2/",
    ] {
        if let Some(tail) = name.strip_prefix(prefix) {
            if !tail.ends_with(".ktx2") {
                return false;
            }
            base = tail;
            break;
        }
    }
    runtime(base, bsp, scene)
        || scene
            && (texture(base)
                || base == "world/static.l2s"
                || base
                    .strip_prefix("world/meshes/")
                    .and_then(|s| s.strip_suffix(".l2s"))
                    .is_some_and(|s| hex(s, 16)))
}
fn engine(name: &str) -> bool {
    matches!(name, "l2_bevy.js" | "l2_bevy_bg.wasm")
        || name.starts_with("snippets/")
            && name.split('/').all(|s| {
                !s.is_empty()
                    && !s.starts_with('.')
                    && !s.ends_with([' ', '.'])
                    && !s.contains([':', '\\'])
                    && !s.chars().any(char::is_control)
            })
}
fn group(name: &str) -> usize {
    if name.starts_with("desktop/")
        || name.starts_with("mobile/")
        || name.contains("/terrain/chunks/")
        || name.starts_with("world/meshes/")
        || texture(name)
    {
        2
    } else if name.starts_with("world/") {
        1
    } else {
        0
    }
}
fn field<'a>(row: &'a V, name: &str) -> R<&'a str> {
    row[name].as_str().ok_or("Invalid string field".into())
}
fn list(v: &V) -> R<&[V]> {
    Ok(v.as_array().ok_or("Expected array")?)
}
fn packages(assets: &[V]) -> R<V> {
    let mut groups = json!([{"id":"core","required":true,"paths":[]},{"id":"starter-world","required":true,"paths":[]},{"id":"streaming-content","required":false,"paths":[]}]);
    let mut seen = HashSet::new();
    for asset in assets {
        let path = field(asset, "path")?;
        if !seen.insert(path) {
            return Err(format!("Duplicate asset {path}").into());
        }
        groups[group(path)]["paths"]
            .as_array_mut()
            .unwrap()
            .push(json!(path));
    }
    Ok(groups)
}
fn version(data: V) -> R<String> {
    hash(&serde_json::to_vec(&data)?)
}
fn blob(output: &Path, digest: &str) -> R<PathBuf> {
    if !hex(digest, 64) {
        return Err("Invalid digest".into());
    }
    Ok(output.join("blobs").join(&digest[..2]).join(digest))
}
fn matches_file(file: &Path, len: u64, digest: &str) -> R<bool> {
    safe(file)?;
    if !file.try_exists()? || fs::metadata(file)?.len() != len {
        return Ok(false);
    }
    Ok(hash(&fs::read(file)?)? == digest)
}
fn install(file: &Path, bytes: &[u8], digest: &str) -> R<()> {
    if matches_file(file, bytes.len() as u64, digest)? {
        return Ok(());
    }
    let dir = file.parent().ok_or("Missing directory")?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".build-{}-{digest}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp)?;
    let result = (|| -> R<()> {
        out.write_all(bytes)?;
        out.sync_all()?;
        drop(out);
        if !matches_file(&tmp, bytes.len() as u64, digest)? {
            return Err("Payload readback failed".into());
        }
        fs::rename(&tmp, file)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn read_frame(input: &mut impl Read, max: usize) -> R<Vec<u8>> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > max {
        return Err("Frame limit".into());
    }
    let mut data = vec![0; len];
    input.read_exact(&mut data)?;
    Ok(data)
}
fn engine_files(files: &V, dir: &Path, pkg: Option<&Path>) -> R<()> {
    let mut names = HashSet::new();
    for row in list(files)? {
        let name = field(row, "name")?;
        let digest = field(row, "sha256")?;
        let len = row["bytes"].as_u64().ok_or("Invalid size")?;
        if !engine(name) || !names.insert(name) || !hex(digest, 64) {
            return Err("Invalid engine inventory".into());
        }
        let path = dir.join(name);
        if let Some(pkg) = pkg {
            let src = pkg.join(name);
            safe(&src)?;
            let bytes = fs::read(src)?;
            if bytes.len() as u64 != len || hash(&bytes)? != digest {
                return Err("Client changed during publication".into());
            }
            install(&path, &bytes, digest)?;
        } else if !matches_file(&path, len, digest)? {
            return Err(format!("Damaged engine file: {name}").into());
        }
    }
    if !names.contains("l2_bevy.js") || !names.contains("l2_bevy_bg.wasm") {
        return Err("Incomplete engine".into());
    }
    Ok(())
}
pub fn publish(target: &str, mut input: impl Read) -> R<()> {
    let (out, _, scene) = mode(target)?;
    safe(&out)?;
    let bsp = Path::new("assets").join(BSP).is_file();
    let files: V = serde_json::from_slice(&read_frame(&mut input, 16 << 20)?)?;
    let mut assets = vec![];
    loop {
        let name = String::from_utf8(read_frame(&mut input, 4096)?)?;
        if name.is_empty() {
            break;
        }
        let bytes = read_frame(&mut input, 1 << 30)?;
        append(&out, bsp, scene, &mut assets, name, &bytes)?;
    }
    if input.read(&mut [0])? != 0 {
        return Err("Trailing bytes".into());
    }
    let result = finish(target, bsp, scene, files, assets)?;
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}
fn append(
    out: &Path,
    bsp: bool,
    scene: bool,
    assets: &mut Vec<V>,
    name: String,
    bytes: &[u8],
) -> R<()> {
    ensure(
        !name.is_empty() && name.len() <= 4096 && bytes.len() <= 1 << 30,
        "Frame limit",
    )?;
    if !allowed(&name, bsp, scene) {
        return Err(format!("Unexpected runtime asset: {name}").into());
    }

    let digest = hash(&bytes)?;
    install(&blob(&out, &digest)?, &bytes, &digest)?;
    assets.push(json!({"path":name,"bytes":bytes.len(),"sha256":digest}));
    Ok(())
}
fn finish(target: &str, bsp: bool, scene: bool, files: V, mut assets: Vec<V>) -> R<V> {
    let (out, pkg, _) = mode(target)?;
    if (bsp || scene) && !assets.iter().any(|a| a["path"] == SHADER) {
        return Err("Missing BSP shader".into());
    }
    if target != "assets" {
        assets.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()))
    }
    let packages = packages(&assets)?;
    let content = version(json!({"assets":assets,"packages":packages}))?;
    let manifest = json!({"schema":2,"contentVersion":content,"assets":assets,"packages":packages});
    let mut result = json!({"manifest":manifest});
    if target != "assets" {
        let release = version(json!({"contentVersion":content,"files":files}))?;
        engine_files(&files, &out.join("releases").join(&release), Some(&pkg))?;
        result["releaseVersion"] = json!(release);
    }
    Ok(result)
}
// Old releases may use different path families. Match validateManifest in
// web/asset-manifest.mjs, including its canonical field order.
fn stored_content(manifest: &V) -> R<String> {
    let mut sizes = HashMap::new();
    let mut remaining = HashSet::new();
    let mut assets = vec![];
    for row in list(&manifest["assets"])? {
        let path = field(row, "path")?;
        let len = row["bytes"].as_u64().ok_or("Invalid asset size")?;
        let digest = field(row, "sha256")?;
        if !hex(digest, 64)
            || sizes.insert(digest, len).is_some_and(|old| old != len)
            || len > 9007199254740991
            || path.starts_with("distribution/")
            || path.split('/').any(|s| {
                matches!(s, "" | "." | "..")
                    || s.contains(['\\', '%', '?', '#'])
                    || s.chars().any(|c| c.is_ascii_control())
            })
            || !remaining.insert(path)
        {
            return Err("Invalid asset record".into());
        }
        assets.push(json!({"path":path,"bytes":len,"sha256":digest}));
    }
    if manifest["schema"] == 1 {
        return version(json!(assets));
    }
    ensure(manifest["schema"] == 2, "Invalid schema")?;
    let mut ids = HashSet::new();
    let mut packages = vec![];
    let mut has_required = false;
    for group in list(&manifest["packages"])? {
        let id = field(group, "id")?;
        let required = group["required"].as_bool().ok_or("Invalid package flag")?;
        if !id.starts_with(|c: char| c.is_ascii_lowercase())
            || !id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || !ids.insert(id)
        {
            return Err("Invalid package".into());
        }
        let paths = list(&group["paths"])?;
        for path in paths {
            if !remaining.remove(path.as_str().ok_or("Invalid path")?) {
                return Err("Invalid package membership".into());
            }
        }
        has_required |= required && !paths.is_empty();
        packages.push(json!({"id":id,"required":required,"paths":paths}));
    }
    if !remaining.is_empty() || !has_required {
        return Err("Incomplete package coverage".into());
    }
    version(json!({"assets":assets,"packages":packages}))
}

pub fn verify(target: &str, candidate: Option<V>) -> R<()> {
    let (out, _, _) = mode(target)?;
    let read = |name: &str| -> R<V> {
        let file = out.join(name);
        safe(&file)?;
        Ok(serde_json::from_slice(&fs::read(file)?)?)
    };
    let manifest = match &candidate {
        Some(doc) => doc["manifest"].clone(),
        None => read("manifest.json")?,
    };
    let assets = list(&manifest["assets"])?;
    let content = stored_content(&manifest)?;
    if manifest["schema"] != 2
        || (candidate.is_some() && manifest["packages"] != packages(assets)?)
        || manifest["contentVersion"] != content
    {
        return Err("Manifest mismatch".into());
    }
    for asset in assets {
        let digest = field(asset, "sha256")?;
        if !matches_file(
            &blob(&out, digest)?,
            asset["bytes"].as_u64().ok_or("Invalid size")?,
            digest,
        )? {
            return Err(format!("Damaged asset: {}", field(asset, "path")?).into());
        }
    }
    if target != "assets" {
        let descriptor = match candidate {
            Some(doc) => doc,
            None => read("release.json")?,
        };
        let files = &descriptor["files"];
        let version = version(json!({"contentVersion":content,"files":files}))?;
        if descriptor["schema"] != 2
            || descriptor["manifest"] != manifest
            || descriptor["contentVersion"] != content
            || descriptor["releaseVersion"] != version
        {
            return Err("Release mismatch".into());
        }
        engine_files(files, &out.join("releases").join(version), None)?;
        if let Some(transport) = descriptor.get("transport") {
            packs::validate(&manifest, transport, |pack| {
                let sha = field(pack, "sha256")?;
                ensure(hex(sha, 64), "Invalid pack digest")?;
                let data = bytes(&out.join("packs").join(format!("{sha}.l2pack")))?;
                ensure(
                    pack["bytes"] == data.len() && hash(&data)? == sha,
                    "Damaged pack",
                )?;
                Ok(data)
            })?;
        }
    }
    println!("Verified {} assets: {content}", assets.len());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_scope() {
        let image = format!("textures/{}.ktx2", "a".repeat(64));
        assert!(allowed(&image, false, true));
        assert!(!allowed(&image, false, false));
        assert!(allowed(
            "desktop/bc/textures/terrain/diffuse.ktx2",
            false,
            false
        ));
        assert!(!allowed("mobile/astc/../x.ktx2", true, true));
        assert!(!engine("snippets/../index.html"));
        assert!(!engine("snippets/a:secret"));
        assert!(engine("snippets/abc/inline0.js"));
    }
    #[test]
    fn categories() {
        assert_eq!(group("manifest.json"), 0);
        assert_eq!(group(BSP), 1);
        assert_eq!(group("world/regions/17_22/terrain/chunks/manifest.json"), 2);
        assert_eq!(group("mobile/etc2/textures/terrain/diffuse.ktx2"), 2);
        let row = json!({"path":"manifest.json"});
        assert!(packages(&[row.clone(), row]).is_err());
    }
    #[test]
    #[cfg(windows)]
    fn verify_legacy_groups_without_reclassifying_them() {
        let path = "world/prepared-v1/17_22/0_0.l2c";
        let rows = json!([{"path":"manifest.json","bytes":2,"sha256":"a".repeat(64)},{"path":path,"bytes":1,"sha256":"b".repeat(64)}]);
        let mut doc = json!({"assets":rows,"packages":[{"id":"core","required":true,"paths":["manifest.json"]},{"id":"streaming-content","required":false,"paths":[path]}]});
        let expected = version(doc.clone()).unwrap();
        assert!(stored_content(&doc).is_err());
        doc["schema"] = json!(2);
        assert_eq!(stored_content(&doc).unwrap(), expected);
        doc["packages"][1]["paths"] = json!([]);
        assert!(stored_content(&doc).is_err());
        doc["packages"][1]["paths"] = json!([path, path]);
        assert!(stored_content(&doc).is_err());
        doc["packages"][1]["paths"] = json!([path]);
        doc["packages"][0]["required"] = json!(false);
        assert!(stored_content(&doc).is_err());
    }
    #[test]
    fn incomplete_frames_fail() {
        assert!(read_frame(&mut &[2, 0, 0, 0, 1][..], 8).is_err());
        assert!(read_frame(&mut &[255, 255, 255, 255][..], 8).is_err());
    }
}
mod benchmark;
mod fixture;
mod http_benchmark;
mod inventory;
mod packs;
mod publish;
mod server;
mod signature;
mod stage;
use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};
fn ensure(ok: bool, message: &str) -> R<()> {
    if !ok {
        return Err(message.to_string().into());
    }
    Ok(())
}
fn encode(b: &[u8]) -> String {
    b.iter().map(|v| format!("{v:02x}")).collect()
}
fn decode(s: &str, len: usize) -> R<Vec<u8>> {
    ensure(hex(s, 2 * len), "Invalid hex")?;
    (0..len)
        .map(|i| Ok(u8::from_str_radix(&s[2 * i..2 * i + 2], 16)?))
        .collect()
}
fn now() -> R<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}
fn integer(v: &V) -> R<u64> {
    v.as_u64()
        .filter(|x| *x <= 9007199254740991)
        .ok_or("Invalid integer".into())
}
fn sequence(v: &V) -> R<u64> {
    integer(&v["sequence"]).and_then(|n| {
        if n == 0 {
            Err("Invalid sequence".into())
        } else {
            Ok(n)
        }
    })
}
fn inside(dir: &Path, p: &Path) -> bool {
    #[cfg(windows)]
    {
        Path::new(&p.to_string_lossy().to_lowercase())
            .starts_with(dir.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        p.starts_with(dir)
    }
}
fn existing_parent(p: &Path) -> R<PathBuf> {
    let mut path = p.to_owned();
    while !path.try_exists()? {
        ensure(path.pop(), "Missing parent")?
    }
    Ok(path.canonicalize()?)
}
fn bytes(p: &Path) -> R<Vec<u8>> {
    safe(p)?;
    Ok(fs::read(p).map_err(|e| {
        format!(
            "{} {}: {e}",
            if e.kind() == io::ErrorKind::NotFound {
                "ENOENT"
            } else {
                "Read"
            },
            p.display()
        )
    })?)
}
fn doc(p: &Path) -> R<V> {
    Ok(serde_json::from_slice(&bytes(p)?)?)
}
fn save(p: &Path, v: &V, pretty: bool) -> R<()> {
    let mut b = if pretty {
        serde_json::to_vec_pretty(v)?
    } else {
        serde_json::to_vec(v)?
    };
    b.push(10);
    install(p, &b, &hash(&b)?)
}
fn pretty(p: &Path, v: &V) -> R<()> {
    save(p, v, true)
}
struct Lock(PathBuf, bool);
impl Lock {
    fn take(p: PathBuf, dir: bool) -> R<Self> {
        safe(&p)?;
        let result = if dir {
            fs::create_dir(&p)
        } else {
            fs::File::create_new(&p).map(drop)
        };
        result.map_err(|e| {
            format!(
                "{}: {e}",
                if e.kind() == io::ErrorKind::AlreadyExists {
                    "EEXIST"
                } else {
                    "Lock"
                }
            )
        })?;
        Ok(Self(p, dir))
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = if self.1 {
            fs::remove_dir(&self.0)
        } else {
            fs::remove_file(&self.0)
        };
    }
}
pub fn command(args: &[String]) -> R<()> {
    let path = |s: &String| PathBuf::from(s);
    match args {
        [c, rest @ ..] if c == "benchmark" => benchmark::run(rest),
        [c, rest @ ..] if c == "benchmark-http" => http_benchmark::run(rest),
        [c, d] if c == "docker-fixture" => fixture::create(&path(d)),
        [c, d] if c == "keygen" => signature::generate(&path(d)),
        [c, p] if c == "audit-wasm" && p == "-" => {
            let mut b = vec![];
            io::stdin().take(512 << 20).read_to_end(&mut b)?;
            publish::audit(&b)
        }
        [c, p] if c == "audit-wasm" => publish::audit(&bytes(&path(p))?),
        [c] if c == "dev" => server::dev(),
        [c, args @ ..] if c == "health" && args.len() <= 1 => server::health(args.first()),
        [c, root, dest, opts @ ..] if c == "packs" && opts.len() <= 2 => {
            let source = path(root).canonicalize()?;
            let out = std::path::absolute(dest)?;
            safe(&out)?;
            let out = out
                .parent()
                .ok_or("parent")?
                .canonicalize()?
                .join(out.file_name().ok_or("destination")?);
            ensure(!inside(&source, &out), "Output must be outside source")?;
            let m = doc(&source.join("manifest.json"))?;
            fs::create_dir(&out)?;
            let limit = |i: usize| -> R<usize> { Ok(args[i].parse()?) };
            println!(
                "{}",
                packs::compile(
                    &source,
                    &out,
                    &m,
                    if opts.is_empty() { 16 << 20 } else { limit(3)? },
                    if opts.len() < 2 { 256 << 10 } else { limit(4)? },
                    true
                )?
            );
            Ok(())
        }

        [c, m, flags @ ..] if c == "publish" && (flags.is_empty() || flags == ["--l2pack"]) => {
            publish::run(m, flags == ["--l2pack"])
        }
        [c, key, dir, opt @ ..] if c == "stage" && (opt.is_empty() || opt == ["--production"]) => {
            stage::create(&path(key), &path(dir), opt == ["--production"])
        }
        [c, state, key, dir] if c == "activate" => {
            stage::activate(&path(state), &path(key), &path(dir))
        }
        [c, state, key] if c == "identity" => {
            println!("{}", stage::identity(&path(state), &bytes(&path(key))?)?);
            Ok(())
        }
        [c, state, key] if c == "serve" => server::run(Some((path(state), path(key)))),
        [c] if c == "preview" => server::run(None),
        [c, p, key] if c == "verify-stage" => {
            stage::load(&path(p), &bytes(&path(key))?)?;
            Ok(())
        }
        _ => Err("Unknown distribution command".into()),
    }
}
