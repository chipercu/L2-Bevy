//! Publish a planned tree, keeping the previous files until the pointer switches.
mod layout;
pub use layout::compact_json;
pub(crate) use layout::logical;
mod plan;
use super::*;
use std::{collections::HashSet, io::Write};
fn rows(doc: &V) -> R<HashMap<&str, &V>> {
    let mut result = HashMap::new();
    for row in doc["rows"].as_array().ok_or("missing rows")? {
        if result.insert(text(&row["id"])?, row).is_some() {
            return Err("duplicate AssetId".into());
        }
    }
    Ok(result)
}
fn fresh(path: &Path, data: &[u8]) -> R<()> {
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    out.write_all(data)?;
    Ok(())
}
fn publish(
    root: &Path,
    stage: &Path,
    q: &mut V,
    keep: &mut bool,
    after_install: impl FnOnce() -> R<()>,
) -> R<()> {
    let db = root.join("content/.registry");
    let file = db.join("tree.json");
    let lock = db.join(".tree.lock");
    safe(&lock)?;
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)?;
    guard
        .try_lock()
        .map_err(|_| "Каталог занят. Обновите список.")?;
    let old: V = serde_json::from_slice(&tree(root)?)?;
    let previous = rows(&old)?;
    if q["layoutRequest"] == true && !layout::prepare(root, q, &old, &previous)? {
        return Ok(());
    }
    let doc = &q["tree"];

    if doc["schema"] != 1 || !doc["generation"].is_string() || old["generation"] != q["previous"] {
        return Err("Каталог изменился. Обновите список.".into());
    }
    let pointer = l2_assets::history(l2_assets::pointer(root)?.as_deref())?;
    if doc["current"] != pointer["current"] {
        return Err("Версия изменилась. Обновите список.".into());
    }
    if !plan::prepare(root, q, &old, &previous)? {
        return Ok(());
    }
    let doc = &q["tree"];
    let next = rows(doc)?;
    let mut backups = vec![];
    let mut removals = vec![];
    let mut ids = HashSet::new();
    for id in q["remove"].as_array().ok_or("missing removals")? {
        let id = text(id)?;
        if !ids.insert(id) {
            return Err("duplicate removal".into());
        }
        let before = previous.get(id).ok_or("unowned Content file")?;
        removals.push(target(root, before)?);
    }
    let mut writes = vec![];
    let mut unique = HashSet::new();
    for (i, c) in q["changes"]
        .as_array()
        .ok_or("missing changes")?
        .iter()
        .enumerate()
    {
        let id = text(&c["id"])?;
        if !unique.insert(id) {
            return Err("duplicate destination".into());
        }
        let row = next.get(id).ok_or("missing entry")?;
        let dest = location(root, row)?;
        fs::create_dir_all(dest.parent().ok_or("missing folder")?)?;
        let temp = stage.join(format!("new{i}"));
        if let Some(m) = c["move"].as_u64() {
            if q["remove"].get(m as usize) != Some(&c["id"]) || previous[id]["sha"] != row["sha"] {
                return Err("invalid move".into());
            }
            writes.push((stage.join(format!("old{m}")), dest));
            continue;
        }
        let bytes = if let Some(data) = c["data"].as_str() {
            data.as_bytes().to_vec()
        } else {
            let name = text(&c["source"])?;
            let digest = text(&row["digest"])?;
            if digest.len() != 64
                || !digest.bytes().all(|b| b.is_ascii_hexdigit())
                || !name.starts_with(digest)
                || !component(name)
            {
                return Err("invalid source".into());
            }
            let folder = if row["ext"] == ".glb" {
                "meshes"
            } else {
                "textures"
            };
            let src = db.join(folder).join(name);
            let bytes = read(&src, 256 << 20)?;
            if folder == "meshes" && hash(&bytes)? != digest {
                return Err("GLB digest mismatch".into());
            }
            bytes
        };
        fresh(&temp, &bytes)?;
        if row["sha"] != hash(&read(&temp, 256 << 20)?)? {
            return Err("Файл изменён при подготовке Content".into());
        }
        writes.push((temp, dest));
    }
    let manifest = stage.join("next.json");
    fresh(&manifest, &serde_json::to_vec(doc)?)?;
    let library = db.join("material-editor/library.json");
    let pending = q["pending"].as_str();
    if let Some(data) = pending {
        safe(&library)?;
        fs::create_dir_all(library.parent().unwrap())?;
        fresh(&stage.join("materials.json"), data.as_bytes())?;
    }
    if l2_assets::history(l2_assets::pointer(root)?.as_deref())?["current"] != doc["current"]
        || serde_json::from_slice::<V>(&tree(root)?)?["generation"] != q["previous"]
    {
        return Err("Каталог изменился. Обновите список.".into());
    }
    let mut added = vec![];
    let result = (|| -> R<()> {
        for (i, path) in removals.iter().enumerate() {
            let backup = stage.join(format!("old{i}"));
            fs::rename(path, &backup)?;
            backups.push((backup.clone(), path.clone()));
            let row = previous[text(&q["remove"][i])?];
            if hash(&read(&backup, 256 << 20)?)? != row["sha"] {
                return Err("Файл изменён вне редактора".into());
            }
        }
        for (src, dst) in writes {
            if dst.try_exists()? {
                return Err("В папке уже есть файл".into());
            }
            if fs::hard_link(&src, &dst).is_err() {
                let mut out = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&dst)?;
                added.push(dst);
                std::io::copy(&mut fs::File::open(src)?, &mut out)?;
            } else {
                added.push(dst)
            }
        }
        if pending.is_some() {
            if library.try_exists()? {
                let backup = stage.join("previous.json");
                fs::copy(&library, &backup)?;
                backups.push((backup, library.clone()));
            } else {
                added.push(library.clone())
            }
            fs::rename(stage.join("materials.json"), &library)?;
        }
        after_install()?;
        fs::rename(manifest, file)?;
        Ok(())
    })();
    if let Err(error) = result {
        let mut failed = false;
        for p in added.iter().rev() {
            if let Err(e) = fs::remove_file(p) {
                failed |= e.kind() != std::io::ErrorKind::NotFound
            }
        }
        for (backup, dest) in backups.iter().rev() {
            failed |= fs::rename(backup, dest).is_err()
        }
        if failed {
            *keep = true;
            return Err(format!(
                "Rollback failed, backups retained at {}: {error}",
                stage.display()
            )
            .into());
        }
        return Err(error);
    }
    Ok(())
}
pub fn sync(root: &Path, stage: &Path, input: impl Read) -> R<String> {
    let mut data = vec![];
    input.take((512 << 20) + 1).read_to_end(&mut data)?;
    if data.len() > 512 << 20 {
        return Err("Content plan size".into());
    }
    let mut q: V = serde_json::from_slice(&data)?;
    drop(data);
    if q["layoutRequest"] == true {
        let db = root.join("content/.registry");
        safe(&db)?;
        if !db.try_exists()? {
            if !q["change"].is_null() {
                return Err("Обновите каталог".into());
            }
            return Ok("empty".into());
        }
        let h = hash(format!("{}:{:?}", stage.display(), SystemTime::now()).as_bytes())?;
        q["generation"] = serde_json::json!(format!(
            "{}-{}-4{}-8{}-{}",
            &h[..8],
            &h[8..12],
            &h[13..16],
            &h[17..20],
            &h[20..32]
        ));
    }
    let work = stage.join("transaction");
    fs::create_dir(&work)?;
    let mut keep = false;
    let result = publish(root, &work, &mut q, &mut keep, || Ok(()));
    if keep {
        return result.map(|_| "ok".into());
    }
    fs::remove_dir_all(&work)?;
    result?;
    Ok("ok".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rollback_restores_moved_asset_library_and_generation() -> R<()> {
        let root = std::env::temp_dir().join(format!(
            "l2-publish-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let db = root.join("content/.registry");
        let stage = root.join("stage");
        let folder = root.join("content/Materials");
        let library = db.join("material-editor/library.json");
        fs::create_dir_all(library.parent().unwrap())?;
        fs::create_dir(&stage)?;
        fs::create_dir(&folder)?;
        let before = folder.join("before.material.json");
        let after = folder.join("after.material.json");
        fs::write(&before, b"working")?;
        fs::write(&library, b"{}")?;
        let row = json!({"id":"1","name":"before","dir":"Materials","ext":".material.json","sha":hash(b"working")?});
        let old = json!({"schema":1,"generation":"a","rows":[row],"current":null});
        fs::write(db.join("tree.json"), old.to_string())?;
        let mut next = old.clone();
        next["rows"][0]["name"] = json!("after");
        next["generation"] = json!("b");
        let mut q = json!({"previous":"a","tree":next,"pending":"{\"revision\":1}","candidates":[{"same":false,"data":"working"}]});
        let mut keep = false;
        let err = publish(&root, &stage, &mut q, &mut keep, || {
            assert!(!before.exists());
            assert_eq!(fs::read(&after)?, b"working");
            assert_eq!(fs::read_to_string(&library)?, "{\"revision\":1}");
            Err("injected write failure".into())
        })
        .unwrap_err();
        assert!(err.to_string().contains("injected write failure"));
        assert!(!keep);
        assert_eq!(tree(&root)?, old.to_string().as_bytes());
        assert_eq!(fs::read(&before)?, b"working");
        assert!(!after.exists());
        assert_eq!(fs::read(&library)?, b"{}");
        q["previous"] = json!("other");
        assert!(publish(&root, &stage, &mut q, &mut keep, || Ok(())).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
