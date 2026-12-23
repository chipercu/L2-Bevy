//! Persistent Model400 edits. The current pointer is always installed last.
use l2_assets::{hash, safe};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
const BASE: &str = "17_22-v1-bf618e63c3ab2c7d";
pub struct Project {
    dir: PathBuf,
    legacy: PathBuf,
    output: PathBuf,
}
fn valid(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f' | b'-'))
}
fn read(p: &Path) -> R<Vec<u8>> {
    safe(p)?;
    if fs::metadata(p)?.len() > 32 << 20 {
        return Err("Размер документа BSP".into());
    }
    Ok(fs::read(p)?)
}
fn install(p: &Path, data: &[u8], id: &str) -> R<()> {
    safe(p)?;
    let parent = p.parent().ok_or("missing BSP directory")?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!("{id}.tmp"));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let res = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, p)
    })();
    if res.is_err() {
        let _ = fs::remove_file(tmp);
    }
    Ok(res?)
}
impl Project {
    fn lock(&self) -> R<fs::File> {
        let lock = self.dir.join(".write.lock");
        safe(&lock)?;
        fs::create_dir_all(&self.dir)?;
        let guard = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock)?;
        guard.try_lock().map_err(|_| "Проект BSP занят")?;
        Ok(guard)
    }
    fn active(&self) -> R<&Path> {
        Ok(if self.dir.join("current.json").try_exists()? {
            &self.dir
        } else {
            &self.legacy
        })
    }
    pub fn legacy_cells(&self, version: &str) -> R<Vec<u8>> {
        let state = self.state(false)?;
        if state["version"] != version || !valid(version) || state["manifest"]["layout"] == 2 {
            return Err("Сначала сохраните актуальный проект".into());
        }
        let files = state["manifest"]["files"]
            .as_object()
            .ok_or("Нет таблицы вершин")?;
        if files.keys().next().map(String::as_str) != Some("vertices.bin") {
            return Err("Нет таблицы вершин".into());
        }
        let dir = self.active()?.join(version);
        let mut result = vec![];
        for (name, digest) in files {
            let coord = |s: &str| {
                let v = s.strip_prefix('-').unwrap_or(s);
                !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())
            };
            if name != "vertices.bin"
                && !name
                    .strip_suffix(".bin")
                    .and_then(|s| s.split_once('_'))
                    .is_some_and(|(x, z)| coord(x) && coord(z))
            {
                return Err("Неверный чанк".into());
            }
            let bytes = read(&dir.join(name))?;
            if *digest != hash(&bytes)? {
                return Err(format!("Повреждён чанк {name}").into());
            }
            if result.len() + bytes.len() > 256 << 20 {
                return Err("Размер сцены BSP".into());
            }
            result.extend(bytes);
        }
        Ok(result)
    }
    pub fn runtime(&self, q: &V, game: &[u8]) -> R<Vec<u8>> {
        let _guard = if game.is_empty() {
            None
        } else {
            Some(self.lock()?)
        };
        let state = self.state(false)?;
        if state.get("version") != q.get("version") {
            return Err("Другая версия BSP".into());
        }
        let digest = state["manifest"]["game"].as_str();
        safe(&self.output)?;
        if game.is_empty() {
            if let Some(d) = digest
                && self.output.try_exists()?
            {
                let bytes = fs::read(&self.output)?;
                if hash(&bytes)? == d {
                    return Ok(bytes);
                }
            }
            return Ok(vec![]);
        }
        let id = q["id"]
            .as_str()
            .filter(|s| valid(s))
            .ok_or("invalid write id")?;
        if !game.starts_with(b"L2BSP001") {
            return Err("invalid BSP game data".into());
        }
        if let Some(d) = digest
            && hash(game)? != d
        {
            return Err("Изменились материалы BSP. Сохраните новую версию.".into());
        }
        if !self.output.try_exists()? || fs::read(&self.output)? != game {
            install(&self.output, game, id)?
        }
        Ok(vec![])
    }

    pub fn local() -> R<Self> {
        let root = std::env::current_dir()?;
        Ok(
            match std::env::var_os("L2_BSP_PROJECT_DIR").filter(|v| !v.is_empty()) {
                Some(dir) => Self::isolated(dir.into()),
                None => Self {
                    dir: root.join("content/Maps/17_22/BSP"),
                    legacy: root.join("data/bsp-project/17_22"),
                    output: root.join("assets/world/regions/17_22/bsp/scene.l2b"),
                },
            },
        )
    }
    pub fn isolated(dir: PathBuf) -> Self {
        Self {
            legacy: dir.clone(),
            output: dir.join("runtime/scene.l2b"),
            dir,
        }
    }
    pub fn state(&self, recover: bool) -> R<V> {
        let active = self.active()?;
        let pointer = active.join("current.json");
        let mut state = if pointer.try_exists()? {
            let p: V = serde_json::from_slice(&read(&pointer)?)?;
            let version = p["version"]
                .as_str()
                .filter(|v| valid(v))
                .ok_or("Неверная версия проекта")?;
            let data = active.join(version);
            let manifest: V = serde_json::from_slice(&read(&data.join("manifest.json"))?)?;
            let edits = read(&data.join("edits.json"))?;
            if manifest["edits"] != hash(&edits)? {
                return Err("Файл правок повреждён".into());
            }
            let draft: V = serde_json::from_slice(&edits)?;
            json!({"version":version,"draft":draft,"manifest":manifest})
        } else {
            json!({"version":null,"draft":{"base":BASE,"moves":[]}})
        };
        if recover {
            let mut file = self.dir.join("draft.json");
            if !file.try_exists()? {
                file = active.join("draft.json")
            }
            state["recovery"] = json!({"token":null});
            if file.try_exists()? {
                let bytes = read(&file)?;
                let doc: V = serde_json::from_slice(&bytes)?;
                if doc.get("version") == state.get("version") {
                    state["recovery"] = json!({"token":hash(&bytes)?,"draft":doc["draft"]})
                }
            }
        }
        Ok(state)
    }
    pub fn commit(&self, q: &V, game: &[u8]) -> R<V> {
        let id = q["id"]
            .as_str()
            .filter(|v| valid(v))
            .ok_or("invalid BSP version")?;
        let _guard = self.lock()?;
        let state = self.state(true)?;
        if q.get("previous") != state.get("version")
            || q.get("token") != state["recovery"].get("token")
        {
            return Err("Черновик или проект изменён. Загрузите проект.".into());
        }
        let edits = q["edits"].as_str().ok_or("missing BSP edits")?;
        let draft: V = serde_json::from_str(edits)?;
        if draft["base"] != BASE
            || draft["moves"].as_array().is_none_or(|a| a.len() > 512)
            || edits.len() > 3 << 20
        {
            return Err("Неверный черновик BSP".into());
        }
        if q["autosave"] == true {
            let bytes = format!("{{\"version\":{},\"draft\":{edits}}}", state["version"]);
            install(&self.dir.join("draft.json"), bytes.as_bytes(), id)?;
            return Ok(json!({"token":hash(bytes.as_bytes())?}));
        }
        let mut manifest = q["manifest"].clone();
        if manifest["layout"] != 2 || !manifest["files"].is_object() {
            return Err("invalid BSP manifest".into());
        }
        manifest["edits"] = json!(hash(edits.as_bytes())?);
        manifest["game"] = if game.is_empty() {
            if self.output.try_exists()? {
                return Err("Проверьте зоны и источник материалов BSP перед сборкой.".into());
            }
            V::Null
        } else {
            if !game.starts_with(b"L2BSP001") {
                return Err("invalid BSP game data".into());
            }
            json!(hash(game)?)
        };
        let data = self.dir.join(id);
        fs::create_dir(&data)?;
        fs::write(data.join("edits.json"), edits)?;
        fs::write(
            data.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        if !game.is_empty() {
            install(&self.output, game, id)?
        }
        install(
            &self.dir.join("current.json"),
            &serde_json::to_vec(&json!({"version":id}))?,
            id,
        )?;
        Ok(json!({"version":id,"manifest":manifest}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> R<PathBuf> {
        let dir = std::env::temp_dir().join(format!(
            "l2-bsp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        Ok(dir)
    }
    #[test]
    fn legacy_cell_order_integrity_and_paths() -> R<()> {
        let dir = fixture()?;
        let p = Project::isolated(dir.clone());
        let id = "00000000-0000-4000-8000-111111111111";
        let data = dir.join(id);
        fs::create_dir(&data)?;
        fs::write(dir.join("current.json"), json!({"version":id}).to_string())?;
        fs::write(data.join("edits.json"), "{}")?;
        let mut manifest = json!({"edits":hash(b"{}")?,"files":{}});
        for (name, b) in [("vertices.bin", "v"), ("1_0.bin", "a"), ("-1_0.bin", "b")] {
            fs::write(data.join(name), b)?;
            manifest["files"][name] = json!(hash(b.as_bytes())?);
        }
        fs::write(data.join("manifest.json"), manifest.to_string())?;
        assert_eq!(p.legacy_cells(id)?, b"vab");
        fs::write(data.join("-1_0.bin"), "x")?;
        assert!(
            p.legacy_cells(id)
                .unwrap_err()
                .to_string()
                .contains("Повреждён чанк")
        );
        manifest["files"] = json!({"vertices.bin":hash(b"v")?,"../other.bin":"bad"});
        fs::write(data.join("manifest.json"), manifest.to_string())?;
        assert_eq!(p.legacy_cells(id).unwrap_err().to_string(), "Неверный чанк");
        fs::remove_dir_all(dir)?;
        Ok(())
    }
    #[test]
    fn stale_drafts_do_not_replace_a_saved_project() -> R<()> {
        let dir = fixture()?;
        let p = Project::isolated(dir.clone());
        let id = "12345678-0000-4000-8000-111111111111";
        let mut q = json!({"id":id,"edits":json!({"base":BASE,"moves":[]}).to_string(),"previous":null,"token":null,"autosave":true});
        let result = p.commit(&q, &[])?;
        assert!(p.commit(&q, &[]).is_err());
        assert_eq!(p.state(true)?["recovery"]["token"], result["token"]);
        q["token"] = result["token"].clone();
        q["autosave"] = json!(false);
        q["manifest"] = json!({"layout":2,"files":{}});
        p.commit(&q, &[])?;
        assert!(p.commit(&q, &[]).is_err());
        assert_eq!(p.state(true)?["version"], id);
        assert!(p.state(true)?["recovery"]["token"].is_null());
        fs::write(dir.join(id).join("edits.json"), "{}")?;
        assert!(p.state(false).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
