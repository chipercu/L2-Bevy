//! Editor operations for material graphs, supplemental attributes and bindings.
mod compile;
mod finish;
pub use finish::finish as finish_batch;
pub use import::{batch as batch_graph, context as surface_context, sources as batch_sources};
mod frame;
mod graph;
mod import;
mod packet;
mod source;
use serde_json::{Value as V, json};
use std::io::{self, Error};
type R<T> = io::Result<T>;
fn invalid() -> Error {
    Error::other("Неверные данные материала")
}
fn list(v: &V) -> R<&[V]> {
    v.as_array().map(Vec::as_slice).ok_or_else(invalid)
}
fn text(v: &V) -> R<&str> {
    v.as_str().ok_or_else(invalid)
}
fn field<'a>(a: &'a V, key: &str) -> R<&'a V> {
    let mut values = a["ir"]["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["name"] == key);
    let value = values.next().map(|v| &v["value"]).unwrap_or(&V::Null);
    if values.next().is_some() {
        return Err(Error::other(format!("Повтор свойства {key}")));
    }
    Ok(value)
}
fn edge<'a>(a: &'a V, key: &str) -> &'a V {
    a["links"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|l| l["property"] == key)
        .unwrap_or(&V::Null)
}
fn input(a: &V, g: &V) -> R<V> {
    let source = edge(
        a,
        if a["classPath"] == "Engine.FinalBlend" {
            "Material"
        } else {
            "Diffuse"
        },
    );
    let target = &g["target"];
    if target["classPath"] == "Engine.Texture" {
        return Ok(json!({"ref":source["ref"],"texture":target["id"]}));
    }
    if a["classPath"] != "Engine.Shader"
        || field(a, "OutputBlending")? != 3
        || target["classPath"] != "Engine.Combiner"
        || target["ir"]["status"] != "linked"
        || field(target, "CombineOperation")? != 2
        || field(target, "Modulate2X")? != true
        || list(&target["links"])?.len() != 2
        || target["packageHash"] != a["packageHash"]
    {
        return Ok(V::Null);
    }
    let base = &g["base"];
    let fade = &g["fade"];
    if base["classPath"] != "Engine.Texture"
        || fade["classPath"] != "Engine.FadeColor"
        || fade["packageHash"] != a["packageHash"]
        || fade["ir"]["status"] != "linked"
        || field(fade, "ColorFadeType")? != 1
    {
        return Ok(V::Null);
    }
    let Some(period) = field(fade, "FadePeriod")?
        .as_f64()
        .filter(|x| (0.02..=360.).contains(x))
    else {
        return Ok(V::Null);
    };
    let Some(phase) = field(fade, "FadePhase")?
        .as_f64()
        .filter(|x| x.abs() <= 64.)
    else {
        return Ok(V::Null);
    };
    let mut tint = vec![];
    for (key, last) in [("Color1", 1. / period), ("Color2", phase)] {
        let color = list(field(fade, key)?)?;
        if color.len() != 4 || color.iter().any(|v| v.as_u64().is_none_or(|x| x > 255)) {
            return Err(Error::other("Цвет FadeColor"));
        }
        for v in color[..3].iter().rev() {
            tint.push(v.as_f64().unwrap() / 255.)
        }
        tint.push(last);
    }
    Ok(json!({"ref":source["ref"],"texture":base["id"],"fade":tint}))
}
pub fn surface(a: &V, r: &V, g: &V) -> R<V> {
    let ty = text(&r["type"])?;
    let links = list(&a["links"])?;
    let deps = list(&a["dependencies"])?;
    let two = r
        .get("twoSided")
        .is_some_and(|v| v.is_null() || v.is_boolean());
    if ty == "layerPreview" {
        let source = input(a, g)?;
        let blend = field(a, "OutputBlending")?;
        let opacity = edge(a, "Opacity");
        let mode = if blend == 1 || field(a, "AlphaTest")? == true {
            "cutout"
        } else if blend == 3 || blend == 5 {
            "glow"
        } else if !opacity.is_null() {
            "blend"
        } else {
            "opaque"
        };
        if a["classPath"] != "Engine.Shader"
            || source.is_null()
            || source["ref"] != r["textureRef"]
            || r["mode"] != mode
            || !opacity.is_null() && opacity["targetId"] != edge(a, "Diffuse")["targetId"]
            || mode != "glow" && !source["fade"].is_null()
        {
            return Err(Error::other("Изменились входы слоя"));
        }
        let mut out = json!({"type":ty,"texture":source["texture"],"mode":mode});
        if !source["fade"].is_null() {
            out["fade"] = source["fade"].clone()
        }
        return Ok(out);
    }
    if ty == "finalBlend" {
        let mode = match r["frame"].as_u64() {
            Some(0) => "opaque",
            Some(2) => "alpha",
            Some(8) => "add",
            _ => return Err(Error::other("Неподдерживаемый FinalBlend")),
        };
        if a["classPath"] != "Engine.FinalBlend"
            || links.len() != 1
            || links[0]["property"] != "Material"
            || !links[0]["targetId"].is_string()
            || links[0]["ref"] != r["textureRef"]
            || deps.len() != 1
            || deps[0] != links[0]["targetId"]
            || !two
            || r["mode"] != mode
        {
            return Err(Error::other("Неподдерживаемый FinalBlend"));
        }
        return Ok(
            json!({"type":ty,"texture":deps[0],"frame":r["frame"],"mode":mode,"twoSided":r["twoSided"]}),
        );
    }
    let expected = match ty {
        "mask" | "opacityPreview" => "Diffuse,Opacity",
        "diffusePreview" => "Diffuse",
        "litDiffusePreview" => "Diffuse,SelfIllumination,SelfIlluminationMask",
        _ => return Err(invalid()),
    };
    let mut props = links
        .iter()
        .map(|l| text(&l["property"]))
        .collect::<R<Vec<_>>>()?;
    props.sort();
    if a["kind"] != "material"
        || a["classPath"] != "Engine.Shader"
        || deps.len() != 1
        || !deps[0].is_string()
        || props.join(",") != expected
        || links
            .iter()
            .any(|l| l["targetId"] != deps[0] || l["ref"] != r["textureRef"])
    {
        return Err(Error::other("Не совпадают входы материала"));
    }
    if ty == "mask" {
        if r["doubleSided"] != true || r["alphaRef"].as_u64().is_none_or(|x| x > 255) {
            return Err(invalid());
        }
        return Ok(
            json!({"type":ty,"texture":deps[0],"alphaRef":r["alphaRef"],"doubleSided":true}),
        );
    }
    if !two
        || !r
            .get("outputBlending")
            .is_some_and(|v| v.is_null() || v == 1)
    {
        return Err(invalid());
    }
    Ok(
        json!({"type":ty,"texture":deps[0],"outputBlending":r["outputBlending"],"twoSided":r["twoSided"]}),
    )
}
fn hex(v: &V, n: usize) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == n
            && s.bytes()
                .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase())
    })
}
pub fn attributes(entries: &V, doc: &V, flags: &V, revision: &V) -> R<V> {
    for d in [doc, flags] {
        if !d.is_null() && (d["schema"] != 1 || d["revision"] != *revision) {
            return Err(invalid());
        }
    }
    let mut billboards = std::collections::HashSet::new();
    if !flags.is_null() {
        for id in list(&flags["ids"])? {
            if !billboards.insert(text(id)?) {
                return Err(invalid());
            }
        }
    }
    let mut out = json!({});
    for a in list(entries)? {
        let id = text(&a["id"])?;
        if a["kind"] == "mesh" && billboards.remove(id) {
            if a["billboard"] == false {
                return Err(invalid());
            }
            out[id] = json!({"billboard":true});
        }
        let fx = &doc["procedural"][id];
        let (steps, cube) = (&doc["sequences"][id], &doc["cubes"][id]);
        let mut links = vec![];
        match a["classPath"].as_str() {
            Some("Engine.Cubemap") if !cube.is_null() => {
                if list(cube)?.len() != 6 {
                    return Err(invalid());
                }
                for (i, v) in list(cube)?.iter().enumerate() {
                    links.push(json!({"property":format!("Face{i}"),"targetId":v,"status":"local"}))
                }
            }
            Some("Engine.MaterialSequence") if !steps.is_null() => {
                if !(2..=4).contains(&list(steps)?.len()) {
                    return Err(invalid());
                }
                for (i, v) in list(steps)?.iter().enumerate() {
                    let mut link = v.clone();
                    if !link.is_object() {
                        return Err(invalid());
                    }
                    link["property"] = json!(format!("Step{i}"));
                    link["status"] = json!("local");
                    links.push(link)
                }
            }
            Some("Fire.FireTexture") if !fx.is_null() => {
                if !hex(&fx["ramp"], 2048) {
                    return Err(invalid());
                }
                out[id] = json!({"procedural":fx});
                continue;
            }
            Some("Fire.WetTexture") if !fx.is_null() => links
                .push(json!({"property":"SourceTexture","targetId":fx["source"],"status":"local"})),
            _ => continue,
        }
        let mut deps = vec![];
        for link in &links {
            let target = &link["targetId"];
            if !hex(target, 16) {
                return Err(invalid());
            }
            if !deps.contains(target) {
                deps.push(target.clone())
            }
        }
        if a["classPath"] == "Engine.Cubemap" {
            let mut order = deps.clone();
            order.push(json!(id));
            out[id] = json!({"kind":"material","links":links,"dependencies":deps,"ir":{"op":"cube","status":"linked","order":order}});
        } else {
            out[id] = json!({"links":links,"dependencies":deps});
        }
    }
    if !billboards.is_empty() {
        return Err(invalid());
    }
    Ok(out)
}
fn valid_target(key: &str, terrain: &V) -> R<bool> {
    let digits = |s: &str| !s.is_empty() && s.len() <= 7 && s.bytes().all(|x| x.is_ascii_digit());
    Ok(if let Some(key) = key.strip_prefix("b:") {
        key.split_once('/')
            .is_some_and(|(a, b)| digits(a) && digits(b))
    } else if let Some(key) = key.strip_prefix("m:") {
        key.split_once(':').is_some_and(|(id, slot)| {
            hex(&json!(id), 16)
                && slot
                    .parse::<usize>()
                    .is_ok_and(|n| n <= 1023 && n.to_string() == slot)
        })
    } else {
        list(terrain)?.iter().any(|s| s == key)
    })
}
pub fn assignments(state: &V, terrain: &V) -> R<V> {
    let mut out = json!({});
    let mut by_id = std::collections::HashMap::new();
    for m in list(&state["materials"])? {
        by_id.insert(text(&m["id"])?, m);
    }
    for (key, id) in state["bindings"].as_object().ok_or_else(invalid)? {
        let m = by_id.get(text(id)?).ok_or_else(invalid)?;
        if !valid_target(key, terrain)? || !hex(&m["digest"], 64) {
            return Err(invalid());
        }
        let mut target = json!({"id":id,"digest":m["digest"],"ref":m["ref"],"size":m["graph"]["size"],"alpha":m["alpha"]});
        for k in [
            "maskUV",
            "secondaryUV",
            "uvChannel",
            "layers",
            "animation",
            "profile",
        ] {
            if !m[k].is_null() && !(k == "uvChannel" && m[k] == 0) {
                target[k] = m[k].clone()
            }
        }
        if !m["profile"].is_null() && m.get("normal").is_some() {
            target["normal"] = m["normal"].clone()
        }
        out[key] = target;
    }
    Ok(out)
}
fn edit(mut state: V, command: &V, terrain: &V) -> R<V> {
    let id = text(&command["id"])?;
    let items = list(&state["materials"])?;
    let index = items.iter().position(|m| m["id"] == id);
    let vertex = |m: &V| {
        matches!(
            m["layers"][0].as_i64(),
            Some(-4 | -7 | -10 | -15 | -16 | -17)
        )
    };
    match text(&command["action"])? {
        "revert" => {
            let i = index.ok_or_else(invalid)?;
            let src = &items[i]["source"];
            if src.is_null()
                || src["hash"] != command["source"]["hash"]
                || src["ref"] != command["source"]["ref"]
                || command["source"]["id"] != id
            {
                return Err(Error::other("Нет правки этого материала"));
            }
            state["materials"]
                .as_array_mut()
                .ok_or_else(invalid)?
                .remove(i);
            state["bindings"]
                .as_object_mut()
                .ok_or_else(invalid)?
                .retain(|_, v| v != id);
            if state["selected"] == id {
                state
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .remove("selected");
            }
        }
        "assign" => {
            let key = text(&command["target"])?;
            if !valid_target(key, terrain)? {
                return Err(Error::other("Выберите грань, слой или слот модели"));
            }
            if id.is_empty() {
                state["bindings"]
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .remove(key);
            } else {
                let item =
                    &items[index.ok_or_else(|| Error::other("Сначала сохраните материал"))?];
                if !item["source"].is_null() && item["source"]["id"] != id {
                    return Err(invalid());
                }
                if key.starts_with("b:") && vertex(item) {
                    return Err(Error::other("VertexColor требует модель с цветом вершин"));
                }
                state["bindings"][key] = json!(id);
            }
        }
        "save" => {
            let entry = &command["entry"];
            if entry["id"] != id || !hex(&entry["digest"], 64) {
                return Err(invalid());
            }
            if index.is_none() && items.len() >= 512 {
                return Err(Error::other("Лимит библиотеки"));
            }
            if entry["source"].is_null() {
                let name = text(&entry["graph"]["name"])?.to_lowercase();
                if items.iter().any(|m| {
                    m["source"].is_null()
                        && m["id"] != id
                        && m["graph"]["name"]
                            .as_str()
                            .is_some_and(|n| n.to_lowercase() == name)
                }) {
                    return Err(Error::other("Такое имя уже занято"));
                }
            }
            if vertex(entry)
                && state["bindings"]
                    .as_object()
                    .ok_or_else(invalid)?
                    .iter()
                    .any(|(k, v)| k.starts_with("b:") && v == id)
            {
                return Err(Error::other("Сначала отвяжите материал от BSP"));
            }
            let materials = state["materials"].as_array_mut().ok_or_else(invalid)?;
            if let Some(i) = index {
                materials[i] = entry.clone()
            } else {
                materials.insert(0, entry.clone())
            }
            state["selected"] = json!(id);
        }
        _ => return Err(invalid()),
    }
    Ok(state)
}

