//! Bridge to the asset compiler. Never pass the publisher's signing key to workers.
use super::*;
use std::io::{BufRead, BufReader};
use std::process::Stdio;
fn command(flag: &str) -> Command {
    let mut c = Command::new(".local/editor-tools/asset-index.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.arg(flag)
        .env_remove("L2_RELEASE_SIGNING_KEY")
        .env_remove("L2_BSP_PROJECT_DIR");
    c
}
fn worker(flag: &str, input: &[u8]) -> R<Vec<u8>> {
    let mut child = command(flag)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut pipe = child.stdin.take().unwrap();
    let result = std::thread::scope(|scope| -> R<_> {
        let write = scope.spawn(move || pipe.write_all(input));
        let result = child.wait_with_output()?;
        ensure(result.status.success(), flag)?;
        write.join().unwrap()?;
        Ok(result.stdout)
    })?;
    Ok(result)
}
fn word(data: &[u8], at: usize) -> R<usize> {
    Ok(u32::from_le_bytes(
        data.get(at..at + 4)
            .ok_or("Incomplete packet")?
            .try_into()?,
    ) as usize)
}
fn overrides(bsp: bool) -> R<HashMap<&'static str, Vec<u8>>> {
    let mut map = HashMap::new();
    if Path::new("content/.registry/registry.json").is_file() {
        let data = worker("--bsp-command", br#"{"op":"terrain","args":{}}"#)?;
        ensure(data.starts_with(b"L2TP"), "Terrain packet")?;
        let mut at = 4;
        for name in [
            "world/regions/17_22/terrain/layers.l2t",
            "world/regions/17_23/terrain/layers.l2t",
            "textures/terrain/diffuse.ktx2",
        ] {
            let n = word(&data, at)?;
            at += 4;
            map.insert(
                name,
                data.get(at..at + n).ok_or("Short terrain packet")?.to_vec(),
            );
            at += n;
        }
        ensure(at == data.len(), "Trailing terrain packet")?;
        if bsp {
            map.insert(BSP, worker("--bsp-command", br#"{"op":"release"}"#)?);
        }
    }
    let lamp = "world/environment/lights.l2e";
    if Path::new("content/Maps/17_22/Lighting/lights.json").is_file() {
        let b = bytes(&Path::new("assets").join(lamp))?;
        let edits = doc(Path::new("content/Maps/17_22/Lighting/lights.json"))?;
        ensure(
            edits["schema"] == 1 && edits["source"] == hash(&b)?,
            "Lighting source changed",
        )?;
        map.insert(
            lamp,
            l2_assets::lighting::compile(b, &edits["changes"]).map_err(|(_, m)| m)?,
        );
    }
    if let Some(scene) = map.get(BSP) {
        let path = Path::new("assets").join(lamp);
        if map.contains_key(lamp) || path.is_file() {
            let mut data = if let Some(b) = map.get(lamp) {
                b.clone()
            } else {
                bytes(&path)?
            };
            ensure(scene.starts_with(b"L2BSP001"), "BSP magic")?;
            let at = 12 + word(scene, 8)?;
            let n = word(scene, at)?;
            data.extend(scene.get(at + 4..at + 4 + n).ok_or("BSP cells")?);
            map.insert(lamp, worker("--bake-lamps", &data)?);
        }
    }
    Ok(map)
}
fn frames(input: impl Read, mut send: impl FnMut(&str, &str, &[u8]) -> R<()>) -> R<()> {
    let mut input = BufReader::new(input);
    loop {
        let mut header = String::new();
        if input.by_ref().take(257).read_line(&mut header)? == 0 {
            return Ok(());
        }
        ensure(header.ends_with('\n'), "Missing frame header")?;
        let words = header.split_whitespace().collect::<Vec<_>>();
        ensure(matches!(words.len(), 2 | 3), "Frame header")?;
        let n = words.last().unwrap().parse::<usize>()?;
        ensure(n > 0 && n <= 160 << 20, "Frame size")?;
        let mut data = vec![0; n];
        input.read_exact(&mut data)?;
        send(words[0], words[1], &data)?
    }
}

pub fn emit(
    names: Vec<String>,
    target: &str,
    bsp: bool,
    scene: bool,
    mut send: impl FnMut(String, &[u8]) -> R<()>,
) -> R<()> {
    let mut overrides = if target == "assets" {
        HashMap::new()
    } else {
        overrides(bsp)?
    };
    let mut enabled = None;
    let mut add = |name: &str, usage: &str, b: &[u8]| -> R<()> {
        send(name.to_string(), b)?;
        if target != "assets" && name.ends_with(".ktx2") {
            if enabled.is_none() {
                let have = env::var_os("L2_KTX_CLI").is_some_and(|s| !s.is_empty())
                    || Path::new(".local/editor-tools/ktx-4.4.2/bin/ktx.exe").is_file();
                enabled = Some(have && !worker("--ktx-version", &[])?.is_empty());
                if enabled == Some(false) {
                    eprintln!("KTX CLI unavailable, using lossless KTX2")
                }
            }
            if enabled == Some(true) {
                ensure(matches!(usage, "mask" | "color" | "normal"), "GPU usage")?;
                let data = worker(&format!("--gpu-{usage}"), b)?;
                frames(&data[..], |dir, _, bytes| {
                    send(format!("{dir}/{name}"), bytes)
                })?
            }
        }
        Ok(())
    };
    for name in names {
        let data = match overrides.remove(name.as_str()) {
            Some(v) => v,
            None => bytes(&Path::new("assets").join(&name))?,
        };
        add(
            &name,
            if name.ends_with("/weights.ktx2") {
                "mask"
            } else {
                "color"
            },
            &data,
        )?;
    }
    ensure(overrides.is_empty(), "Missing world assets")?;
    if scene {
        let mut child = command("--release-static").stdout(Stdio::piped()).spawn()?;
        let result = frames(child.stdout.take().unwrap(), add);
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        result?;
        ensure(status.success(), "Static stream failed")?
    }
    Ok(())
}
