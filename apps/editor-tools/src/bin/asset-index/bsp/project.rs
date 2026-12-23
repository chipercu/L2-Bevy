//! A loaded project holds immutable base geometry. Read mutable edits and bindings per request.
use super::*;
use crate::editor::Job;
use l2_export::{bsp::Project, content::compact_json};
use materials::{Materials, text};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) struct Scene {
    project: Project,
    mesh: V,
    topology: Vec<u8>,
    zones: PathBuf,
    m: Materials,
}
pub(super) fn version() -> R<String> {
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoCreateGuid(out: *mut [u32; 4]) -> i32;
    }
    let mut id = [0; 4];
    // SAFETY: GUID is 16 bytes with four-byte alignment. No pointers escape.
    if unsafe { CoCreateGuid(&mut id) } != 0 {
        return Err("GUID generation failed".into());
    }
    let [a, b, c, d] = id;
    Ok(format!(
        "{a:08x}-{:04x}-{:04x}-{:04x}-{:04x}{:08x}",
        b & 65535,
        b >> 16,
        c.swap_bytes() >> 16,
        c.swap_bytes() & 65535,
        d.swap_bytes()
    ))
}
pub(super) fn base(root: &Path) -> PathBuf {
    let dir = root.join("content/Maps/17_22/BSP/base");
    if dir.exists() {
        dir
    } else {
        root.join("assets/world/bsp/visual-preview")
    }
}
impl Scene {
    pub(super) fn open(root: &Path, job: &Job) -> R<Self> {
        Self::with_project(root, job, Project::local()?)
    }
    pub(super) fn with_project(root: &Path, job: &Job, project: Project) -> R<Self> {
        let dir = base(root);
        let data = fs::read(dir.join("diagnostic-collision.bci1"))?;
        let mesh: V = serde_json::from_slice(&source::load(
            &data,
            &fs::read(dir.join("surface-triangles.bscsv"))?,
        )?)?;
        let topology = [&data[..16], &data[16 + 24 * read(&data, 8)? as usize..]].concat();
        let file = root.join("content/Maps/17_22/BSP/base/surfaces.json");
        let catalog = match model::catalog(root, &mesh) {
            Ok(c) => c,
            Err(e) if !file.exists() => {
                eprintln!("BSP source: {e}");
                json!({})
            }
            Err(e) => return Err(e),
        };
        let m = materials::load(root, job, catalog.clone()).unwrap_or_else(|e| {
            eprintln!("BSP materials: {e}");
            Materials {
                catalog,
                graphs: json!({"nodes":[],"roots":{}}),
                ..Default::default()
            }
        });
        let mut installed = prepare::install(
            &json!({"points":mesh["points"],"faces":mesh["faces"],"catalog":m.catalog}),
        )?;
        installed["base"] = mesh["base"].clone();
        Ok(Self {
            project,
            mesh: installed,
            topology,
            zones: dir.join("zones.bzp1"),
            m,
        })
    }
    fn query(&self, draft: &V, bindings: &V) -> R<V> {
        if draft["base"] != self.mesh["base"] {
            return Err("Файл от другой версии BSP".into());
        }
        Ok(
            json!({"source":self.mesh["points"],"moves":draft["moves"],"faces":self.mesh["faces"],"bindings":bindings,"walls":self.mesh["walls"]}),
        )
    }
    fn cells(&self, draft: &V, bindings: &V) -> R<(V, Vec<u8>)> {
        let output = compile(&self.query(draft, bindings)?)?;
        let mut input = output.as_slice();
        let header: V = serde_json::from_slice(take(&mut input)?)?;
        let mut cells = vec![];
        for _ in list(&header["names"])? {
            cells.extend(take(&mut input)?)
        }
        if !input.is_empty() {
            return Err("unexpected BSP cells".into());
        }
        Ok((header, cells))
    }
    fn changed(&self, s: &V) -> bool {
        (!self.m.revision.is_null() && self.m.revision != s["manifest"]["sourceRevision"])
            || (self.mesh["walls"] == true && s["manifest"]["walls"] != true)
    }
    fn build(&self, s: &V, id: &V) -> R<Vec<u8>> {
        if id.is_null() || *id != s["version"] {
            return Err("Сначала сохраните актуальный проект".into());
        }
        let m = &s["manifest"];
        let empty = json!({});
        let bindings = m.get("bindings").unwrap_or(&empty);
        if self.changed(s) {
            return Ok(self.cells(&s["draft"], bindings)?.1);
        }
        if m["layout"] != 2 {
            return self.project.legacy_cells(text(id)?);
        }
        let mut q = self.query(&s["draft"], bindings)?;
        q["expected"] = m["files"].clone();
        compile(&q)
    }
    fn pack(&self, job: &Job, bindings: &V, cells: &[u8]) -> R<Vec<u8>> {
        if self.m.textures.is_empty() {
            return Err("Проверьте источник материалов BSP".into());
        }
        let normals = bindings
            .as_object()
            .ok_or("bindings")?
            .values()
            .filter(|b| b["profile"][23].as_f64().unwrap_or(0.) > 0.)
            .map(|b| int(&b["ref"]))
            .collect::<R<Vec<_>>>()?;
        let mut packet = vec![];
        blob(&mut packet, &serde_json::to_vec(&normals)?)?;
        blob(&mut packet, cells)?;
        blob(&mut packet, &self.topology)?;
        blob(&mut packet, &fs::read(&self.zones)?)?;
        for id in images(cells, &normals)? {
            if let Some(bytes) = materials::custom(job, bindings, id)? {
                blob(&mut packet, &bytes)?
            } else {
                blob(
                    &mut packet,
                    &self
                        .m
                        .textures
                        .get(&id)
                        .ok_or_else(|| format!("Нет текстуры BSP {id}"))?
                        .bytes,
                )?
            }
        }
        process("--bsp-pack", &packet)
    }
    fn bindings(&self, job: &Job) -> R<V> {
        let b = materials::targets(job)?;
        for v in b.as_object().ok_or("bindings")?.values() {
            if self.m.textures.contains_key(&int(&v["ref"])?) {
                return Err("Конфликт ссылок материалов BSP".into());
            }
        }
        Ok(b)
    }
    fn commit(&self, job: &Job, args: &V, save: bool) -> R<V> {
        let draft = &args["draft"];
        let edits = compact_json(&json!({"base":draft["base"],"moves":draft["moves"]}))?;
        let mut q = json!({"id":version()?,"edits":edits,"previous":args["previous"],"token":args["token"],"autosave":!save});
        if !save {
            compile(&self.query(draft, &json!({}))?)?;
            return self.project.commit(&q, &[]);
        }
        let state = self.project.state(true)?;
        if state["recovery"]["token"] != args["token"] {
            return Err("Черновик изменён. Загрузите проект.".into());
        }
        if state["version"] != args["previous"] {
            return Err("Проект изменился. Загрузите сохранённую версию".into());
        }
        let bindings = self.bindings(job)?;
        let (h, cells) = self.cells(draft, &bindings)?;
        let game = if self.zones.try_exists()? && !self.m.textures.is_empty() {
            self.pack(job, &bindings, &cells)?
        } else {
            vec![]
        };
        q["manifest"] = json!({"layout":2,"walls":self.mesh["walls"],"bindings":bindings,"files":h["hashes"],"shown":h["shown"],"textured":h["textured"],"chunks":list(&h["names"])?.len()-1});
        if !self.m.revision.is_null() {
            q["manifest"]["sourceRevision"] = self.m.revision.clone()
        }
        self.project.commit(&q, &game)
    }
    fn game(&self, job: &Job, id: &V, release: bool) -> R<Vec<u8>> {
        let s = self.project.state(false)?;
        let v = &s["version"];
        let m = &s["manifest"];
        let bindings = self.bindings(job)?;
        if !release
            && id
                != s.get("version")
                    .filter(|x| !x.is_null())
                    .unwrap_or(&json!("base"))
        {
            return Err("Другая версия BSP".into());
        }
        let rebuild = || self.pack(job, &bindings, &self.cells(&s["draft"], &bindings)?.1);
        if release
            || (!v.is_null()
                && (self.changed(&s)
                    || compact_json(&bindings)?
                        != compact_json(m.get("bindings").unwrap_or(&json!({})))?))
        {
            return rebuild();
        }
        let q = json!({"id":version()?,"version":v});
        if m["game"].is_string() {
            let cached = self.project.runtime(&q, &[])?;
            if !cached.is_empty() {
                return Ok(cached);
            }
        }
        let bytes = if v.is_null() {
            rebuild()?
        } else {
            self.pack(job, &bindings, &self.build(&s, v)?)?
        };
        self.project.runtime(&q, &bytes)?;
        Ok(bytes)
    }
    pub(super) fn execute(&self, job: &Job, op: &str, args: &V) -> R<(u32, Vec<u8>)> {
        let value = match op {
            "draft" | "save" => self.commit(job, args, op == "save")?,
            "bspCatalog" => self.m.catalog.clone(),
            "graphs" => self.m.graphs.clone(),
            "inspect" => {
                let mut textures = json!({});
                for (id, t) in &self.m.textures {
                    textures[id.to_string()] = t.info.clone()
                }
                json!({"textures":textures,"catalog":self.m.catalog,"graphs":self.m.graphs})
            }
            "lightmaps" => model::lights(
                "17_22",
                self.query(&self.project.state(false)?["draft"], &json!({}))?,
            )?,
            "build" => return Ok((200, self.build(&self.project.state(false)?, args)?)),
            "release" | "game" => return Ok((200, self.game(job, args, op == "release")?)),
            "png" | "ktx2" => {
                let id = int(args)?;
                if op == "ktx2"
                    && id >= CUSTOM
                    && let Some(bytes) = materials::custom(job, &materials::targets(job)?, id)?
                {
                    return Ok((200, bytes));
                }
                let Some(t) = self.m.textures.get(&id) else {
                    return Ok((404, vec![]));
                };
                return Ok((
                    200,
                    if op == "png" {
                        t.thumbnail(job)?
                    } else {
                        t.bytes.as_ref().clone()
                    },
                ));
            }
            _ => return Ok((404, vec![])),
        };
        Ok((200, compact_json(&value)?.into_bytes()))
    }
}