mod slots;
mod validate;
pub use slots::bindings as catalog_bindings;
pub use validate::order;
pub fn process(bytes: &[u8]) -> R<Vec<u8>> {
    let q: V = serde_json::from_slice(bytes)?;
    let out = match text(&q[0])? {
        "batchGraph" => import::batch(&q)?,
        "selectedGraph" => import::selected(&q)?,
        "resolveSurface" => import::resolve(&q)?,
        "compileMap" => compile::plan(&q)?,
        "batchSources" => import::sources(&q)?,
        "finishBatch" => finish::finish(&q)?,
        "sourceGraph" => source::build(&q)?,
        "lowerGraph" => graph::lower(&q[1])?,
        "encodeMap" => frame::encode(&q)?,
        "catalogBindings" => slots::bindings(&q[1])?,
        "meshSlots" => slots::slots(&q[1])?,
        "surface" => surface(&q[1], &q[2], &q[3])?,
        "input" => input(&q[1], &q[2])?,
        "attributes" => attributes(&q[1], &q[2], &q[3], &q[4])?,
        "assignments" => assignments(&q[1], &q[2])?,
        "edit" => edit(q[1].clone(), &q[2], &q[3])?,
        cmd @ ("ramp" | "sequence" | "effects") => {
            use l2_ue2::material_attributes as ma;
            let names: Vec<String> = serde_json::from_value(q[1].clone())?;
            let hex = text(&q[2])?;
            if !hex.is_ascii() || hex.len() % 2 != 0 {
                return Err(invalid());
            }
            let data = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| invalid()))
                .collect::<R<Vec<_>>>()?;
            match cmd {
                "ramp" => json!(
                    ma::ramp(&data, &names)
                        .map_err(Error::other)?
                        .map(|v| v.iter().map(|x| format!("{x:02x}")).collect::<String>())
                ),
                "sequence" => json!(
                    ma::sequence(&data, &names)
                        .map_err(Error::other)?
                        .into_iter()
                        .map(|(id, t, action)| (id, t as f64, action))
                        .collect::<Vec<_>>()
                ),
                _ => json!(ma::effects(&data, &names).map_err(Error::other)?),
            }
        }
        _ => return Err(invalid()),
    };
    Ok(serde_json::to_vec(&out)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revert_requires_same_source_and_unbinds_only_that_edit() {
        let source = json!({"id":"a","hash":"old","ref":8});
        let state = json!({"selected":"a","materials":[{"id":"a","source":source},{"id":"b"}],"bindings":{"b:1/2":"a","b:2/3":"b"}});
        let mut cmd = json!({"action":"revert","id":"a","source":source});
        let next = edit(state.clone(), &cmd, &json!([])).unwrap();
        assert_eq!(
            next,
            json!({"materials":[{"id":"b"}],"bindings":{"b:2/3":"b"}})
        );
        cmd["source"]["ref"] = json!(9);
        assert!(edit(state, &cmd, &json!([])).is_err());
    }
    #[test]
    fn reject_invalid_attributes_and_vertex_only_bsp_bindings() {
        let assets = json!([{"id":"a","classPath":"Engine.Cubemap"}]);
        let doc = json!({"schema":1,"revision":"r","cubes":{"a":["x"]}});
        assert!(attributes(&assets, &doc, &V::Null, &json!("r")).is_err());
        let state = json!({"materials":[{"id":"a","layers":[-4]}],"bindings":{}});
        let cmd = json!({"action":"assign","id":"a","target":"b:2/3"});
        assert!(edit(state, &cmd, &json!([])).is_err());
    }
}

