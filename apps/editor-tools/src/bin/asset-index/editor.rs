//! Editor requests use a per-command staging area. Only committed edits touch Content.
use l2_assets::{hash, safe, store};
use l2_export::{
    catalog::{editor_view, material_file, targets},
    content::compact_json,
};
use l2_materials::editor::order;
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};
pub(crate) mod scene;
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn text(v: &V) -> R<&str> {
    v.as_str().ok_or("Ожидается строка".into())
}
fn list(v: &V) -> R<&Vec<V>> {
    v.as_array().ok_or("Ожидается список".into())
}
fn num(v: &V) -> R<usize> {
    Ok(v.as_u64().ok_or("Ожидается число")?.try_into()?)
}
fn op(q: V) -> R<V> {
    Ok(serde_json::from_slice(&l2_materials::editor::process(
        &serde_json::to_vec(&q)?,
    )?)?)
}
fn flag(v: &V) -> bool {
    !v.is_null() && v != false
}
fn selected(v: &V, keys: &[&str]) -> V {
    let mut out = json!({});
    for &k in keys {
        if !v[k].is_null() {
            out[k] = v[k].clone()
        }
    }
    out
}
fn digest(s: &str) -> R<&str> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid digest".into());
    }
    Ok(s)
}
const CONFIG: &[u8] = include_bytes!("../../../../../scripts/terrain-reference.json");
pub(crate) struct Job<'a> {
    root: &'a Path,
    stage: &'a Path,
    folder: &'a Path,
}
impl<'a> Job<'a> {
    pub(crate) fn new(root: &'a Path, stage: &'a Path, folder: &'a Path) -> Self {
        Self {
            root,
            stage,
            folder,
        }
    }

