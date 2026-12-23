//! Diagnostic-only BSP pipeline. Installation is a separate, confirmed operation.
use super::{Path, R, V, fs, hash, json, validate};
use std::{
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    process::{Command, Stdio},
};
fn arg<'a>(a: &'a V, key: &str) -> R<&'a str> {
    a[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing {key}").into())
}
fn exclusive(path: &Path) -> R<PathBuf> {
    let abs = std::path::absolute(path)?;
    let parent = abs
        .parent()
        .ok_or("missing destination parent")?
        .canonicalize()?;
    let dest = parent.join(abs.file_name().ok_or("invalid destination")?);
    match fs::symlink_metadata(&dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(dest),
        Err(e) => Err(e.into()),
        Ok(_) => Err("Destination already exists".into()),
    }
}
fn auto_cap(a: &V) -> bool {
    a["auto"] == true
        && arg(a, "reviewedCap").is_err()
        && arg(a, "source")
            .ok()
            .and_then(|s| Path::new(s).file_stem())
            .is_some_and(|s| s == "17_22")
}
fn prepare(a: &V, target: &Path) -> R<PathBuf> {
    let source = Path::new(arg(a, "source")?).canonicalize()?;
    if !source.is_file()
        || !source
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("unr"))
    {
        return Err("BSP source must be a regular UNR file".into());
    }
    let client = source
        .parent()
        .and_then(Path::parent)
        .ok_or("missing client root")?;
    let default = format!("{}.bundle", arg(a, "output")?);
    let dest = exclusive(Path::new(arg(a, "bundle").unwrap_or(&default)))?;
    if target.starts_with(client) || dest.starts_with(client) {
        return Err("BSP outputs must be outside original client directory".into());
    }
    if target.starts_with(&dest) || dest.starts_with(target) {
        return Err("Nested destinations".into());
    }
    let policy = match arg(a, "policyFile") {
        Ok(p) => p,
        Err(_) if source.file_stem().is_some_and(|s| s == "17_22") => {
            "tools/l2-world-extractor/legacy/bsp-policy-17_22.experimental.json"
        }
        _ => return Err("Explicit experimental policy required".into()),
    };
    let policy: V = serde_json::from_slice(&fs::read(policy)?)?;
    if !policy["origin"]
        .as_array()
        .is_some_and(|v| v.len() == 3 && v.iter().all(V::is_number))
    {
        return Err("Automatic BSP requires explicit finite policy.origin".into());
    }
    super::bundle::prepare(&source, &policy, &dest)?;
    let manifest: V = serde_json::from_slice(&fs::read(dest.join("manifest.json"))?)?;
    if manifest["sourceSha256"] != hash(&fs::read(source)?)? {
        return Err("BSP preparation source binding mismatch".into());
    }
    Ok(dest)
}
fn validate_bundle(dir: &Path) -> R<V> {
    let path = dir.join("manifest.json");
    let manifest: V = if path.try_exists()? {
        let v: V = serde_json::from_slice(&fs::read(path)?)?;
        for (name, meta) in v["files"].as_object().ok_or("Invalid BSP manifest files")? {
            if name.is_empty()
                || matches!(name.as_str(), "." | ".." | "manifest.json")
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                return Err("Invalid BSP manifest member name".into());
            }
            let member = dir.join(name);
            let info = fs::symlink_metadata(&member)?;
            if !info.is_file()
                || info.len() == 0
                || info.len() > 128 << 20
                || meta["bytes"] != info.len()
                || meta["sha256"] != hash(&fs::read(member)?)?
            {
                return Err(format!("BSP manifest content mismatch: {name}").into());
            }
        }
        v
    } else {
        V::Null
    };
    let mut data: [Vec<u8>; 4] = Default::default();
    for (v, name) in data.iter_mut().zip(validate::NAMES) {
        let path = dir.join(name);
        let info = fs::symlink_metadata(&path)?;
        if !info.is_file() || info.len() > 128 << 20 {
            return Err("Invalid BSP member".into());
        }
        *v = fs::read(path)?;
    }
    validate::check(data.each_ref().map(Vec::as_slice), &manifest)
}
fn outcome(code: Option<i32>, missing: &[String], tail: &str) -> R<bool> {
    let code = code.ok_or("BSP compiler terminated")?;
    if !missing.is_empty()
        || code != 0
            && !tail
                .to_ascii_lowercase()
                .contains("contact collision precision loss")
    {
        let reason = if code != 0 {
            format!("BSP experimental compiler exit {code}")
        } else {
            "BSP compiler returned success without required diagnostic package".into()
        };
        return Err(format!("{reason}. Missing: {}. {tail}", missing.join(", ")).into());
    }
    Ok(code == 0)
}
fn tail(path: &Path) -> R<String> {
    if !path.try_exists()? {
        return Ok(String::new());
    }
    let mut file = fs::File::open(path)?;
    let n = file.metadata()?.len().min(16000);
    file.seek(SeekFrom::End(-(n as i64)))?;
    let mut buf = vec![];
    file.take(n).read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}