/// Resolve UV requirements from original source links only. Synthetic image
/// identifiers let the graph compiler operate without baking or editing assets.
pub fn audit_channel(assets: &std::collections::HashMap<String, V>, root: &str) -> R<V> {
    let mut selected = json!({});
    let mut todo = vec![root];
    while let Some(id) = todo.pop() {
        if !selected[id].is_null() {
            continue;
        }
        let Some(a) = assets.get(id) else { continue };
        let mut row = a.clone();
        if row["links"].is_null() {
            row["links"] = json!([])
        }
        if let Some(y) = row["ir"]["tags"]
            .as_array()
            .and_then(|tags| tags.iter().find(|t| t["name"] == "PanDirection"))
            .and_then(|t| t["value"][1].as_f64())
        {
            let rad = y * std::f64::consts::PI / 32768.;
            row["direction"] = json!([rad.cos(), rad.sin()]);
        }
        if a["kind"] == "texture" {
            row["sample"] = json!({"image":id.repeat(4)})
        } else {
            for link in a["links"].as_array().into_iter().flatten() {
                if let Some(next) = link["targetId"].as_str() {
                    todo.push(next)
                }
            }
        }
        selected[id] = row;
    }
    let graph = source::build(&V::Array(vec![V::Null, selected, json!(root)]))?;
    let c = graph::lower(&order(&graph)?).map_err(|e|{
 // The standalone report uses the labels from the graph editor.
 match e.to_string().as_str(){
 "environment · подключите после смешивания, перед выходом"=>Error::other("TexEnvMap · 2D · подключите после смешивания, перед выходом"),
 "Неверный порядок преобразований материала"=>Error::other("Порядок к выходу · TexScaler → TexRotator → TexOscillator → TexPanner → TexEnvMap · 2D → Combiner · слой → Shader · Specular → TexEnvMap · прозрачность → FadeColor → Normal Map → Shader → Emissive → FinalBlend"),
 _=>e
 }
 })?;
    if c.get("missingUV").is_some() {
        return Ok(json!("unknown"));
    }
    Ok(json!(
        ["uvChannel", "secondaryUV", "maskUV"]
            .iter()
            .filter_map(|&k| c[k].as_u64())
            .max()
            .unwrap_or_default()
    ))
}
