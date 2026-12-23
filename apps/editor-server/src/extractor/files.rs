use super::*;
use std::{collections::HashSet, env, io::Write};
pub(super) fn config() -> R<PathBuf> {
    let env = |key| {
        env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let root = match env("L2_EXTRACTOR_CONFIG_DIR") {
        Some(d) => d,
        None => env("LOCALAPPDATA")
            .or_else(|| env("HOME").map(|p| p.join(".config")))
            .ok_or("missing settings root")?
            .join("L2WorldExtractor"),
    };
    Ok(root.join("settings.json"))
}
pub fn normalize(a: &V) -> R<V> {
    if !a.is_object() {
        return Err("Invalid settings".into());
    }
    let strval = |k: &str| a[k].as_str().unwrap_or_default();
    let mut seen = HashSet::new();
    let maps = a["maps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .filter(|s| seen.insert(*s))
        .take(1000)
        .collect::<Vec<_>>();
    let modes = ["raw", "dependencies", "terrain", "actors", "textures"]
        .into_iter()
        .filter(|m| {
            a["modes"]
                .as_array()
                .is_none_or(|v| v.iter().any(|s| s == m))
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"version":1,"textureProfile":if a["textureProfile"]=="archive"{"archive"}else{"standard"},"textureScope":if a["textureScope"]=="all"{"all"}else{"region"},"texturePolicy":match strval("texturePolicy"){"full"=>"full","retry"=>"retry",_=>"incremental"},"client":strval("client"),"output":strval("output"),"map":strval("map"),"maps":maps,"modes":modes}),
    )
}
pub fn save(path: &Path, a: &V) -> R<V> {
    let s = normalize(a)?;
    fs::create_dir_all(path.parent().ok_or("missing settings folder")?)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.write(true).create_new(true).open(&tmp)?;
    let result = (|| -> R<()> {
        serde_json::to_writer_pretty(&mut file, &s)?;
        writeln!(file)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    Ok(s)
}
fn setting<'a>(cfg: &'a V, key: &str) -> Option<&'a Path> {
    cfg[key].as_str().filter(|s| !s.is_empty()).map(Path::new)
}
pub fn inventory(root: &Path) -> R<Vec<PathBuf>> {
    let mut files = vec![];
    for dir in [
        "Maps",
        "Textures",
        "StaticMeshes",
        "System",
        "Animations",
        "Sounds",
        "SysTextures",
    ] {
        let base = root.join(dir);
        if !base.try_exists()? {
            continue;
        }
        let mut group = vec![];
        for item in fs::read_dir(base)? {
            let item = item?;
            let path = item.path();
            if item.file_type()?.is_file()
                && matches!(
                    path.extension()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .as_str(),
                    "unr" | "utx" | "usx" | "u" | "ukx" | "uax"
                )
            {
                group.push(path)
            }
        }
        group.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
        files.extend(group);
    }
    Ok(files)
}
pub fn maps(cfg: &V) -> R<Vec<String>> {
    Ok(inventory(setting(cfg, "client").ok_or("missing client")?)?
        .into_iter()
        .filter(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("unr")))
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect())
}
pub fn packages(cfg: &V) -> R<V> {
    let mut rows = vec![];
    if let Some(root) = setting(cfg, "client") {
        for file in inventory(root)? {
            rows.push(json!({"name":file.file_name().unwrap().to_string_lossy(),"directory":file.parent().unwrap().file_name().unwrap().to_string_lossy(),"type":file.extension().unwrap().to_string_lossy().to_uppercase(),"bytes":file.metadata()?.len()}))
        }
        rows.sort_by_cached_key(|r| r["name"].as_str().unwrap().to_lowercase());
    }
    Ok(V::Array(rows))
}
pub fn registry(cfg: &V) -> R<V> {
    if let Some(root) = setting(cfg, "output") {
        let path = root.join("texture-registry.json");
        if path.try_exists()? {
            return Ok(serde_json::from_slice(&fs::read(path)?)?);
        }
    }
    Ok(json!([]))
}
pub fn preview(cfg: &V, i: usize) -> R<Vec<u8>> {
    let output = setting(cfg, "output").ok_or("Preview unavailable")?;
    let registry = registry(cfg)?;
    let name = registry[i]["preview"]
        .as_str()
        .ok_or("Preview unavailable")?;
    let root = output.join("source/Textures").canonicalize()?;
    let file = output.join(name).canonicalize()?;
    if !file.starts_with(root)
        || !file
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err("Invalid preview path".into());
    }
    Ok(fs::read(file)?)
}
pub fn regions(cfg: &V) -> R<Vec<String>> {
    let mut rows = vec![];
    if let Some(root) = setting(cfg, "output") {
        let base = root.join("source/Maps");
        if base.try_exists()? {
            for item in fs::read_dir(base)? {
                let item = item?;
                let name = item.file_name().to_string_lossy().into_owned();
                let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
                if name
                    .split_once('_')
                    .is_some_and(|(a, b)| digits(a) && digits(b))
                    && item.file_type()?.is_dir()
                    && item.path().join("height.bin").is_file()
                {
                    rows.push(name)
                }
            }
        }
    }
    rows.sort();
    Ok(rows)
}
pub fn terrain(cfg: &V, region: &str) -> R<V> {
    if !regions(cfg)?.iter().any(|s| s == region) {
        return Err("Region unavailable".into());
    }
    let base = setting(cfg, "output")
        .ok_or("missing output")?
        .join("source/Maps")
        .canonicalize()?;
    let dir = base.join(region).canonicalize()?;
    if dir.parent() != Some(base.as_path()) {
        return Err("Invalid region".into());
    }
    let read = |name: &str| -> R<Vec<u8>> {
        let path = dir.join(name).canonicalize()?;
        if path.parent() != Some(dir.as_path()) || path.metadata()?.len() > 16 << 20 {
            return Err("Invalid terrain file".into());
        }
        Ok(fs::read(path)?)
    };
    let optional = |name: &str| -> R<V> {
        if !dir.join(name).try_exists()? {
            return Ok(json!([]));
        }
        Ok(serde_json::from_slice(&read(name)?)?)
    };
    let field = l2_world::terrain::format::Heightfield::decode(&read("height.bin")?)?;
    let h = field.header();
    let [x, y, z] = h.origin;
    let [sx, sy, sz] = h.scale;
    let height = |v: &u16| z as f64 + (*v as f64 - 32768.) * (sz as f64) / 256.;
    let (min, max) = field
        .samples()
        .iter()
        .map(height)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
            (a.min(v), b.max(v))
        });
    Ok(
        json!({"width":h.width,"height":h.height,"originX":x,"originY":y,"originZ":z,"scaleX":sx,"scaleY":sy,"scaleZ":sz,"yaw":h.yaw,"inverted":field.inverted(),"min":min,"max":max,"samples":field.samples(),"layers":optional("terrain-layers.json")?,"bindings":optional("texture-bindings.json")?}),
    )
}
