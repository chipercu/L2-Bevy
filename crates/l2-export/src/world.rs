//! Windows offline world export. Only fixed project-relative destinations
//! are accepted. No output becomes visible until all inputs have passed.
use crate::{catalog::package, environment, height, scene_lights};
use l2_assets::{hash, safe};
use l2_world::terrain::layers::START_REGIONS;
use serde_json::{Value as V, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
type Files = Vec<(String, Vec<u8>)>;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Export,
    ImportEnvironment,
    ExportEnvironment,
    BuildHeights,
    BuildEnvironment,
    BuildWorld,
}
impl Mode {
    pub fn parse(cmd: &str) -> Option<Self> {
        Some(match cmd {
            "--export-world" => Self::Export,
            "--export-environment-content" => Self::ExportEnvironment,
            "--import-environment" => Self::ImportEnvironment,
            "--build-heights" => Self::BuildHeights,
            "--build-environment" => Self::BuildEnvironment,
            "--build-world" => Self::BuildWorld,
            _ => return None,
        })
    }
}
fn read(path: &Path) -> R<Vec<u8>> {
    safe(path)?;
    let m = fs::metadata(path)?;
    if !m.is_file() || m.len() > 256 * 1024 * 1024 {
        return Err("Invalid world input".into());
    }
    Ok(fs::read(path)?)
}

fn publish(root: &Path, files: &Files) -> R<()> {
    let dir = root.join("temp").join(format!(
        "world-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_nanos()
    ));
    safe(&dir)?;
    fs::create_dir(&dir)?;
    let mut pending = vec![];
    let mut applied = 0;
    let result = (|| -> R<()> {
        for (i, (name, data)) in files.iter().enumerate() {
            let dest = root.join(name);
            safe(&dest)?;
            let backup = if dest.try_exists()? {
                if read(&dest)? == *data {
                    continue;
                }
                Some(dir.join(format!("old{i}")))
            } else {
                None
            };
            let staged = dir.join(format!("input{i}"));
            fs::write(&staged, data)?;
            pending.push((dest, backup, staged));
        }
        for (dest, backup, staged) in &pending {
            fs::create_dir_all(dest.parent().unwrap())?;
            if let Some(old) = backup {
                fs::rename(dest, old)?
            }
            applied += 1;
            fs::rename(staged, dest)?;
        }
        Ok(())
    })();
    if let Err(err) = &result {
        for (dest, backup, staged) in pending[..applied].iter().rev() {
            let rollback = (|| -> io::Result<()> {
                if !staged.try_exists()? {
                    fs::remove_file(dest)?
                }
                if let Some(old) = backup {
                    fs::rename(old, dest)?
                }
                Ok(())
            })();
            if let Err(e) = rollback {
                return Err(
                    format!("{err}. Rollback failed: {e}. Backups: {}", dir.display()).into(),
                );
            }
        }
    }
    fs::remove_dir_all(&dir)?;
    result
}

fn sky(root: &Path, revision: &str) -> R<Vec<u8>> {
    let bytes = l2_assets::read_catalog(root, "snapshot", revision)?;
    let doc: V = serde_json::from_slice(&bytes)?;
    let assets = doc["assets"].as_array().ok_or("assets")?;
    let mut frames = vec![];
    for name in [
        "Textures.WhiteCloud",
        "Textures.Cloud_Final04",
        "Textures.StarField_largeStar02",
        "moon.Default_Moon",
    ] {
        let key = format!("L2_Skies.{name}");
        let mut found = assets.iter().filter(|a| {
            matches!(a["kind"].as_str(), Some("material" | "texture"))
                && a["path"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&key))
        });
        let a = found.next().ok_or_else(|| format!("Missing {key}"))?;
        let s = &a["surface"];
        if found.next().is_some() || a["kind"] != "texture" || s["format"] == "G16" {
            return Err(format!("Invalid sky texture {key}").into());
        }
        let d = s["digest"].as_str().ok_or("missing image digest")?;
        if d.len() != 64 || !d.bytes().all(|x| x.is_ascii_hexdigit()) {
            return Err("Invalid image digest".into());
        }
        let w = s["width"].as_u64().ok_or("width")? as usize;
        let h = s["height"].as_u64().ok_or("height")? as usize;
        let n = match s.get("levels") {
            None => 1,
            Some(x) => x.as_u64().ok_or("levels")? as usize,
        };
        if w != h || w < 512 || !w.is_power_of_two() || n == 0 || n > w.ilog2() as usize + 1 {
            return Err("Missing 512 sky mip".into());
        }
        let path = root.join(format!("content/.registry/textures/{d}-{w}x{h}-{n}.ktx2"));
        let mut levels = l2_textures::ktx2::read_rgba(&read(&path)?, w, h)?;
        if hash(&levels[..n].concat())? != d {
            return Err("Sky texture SHA-256".into());
        }
        frames.push(l2_textures::pyramid(
            levels.swap_remove((w / 512).ilog2() as usize),
            512,
        )?);
    }
    Ok(l2_textures::ktx2::encode(512, &frames, true)?)
}

