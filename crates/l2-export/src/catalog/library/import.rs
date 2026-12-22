//! Resolve selected meshes or missing images against one immutable registry revision.
use super::*;
use l2_materials::editor::{batch_graph, batch_sources, finish_batch, surface, surface_context};

mod attributes;
mod transport;
pub use attributes::import_attributes;

fn filename(s: &V) -> R<String> {
    let d = text(&s["digest"])?;
    if d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid texture digest".into());
    }
    let suffix = if s["format"] == "G16" { "-g16" } else { "" };
    Ok(format!(
        "{}-{}x{}-{}{suffix}.ktx2",
        d,
        number(&s["width"])?,
        number(&s["height"])?,
        s["levels"].as_u64().unwrap_or(1)
    ))
}
fn stage_image(stage: &Path, r: &V, pixels: &[u8], dependency: Option<V>) -> R<V> {
    let mut s = json!({"type":"texture","format":r["format"],"width":r["width"],"height":r["height"],"levels":r["levels"],"digest":hash(pixels)?});
    if let Some(p) = dependency {
        if s["format"] != "P8" {
            return Err("unexpected external palette".into());
        }
        s["palette"] = p;
    }
    let g16 = s["format"] == "G16";
    if !g16 && pixels.chunks_exact(4).any(|p| p[3] != 255) {
        s["hasAlpha"] = json!(true)
    }
    let size = |k: &str| number(&s[k]).map(|x| x as u32);
    let bytes = transform(
        &[
            0,
            size("width")?,
            size("height")?,
            size("levels")?,
            1,
            if g16 { 2 } else { 0 },
        ],
        pixels,
    )?;
    store(stage, &stage.join(filename(&s)?), &bytes, false)?;
    Ok(s)
}
fn slots(root: &Path, a: &V) -> R<Vec<usize>> {
    let m = &a["working"];
    let digest = text(&m["digest"])?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid model digest".into());
    }
    let data = read(&root.join(format!("content/.registry/meshes/{digest}.glb")))?;
    if hash(&data)? != digest {
        return Err("GLB digest mismatch".into());
    }
    let (doc, bin) = glb(&data)?;
    rebuild::profile(&data, &doc, bin, m)?;
    array(&doc["meshes"][0]["primitives"])?
        .iter()
        .map(|p| number(&p["extras"]["sourceSlot"]))
        .collect()
}
fn update_outputs(
    root: &Path,
    stage: &Path,
    assets: &V,
    outputs: &mut HashMap<String, V>,
) -> R<usize> {
    let rows = assets.as_object().ok_or("assets")?;
    let by_id = rows.iter().map(|(id, a)| (id.as_str(), a)).collect();
    let mut input = vec![];
    let mut count = 0;
    for (id, a) in rows {
        let s = &a["surface"];
        if a["kind"] == "mesh" || s.is_null() || outputs.contains_key(id) {
            continue;
        }
        count += 1;
        if s["type"] == "texture" {
            outputs.insert(id.clone(), texture(root, s)?);
            continue;
        }
        validate(a, &by_id)?;
        let mut desc = json!({"schema":1});
        for (k, v) in s.as_object().ok_or("invalid material")? {
            desc[k] = v.clone()
        }
        serde_json::to_writer(
            &mut input,
            &json!({"id":id,"kind":"material","descriptor":desc.to_string()}),
        )?;
        input.push(b'\n');
    }
    if !input.is_empty() {
        let files: Vec<(String, V)> =
            serde_json::from_str(&rebuild_assets(root, stage, &input[..])?)?;
        outputs.extend(files);
    }
    Ok(count)
}

