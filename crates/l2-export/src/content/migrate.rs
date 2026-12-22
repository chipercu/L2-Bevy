//! Offline Content migrations. Keep the original files in an independent backup.
use super::*;
mod textures;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    io::Write,
    os::windows::fs::MetadataExt,
};
pub use textures::{activate, prepare};

fn ensure(ok: bool) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err("Content changed or invalid migration input".into())
    }
}
fn plain(path: &Path) -> R<()> {
    for p in path.ancestors() {
        match fs::symlink_metadata(p) {
            Ok(m) => ensure(m.file_attributes() & 0x400 == 0)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
fn folder(path: &Path) -> R<()> {
    plain(path)?;
    fs::create_dir_all(path)?;
    Ok(())
}
fn fresh(path: &Path, data: &[u8]) -> R<()> {
    folder(path.parent().ok_or("path")?)?;
    let mut file = fs::File::create_new(path)?;
    file.write_all(data)?;
    Ok(())
}
fn bytes(p: &Path) -> R<Vec<u8>> {
    plain(p)?;
    read(p, 512 << 20)
}
fn digest(p: &Path) -> R<String> {
    hash(&bytes(p)?)
}
fn doc(p: &Path) -> R<V> {
    Ok(serde_json::from_slice(&bytes(p)?)?)
}
fn token() -> R<String> {
    let h = hash(format!("{}:{:?}", std::process::id(), SystemTime::now()).as_bytes())?;
    Ok(format!(
        "{}-{}-4{}-8{}-{}",
        &h[..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    ))
}
fn backup(root: &Path, kind: &str) -> R<PathBuf> {
    let dir = root.join(".local/backups");
    folder(&dir)?;
    let path = dir.join(format!("{kind}-backup-{}", token()?));
    ensure(!path.try_exists()?)?;
    Ok(path)
}
type Inventory = BTreeMap<PathBuf, String>;
fn walk(base: &Path, dir: &Path, files: &mut Inventory) -> R<()> {
    plain(dir)?;
    for e in fs::read_dir(dir)? {
        let path = e?.path();
        let m = fs::symlink_metadata(&path)?;
        ensure(m.file_attributes() & 0x400 == 0)?;
        if m.is_dir() {
            walk(base, &path, files)?
        } else {
            ensure(m.is_file())?;
            files.insert(path.strip_prefix(base)?.to_owned(), digest(&path)?);
        }
    }
    Ok(())
}
fn inventory(base: &Path) -> R<Inventory> {
    let mut files = Inventory::new();
    walk(base, base, &mut files)?;
    Ok(files)
}
fn converted(src: &Path) -> PathBuf {
    for key in [
        "registry.json",
        "versions",
        "material-editor",
        "textures",
        "meshes",
    ] {
        if src.starts_with(key) {
            return Path::new(".registry").join(src);
        }
    }
    if let Ok(rest) = src.strip_prefix("world/regions/17_22/bsp") {
        return Path::new("Maps/17_22/BSP").join(rest);
    }
    src.to_owned()
}
fn swap(pairs: &[(PathBuf, PathBuf)], verify: impl FnOnce() -> R<String>) -> R<String> {
    let mut moved = vec![];
    let result = (|| {
        for (a, b) in pairs {
            plain(a)?;
            plain(b)?;
            ensure(!b.try_exists()?)?;
            fs::rename(a, b)?;
            moved.push((b, a));
        }
        verify()
    })();
    if result.is_err() {
        for (from, to) in moved.into_iter().rev() {
            fs::rename(from, to)?
        }
    }
    result
}
fn rows(doc: &V) -> R<&Vec<V>> {
    doc["rows"].as_array().ok_or("missing tree rows".into())
}

pub fn content(root: &Path, stage: &Path) -> R<String> {
    let content = root.join("content");
    plain(&content)?;
    if content.join(".registry").try_exists()? {
        return Ok(json!({"migrated":false}).to_string());
    }
    let before = inventory(&content)?;
    let old = backup(root, "content")?;
    let dest = stage.join("content");
    fs::create_dir(&dest)?;
    let mut expected = Inventory::new();
    for (path, h) in &before {
        let rel = converted(path);
        fresh(&dest.join(&rel), &bytes(&content.join(path))?)?;
        expected.insert(rel, h.clone());
    }
    ensure(inventory(&dest)? == expected)?;
    sync(
        stage,
        stage,
        br#"{"layoutRequest":true,"change":null,"initial":false}"#.as_slice(),
    )?;
    let tree: V = serde_json::from_slice(&tree(stage)?)?;
    ensure(inventory(&content)? == before)?;
    swap(
        &[(content.clone(), old.clone()), (dest, content.clone())],
        || {
            let after = inventory(&content)?;
            ensure(expected.iter().all(|(k, h)| after.get(k) == Some(h)))?;
            let catalog: V = serde_json::from_slice(&crate::catalog::editor_view(
                root,
                "editor-textures",
                "current",
            )?)?;
            let library: V = serde_json::from_slice(&crate::catalog::material_file(
                root,
                stage,
                &content.join(".registry"),
                "library",
                "-",
                &[],
            )?)?;
            let items = catalog["registry"]["assets"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);
            ensure(
                tree["current"] == catalog["current"]
                    && rows(&tree)?.len()
                        == items.len() + library["materials"].as_array().ok_or("materials")?.len(),
            )?;
            let mut size = 0;
            for row in rows(&tree)? {
                size += fs::metadata(location(root, row)?)?.len()
            }
            Ok(json!({
                "migrated":true,
                "backup": old,
                "current": catalog["current"],
                "assets": items.len(),
                "models": catalog["models"].as_array().map_or(0,Vec::len),
                "packages": items.iter().map(|a|a["file"].as_str()).collect::<HashSet<_>>().len(),
                "files": before.len(),
                "namedBytes": size
            })
            .to_string())
        },
    )
}
#[test]
fn preserve_unmanaged_files() {
    assert_eq!(
        converted(Path::new("world/regions/17_22/bsp/draft.json")),
        Path::new("Maps/17_22/BSP/draft.json")
    );
    assert_eq!(
        converted(Path::new("textures-old/custom")),
        Path::new("textures-old/custom")
    );
}

#[test]
fn failed_switch_restores_both_trees() -> R<()> {
    let root = std::env::temp_dir().join(token()?);
    fs::create_dir(&root)?;
    let live = root.join("current");
    let next = root.join("next");
    let backup = root.join("backup");
    fresh(&live, b"original")?;
    fresh(&next, b"staged")?;
    let pairs = [(live.clone(), backup.clone()), (next.clone(), live.clone())];
    assert!(swap(&pairs, || Err("verification failed".into())).is_err());
    assert_eq!(bytes(&live)?, b"original");
    assert_eq!(bytes(&next)?, b"staged");
    assert!(!backup.exists());
    fs::remove_file(live)?;
    fs::remove_file(next)?;
    fs::remove_dir(root)?;
    Ok(())
}
