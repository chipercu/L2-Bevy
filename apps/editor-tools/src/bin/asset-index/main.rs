//! Local editor sources. Only the settings commands return OS paths.
use l2_ue2 as asset_package;
use std::{env, fs, io, path::Path};
mod bake_lamps;
#[cfg(windows)]
mod bsp;
#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod inventory;
mod material_map;
#[cfg(windows)]
mod materials;
#[cfg(windows)]
mod release;
#[cfg(windows)]
mod terrain;
#[cfg(windows)]
mod textures;
#[cfg(windows)]
mod trial;
use l2_export::scene_lights;
use l2_world::placements as mesh_placements;

fn classify(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "u" => Some("script"),
        "ugx" => Some("ugx"),
        "uix" => Some("uix"),
        "bmp" => Some("bitmap"),
        "unr" => Some("map"),
        "usx" => Some("mesh"),
        "utx" => Some("texture"),
        "ukx" | "psa" => Some("animation"),
        "uax" | "wav" | "ogg" | "mp3" => Some("sound"),
        _ => None,
    }
}

fn regular_folder(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(meta.is_dir() && !linked(&meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
fn linked(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Junctions are reparse points too.
    meta.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn linked(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

fn scan(path: &Path, allowed: &[&str], prefix: &str, output: &mut Vec<String>) -> io::Result<()> {
    if !regular_folder(path)? {
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if !meta.is_file() || linked(&meta) {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') || name.chars().any(char::is_control) || name.contains('\\') {
            continue;
        }
        let Some((_, ext)) = name.rsplit_once('.') else {
            continue;
        };
        if let Some(kind) = classify(ext).filter(|kind| allowed.contains(kind)) {
            output.push(format!("{kind}\t{}\t{prefix}{name}", meta.len()));
        }
    }
    Ok(())
}

fn client_sources(root: &Path) -> io::Result<Vec<String>> {
    if !root.is_absolute() {
        return Err(io::Error::other("Invalid original client directory"));
    }
    for dir in root.ancestors() {
        if !regular_folder(dir)? {
            return Err(io::Error::other("Missing or linked directory"));
        }
    }
    let mut rows = vec![];
    for (folder, kinds) in [
        ("Maps", &["map"][..]),
        ("StaticMeshes", &["mesh"]),
        ("Textures", &["texture"]),
        ("SysTextures", &["texture", "ugx", "bitmap"]),
        ("Animations", &["animation", "uix"]),
        ("Sounds", &["sound"]),
        ("Voice", &["sound"]),
        ("Music", &["sound"]),
        ("System-eu", &["script"]),
        ("System-ru", &["script"]),
    ] {
        scan(&root.join(folder), kinds, &format!("{folder}/"), &mut rows)?;
    }
    if rows.is_empty() {
        return Err(io::Error::other("No client packages in selected directory"));
    }
    Ok(rows)
}

fn local_path(value: &str) -> io::Result<&Path> {
    let path = Path::new(value);
    if !path.is_absolute()
        || path.parent().is_none()
        || value.chars().any(char::is_control)
        || value.len() > 4096
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(io::Error::other("Expected an absolute local directory"));
    }
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        || value[2..].contains(':')
    {
        return Err(io::Error::other("Expected a local drive"));
    }
    Ok(path)
}

// Keep other editor settings intact when changing the source list.
fn settings(config: &Path) -> io::Result<(Vec<String>, String)> {
    let content = match fs::read_to_string(config) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(e),
    };
    let mut roots = vec![];
    let mut other = String::new();
    let mut sources = false;
    for line in content.trim_start_matches('\u{feff}').lines() {
        let entry = line.trim();
        if entry.starts_with('[') && entry.ends_with(']') {
            sources = entry == "[sources]";
            if sources {
                continue;
            }
        }
        if !sources {
            other.push_str(line);
            other.push('\n');
        } else if !entry.is_empty() && !entry.starts_with(['#', ';']) {
            let value = entry
                .strip_prefix("root=")
                .ok_or_else(|| io::Error::other("Invalid source entry"))?;
            local_path(value)?;
            roots.push(value.to_owned());
        }
    }
    Ok((roots, other))
}

fn saved_roots(config: &Path) -> io::Result<Vec<String>> {
    Ok(settings(config)?.0)
}

fn update_sources(config: &Path, value: &str, remove: bool) -> io::Result<Vec<String>> {
    use std::io::Write;
    let root = local_path(value)?;
    if !remove {
        client_sources(root)?;
    }
    let (mut roots, other) = settings(config)?;
    roots.retain(|p| {
        if cfg!(windows) {
            !p.replace('/', "\\")
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(value.replace('/', "\\").trim_end_matches('\\'))
        } else {
            Path::new(p) != root
        }
    });
    if !remove {
        roots.insert(0, value.to_owned());
    }
    let tmp = config.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp)?;
    let result = (|| {
        writeln!(out, "{other}[sources]")?;
        for root in &roots {
            writeln!(out, "root={root}")?;
        }
        out.sync_all()?;
        drop(out);
        fs::rename(&tmp, config)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    Ok(roots)
}

#[cfg(windows)]
fn registry_command(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use l2_assets as assets;
    use std::io::Read;
    let root = env::current_dir()?;
    if let [cmd, mode, revision] = args
        && cmd == "--read-assets"
    {
        use std::io::Write;
        let bytes = if matches!(
            mode.as_str(),
            "editor-textures" | "editor-models" | "mesh-inputs"
        ) {
            l2_export::catalog::editor_view(&root, mode, revision)?
        } else if mode == "carry" {
            l2_export::catalog::carry(&root, revision, io::stdin().lock())?
        } else if mode == "batch" {
            l2_export::catalog::batch(&root, revision)?
        } else {
            assets::read_catalog(&root, mode, revision)?
        };
        io::stdout().lock().write_all(&bytes)?;
        return Ok(());
    }
    if args == ["--asset-history"] {
        let index = assets::history(assets::pointer(&root)?.as_deref())?;
        println!("{index}");
        return Ok(());
    }
    let bsp = env::var_os("L2_BSP_PROJECT_DIR")
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from);
    // Atomic publication requires the staging directory to share the destination volume.
    let temp = if args.first().is_some_and(|s| s == "--material-file")
        && !matches!(
            args.get(1).map(String::as_str),
            Some("editor-catalog" | "editor-placements" | "editor-decorate")
        ) {
        bsp.clone().unwrap_or_else(|| root.join("temp"))
    } else {
        root.join("temp")
    };
    let stage = temp.join(format!(
        "registry-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    assets::safe(&stage)?;
    fs::create_dir_all(stage.parent().unwrap())?;
    fs::create_dir(&stage)?;
    if let [cmd, op, id] = args
        && cmd == "--material-file"
    {
        use std::io::Write;
        let folder = bsp.unwrap_or_else(|| root.join("content/.registry"));
        let mut input = vec![];
        io::stdin().take((160 << 20) + 1).read_to_end(&mut input)?;
        let result = if input.len() > 160 << 20 {
            Err("material packet too large".into())
        } else {
            if let Some(action) = op.strip_prefix("editor-") {
                editor::run(&root, &stage, &folder, action, id, &input)
            } else {
                l2_export::catalog::material_file(&root, &stage, &folder, op, id, &input)
            }
        };
        let _ = fs::remove_file(stage.join("write.tmp"));
        let _ = fs::remove_dir(stage);
        io::stdout().lock().write_all(&result?)?;
        return Ok(());
    }
    let result = (|| -> Result<String, Box<dyn std::error::Error>> {
        let input = io::stdin().lock();
        match args {
            [cmd, tail @ ..]
                if matches!(
                    cmd.as_str(),
                    "--placements" | "--check-placements" | "--map-inventory" | "--scan-map"
                ) =>
            {
                use l2_export::catalog::maps;
                let config = Path::new(".local/editor-settings.ini");
                let roots = saved_roots(config)?;
                let current = roots
                    .first()
                    .ok_or("Выберите клиент в настройках редактора")?;
                let source = local_path(current)?;
                let active = || saved_roots(config).is_ok_and(|v| v.first() == Some(current));
                match (cmd.as_str(), tail) {
                    ("--scan-map", [file]) => Ok(maps::diagnostic(source, file)?.to_string()),
                    ("--map-inventory", []) => {
                        let data = maps::inventory(source, maps::View::Inspector)?;
                        if !active() {
                            return Err("Источник изменился".into());
                        }
                        Ok(data.to_string())
                    }
                    ("--placements" | "--check-placements", [rev]) => {
                        if env::var("L2_EDITOR_IMPORT_ROOT").as_ref() != Ok(current) {
                            return Err("Источник изменился".into());
                        }
                        maps::placements(
                            &root,
                            source,
                            rev,
                            (cmd == "--placements").then_some(stage.as_path()),
                            active,
                        )
                    }
                    _ => Err("Неверная команда карт".into()),
                }
            }
            [cmd] if cmd == "--sync-content" => l2_export::content::sync(&root, &stage, input),
            [cmd, args @ ..] if cmd == "--build-terrain" && args.len() <= 2 => {
                terrain::build(&root, &stage, args)
            }
            [cmd, args @ ..] if cmd == "--prepare-textures" && args.len() <= 1 => {
                l2_export::content::migrate::prepare(
                    &root,
                    args.first().map(|s| s.parse()).transpose()?.unwrap_or(6),
                )
            }
            [cmd, name] if cmd == "--activate-textures" => {
                l2_export::content::migrate::activate(&root, name)
            }
            [cmd] if cmd == "--release-static" => {
                editor::release_static(&root, &stage)?;
                Ok(String::new())
            }
            [cmd] if cmd == "--migrate-content" => {
                l2_export::content::migrate::content(&root, &stage)
            }
            [cmd] if cmd == "--migrate-meshes" => {
                l2_export::catalog::legacy_meshes(&root, &stage, None)
            }
            [cmd] if cmd == "--publish-meshes" => {
                let mut data = vec![];
                input.take((512 << 20) + 1).read_to_end(&mut data)?;
                if data.len() > 512 << 20 {
                    return Err("catalog size".into());
                }
                l2_export::catalog::legacy_meshes(&root, &stage, Some(&data))
            }
            [cmd] if cmd == "--restore-library" || cmd == "--build-library" => {
                let (build, request) = l2_export::catalog::restore_library(&root, &stage)?;
                if cmd == "--build-library" {
                    mesh_placements::report::snapshot(&request)?;
                }
                Ok(build)
            }
            [cmd] if cmd == "--rebuild-assets" => {
                l2_export::catalog::rebuild_assets(&root, &stage, input)
            }
            [cmd] if cmd == "--publish-collection" => {
                assets::publish_collection(&root, &stage, input)
            }
            [cmd] if cmd == "--publish-assets" => assets::publish_editor(&root, &stage, input),
            [cmd, id] if cmd == "--restore-asset-manifest" => {
                assets::restore_manifest(&root, &stage, id, input)
            }
            [cmd, id] if cmd == "--rollback-assets" => {
                let mut data = vec![];
                input.take(16 * 1024 * 1024).read_to_end(&mut data)?;
                assets::rollback(&root, &stage, id, &data)?;
                Ok("ok".to_owned())
            }
            _ => Err("invalid registry command".into()),
        }
    })();
    let _ = fs::remove_file(stage.join("write.tmp"));
    let _ = fs::remove_dir(stage);
    let status = result?;
    if !status.is_empty() {
        println!("{status}");
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let config = Path::new(".local/editor-settings.ini");
    let args: Vec<_> = env::args().skip(1).collect();
    #[cfg(windows)]
    if let [cmd] = args.as_slice()
        && (cmd == "--ktx-version" || cmd.starts_with("--gpu-"))
    {
        return release::serve(cmd).map_err(|e| io::Error::other(e.to_string()));
    }
    #[cfg(windows)]
    if args.len() == 1
        && matches!(
            args[0].as_str(),
            "--editor-operations" | "--bsp-command" | "--build-scene"
        )
    {
        return bsp::serve(&args[0]).map_err(|e| io::Error::other(e.to_string()));
    }
    #[cfg(windows)]
    if args.first().is_some_and(|a| a == "--map-diagnostics") {
        return inventory::diagnostics(config, &args[1..])
            .map_err(|e| io::Error::other(e.to_string()));
    }
    #[cfg(windows)]
    if let [cmd, revision] = args.as_slice()
        && cmd == "--scan-animations"
    {
        return l2_export::catalog::scan_animations(
            &env::current_dir()?,
            revision,
            io::stdin().lock(),
            io::stdout().lock(),
        )
        .map_err(|e| io::Error::other(e.to_string()));
    }
    if args == ["--import-plan"] {
        return l2_export::import_plan::run(io::stdin().lock(), io::stdout().lock());
    }
    #[cfg(windows)]
    if let [mode] = args.as_slice()
        && matches!(
            mode.as_str(),
            "--bsp-prepare"
                | "--bsp-source"
                | "--bsp-legacy"
                | "--bsp-runtime"
                | "--bsp-state"
                | "--bsp-recover"
                | "--bsp-commit"
                | "--bsp-compile"
                | "--bsp-images"
                | "--bsp-pack"
        )
    {
        return bsp::run(mode);
    }
    #[cfg(windows)]
    if let [cmd] = args.as_slice()
        && let Some(mode) = l2_export::world::Mode::parse(cmd)
    {
        let result = l2_export::world::run(&env::current_dir()?, mode, || {
            let roots = saved_roots(config)?;
            let value = roots.first().ok_or_else(|| {
                io::Error::other("Выберите оригинальный клиент в настройках редактора")
            })?;
            Ok(local_path(value)?.to_owned())
        })
        .map_err(|e| io::Error::other(e.to_string()))?;
        println!("{result}");
        return Ok(());
    }
    #[cfg(windows)]
    if (args.len() == 2 && args[0] == "--placements")
        || matches!(
            args.first().map(String::as_str),
            Some(
                "--asset-history"
                    | "--map-inventory"
                    | "--check-placements"
                    | "--scan-map"
                    | "--sync-content"
                    | "--build-terrain"
                    | "--migrate-meshes"
                    | "--publish-meshes"
                    | "--release-static"
                    | "--migrate-content"
                    | "--prepare-textures"
                    | "--activate-textures"
                    | "--restore-library"
                    | "--build-library"
                    | "--rebuild-assets"
                    | "--publish-collection"
                    | "--read-assets"
                    | "--material-file"
                    | "--publish-assets"
                    | "--restore-asset-manifest"
                    | "--rollback-assets"
            )
        )
    {
        return registry_command(&args).map_err(|e| io::Error::other(e.to_string()));
    }
    if args == ["--texture-stream"] {
        return l2_textures::stream::serve_with(io::stdin().lock(), io::stdout().lock(), |data| {
            if let Some(packet) = data.strip_prefix(&10u32.to_le_bytes()) {
                l2_materials::editor::process(packet)
            } else {
                l2_textures::stream::process(data)
            }
        });
    }
    if args == ["--asset-manifest"] {
        use std::io::Write;
        let bytes = l2_assets::read_manifest(io::stdin().lock())
            .map_err(|e| io::Error::other(e.to_string()))?;
        return io::stdout().lock().write_all(&bytes);
    }
    #[cfg(windows)]
    if args == ["--import-usx"]
        || args == ["--trial-usx"]
        || args.first().is_some_and(|v| v == "--trial")
        || args == ["--plan-source"]
        || matches!(
            args.first().map(String::as_str),
            Some("--batch" | "--model-materials" | "--textures" | "--animations" | "--attributes")
        )
    {
        let requested = env::var("L2_EDITOR_IMPORT_ROOT").map_err(io::Error::other)?;
        let source = local_path(&requested)?;
        if saved_roots(config)?.first() != Some(&requested) {
            return Err(io::Error::other("Источник изменился"));
        }
        if args[0] == "--trial" {
            return trial::run(source, &args[1..], || {
                saved_roots(config).is_ok_and(|v| v.first() == Some(&requested))
            })
            .map_err(|e| io::Error::other(e.to_string()));
        }
        if args == ["--plan-source"] {
            return inventory::plan(source).map_err(|e| io::Error::other(e.to_string()));
        }
        if matches!(
            args[0].as_str(),
            "--batch" | "--model-materials" | "--textures" | "--animations" | "--attributes"
        ) {
            return materials::run(source, &args, || {
                saved_roots(config).is_ok_and(|v| v.first() == Some(&requested))
            })
            .map_err(|e| io::Error::other(e.to_string()));
        }
        let trial = args == ["--trial-usx"];
        let mut plan = Vec::new();
        if trial {
            use std::io::Read;
            io::stdin().take(1024 * 1024 + 1).read_to_end(&mut plan)?;
            if plan.len() > 1024 * 1024 {
                return Err(io::Error::other("Trial plan limit"));
            }
        }
        let report =
            l2_export::catalog::import(Path::new("."), source, trial.then_some(plan.as_slice()))
                .map_err(|e| io::Error::other(e.to_string()))?;
        if trial {
            println!("{report}");
            return Ok(());
        }
        println!(
            "GLB · {}   Без привязки · {}   Ошибок · {}",
            report["models"],
            report["unlinked"],
            report["errors"].as_array().unwrap().len()
        );
        for warning in report["warnings"].as_array().unwrap() {
            eprintln!("{}", warning.as_str().unwrap());
        }
        for row in report["errors"].as_array().unwrap() {
            eprintln!("{} · {}", row["path"], row["error"]);
        }
        if report["errors"].as_array().is_some_and(|v| !v.is_empty()) {
            std::process::exit(2)
        }
        return Ok(());
    }

    if let [flag, file, hash] = args.as_slice()
        && flag == "--export-usx-report"
    {
        return l2_export::usx::export(file, hash, io::stdin().lock(), io::stdout().lock());
    }
    if let [flag, file, hash] = args.as_slice()
        && flag == "--export-usx"
    {
        return l2_mesh::export(file, hash, io::stdin().lock(), io::stdout().lock());
    }
    if args == ["--plan-usx-batches"] {
        return l2_export::mesh_plan::batches(io::stdin().lock(), io::stdout().lock());
    }
    if args == ["--plan-usx"] {
        return l2_export::mesh_plan::export(io::stdin().lock(), io::stdout().lock());
    }
    if args == ["--export-environment"] {
        return l2_export::environment::export(io::stdin().lock(), io::stdout().lock());
    }
    if args == ["--level-lamps"] {
        return l2_export::environment::lamps(io::stdin().lock(), io::stdout().lock());
    }
    if let [flag, region] = args.as_slice()
        && flag == "--export-height"
    {
        return l2_export::export_height(region, io::stdin().lock(), io::stdout().lock());
    }
    if !args.is_empty() {
        if let [flag, stem, ids @ ..] = args.as_slice()
            && flag == "--surfaces"
        {
            return asset_package::texture::export_surfaces(stem, ids);
        }
        if let [flag, stem, size, selection] = args.as_slice()
            && flag == "--attribute-stream"
        {
            return asset_package::texture::attributes::inspect(stem, size, selection);
        }
        if args == ["--material-stream"] {
            return material_map::stream();
        }
        if args == ["--material-map"] {
            return material_map::export();
        }
        if let [flag, stem] = args.as_slice()
            && flag == "--plan-package"
        {
            return asset_package::texture::plan::inspect(stem);
        }
        if let [flag, stem, sha] = args.as_slice()
            && flag == "--plan-package"
        {
            return asset_package::texture::plan::inspect_hashed(stem, sha);
        }
        if let [flag, stem, size, sha] = args.as_slice()
            && flag == "--plan-stream"
        {
            return asset_package::texture::plan::inspect_stream(stem, size, sha);
        }
        if args == ["--batch-materials"] {
            return asset_package::texture::batch::export();
        }
        if let [flag, region] = args.as_slice()
            && flag == "--bsp-lightmaps"
        {
            return asset_package::lightmaps::inspect(region);
        }
        if args == ["--bake-lamps"] {
            return bake_lamps::export();
        }
        if args == ["--environment"] {
            return scene_lights::export();
        }
        #[cfg(windows)]
        if args == ["--world-report"] || args == ["--world-snapshot"] {
            return mesh_placements::report::run(args == ["--world-snapshot"])
                .map_err(|e| io::Error::other(format!("Ошибка расчёта размещений · {e}")));
        }
        if args == ["--placements"] {
            return mesh_placements::export();
        }
        if args == ["--compile-meshes"] {
            return l2_mesh::runtime::export();
        }
        if args == ["--stream-graph"] {
            return asset_package::registry::export_stream();
        }
        if args == ["--asset-graph"] {
            return asset_package::registry::export();
        }
        if let [flag, stem, id, level] = args.as_slice()
            && flag == "--graph-preview"
        {
            return asset_package::texture::swatch::export(stem, id, level);
        }
        if let [flag, stem, id, level] = args.as_slice()
            && flag == "--preview"
        {
            return asset_package::texture::inspect(stem, id, level);
        }
        if let [flag, stem, lookup @ ..] = args.as_slice()
            && flag == "--tables"
        {
            return asset_package::inspect(stem, lookup);
        }
        let roots = match args.as_slice() {
            [flag] if flag == "--roots" => saved_roots(config)?,
            [flag, value] if flag == "--set-root" => update_sources(config, value, false)?,
            [flag, value] if flag == "--remove-root" => update_sources(config, value, true)?,
            _ => return Err(io::Error::other("Unexpected asset index command")),
        };
        for root in roots {
            println!("{root}");
        }
        return Ok(());
    }
    let mut rows = match saved_roots(config)?.first() {
        Some(root) => client_sources(Path::new(root))?,
        None => vec![],
    };
    rows.sort();
    // Labels only. Source identity is resolved separately by the importer.
    for line in rows {
        println!("{line}")
    }
    Ok(())
}

#[test]
fn lists_only_expected_regular_files() {
    let dir = env::temp_dir().join(format!("l2-index-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for name in ["Дуб.USX", "sound.ogg", "hidden.usx.key", ".private.usx"] {
        fs::write(dir.join(name), b"123").unwrap();
    }
    fs::create_dir(dir.join("folder.usx")).unwrap();
    let mut rows = vec![];
    scan(&dir, &["mesh"], "", &mut rows).unwrap();
    assert_eq!(rows, ["mesh\t3\tДуб.USX"]);
    assert_eq!(classify("UKX"), Some("animation"));
    assert_eq!(classify("UIX"), Some("uix"));
    assert_eq!(classify("UAX"), Some("sound"));
    assert_eq!(classify("py"), None);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn original_client_has_scoped_names_and_excludes_unrelated_files() {
    let dir = env::temp_dir().join(format!("l2-client-index-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let config = dir.join("editor-settings.ini");
    assert!(saved_roots(&config).unwrap().is_empty());
    fs::write(
        &config,
        format!(
            "\u{feff}[layout]\r\ntheme=dark\r\n[sources]\r\nroot={}\r\n",
            dir.display()
        ),
    )
    .unwrap();
    assert_eq!(Path::new(&saved_roots(&config).unwrap()[0]), dir);
    assert!(client_sources(&dir).is_err());
    assert!(client_sources(Path::new(".")).is_err());
    for folder in [
        "Textures",
        "SysTextures",
        "System-ru",
        "Voice",
        "Music",
        "StaticMeshes",
        "Other",
    ] {
        fs::create_dir(dir.join(folder)).unwrap();
    }
    for name in [
        "Textures/A.utx",
        "SysTextures/A.utx",
        "SysTextures/Ui.ugx",
        "SysTextures/Logo.bmp",
        "System-ru/Core.u",
        "System-ru/private.dat",
        "System-ru/file.dll",
        "Voice/a.uax",
        "Music/a.ogg",
        "StaticMeshes/t.USX",
        "StaticMeshes/other.utx",
        "Other/t.usx",
        "root.usx",
    ] {
        fs::write(dir.join(name), b"x").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("Other"), dir.join("Maps")).unwrap();
    let mut rows = client_sources(&dir).unwrap();
    rows.sort();
    assert_eq!(
        rows,
        [
            "bitmap\t1\tSysTextures/Logo.bmp",
            "mesh\t1\tStaticMeshes/t.USX",
            "script\t1\tSystem-ru/Core.u",
            "sound\t1\tMusic/a.ogg",
            "sound\t1\tVoice/a.uax",
            "texture\t1\tSysTextures/A.utx",
            "texture\t1\tTextures/A.utx",
            "ugx\t1\tSysTextures/Ui.ugx"
        ]
    );
    let second = dir.join("Второй клиент");
    fs::create_dir_all(second.join("Maps")).unwrap();
    let before = fs::read(&config).unwrap();
    for bad in [
        "relative",
        "C:relative",
        "\\\\server\\share",
        "a\nb",
        second.to_str().unwrap(),
    ] {
        assert!(update_sources(&config, bad, false).is_err());
    }
    assert_eq!(before, fs::read(&config).unwrap());
    fs::write(second.join("Maps/17_23.unr"), b"x").unwrap();
    let path = second.to_str().unwrap();
    let first = dir.to_str().unwrap();
    assert_eq!(update_sources(&config, path, false).unwrap(), [path, first]);
    assert_eq!(
        update_sources(&config, first, false).unwrap(),
        [first, path]
    );
    assert_eq!(
        update_sources(&config, first, false).unwrap(),
        saved_roots(&config).unwrap()
    );
    assert_eq!(saved_roots(&config).unwrap(), [first, path]);
    assert_eq!(update_sources(&config, first, true).unwrap(), [path]);
    assert!(update_sources(&config, path, true).unwrap().is_empty());
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("[layout]\ntheme=dark")
    );
    assert!(second.join("Maps/17_23.unr").exists());
    fs::write(&config, "[sources]\nroot=relative").unwrap();
    assert!(saved_roots(&config).is_err());
    fs::remove_dir_all(dir).unwrap();
}
