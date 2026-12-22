//! Resolve only the material graph reachable from map-local signed references.
use super::*;
use crate::editor::{Job, scene::Graphs, terrain_keys};
use l2_assets::{hash, safe};
use std::{fs, path::Path, sync::Arc};

pub(super) fn text(v: &V) -> R<&str> {
    v.as_str().ok_or("missing BSP string".into())
}
pub(super) struct Texture {
    pub info: V,
    pub bytes: Arc<Vec<u8>>,
    source: V,
}
impl Texture {
    pub fn thumbnail(&self, job: &Job) -> R<Vec<u8>> {
        let w = int(&self.source["width"])? as u32;
        let h = int(&self.source["height"])? as u32;
        let pixels = job.levels(&self.source, None)?;
        atlas::png(
            w,
            h,
            pixels
                .get(..w as usize * h as usize * 4)
                .ok_or("thumbnail")?,
        )
    }
}
#[derive(Default)]
pub(super) struct Materials {
    pub revision: V,
    pub catalog: V,
    pub graphs: V,
    pub textures: HashMap<i32, Arc<Texture>>,
}
pub(super) fn targets(job: &Job) -> R<V> {
    let data = serde_json::to_vec(&json!([job.library()?, terrain_keys()?]))?;
    Ok(serde_json::from_slice(&job.file(
        "bsp-targets",
        "-",
        &data,
    )?)?)
}
pub(super) fn custom(job: &Job, bindings: &V, id: i32) -> R<Option<Vec<u8>>> {
    if id < CUSTOM {
        return Ok(None);
    }
    let normal = id >= CUSTOM * 2;
    for b in bindings.as_object().ok_or("bindings")?.values() {
        if int(&b["ref"])? == id - if normal { CUSTOM } else { 0 }
            && let Some(k) = b[if normal { "normal" } else { "digest" }].as_str()
        {
            let bytes = job.file("map", k, &[])?;
            if !bytes.is_empty() {
                return Ok(Some(bytes));
            }
        }
    }
    Ok(None)
}