#[derive(Clone, Copy)]
pub enum Selection<'a> {
    All,
    One(&'a str),
    Images,
}
pub fn import_batch(
    root: &Path,
    client: &Path,
    stage: &Path,
    rev: &str,
    mode: Selection<'_>,
) -> R<V> {
    let initial = pointer(root)?;
    if history(initial.as_deref())?["current"] != rev {
        return Err("Версия изменилась".into());
    }
    let images = matches!(mode, Selection::Images);
    let mut outputs: HashMap<String, V>;
    let (mut state, cache, mut pending) = if images {
        let mut doc: V = serde_json::from_slice(&read_catalog(root, "inputs", rev)?)?;
        outputs = HashMap::new();
        for entry in array(&doc[1])? {
            if entry["file"].is_string() {
                outputs.insert(text(&entry["id"])?.to_owned(), entry.clone());
            }
        }
        (doc[0].take(), V::Null, vec![])
    } else {
        let mut doc: V = serde_json::from_slice(&batch(root, rev)?)?;
        outputs = serde_json::from_value(doc[1].take())?;
        (
            doc[0].take(),
            doc[2].take(),
            serde_json::from_value::<Vec<String>>(doc[3].take())?,
        )
    };
    let models = if images {
        vec![]
    } else {
        array(&state["imports"]["staticMesh"]["models"])?.clone()
    };
    if let Selection::One(id) = mode {
        if !models.iter().any(|m| m == id) {
            return Err("Выберите модель текущей версии".into());
        }
        pending = vec![id.to_owned()];
    }
    let dir = root.join("content/.registry/textures");
    let mut assets = json!({});
    let mut missing = vec![];
    let mut resources = json!({});
    let mut targets = HashSet::new();
    for mut a in serde_json::from_value::<Vec<V>>(state["assets"].take())? {
        let id = text(&a["id"])?.to_owned();
        if images
            && a["kind"] == "texture"
            && (a["surface"].is_null() || !dir.join(filename(&a["surface"])?).try_exists()?)
        {
            missing.push(id.clone())
        }
        let cached = if matches!(mode, Selection::All) {
            cache[&id].as_u64().unwrap_or(0)
        } else {
            0
        };
        if cached == 2 {
            a["surface"]["hasAlpha"] = json!(true)
        }
        if cached > 0 {
            resources[&id] =
                json!({"kind":a["kind"],"cached":true,"staged":false,"surface":a["surface"]})
        }
        a["cached"] = json!(cached);
        assets[&id] = a;
    }

    for model in &models {
        let id = text(model)?;
        if !images && matches!(mode, Selection::All) || pending.iter().any(|x| x == id) {
            for l in array(&assets[id]["links"])? {
                if let Some(t) = l["targetId"].as_str() {
                    targets.insert(t.to_owned());
                }
            }
        }
    }
    let mut rows = vec![];
    let mut indices = HashMap::new();
    for id in &pending {
        let a = &assets[id];
        let slots = slots(root, a)?;
        let links = slots
            .iter()
            .map(|&i| a["links"][i].clone())
            .collect::<Vec<_>>();
        rows.push(json!([id, links]));
        indices.insert(id.clone(), slots);
    }
    let mut requested = HashSet::new();
    let mut rejected = vec![];
    let mut accepted = HashSet::new();
    let mut decoded = 0;
    if !rows.is_empty() || !missing.is_empty() {
        let mut q = V::Array(vec![V::Null, assets, V::Array(rows), json!(missing)]);
        let graph = batch_graph(&q)?;
        assets = q[1].take();
        rows = serde_json::from_value(q[2].take())?;
        let mut active = String::new();
        let mut dep = None;
        transport::run(text(&graph["plan"])?, |msg, pixels| {
            if let Some(key) = msg["package"].as_str() {
                if !requested.insert(key.to_owned()) || dep.is_some() {
                    return Err("invalid package".into());
                }
                active = key.to_owned();
                let a = &assets[text(&graph["packages"][key])?];
                eprintln!(
                    "Пакет {} из {} · {}",
                    requested.len(),
                    msg["total"],
                    text(&a["file"])?
                );
                return transport::load(client, a);
            }
            if let Some(path) = msg["palette"].as_str() {
                let stem = path.split('.').next().ok_or("palette")?;
                let mut matches = assets.as_object().unwrap().values().filter(|a| {
                    a["file"].as_str().is_some_and(|f| {
                        Path::new(f)
                            .file_stem()
                            .and_then(|x| x.to_str())
                            .is_some_and(|x| x.eq_ignore_ascii_case(stem))
                    })
                });
                let a = matches.next().ok_or("missing palette")?;
                if !images || dep.is_some() || matches.any(|b| b["file"] != a["file"]) {
                    return Err("ambiguous palette".into());
                }
                dep = Some(json!({"file":a["file"],"packageHash":a["packageHash"],"path":path}));
                return transport::load(client, a);
            }
            if let Some(id) = msg["model"].as_str() {
                if !indices.contains_key(id) {
                    return Err("unexpected model".into());
                }
                if msg["error"].is_string() {
                    let input = &assets[msg["asset"].as_str().unwrap_or("")]["path"];
                    rejected.push(json!({"id":id,"asset":msg["asset"],"reason":msg["error"],"path":assets[id]["path"],"input":input}));
                } else {
                    accepted.insert(id.to_owned());
                }
                return Ok(vec![]);
            }

            let id = text(&msg["asset"])?;
            let a = &assets[id];
            let r = &msg["record"];
            if a["packageHash"] != active
                || a["ref"] != r["ref"]
                || a["path"] != r["path"]
                || !resources[id].is_null()
            {
                return Err("source mismatch".into());
            }
            let s = if r["type"] == "texture" && a["kind"] == "texture" && !pixels.is_empty() {
                stage_image(stage, r, pixels, dep.take())?
            } else {
                let mut s = surface(a, r, &surface_context(a, &assets))?;
                normalize_fade(&mut s);
                s
            };
            resources[id] = json!({"kind":a["kind"],"cached":false,"staged":true,"surface":s});
            decoded += 1;
            Ok(vec![])
        })?;
        if dep.is_some()
            || accepted.len() + rejected.len() != pending.len()
            || images && decoded != missing.len()
        {
            return Err("incomplete import".into());
        }
    }
    if matches!(mode, Selection::One(_)) && !rejected.is_empty() {
        return Err(rejected[0].to_string().into());
    }
    if !images {
        let mut q = V::Array(vec![V::Null, assets, json!(targets), json!(requested)]);
        let ids = batch_sources(&q)?;
        assets = q[1].take();
        for id in array(&ids)? {
            transport::load(client, &assets[text(id)?])?;
        }
    }
    rows.retain(|row| row[0].as_str().is_some_and(|id| accepted.contains(id)));
    let used = if images {
        json!(missing)
    } else {
        finish_batch(&json!([null, rows, resources]))?
    };
    for id in &accepted {
        let mesh = assets[id].as_object_mut().ok_or("mesh")?;
        let working = mesh.shift_remove("working").ok_or("model")?;
        mesh.insert("surface".into(), json!({"slots":indices[id]}));
        mesh.insert("working".into(), working);
    }
    for id in array(&used)? {
        let key = text(id)?;
        let s = resources[key]["surface"].take();
        if s["type"] == "texture" {
            let name = filename(&s)?;
            let old = &assets[key]["surface"];
            if images && !old.is_null() && old["digest"] != s["digest"] {
                return Err("Данные оригинального клиента изменились".into());
            }
            store(stage, &dir.join(&name), &read(&stage.join(name))?, false)?;
        }
        outputs.remove(key);
        assets[key]["surface"] = s;
    }
    let added = if images {
        missing.len()
    } else {
        accepted.len()
    };
    let built = if !images || added > 0 {
        update_outputs(root, stage, &assets, &mut outputs)?
    } else {
        0
    };
    if pointer(root)? != initial {
        return Err("Версия изменилась".into());
    }
    let current = if added > 0 {
        let mut list = vec![];
        for (_, mut a) in std::mem::take(assets.as_object_mut().unwrap()) {
            a.as_object_mut().unwrap().shift_remove("cached");
            list.push(a);
        }
        l2_assets::publish(
            root,
            stage,
            list,
            state["imports"].take(),
            &outputs,
            initial,
            || Ok(()),
        )?
    } else {
        rev.to_owned()
    };
    Ok(
        json!({"revision":current,"total":models.len(),"ready":models.len()-pending.len(),"added":added,"packages":requested.len(),"decoded":decoded,"built":built,"rejected":rejected}),
    )
}

