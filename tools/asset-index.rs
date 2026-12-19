//! Local editor sources. Never enumerate the project root, follow links, or send OS paths.
use std::{env, fs, io, path::Path};

fn classify(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "unr" => Some("map"),
        "usx" => Some("mesh"),
        "utx" => Some("texture"),
        "ukx" | "psa" => Some("animation"),
        "uax" | "wav" | "ogg" | "mp3" => Some("sound"),
        _ => None,
    }
}

fn scan(path: &Path, allowed: &str, output: &mut Vec<String>) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_dir() || meta.is_symlink() => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        _ => {}
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') || name.chars().any(char::is_control) {
            continue;
        }
        let Some((_, ext)) = name.rsplit_once('.') else {
            continue;
        };
        if classify(ext) == Some(allowed) {
            output.push(format!(
                "{}\t{}\t{}",
                allowed,
                entry.metadata()?.len(),
                name
            ));
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut rows = Vec::new();
    for (folder, kind) in [
        ("original_unr", "map"),
        ("original_usx", "mesh"),
        ("original_utx", "texture"),
        ("original_ukx", "animation"),
        ("original_uax", "sound"),
        ("original_music", "sound"),
    ] {
        scan(Path::new(folder), kind, &mut rows)?;
    }
    for (key, kind) in [
        ("L2_STATIC_MESH_DIR", "mesh"),
        ("L2_BSP_TEXTURE_DIR", "texture"),
    ] {
        if let Some(value) = env::var_os(key).filter(|s| !s.is_empty()) {
            scan(Path::new(&value), kind, &mut rows)?;
        }
    }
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
    scan(&dir, "mesh", &mut rows).unwrap();
    assert_eq!(rows, ["mesh\t3\tДуб.USX"]);
    assert_eq!(classify("UKX"), Some("animation"));
    assert_eq!(classify("UAX"), Some("sound"));
    assert_eq!(classify("py"), None);
    fs::remove_dir_all(dir).unwrap();
}
