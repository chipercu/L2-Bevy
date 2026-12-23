//! Attribute partial channels only to explicit source bindings.
use super::*;
use std::path::PathBuf;
pub(super) struct Inputs {
    pub revision: String,
    assets: HashMap<String, V>,
    paths: HashMap<String, Option<String>>,
    files: HashMap<String, Option<PathBuf>>,
    exports: HashMap<String, HashSet<String>>,
}
fn key(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
fn rows(v: &V) -> impl DoubleEndedIterator<Item = &V> {
    v.as_array().into_iter().flatten()
}
fn insert<T>(map: &mut HashMap<String, Option<T>>, path: &str, value: T) {
    map.entry(path.to_lowercase())
        .and_modify(|v| *v = None)
        .or_insert(Some(value));
}
impl Inputs {
    pub fn load(client: &Path) -> R<Self> {
        let root = env::current_dir()?;
        let rev = doc("content/.registry/registry.json")?;
        let revision = rev["current"]
            .as_str()
            .ok_or("missing registry revision")?
            .to_owned();
        let mut view: V = serde_json::from_slice(&l2_export::catalog::editor_view(
            &root,
            "mesh-inputs",
            &revision,
        )?)?;
        let mut paths = HashMap::new();
        let mut assets = HashMap::new();
        for a in view[0]["assets"].as_array_mut().ok_or("missing inputs")? {
            let id = key(&a["id"]).to_owned();
            insert(&mut paths, key(&a["path"]), id.clone());
            assets.insert(id, a.take());
        }
        let mut files = HashMap::new();
        let dir = client.join("Textures");
        l2_assets::safe(&dir)?;
        if dir.is_dir() {
            for entry in fs::read_dir(dir)? {
                let file = entry?.path();
                if file
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("utx"))
                {
                    insert(
                        &mut files,
                        &file.file_name().unwrap().to_string_lossy(),
                        file.clone(),
                    );
                }
            }
        }
        Ok(Self {
            revision,
            assets,
            paths,
            files,
            exports: HashMap::new(),
        })
    }
    fn lookup(&mut self, path: &str) -> R<&'static str> {
        if path.is_empty() {
            return Ok("empty");
        }
        let stem = path.split('.').next().unwrap().to_lowercase();
        let Some(file) = self.files.get(&format!("{stem}.utx")) else {
            return Ok("no-utx");
        };
        let Some(file) = file else {
            return Ok("ambiguous-utx");
        };
        if !self.exports.contains_key(&stem) {
            if l2_assets::safe(file).is_err() {
                return Ok("unavailable");
            }
            let (_, data, _) = package(file)?;
            let table: V = serde_json::from_str(&l2_ue2::inventory::tables(&data, &stem)?)?;
            self.exports.insert(
                stem.clone(),
                rows(&table["exports"])
                    .map(|e| key(&e["path"]).to_lowercase())
                    .collect(),
            );
        }
        Ok(if self.exports[&stem].contains(&path.to_lowercase()) {
            "present-in-utx"
        } else {
            "absent-in-utx"
        })
    }
    pub fn slot(&self, slot: usize, path: Option<&str>, hi: usize) -> R<V> {
        let need = match path {
            None => json!("empty"),
            Some(s) => match self.paths.get(&s.to_lowercase()).and_then(Option::as_ref) {
                None => json!("unknown"),
                Some(id) if self.assets[id]["kind"] == "texture" => json!("texture"),
                Some(id) => l2_materials::editor::audit_channel(&self.assets, id)
                    .unwrap_or_else(|e| json!(format!("unsupported: {e}"))),
            },
        };
        Ok(json!({"slot":slot,"path":path,"hi":hi,"need":need}))
    }
    pub fn evidence(&mut self, path: Option<&str>) -> R<V> {
        let root = self.paths.get(&path.unwrap_or("").to_lowercase());
        if root == Some(&None) {
            return Ok(json!({"status":"ambiguous-registry"}));
        }
        let mut todo = vec![(root.cloned().flatten(), json!(path), V::Null)];
        let mut seen = HashSet::new();
        let mut missing = vec![];
        let mut coords = vec![];
        while let Some((id, requested, from)) = todo.pop() {
            let Some(a) = id.and_then(|id| self.assets.get(&id)) else {
                let status = self.lookup(key(&requested))?;
                missing.push(json!({"from":from,"path":requested,"status":status}));
                continue;
            };
            if !seen.insert(key(&a["id"]).to_owned()) {
                continue;
            }
            for tag in rows(&a["ir"]["tags"]).filter(|t| t["name"] == "TexCoordSource") {
                coords.push(json!({"path":a["path"],"value":tag["value"]}));
            }
            for l in rows(&a["links"]).rev() {
                if l["targetId"].is_string() || l["path"].is_string() {
                    todo.push((
                        l["targetId"].as_str().map(str::to_owned),
                        l["path"].clone(),
                        a["path"].clone(),
                    ));
                }
            }
        }
        Ok(
            json!({"status":if missing.is_empty(){"graph-review"}else{"unresolved"},"unresolved":missing,"coordinates":coords}),
        )
    }
}
