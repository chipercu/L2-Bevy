use super::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
pub(super) fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
}
pub(super) fn submit(ctx: Arc<Studio>, path: &str, mut args: V) -> R<Reply> {
    let is_bsp = path != "/run";
    let install = path == "/bsp/install";
    let mut state = ctx.state.lock().unwrap();
    if state.job["state"] == "running" {
        return Ok(send(409, json!({"error":"Busy"})));
    }
    let phase = if install {
        if args["confirm"] != true
            || state.job["state"] != "done"
            || state.job["kind"] != "bsp"
            || !state.job["packageDir"].is_string()
        {
            return Err("Completed BSP export and explicit confirmation required".into());
        }
        args = json!({"confirm":true,"packageDir":state.job["packageDir"]});
        "install"
    } else if is_bsp {
        if args["auto"] == true {
            let name = args["map"].as_str().ok_or("missing map")?;
            let root = Path::new(args["client"].as_str().ok_or("missing client")?);
            let mut found = files::inventory(root)?.into_iter().filter(|p| {
                p.parent() == Some(root.join("Maps").as_path())
                    && p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(name))
                    && name.to_lowercase().ends_with(".unr")
            });
            let source = found
                .next()
                .filter(|_| found.next().is_none())
                .ok_or("Selected UNR missing or ambiguous in client Maps")?;
            args["source"] = json!(source);
            "bsp-prepare"
        } else {
            args.as_object_mut()
                .ok_or("invalid input")?
                .remove("source");
            "bsp-compile"
        }
    } else {
        "export"
    };
    let source = if is_bsp { "BSP" } else { "EXPORT" };
    let mut job = json!({"state":"running","phase":phase});
    if is_bsp {
        job["kind"] = json!("bsp")
    }
    state.job = job.clone();
    state.logs.add(source, &format!("Start {phase}\n"), phase);
    drop(state);
    let endpoint = path.to_owned();
    std::thread::spawn(move || {
        let result = run(&ctx, &endpoint, &args, source);
        let mut state = ctx.state.lock().unwrap();
        match result {
            Ok(value) => {
                if is_bsp {
                    state.job = value;
                    state.job["kind"] = json!("bsp");
                    if install {
                        state.job["installed"] = json!(true);
                        state.job["packageDir"] = args["packageDir"].clone()
                    }
                } else {
                    state.diagnostics = logs::analyze(&value);
                    state.job = json!({"reports":state.diagnostics["reports"],"cachedPackages":value["cachedPackages"],"textureScope":value["textureScope"],"taskStats":value["taskStats"],"elapsedMs":value["elapsedMs"]})
                }
                state.job["state"] = json!("done");
                state.logs.add(source, "Completed\n", "done")
            }
            Err(e) => {
                state.job["state"] = json!("error");
                state.job["error"] = json!(e.to_string());
                state.logs.add(source, &format!("ERROR: {e}\n"), "error")
            }
        }
    });
    Ok(send(202, job))
}
fn run(ctx: &Studio, path: &str, args: &V, source: &str) -> R<V> {
    let mut input_args = args.clone();
    let native_terrain = |v: &V| matches!(v.as_str(), Some("17_22.unr" | "17_23.unr"));
    let terrain_ok = args["maps"].as_array().map_or_else(
        || native_terrain(&args["map"]),
        |maps| maps.iter().all(native_terrain),
    ) && !Path::new("tools/assets/Textures").exists()
        && !Path::new("tools/assets/SysTextures").exists();
    let mut command = if path == "/run"
        && args["modes"].as_array().is_some_and(|ms| {
            !ms.is_empty()
                && ms.iter().all(|m| {
                    matches!(
                        m.as_str(),
                        Some("raw" | "dependencies" | "actors" | "textures")
                    ) || terrain_ok && m == "terrain"
                })
        }) {
        input_args["files"] = json!(files::inventory(Path::new(
            args["client"].as_str().ok_or("missing client")?
        ))?);
        let mut c = Command::new(if cfg!(windows) {
            ".local/editor-tools/l2-diagnostics.exe"
        } else {
            ".local/editor-tools/l2-diagnostics"
        });
        c.arg("archive-job");
        c
    } else if path == "/run" {
        let mut c = Command::new("node");
        c.arg("tools/l2-world-extractor/worker.mjs").arg(path);
        c
    } else {
        if !cfg!(windows) {
            return Err("BSP diagnostics require Windows".into());
        }
        let mut c = Command::new(".local/editor-tools/l2-diagnostics.exe");
        c.arg(if path == "/bsp/install" {
            "bsp-install"
        } else {
            "bsp-run"
        });
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> R<V> {
        let mut input = child.stdin.take().unwrap();
        input.write_all(&serde_json::to_vec(&input_args)?)?;
        drop(input);
        let mut result = None;
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            let mut item: V = serde_json::from_str(&line?)?;
            if let Some(msg) = item["error"].as_str() {
                return Err(msg.to_owned().into());
            }
            if let Some(report) = item.get_mut("report") {
                result = Some(report.take());
                continue;
            }
            let phase = item["phase"].as_str().unwrap_or("job");
            let mut state = ctx.state.lock().unwrap();
            let message = item["chunk"]
                .as_str()
                .or_else(|| item["tail"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{phase}: {}/{}\n", item["completed"], item["total"]));
            state.logs.add(source, &message, phase);
            if let Some(o) = item.as_object_mut() {
                o.remove("chunk");
            }
            item["state"] = json!("running");
            if source == "BSP" {
                item["kind"] = json!("bsp")
            }
            state.job = item;
        }
        result.ok_or("missing job report".into())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let exit = child.wait()?;
    let report = result?;
    if !exit.success() {
        return Err(format!("job failed: {exit}").into());
    }
    Ok(report)
}