    pub(crate) fn file(&self, op: &str, id: &str, data: &[u8]) -> R<Vec<u8>> {
        material_file(self.root, self.stage, self.folder, op, id, data)
    }
    fn state(&self) -> R<V> {
        Ok(serde_json::from_slice(&self.file("state", "-", CONFIG)?)?)
    }
    pub(crate) fn library(&self) -> R<V> {
        Ok(serde_json::from_slice(&self.file("library", "-", &[])?)?)
    }
    fn blob(&self, data: &[u8]) -> R<String> {
        // A BSP sandbox may be on a different volume from the mesh cache.
        if self.folder != self.root.join("content/.registry")
            && self.stage.parent() != Some(self.folder)
        {
            let temp = self.folder.join(self.stage.file_name().ok_or("stage")?);
            safe(&temp)?;
            fs::create_dir(&temp)?;
            let result = material_file(self.root, &temp, self.folder, "blob", "-", data);
            let _ = fs::remove_file(temp.join("write.tmp"));
            let _ = fs::remove_dir(temp);
            return Ok(String::from_utf8(result?)?);
        }
        Ok(String::from_utf8(self.file("blob", "-", data)?)?)
    }
    fn catalog(&self) -> R<V> {
        Ok(serde_json::from_slice(&editor_view(
            self.root,
            "editor-textures",
            "current",
        )?)?)
    }
    fn tree(&self) -> R<V> {
        let path = self.root.join("content/.registry/tree.json");
        safe(&path)?;
        if !path.try_exists()? {
            return Ok(json!({"rows":[]}));
        }
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
    pub(crate) fn levels(&self, s: &V, expected: Option<&str>) -> R<Vec<u8>> {
        if s["format"] == "G16" {
            return Err("Карта G16 не подходит для цветового входа".into());
        }
        let d = digest(text(&s["digest"])?)?;
        let w = num(&s["width"])?;
        let h = num(&s["height"])?;
        let n = s["levels"].as_u64().unwrap_or(1);
        let path = self
            .root
            .join(format!("content/.registry/textures/{d}-{w}x{h}-{n}.ktx2"));
        safe(&path)?;
        let data = fs::read(path)?;
        if let Some(key) = expected
            && hash(&data)? != key
        {
            return Err("Изменилась текстура".into());
        }
        let raw = texture(&[2, w as u32, h as u32, n as u32, 1, 0], &data)?;
        let authored = (0..n)
            .map(|i| (w >> i).max(1) * (h >> i).max(1) * 4)
            .sum::<usize>();
        if hash(raw.get(..authored).ok_or("levels")?)? != d {
            return Err("Изменились уровни текстуры".into());
        }
        Ok(raw)
    }
    fn image(&self, s: &V) -> R<String> {
        let pixels = self.levels(s, None)?;
        Ok(String::from_utf8(self.file(
            "image",
            "-",
            &packet(s, &pixels)?,
        )?)?)
    }
}
fn texture(words: &[u32], bytes: &[u8]) -> R<Vec<u8>> {
    let mut buf: Vec<_> = words.iter().flat_map(|n| n.to_le_bytes()).collect();
    buf.extend(bytes);
    Ok(l2_textures::stream::process(&buf)?)
}
fn packet(s: &V, pixels: &[u8]) -> R<Vec<u8>> {
    let (w, h) = (num(&s["width"])?, num(&s["height"])?);
    let mut out = (w as u32).to_le_bytes().to_vec();
    out.extend((h as u32).to_le_bytes());
    out.extend(pixels.get(..w * h * 4).ok_or("image size")?);
    Ok(out)
}
fn encode(
    nodes: &V,
    side: usize,
    i: usize,
    mut load: impl FnMut(&str) -> R<Vec<u8>>,
) -> R<Vec<u8>> {
    let plan = op(json!(["encodeMap", side, nodes, i]))?;
    let mut out = vec![];
    for (j, p) in list(&plan["packets"])?.iter().enumerate() {
        for v in list(p)? {
            out.push(u8::try_from(num(v)?)?)
        }
        if j > 0
            && let Some(key) = plan["images"][j - 1].as_str()
        {
            out.extend(load(key)?)
        }
        if out.len() > 64 << 20 {
            return Err("Лимит текстур 64 МиБ".into());
        }
    }
    Ok(out)
}
fn bake(
    side: usize,
    count: usize,
    layers: bool,
    mut generate: impl FnMut(usize) -> R<Vec<u8>>,
) -> R<(Vec<u8>, bool)> {
    if !(1..=256).contains(&count) || side > 4096 || side * side * count > 16 << 20 {
        return Err("Лимит текстур 64 МиБ".into());
    }
    let mut frames = vec![];
    let mut alpha = false;
    for i in 0..count {
        let data = generate(i)?;
        if data.len() < 8 {
            return Err("frame size".into());
        }
        let pixels = super::material_map::levels(data, side)?;
        if i == 0 || !layers {
            alpha |= pixels[..side * side * 4]
                .chunks_exact(4)
                .any(|p| p[3] != 255)
        }
        frames.push(pixels)
    }
    Ok((l2_textures::ktx2::encode(side, &frames, true)?, alpha))
}

fn signature(m: &V) -> R<String> {
    if m["profile"].is_null() {
        return Ok(text(&m["digest"])?.into());
    }
    let mut parts = vec![&m["digest"], &m["profile"], &m["normal"]];
    if let Some(clip) = m.get("animation").or_else(|| m.get("layers")) {
        parts.push(clip)
    }
    hash(compact_json(&json!(parts))?.as_bytes())
}
fn clip_rows<'a>(tree: &'a V, clip: &V) -> R<Vec<&'a V>> {
    let frames = list(&clip["frames"])?;
    if !(2..=256).contains(&frames.len()) {
        return Err("Нужно от 2 до 256 кадров".into());
    }
    let by_id: HashMap<_, _> = list(&tree["rows"])?
        .iter()
        .filter_map(|a| Some((a["id"].as_str()?, a)))
        .collect();
    let mut rows = vec![];
    for id in frames {
        rows.push(*by_id.get(text(id)?).ok_or("Не найден кадр")?)
    }
    let first = rows[0];
    if rows.iter().any(|r| {
        r["ext"] != ".ktx2"
            || r["format"] == "G16"
            || r["width"] != first["width"]
            || r["height"] != first["height"]
    }) || num(&first["width"])? * num(&first["height"])? * rows.len() > 16 << 20
    {
        return Err("Проверьте размеры кадров".into());
    }
    Ok(rows)
}
impl Job<'_> {
    fn from_content(&self, q: &V, state: &V) -> R<V> {
        let tree = self.tree()?;
        if let Some(id) = q["animation"].as_str() {
            let clip = list(&state["animations"])?
                .iter()
                .find(|c| c["id"] == id)
                .ok_or("Анимация не найдена")?;
            let mut result = selected(clip, &["fps", "loop", "loopStart"]);
            result["frames"] = json!(
                clip_rows(&tree, clip)?
                    .into_iter()
                    .map(|s| self.image(s))
                    .collect::<R<Vec<_>>>()?
            );
            return Ok(result);
        }
        let id = text(&q["asset"])?;
        if let Some(row) = list(&tree["rows"])?
            .iter()
            .find(|r| r["id"] == id && r["ext"] == ".ktx2" && r["digest"].is_string())
        {
            return Ok(json!({"image":self.image(row)?}));
        }
        let catalog = self.catalog()?;
        let row = list(&catalog["registry"]["assets"])?
            .iter()
            .find(|r| r["id"] == id && r["kind"] == "texture")
            .ok_or("Сначала подготовьте эту текстуру")?;
        Ok(json!({"image":self.image(&row["surface"])?}))
    }
    fn render(&self, action: &str, graph: &V) -> R<(V, Vec<u8>)> {
        let side = if action == "save" {
            num(&graph["size"])?
        } else {
            128
        };
        let c = op(json!(["lowerGraph", order(graph)?]))?;
        if c["missingUV"] == true {
            return Err("Разные UV пока недоступны".into());
        }
        let count = c["animation"]["count"].as_u64().unwrap_or(1) as usize;
        let total = count + c["extra"].as_array().map_or(0, Vec::len);
        if total * side * side > 16 << 20 {
            return Err("Массив больше 64 МиБ".into());
        }
        let layers = flag(&c["layers"]);
        let map = |nodes: &V, i| encode(nodes, side, i, |key| self.file("input", key, &[]));
        let frame = |i| {
            if i < count {
                map(&c["color"], i)
            } else {
                map(&c["extra"][i - count], 0)
            }
        };
        let normal = flag(&c["normal"]);
        if action == "preview" {
            let detail = if normal {
                l2_materials::render(&map(&c["normal"], 0)?)?
            } else {
                vec![]
            };
            let mut out = vec![];
            for i in 0..total {
                out.extend(l2_materials::render(&frame(i)?)?);
                if !layers {
                    out.extend(&detail)
                }
            }
            if layers {
                out.extend(detail)
            }
            return Ok((V::Null, out));
        }
        let (color, alpha) = bake(side, total, layers, frame)?;
        let detail = if normal {
            bake(side, 1, false, |_| map(&c["normal"], 0))?.0
        } else {
            vec![]
        };
        let mut entry = selected(
            &c,
            &[
                "profile",
                "animation",
                "layers",
                "maskUV",
                "secondaryUV",
                "uvChannel",
            ],
        );
        if entry["profile"][26].as_f64() == Some(-1.) {
            entry["profile"][26] = json!(if alpha { 2 } else { 0 })
        }
        entry["alpha"] = json!(alpha);
        let draft = action == "draft";
        let store = |bytes: &[u8]| if draft { hash(bytes) } else { self.blob(bytes) };
        entry["digest"] = json!(store(&color)?);
        if draft || flag(&entry["profile"]) {
            entry["normal"] = if normal {
                json!(store(&detail)?)
            } else {
                V::Null
            };
        }
        let key = if draft {
            entry["size"] = json!(side);
            let channels = selected(&entry, &["uvChannel", "secondaryUV", "maskUV"]);
            hash(
                compact_json(&json!([
                    "sample",
                    entry["digest"],
                    entry["normal"],
                    entry["profile"],
                    entry.get("animation").or_else(|| entry.get("layers")),
                    channels
                ]))?
                .as_bytes(),
            )?
        } else {
            signature(&entry)?
        };
        entry["ref"] = json!(u32::from_str_radix(&key[..7], 16)? + 0x10000000);
        if draft {
            let mut data = serde_json::to_vec(&json!([entry, color.len()]))?;
            data.push(b'\n');
            data.extend(color);
            data.extend(detail);
            return Ok((entry, data));
        }
        Ok((entry, vec![]))
    }

    fn change(&self, action: &str, q: &V, uuid: &str) -> R<Vec<u8>> {
        let mut state = self.library()?;
        if action == "asset" {
            return Ok(serde_json::to_vec(&self.from_content(q, &state)?)?);
        }
        if matches!(action, "preview" | "draft") {
            return Ok(self.render(action, &q["graph"])?.1);
        }
        if q["revision"] != state["revision"] {
            return Err("Библиотека изменилась".into());
        }
        let mut id = q.get("id").ok_or("id")?.clone();
        let main = self.folder == self.root.join("content/.registry");
        let mut clip_id = None;
        if action == "animation" {
            if !main {
                return Err("Изменение доступно в основной библиотеке".into());
            }
            let c = &q["clip"];
            let name = text(&c["name"])?;
            if name.trim().is_empty()
                || name.encode_utf16().count() > 70
                || !c["fps"]
                    .as_f64()
                    .is_some_and(|f| (0.01..=240.).contains(&f))
                || !c["loop"].is_boolean()
                || num(&c["loopStart"])? >= clip_rows(&self.tree()?, c)?.len()
            {
                return Err("Проверьте имя, FPS и начало цикла".into());
            }
            if state["animations"].is_null() {
                state["animations"] = json!([])
            }
            let clips = state["animations"].as_array_mut().ok_or("clips")?;
            let at = if id.is_null() {
                id = json!(format!("anim-{uuid}"));
                clips.push(json!({"entry":c["frames"][0]}));
                clips.len() - 1
            } else {
                clips
                    .iter()
                    .position(|a| a["id"] == id)
                    .ok_or("Анимация не найдена")?
            };
            let row = &mut clips[at];
            row["schema"] = json!(1);
            row["id"] = id.clone();
            row["edited"] = json!(true);
            row["name"] = json!(name.trim());
            for k in ["frames", "fps", "loop", "loopStart"] {
                row[k] = c[k].clone()
            }
            clip_id = Some(id)
        } else {
            let mut command = json!({"action":action,"id":id});
            let source = &q["source"];
            if !source.is_null() && action != "assign" {
                let cat = self.catalog()?;
                let a = list(&cat["registry"]["assets"])?
                    .iter()
                    .find(|a| a["kind"] == "material" && a["id"] == id)
                    .ok_or("Нет материала")?;
                if source["id"] != id
                    || source["hash"] != a["packageHash"]
                    || source["ref"] != a["ref"]
                {
                    return Err("Исходный материал изменился".into());
                }
                digest(text(&source["hash"])?)?;
                command["source"] = selected(source, &["id", "hash", "ref"]);
            }
            match action {
                "assign" => {
                    if id.is_null() {
                        command["id"] = json!("")
                    } else if text(&id)?.is_empty() {
                        return Err("id".into());
                    }
                    command["target"] = q["target"].clone()
                }
                "revert" => {}
                "save" => {
                    let items = list(&state["materials"])?;
                    let old = items.iter().find(|m| m["id"] == id);
                    if source.is_null() && !id.is_null() && old.is_none()
                        || !source.is_null() && q["graph"]["sourceId"] != id
                        || old.is_some_and(|m| m["source"] != command["source"])
                    {
                        return Err("Материал не совпадает с графом".into());
                    }
                    let (mut entry, _) = self.render("save", &q["graph"])?;
                    for m in items {
                        if m["ref"] == entry["ref"] && signature(m)? != signature(&entry)? {
                            return Err("Конфликт идентификаторов текстур".into());
                        }
                    }
                    if id.is_null() {
                        id = json!(uuid)
                    }
                    entry["id"] = id.clone();
                    entry["graph"] = q["graph"].clone();
                    entry["graph"]["name"] = json!(text(&q["graph"]["name"])?.trim());
                    if !source.is_null() {
                        entry["source"] = command["source"].clone()
                    }
                    command["entry"] = entry;
                    command["id"] = id
                }
                _ => return Err("unknown material operation".into()),
            }
            let keys = terrain_keys()?;
            state = op(json!(["edit", state, command, keys]))?;
            let bindings = targets(self.root, &state, &keys, false)?;
            if bindings
                .as_object()
                .ok_or("bindings")?
                .keys()
                .any(|k| k.starts_with("t:"))
            {
                super::terrain::validate(self.root, &bindings)?;
            }
            let mut models = None;
            for (key, b) in bindings.as_object().ok_or("bindings")? {
                let channel = ["uvChannel", "secondaryUV", "maskUV"]
                    .iter()
                    .filter_map(|&k| b[k].as_u64())
                    .max()
                    .unwrap_or(0);
                let vertex = vertex(b);
                if channel > 0 || vertex {
                    if models.is_none() {
                        models = Some(self.catalog()?)
                    }
                    let id = key
                        .strip_prefix("m:")
                        .and_then(|s| s.split(':').next())
                        .ok_or("Требуется модель")?;
                    let model = list(&models.as_ref().unwrap()["models"])?
                        .iter()
                        .find(|m| m["assetId"] == id)
                        .ok_or("Нет модели")?;
                    if channel >= model["uvSets"].as_u64().unwrap_or(1)
                        || vertex && model["game"]["colors"].is_null()
                    {
                        return Err("Проверьте UV и цвета вершин".into());
                    }
                }
            }
        }
        if self.library()?["revision"] != q["revision"] {
            return Err("Библиотека изменилась".into());
        }
        state["revision"] = json!(num(&state["revision"])? + 1);
        if main && action != "assign" {
            let input =
                json!({"layoutRequest":true,"pending":state,"animationsOnly":action=="animation"});
            l2_export::content::sync(
                self.root,
                self.stage,
                serde_json::to_vec(&input)?.as_slice(),
            )?;
        } else {
            self.file("commit", "-", &serde_json::to_vec(&state)?)?;
        }
        let mut reply = self.state()?;
        if let Some(id) = clip_id {
            reply["clipId"] = id
        }
        Ok(serde_json::to_vec(&reply)?)
    }
}
fn vertex(b: &V) -> bool {
    matches!(
        b["layers"][0].as_f64().map(|x| x as i32),
        Some(-4 | -7 | -10 | -15 | -16 | -17)
    )
}
pub(crate) fn terrain_keys() -> R<V> {
    let config: V = serde_json::from_slice(CONFIG)?;
    let mut keys = vec![];
    for (region, layers) in config.as_object().ok_or("terrain")? {
        for i in 0..list(layers)?.len() {
            keys.push(format!("t:{region}:{i}"))
        }
    }
    Ok(json!(keys))
}
pub fn run(
    root: &Path,
    stage: &Path,
    folder: &Path,
    action: &str,
    id: &str,
    data: &[u8],
) -> R<Vec<u8>> {
    let job = Job {
        root,
        stage,
        folder,
    };
    if matches!(action, "catalog" | "placements" | "decorate") {
        return job.scene(action, data);
    }
    job.change(action, &serde_json::from_slice(data)?, id)
}

