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
    let (out, pkg, scene) = mode(target)?;
    safe(&out)?;
    let bsp = Path::new("assets").join(BSP).is_file();
    let files: V = serde_json::from_slice(&read_frame(&mut input, 16 << 20)?)?;
    let mut assets = vec![];
    loop {
        let name = String::from_utf8(read_frame(&mut input, 4096)?)?;
        if name.is_empty() {
            break;
        }
        if !allowed(&name, bsp, scene) {
            return Err(format!("Unexpected runtime asset: {name}").into());
        }
        let bytes = read_frame(&mut input, 1 << 30)?;
        let digest = hash(&bytes)?;
        install(&blob(&out, &digest)?, &bytes, &digest)?;
        assets.push(json!({"path":name,"bytes":bytes.len(),"sha256":digest}));
    }
    if input.read(&mut [0])? != 0 {
        return Err("Trailing bytes".into());
    }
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
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}
// Old releases may use different path families. Match validateManifest in
// web/asset-manifest.mjs, including its canonical field order.
fn stored_content(manifest: &V) -> R<String> {
    let mut remaining = HashSet::new();
    let mut assets = vec![];
    for row in list(&manifest["assets"])? {
        let path = field(row, "path")?;
        let len = row["bytes"].as_u64().ok_or("Invalid asset size")?;
        let digest = field(row, "sha256")?;
        if !hex(digest, 64)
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
        if let Some(packs) = descriptor.pointer("/transport/packs") {
            for pack in list(packs)? {
                let sha = field(pack, "sha256")?;
                if !hex(sha, 64)
                    || !matches_file(
                        &out.join("packs").join(format!("{sha}.l2pack")),
                        pack["bytes"].as_u64().ok_or("Invalid pack size")?,
                        sha,
                    )?
                {
                    return Err("Damaged pack".into());
                }
            }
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
        assert_eq!(stored_content(&doc).unwrap(), version(doc.clone()).unwrap());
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
