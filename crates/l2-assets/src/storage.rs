use super::*;
use std::{fs, io::Write, path::Path};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
pub fn hash(data: &[u8]) -> R<String> {
    let mut out = [0u8; 32];
    // SAFETY: both buffers stay alive and their exact sizes are passed to CNG.
    let n = data.len().try_into()?;
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            n,
            out.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return Err("SHA-256 failed".into());
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}
pub fn safe(p: &Path) -> R<()> {
    for a in p.ancestors().filter(|a| !a.as_os_str().is_empty()) {
        match fs::symlink_metadata(a) {
            Ok(m) if m.is_symlink() => return Err("symlink in export path".into()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => (),
        }
    }
    Ok(())
}
pub fn verified(root: &Path, folder: &str, digest: &str) -> R<V> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid revision".into());
    }
    let path = root.join(folder).join(format!("{digest}.json"));
    safe(&path)?;
    let data = fs::read(path)?;
    if hash(&data)? != digest {
        return Err("registry digest".into());
    }
    Ok(serde_json::from_slice(&data)?)
}
pub fn store(stage: &Path, dest: &Path, data: &[u8], mutable: bool) -> R<()> {
    safe(dest)?;
    if dest.try_exists()? && !mutable {
        if fs::read(dest)? != data {
            return Err(format!("conflicting file {}", dest.display()).into());
        }
        return Ok(());
    }
    fs::create_dir_all(dest.parent().ok_or("missing folder")?)?;
    let temp = stage.join("write.tmp");
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    out.write_all(data)?;
    drop(out);
    fs::rename(temp, dest)?;
    Ok(())
}
pub fn pointer(root: &Path) -> R<Option<Vec<u8>>> {
    if root.join("content/registry.json").try_exists()? {
        return Err("Migrate legacy Content first".into());
    }
    let file = root.join("content/.registry/registry.json");
    safe(&file)?;
    if file.try_exists()? {
        Ok(Some(fs::read(file)?))
    } else {
        Ok(None)
    }
}

pub fn publish(
    root: &Path,
    stage: &Path,
    assets: Vec<V>,
    imports: V,
    outputs: &HashMap<String, V>,
    initial: Option<Vec<u8>>,
    publish_files: impl FnOnce() -> R<()>,
) -> R<String> {
    let index = match &initial {
        Some(b) => serde_json::from_slice(b)?,
        None => V::Null,
    };
    let manifest = manifest(&assets, outputs)?;
    let build = hash(&manifest)?;
    let doc =
        serde_json::to_vec(&json!({"schema":1,"assets":assets,"imports":imports,"build":build}))?;
    let current = hash(&doc)?;
    if !index.is_null()
        && (index["schema"] != 1
            || !array(&index["versions"])?.contains(&index["current"])
            || !array(&index["versions"])?
                .iter()
                .all(|v| v.as_str().is_some_and(|s| lower_hex(s, 64))))
    {
        return Err("invalid registry".into());
    }
    if pointer(root)? != initial {
        return Err("Registry changed during export".into());
    }
    publish_files()?;
    store(
        stage,
        &root.join(format!("assets/registry/{build}.json")),
        &manifest,
        false,
    )?;
    store(
        stage,
        &root.join(format!("content/.registry/versions/{current}.json")),
        &doc,
        false,
    )?;
    let mut versions = vec![json!(current)];
    if !index.is_null() {
        versions.extend(
            array(&index["versions"])?
                .iter()
                .filter(|v| **v != current)
                .cloned(),
        )
    }
    if pointer(root)? != initial {
        return Err("Registry changed during export".into());
    }
    if index["current"] != current {
        store(
            stage,
            &root.join("content/.registry/registry.json"),
            &serde_json::to_vec(&json!({"schema":1,"current":current,"versions":versions}))?,
            true,
        )?;
    }
    Ok(current)
}