/// One header per file, followed by exactly the declared payload.
pub fn release_static(root: &Path, stage: &Path) -> R<()> {
    use std::io::Write;
    let db = root.join("content/.registry");
    let job = Job::new(root, stage, &db);
    let snapshot: V = serde_json::from_slice(&job.scene("placements", &[])?)?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    l2_export::static_scene::stream(
        root,
        &snapshot,
        |op, id| job.file(op, id, &[]),
        |path, usage, bytes| {
            writeln!(out, "{path} {usage} {}", bytes.len())?;
            out.write_all(bytes)?;
            Ok(())
        },
    )?;
    out.flush()?;
    Ok(())
}

#[test]
fn layered_material_plan_writes_array_for_mesh_fx() -> R<()> {
    let plan = op(
        json!(["compileMap",{"layers":[-1.0,1.0,3.0,0.0],"color":[{}],"extra":[[{}],[{}]]},{},{}]),
    )?;
    let side = num(&plan["side"])?;
    let count = list(&plan["raw"])?.len();
    let (bytes, _) = bake(side, count, true, |i| {
        let mut raw = b"RAW1".to_vec();
        raw.extend((side as u32).to_le_bytes());
        raw.extend(vec![i as u8; l2_textures::ktx2::chain_size(side)?]);
        Ok(raw)
    })?;
    assert_eq!(u32::from_le_bytes(bytes[32..36].try_into()?), 3);
    Ok(())
}
