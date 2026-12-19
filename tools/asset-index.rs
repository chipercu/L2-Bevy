//! Local editor sources. Never enumerate the project root, follow links, or send OS paths.
use std::{env, fs, io, path::Path};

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
    if !root.is_absolute() || !regular_folder(root)? {
        return Err(io::Error::other("Invalid original client directory"));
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

fn configured_root(config: &Path) -> io::Result<Option<std::path::PathBuf>> {
    let content = match fs::read_to_string(config) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let value = content.trim_start_matches('\u{feff}').trim();
    if value.is_empty() || value.contains(['\n', '\r']) {
        return Err(io::Error::other("Expected one original client path"));
    }
    Ok(Some(value.into()))
}

fn sample_sources() -> io::Result<Vec<String>> {
    let mut rows = Vec::new();
    for (folder, kind) in [
        ("original_unr", "map"),
        ("original_usx", "mesh"),
        ("original_utx", "texture"),
        ("original_ukx", "animation"),
        ("original_uax", "sound"),
        ("original_music", "sound"),
    ] {
        scan(Path::new(folder), &[kind], "", &mut rows)?;
    }
    for (key, kind) in [
        ("L2_STATIC_MESH_DIR", "mesh"),
        ("L2_BSP_TEXTURE_DIR", "texture"),
    ] {
        if let Some(value) = env::var_os(key).filter(|s| !s.is_empty()) {
            scan(Path::new(&value), &[kind], "", &mut rows)?;
        }
    }
    Ok(rows)
}

fn main() -> io::Result<()> {
    let mut rows = match configured_root(Path::new("data/original-client.txt"))? {
        Some(root) => client_sources(&root)?,
        None => sample_sources()?,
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
    let config = dir.join("original-client.txt");
    assert!(configured_root(&config).unwrap().is_none());
    fs::write(&config, format!("\u{feff}{}\r\n", dir.display())).unwrap();
    assert_eq!(configured_root(&config).unwrap().unwrap(), dir);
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
    fs::write(&config, "a\nb").unwrap();
    assert!(configured_root(&config).is_err());
    fs::remove_dir_all(dir).unwrap();
}