pub(super) fn load(root: &Path, job: &Job, mut catalog: V) -> R<Materials> {
    let current = l2_assets::history(l2_assets::pointer(root)?.as_deref())?["current"].clone();
    let state = l2_assets::verified(root, "content/.registry/versions", text(&current)?)?;
    let all = list(&state["assets"])?;
    let wanted = catalog
        .as_object()
        .ok_or("catalog")?
        .values()
        .map(|f| text(&f["name"]).map(str::to_lowercase))
        .collect::<R<HashSet<_>>>()?;
    let mut names = json!({});
    let mut index = HashMap::new();
    let mut todo = vec![];
    for a in all {
        let id = text(&a["id"])?;
        index.insert(id, a);
        if !matches!(a["kind"].as_str(), Some("material" | "texture")) {
            continue;
        }
        let name = text(&a["path"])?.to_lowercase();
        if wanted.contains(&name) {
            if !names[&name].is_null() {
                return Err(format!("Неоднозначное имя Content · {name}").into());
            }
            names[name] = json!(id);
            todo.push(id);
        }
    }
    let mut assets = json!({});
    while let Some(id) = todo.pop() {
        if !assets[id].is_null() {
            continue;
        }
        let Some(&a) = index.get(id) else { continue };
        assets[id] = a.clone();
        for v in list(&a["links"])?
            .iter()
            .map(|v| &v["targetId"])
            .chain([&a["ir"]["profile"]["opacity"], &a["ir"]["profile"]["image"]])
        {
            if let Some(k) = v.as_str() {
                todo.push(k)
            }
        }
    }
    let library = job.library()?;
    let mut clips = HashMap::new();
    for c in library["animations"].as_array().into_iter().flatten() {
        if c["source"].as_array().is_some_and(|v| !v.is_empty()) {
            clips.insert(text(&c["entry"])?, c);
        }
    }
    let plan = prepare::materials(
        &json!({"catalog":catalog,"assets":assets,"names":names,"clips":clips.keys().collect::<Vec<_>>()}),
    )?;
    let nodes = list(&plan["nodes"])?
        .iter()
        .map(|k| &assets[k.as_str().unwrap()])
        .collect::<Vec<_>>();
    let graphs = json!({"nodes":nodes,"roots":plan["roots"]});
    let mut files = HashMap::new();
    let mut images = HashMap::new();
    for k in list(&plan["images"])? {
        let id = text(k)?;
        let s = &assets[id]["surface"];
        let sha = text(&s["digest"])?;
        let (w, h, n) = (int(&s["width"])?, int(&s["height"])?, int(&s["levels"])?);
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid texture hash".into());
        }
        let file = root.join(format!("content/.registry/textures/{sha}-{w}x{h}-{n}.ktx2"));
        safe(&file)?;
        let bytes = fs::read(file)?;
        let digest = hash(&bytes)?;
        job.levels(s, Some(&digest))?;
        files.insert(id, json!({"sha256":digest}));
        images.insert(id, Arc::new(bytes));
    }
    let compiler = Graphs {
        assets: index,
        files: files.iter().map(|(&k, v)| (k, v)).collect(),
        clips,
        edits: HashMap::new(),
    };
    let mut textures = HashMap::new();
    for j in list(&plan["jobs"])? {
        let f = &catalog[text(&j["key"])?];
        let id = int(&f["material"])?;
        let a = &assets[text(&j["id"])?];
        let profile = &a["ir"]["profile"];
        let key = text(&j["image"])?;
        let image = images.get(key);
        let mut bytes = image.cloned();
        let mut info = json!({});
        if j["mode"] == "water" {
            let s = &assets[text(&profile["opacity"])?]["surface"];
            let raw = job.levels(s, None)?;
            let len = int(&s["width"])? as usize * int(&s["height"])? as usize * 4;
            let mask = raw.get(..len).ok_or("mask")?;
            if mask.is_empty() || !mask.chunks_exact(4).all(|p| p[3] == mask[3]) {
                return Err("Неоднородная маска воды".into());
            }
            info["program"] = json!({"kind":profile["kind"],"motion":profile["motion"],"tint":[0.35,0.85,1,mask[3] as f64/255.]});
        } else if j["mode"] == "graph" {
            let mut result = compiler.compile(job, a, false, true)?;
            let mut b = result["binding"].take();
            if b.is_null()
                || b["uvChannel"].as_u64().unwrap_or(0) != 0
                || !b["secondaryUV"].is_null()
                || !b["maskUV"].is_null()
            {
                return Err(format!("Граф BSP · {} · {result}", f["name"]).into());
            }
            let digest = text(&b["digest"])?;
            if result["generated"] == true {
                bytes = Some(Arc::new(job.file("map", digest, &[])?))
            }
            let data = bytes.as_ref().ok_or("missing BSP image")?;
            if hash(data)? != digest {
                return Err("Нет карты BSP".into());
            }
            b["ref"] = j["draw"].clone();
            b["size"] = json!(read(data, 20)?);
            info["binding"] = b;
        }
        let bytes = bytes.ok_or("Не подготовлена текстура BSP")?;
        let source = image.unwrap_or(&bytes);
        info["size"] = json!([read(source, 20)?, read(source, 24)?]);
        let t = Arc::new(Texture {
            info,
            bytes,
            source: assets[key]["surface"].clone(),
        });
        if !t.info["binding"].is_null() {
            textures.insert(int(&j["draw"])?, t.clone());
        }
        textures.insert(id, t);
    }
    for (k, v) in plan["content"].as_object().ok_or("plan")? {
        let f = &mut catalog[k];
        let t = &textures[&int(&f["material"])?].info;
        f["content"] = v.clone();
        f["size"] = t["size"].clone();
        if !t["program"].is_null() {
            f["program"] = t["program"].clone()
        }
        if !t["binding"].is_null() {
            f["defaultBinding"] = t["binding"].clone()
        }
    }
    Ok(Materials {
        revision: current,
        catalog,
        graphs,
        textures,
    })
}