pub fn animation_report(
    root: &Path,
    client: &Path,
    revision: &str,
    old: &V,
    compare: impl Fn(&str, &str) -> std::cmp::Ordering,
) -> R<(V, V)> {
    let mut keys = vec![];
    let mut clips = vec![];
    let mut report = V::Null;
    transport::scan(root, revision, |msg, _| {
        if msg["file"].is_string() {
            return transport::load(client, &msg);
        }
        if let Some(key) = msg.get("key") {
            keys.push(key.clone())
        } else if msg["sort"] == keys.len() {
            let mut order: Vec<_> = (0..keys.len()).collect();
            order.sort_by(|&i, &j| {
                let a = &keys[i];
                let b = &keys[j];
                b[0].as_bool()
                    .cmp(&a[0].as_bool())
                    .then_with(|| {
                        compare(
                            a[1].as_str().unwrap_or_default(),
                            b[1].as_str().unwrap_or_default(),
                        )
                    })
                    .then_with(|| a[2].as_str().cmp(&b[2].as_str()))
            });
            return Ok(serde_json::to_vec(&(order, old))?);
        } else if let Some(clip) = msg.get("clip") {
            clips.push(clip.clone())
        } else if msg["report"]["revision"] == revision {
            report = msg["report"].clone()
        } else {
            return Err("invalid animation message".into());
        }
        Ok(vec![])
    })?;
    if report.is_null() {
        return Err("missing animation report".into());
    }
    Ok((V::Array(clips), report))
}
