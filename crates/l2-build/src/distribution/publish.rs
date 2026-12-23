//! Build immutable files, verify the complete candidate, then install descriptors.
use super::*;
pub fn audit(data: &[u8]) -> R<()> {
    use wasmparser::{Parser, Payload, Validator};
    ensure(data.starts_with(b"\0asm\x01\0\0\0"), "Invalid WASM module")?;
    Validator::new()
        .validate_all(data)
        .map_err(|e| format!("Invalid WASM module: {e}"))?;
    let mut forbidden = vec![];
    let mut exports = vec![];
    let mut imports = 0;
    for section in Parser::new(0).parse_all(data) {
        match section? {
            Payload::CustomSection(s) if matches!(s.name(), "name" | "producers") => {
                forbidden.push(s.name())
            }
            Payload::ImportSection(s) => imports += s.into_imports().count(),
            Payload::ExportSection(s) => {
                for e in s {
                    use wasmparser::ExternalKind::*;
                    let e = e?;
                    let kind = match e.kind {
                        Func => "function",
                        Table => "table",
                        Memory => "memory",
                        Global => "global",
                        Tag => "tag",
                        _ => "function",
                    };
                    exports.push(json!({"name":e.name,"kind":kind}))
                }
            }
            _ => (),
        }
    }
    let forbidden = ["name", "producers"]
        .into_iter()
        .filter(|n| forbidden.contains(n))
        .collect::<Vec<_>>();
    println!(
        "{}",
        json!({"bytes":data.len(),"forbiddenSections":forbidden,"exports":exports,"imports":imports,"passed":forbidden.is_empty()})
    );
    ensure(forbidden.is_empty(), "Production WASM audit failed")
}
fn collect(dir: &Path, base: &str, names: &mut Vec<String>) -> R<()> {
    let entries = fs::read_dir(dir.join(base))?.collect::<io::Result<Vec<_>>>()?;
    let mut entries = entries;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = format!("{base}/{}", e.file_name().to_str().ok_or("engine path")?);
        safe(&e.path())?;
        if e.file_type()?.is_dir() {
            collect(dir, &name, names)?
        } else {
            names.push(name)
        }
    }
    Ok(())
}
fn record(name: &str, b: &[u8]) -> R<V> {
    Ok(json!({"name":name,"bytes":b.len(),"sha256":hash(b)?}))
}
fn engine_inventory(pkg: &Path, target: &str) -> R<V> {
    let prod = target == "production";
    let mut names = vec!["l2_bevy.js".to_string(), "l2_bevy_bg.wasm".into()];
    let wasm = "l2_bevy_bg.wasm";
    let audited = if prod {
        let data = bytes(&pkg.join(wasm))?;
        audit(&data)?;
        Some(hash(&data)?)
    } else {
        None
    };
    let dir = pkg.join("snippets");
    ensure(
        safe(&dir).is_ok() && (!dir.try_exists()? || dir.is_dir()),
        "Invalid snippets directory",
    )?;
    if dir.is_dir() {
        collect(pkg, "snippets", &mut names)?
    }
    let mut files = vec![];
    for name in names {
        ensure(
            engine(&name) && (target == "release" || stage::valid_engine(&name)),
            "Unexpected production engine file",
        )?;
        let path = pkg.join(&name);
        ensure(safe(&path).is_ok(), "Unexpected production engine link")?;
        let data = bytes(&path)?;
        if name == wasm && prod {
            ensure(
                audited.as_deref() == Some(&hash(&data)?),
                "WASM changed after production audit",
            )?
        }
        files.push(record(&name, &data)?)
    }
    Ok(V::Array(files))
}
pub fn run(target: &str, pack: bool) -> R<()> {
    let (out, pkg, scene) = mode(target)?;
    safe(&out)?;
    let production = target == "production";
    let signing =
        env::var_os("L2_RELEASE_SIGNING_KEY").filter(|p| !p.is_empty() && target != "preview");
    ensure(
        signing.is_none() || target != "assets",
        "Signing requires --release",
    )?;
    ensure(
        !production || signing.is_some(),
        "Production requires signed --release",
    )?;
    ensure(!pack || production, "L2PACK requires signed production")?;
    let pair = signing
        .map(|path| signature::key(Path::new(&path)))
        .transpose()?;
    let seq = if pair.is_some() {
        let n = env::var("L2_RELEASE_SEQUENCE")
            .unwrap_or_default()
            .parse::<u64>()
            .unwrap_or(0);
        ensure(
            (1..=9007199254740991).contains(&n),
            "Set positive L2_RELEASE_SEQUENCE for signed publication",
        )?;
        n
    } else {
        0
    };
    let signed = out.join("release.signed.json");
    let _lock = if production {
        let parent = out.parent().unwrap();
        fs::create_dir_all(parent)?;
        let lock = Lock::take(parent.join(".publish.lock"), false)?;
        if signed.try_exists()? {
            let previous =
                signature::verify(&doc(&signed)?, &signature::public(pair.as_ref().unwrap()))
                    .map_err(|_| "Previous production signature invalid")?;
            ensure(
                seq > sequence(&previous)?,
                "Production sequence must increase",
            )?
        }
        Some(lock)
    } else {
        None
    };
    let files = if target == "assets" {
        json!([])
    } else {
        engine_inventory(&pkg, target)?
    };
    let bsp = Path::new("assets").join(BSP).is_file();
    let mut names = vec![];
    safe(Path::new("assets"))?;
    walk(Path::new("assets"), "", bsp, scene, &mut names)?;
    let mut assets = vec![];
    inventory::emit(names, target, bsp, scene, |name, data| {
        append(&out, bsp, scene, &mut assets, name, data)
    })?;
    let result = finish(target, bsp, scene, files.clone(), assets)?;
    let m = &result["manifest"];
    let mut d = json!({"schema":2,"releaseVersion":result["releaseVersion"],"contentVersion":m["contentVersion"],"files":files,"manifest":m});
    if pack {
        d["transport"] = packs::compile(&out, &out.join("packs"), m, 16 << 20, 256 << 10, false)?
    }
    if production {
        let key = signature::public(pair.as_ref().unwrap());
        let mut rows = vec![];
        for name in stage::bootstrap(pack) {
            let data = if name == "release-trust.mjs" {
                stage::trust(&key)
            } else {
                bytes(&Path::new("web").join(name))?
            };
            rows.push(record(name, &data)?)
        }
        d["bootstrap"] = json!(rows)
    }
    let path = out.join("release.json");
    if target != "assets" && path.try_exists()? {
        let old = doc(&path)?;
        let prev = if old["releaseVersion"] == d["releaseVersion"] {
            &old["previous"]
        } else {
            &old
        };
        if prev["schema"] == 2 {
            for k in [
                "schema",
                "releaseVersion",
                "contentVersion",
                "files",
                "manifest",
            ] {
                d["previous"][k] = prev[k].clone()
            }
        }
    }
    verify(target, Some(d.clone()))?;
    let envelope = if let Some(key) = pair {
        let issued = now()?;
        let mut payload = d.clone();
        payload["sequence"] = json!(seq);
        payload["issuedAt"] = json!(issued);
        payload["expiresAt"] = json!(issued + 30 * 86400000u64);
        Some(signature::sign(&payload, &key)?)
    } else {
        None
    };
    pretty(&out.join("manifest.json"), m)?;
    if target != "assets" {
        pretty(&path, &d)?
    }
    if let Some(v) = envelope {
        save(&signed, &v, false)?
    }
    Ok(())
}