pub fn run(root: &Path, mode: Mode, client: impl Fn() -> io::Result<PathBuf>) -> R<V> {
    use Mode::*;
    let temp = root.join("temp");
    safe(&temp)?;
    fs::create_dir_all(&temp)?;
    let ids = START_REGIONS.map(|[x, y]| format!("{x}_{y}"));
    let mut files = Files::new();
    let source = matches!(mode, Export | ImportEnvironment | ExportEnvironment)
        .then(&client)
        .transpose()?;
    let mut env = vec![];
    let env_path = "content/Maps/environment.json";
    let levels = if let Some(base) = &source {
        ids.iter()
            .map(|id| package(&base.join(format!("Maps/{id}.unr"))).map(|v| v.1))
            .collect::<R<Vec<_>>>()?
    } else {
        vec![]
    };
    let placements = root.join("content/Maps/placements.json");
    let heights = matches!(mode, Export | BuildHeights | BuildWorld);
    let previous = if heights && placements.try_exists()? {
        Some(read(&placements)?)
    } else {
        None
    };
    if heights {
        let doc: V = match &previous {
            Some(bytes) => serde_json::from_slice(bytes)?,
            None if mode == Export => json!({"regions":[]}),
            None => return Err("Missing placements".into()),
        };
        let regions = doc["regions"].as_array().ok_or("Missing regions")?;
        for (i, id) in ids.iter().enumerate() {
            let content = format!("content/Maps/{id}/Terrain/height.bin");
            let (name, data) = if let Some(base) = &source {
                let texture = package(&base.join(format!("Textures/T_{id}.utx")))?.1;
                (content, height(id, &levels[i], &texture)?)
            } else {
                (
                    format!("assets/world/regions/{id}/terrain/height.bin"),
                    read(&root.join(content))?,
                )
            };
            let mut matching = regions.iter().filter(|r| r["id"] == *id);
            let expected = matching.next().and_then(|r| r.get("heightHash"));
            let digest = hash(&data)?;
            if matching.next().is_some()
                || expected.is_none() && mode != Export
                || expected.is_some_and(|d| d.as_str() != Some(&digest))
            {
                return Err(format!("Height does not match placements: {id}").into());
            }
            files.push((name, data));
        }
    }
    if let Some(base) = &source {
        let sky = package(&base.join("Maps/SkyLevel.unr"))?.1;
        environment::write_environment(&sky, &levels, &mut env)?;
        files.push((env_path.into(), env.clone()));
    }
    if matches!(mode, BuildEnvironment | BuildWorld | ImportEnvironment) {
        if env.is_empty() {
            env = read(&root.join(env_path))?
        }
        let doc: V = serde_json::from_slice(&env)?;
        let rows = doc["rows"].as_array().ok_or("environment rows")?;
        if doc["schema"] != 1 || doc["maps"] != json!(ids) || rows.is_empty() || rows.len() > 4096 {
            return Err("Invalid Content environment".into());
        }
        let lines = rows
            .iter()
            .map(|r| {
                r.as_str()
                    .filter(|s| s.split(' ').count() == 11 && !s.contains(['\r', '\n']))
                    .ok_or("Invalid light")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let lights = scene_lights::compile(&lines.join("\n"))?;
        let initial = l2_assets::pointer(root)?;
        let index = l2_assets::history(initial.as_deref())?;
        let atlas = sky(
            root,
            index["current"]
                .as_str()
                .ok_or("Импортируйте каталог Content")?,
        )?;
        if l2_assets::pointer(root)? != initial {
            return Err("Content changed".into());
        }
        files.push(("assets/world/environment/sky.ktx2".into(), atlas));
        files.push(("assets/world/environment/lights.l2e".into(), lights));
    }
    if let Some(base) = &source
        && client()? != *base
    {
        return Err("Источник изменился".into());
    }
    if heights
        && placements
            .try_exists()?
            .then(|| read(&placements))
            .transpose()?
            != previous
    {
        return Err("Placements changed".into());
    }
    publish(root, &files)?;
    Ok(json!(
        files
            .iter()
            .map(|(name, _)| name.strip_prefix("content/Maps/").unwrap_or(name))
            .collect::<Vec<_>>()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_install_restores_originals() -> R<()> {
        let root = std::env::temp_dir().join(format!(
            "world-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        fs::create_dir(root.join("temp"))?;
        fs::write(root.join("first"), b"original")?;
        // A file installed in the second step blocks creation of the final directory.
        let jobs = vec![
            ("first".into(), vec![1]),
            ("block".into(), vec![2]),
            ("block/child".into(), vec![3]),
        ];
        assert!(publish(&root, &jobs).is_err());
        assert_eq!(fs::read(root.join("first"))?, b"original");
        assert!(!root.join("block").exists());
        assert!(fs::read_dir(root.join("temp"))?.next().is_none());
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