fn script(name: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("powershell.exe");
    cmd.creation_flags(0x08000000);
    cmd.args(["-NoProfile", "-NonInteractive", "-File", name])
        .stdin(Stdio::null());
    cmd
}
fn execute(mut cmd: Command, phase: &str) -> R<(Option<i32>, String)> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (tx, rx) = std::sync::mpsc::sync_channel(32);
    let readers: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    for mut r in readers {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0
                    || tx
                        .send(String::from_utf8_lossy(&buf[..n]).into_owned())
                        .is_err()
                {
                    break;
                }
            }
        });
    }
    drop(tx);
    let mut output = String::new();
    for chunk in rx {
        output.push_str(&chunk);
        if output.len() > 16000 {
            output.drain(..output.ceil_char_boundary(output.len() - 16000));
        }
        println!("{}", json!({"phase":phase,"chunk":chunk,"tail":output}));
    }
    Ok((child.wait()?.code(), output))
}
fn process(a: &V, install: bool) -> R<V> {
    if install {
        if a["confirm"] != true {
            return Err("explicit confirmation required".into());
        }
        let mut cmd = script("scripts/bsp-install-diagnostic.ps1");
        cmd.args(["-Package", arg(a, "packageDir")?, "-Install"]);
        let (code, tail) = execute(cmd, "install")?;
        if code != Some(0) {
            return Err(format!("Installation failed: {tail}").into());
        }
        return Ok(json!({"tail":tail}));
    }
    if a["mode"] != "experimental" {
        return Err("Production BSP export is disabled".into());
    }
    let output = exclusive(Path::new(arg(a, "output")?))?;
    let dir = if a["auto"] == true {
        prepare(a, &output)?
    } else {
        Path::new(arg(a, "bundle")?).canonicalize()?
    };
    if output.starts_with(&dir) {
        return Err("Output must be outside source bundle".into());
    }
    let checked = validate_bundle(&dir)?;
    println!(
        "{}",
        json!({"phase":"bsp-validated","tail":format!("Validated {} brushes / {}",checked["brushes"],checked["geometrySha256"])})
    );
    let mut cmd = script("scripts/bsp-compile-diagnostic.ps1");
    cmd.arg("-Bundle")
        .arg(&dir)
        .arg("-Output")
        .arg(&output)
        .arg("-VisualPreview");
    let cap = if auto_cap(a) {
        Some(Path::new("apps/editor-tools/17_22-brush78-cap.txt").canonicalize()?)
    } else {
        arg(a, "reviewedCap")
            .ok()
            .map(|s| Path::new(s).canonicalize())
            .transpose()?
    };
    if let Some(file) = &cap {
        cmd.arg("-ReviewedCap")
            .arg(file)
            .args(["-Budget", "100000000"]);
    }
    if let Ok(file) = arg(a, "surfacePolicy") {
        cmd.arg("-SurfacePolicy")
            .arg(Path::new(file).canonicalize()?);
    }
    let (code, process_tail) = execute(cmd, "bsp-compile")?;
    let package = output.join("visual-preview/diagnostic-chunks");
    let log = output.join("compile.log");
    let mut missing = vec![];
    for name in ["DIAGNOSTIC_ONLY.txt", "index.bsi1"] {
        if !fs::symlink_metadata(package.join(name)).is_ok_and(|m| m.is_file() && m.len() > 0) {
            missing.push(name.to_owned())
        }
    }
    let strict = outcome(
        code,
        &missing,
        &format!("{}\n{}\n{process_tail}", log.display(), tail(&log)?),
    )?;
    Ok(
        json!({"packageDir":package,"bundle":dir,"source":a["source"],"compileLog":log,"reviewedCap":cap,"compileExit":code,"strictCompilePass":strict,"diagnosticOnly":true,"tail":process_tail}),
    )
}
pub fn run(install: bool) -> R<()> {
    let args: V = serde_json::from_reader(std::io::stdin().lock())?;
    match process(&args, install) {
        Ok(report) => println!("{}", json!({"report":report})),
        Err(e) => {
            println!("{}", json!({"error":e.to_string()}));
            return Err(e);
        }
    }
    Ok(())
}
#[test]
fn compiler_markers() {
    let fail = "contact collision precision loss";
    assert!(!outcome(Some(1), &[], fail).unwrap());
    assert!(outcome(Some(0), &[], "").unwrap());
    assert!(outcome(None, &[], "").is_err());
    assert!(outcome(Some(1), &[], "unclosed brush").is_err());
    for code in [0, 1] {
        assert!(outcome(Some(code), &["index.bsi1".into()], fail).is_err())
    }
}
#[test]
fn cap_is_map_specific() {
    let mut a = json!({"auto":true,"source":"C:/Maps/17_22.unr"});
    assert!(auto_cap(&a));
    a["auto"] = json!(false);
    assert!(!auto_cap(&a));
    a["auto"] = json!(true);
    a["reviewedCap"] = json!("manual");
    assert!(!auto_cap(&a));
    a["reviewedCap"] = V::Null;
    a["source"] = json!("17_23.unr");
    assert!(!auto_cap(&a));
}
#[test]
fn reject_client_writes_and_invalid_policy() -> R<()> {
    let root = std::env::temp_dir().join(format!("l2-bsp-test-{}", std::process::id()));
    fs::create_dir(&root)?;
    let src = root.join("client/Maps/18_22.unr");
    fs::create_dir_all(src.parent().unwrap())?;
    fs::write(&src, b"fixture")?;
    let policy = root.join("policy.json");
    fs::write(&policy, "{}")?;
    let mut a = json!({"auto":true,"mode":"experimental","source":src,"output":root.join("client/out"),"policyFile":policy});
    assert!(
        process(&a, false)
            .unwrap_err()
            .to_string()
            .contains("outside original client")
    );
    a["output"] = json!(root.join("out"));
    assert!(
        process(&a, false)
            .unwrap_err()
            .to_string()
            .contains("policy.origin")
    );
    assert!(!root.join("out.bundle").exists());
    fs::create_dir(root.join("out"))?;
    assert!(
        process(&a, false)
            .unwrap_err()
            .to_string()
            .contains("already exists")
    );
    fs::remove_dir_all(root)?;
    Ok(())
}
