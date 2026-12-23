use super::*;

pub(super) fn fixture(id: &str) -> R<(Bytes, usize)> {
    if env::var_os("L2_TEST_MAPS").is_none() {
        return Ok((Bytes::from_static(b"{}"), 0));
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let exe = root.join(".local/editor-tools/asset-index.exe");
    let run = |args: &[&str], valid: bool| -> R<Vec<u8>> {
        let out = Command::new(&exe).args(args).current_dir(&root).output()?;
        if out.status.success() != valid {
            return Err(format!(
                "Unexpected result for {}: {}",
                args[0],
                String::from_utf8_lossy(&out.stderr)
            )
            .into());
        }
        Ok(out.stdout)
    };
    let roots = String::from_utf8(run(&["--roots"], true)?)?;
    let Some(client) = roots.lines().next().map(Path::new) else {
        return Ok((Bytes::from_static(b"{}"), 0));
    };
    for name in [
        "Maps/17_22.unr",
        "Maps/17_23.unr",
        "StaticMeshes/GL_V_S.usx",
        "StaticMeshes/FX_E_S.usx",
        "StaticMeshes/gludio_tree_S.usx",
    ] {
        if !client.join(name).try_exists()? {
            eprintln!("Skipping map tests: missing {name}");
            return Ok((Bytes::from_static(b"{}"), 0));
        }
    }
    let file = env::temp_dir().join(format!("l2-map-{id}.json"));
    let args = [
        "--map-diagnostics",
        file.to_str().ok_or("invalid temporary path")?,
    ];
    run(&args, true)?;
    let data = fs::read(&file);
    let repeated = run(&args, false);
    fs::remove_file(file)?;
    repeated?;
    let inventory = run(&["--map-inventory"], true)?;
    assert!(inventory == run(&["--map-inventory"], true)?);
    run(&["--scan-map", "../17_22.unr"], false)?;
    let mut out = b"{\"report\":".to_vec();
    out.extend(data?);
    out.extend(b",\"inspected\":");
    out.extend(inventory);
    let pivots = client.join("Maps/18_16.unr").try_exists()?;
    if pivots {
        out.extend(b",\"pivot\":");
        out.extend(run(&["--scan-map", "18_16.unr"], true)?);
    }
    out.push(b'}');
    Ok((out.into(), 1 + usize::from(pivots)))
}
