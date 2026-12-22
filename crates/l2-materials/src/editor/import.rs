//! Resolve material inputs against one immutable snapshot for both import paths.
use super::*;
use std::collections::HashSet;
pub(super) fn direct(a: &V) -> R<&str> {
    if field(a, "bMasked")? == true && field(a, "bAlphaTexture")? != true {
        return Ok("cutout");
    }
    Ok(a["ir"]["direct"].as_str().unwrap_or("unresolved"))
}
fn get<'a>(assets: &'a V, id: &V) -> &'a V {
    id.as_str()
        .and_then(|key| assets.get(key))
        .unwrap_or(&V::Null)
}
fn context(a: &V, assets: &V) -> V {
    let link = if a["classPath"] == "Engine.FinalBlend" {
        "Material"
    } else {
        "Diffuse"
    };
    let target = get(assets, &edge(a, link)["targetId"]);
    json!({"target":target,"base":get(assets,&edge(target,"Material1")["targetId"]),"fade":get(assets,&edge(target,"Material2")["targetId"])})
}
pub(super) fn resolve(q: &V) -> R<V> {
    let a = &q[1];
    let g = context(a, &q[2]);
    if let Some(record) = q.get(3) {
        surface(a, record, &g)
    } else {
        input(a, &g)
    }
}
// Check even the packages skipped by the worker because their images were cached.
pub(super) fn sources(q: &V) -> R<V> {
    let assets = &q[1];
    let mut files = json!({});
    let mut add = |a: &V| -> R<()> {
        files[text(&a["file"])?] = a["id"].clone();
        Ok(())
    };
    for key in list(&q[2])? {
        let a = get(assets, key);
        if a.is_null() {
            continue;
        }
        add(a)?;
        if a["kind"] == "material" {
            let layer = input(a, &context(a, assets))?;
            if !layer.is_null() {
                add(get(assets, &layer["texture"]))?
            }
        }
        for id in list(&a["dependencies"])? {
            let dep = get(assets, id);
            if dep.is_null() {
                return Err(invalid());
            }
            if dep["kind"] == "texture" {
                add(dep)?
            }
        }
    }
    let checked: HashSet<_> = list(&q[3])?.iter().collect();
    Ok(V::Array(
        files
            .as_object()
            .ok_or_else(invalid)?
            .values()
            .filter(|key| !checked.contains(&get(assets, key)["packageHash"]))
            .cloned()
            .collect(),
    ))
}
fn empty(l: &V) -> bool {
    l["status"] == "null" && l["ref"] == 0 && l["targetId"].is_null()
}
const MISSING: &str = "0000000000000000";
fn keys(links: &V) -> R<Vec<&str>> {
    Ok(list(links)?
        .iter()
        .filter(|l| !empty(l))
        .map(|l| l["targetId"].as_str().unwrap_or(MISSING))
        .collect())
}
fn value(v: &V) -> String {
    match v {
        V::Null => String::new(),
        V::String(s) => s.clone(),
        _ => v.to_string(),
    }
}
pub(super) fn batch(q: &V) -> R<V> {
    let assets = &q[1];
    let images = list(&q[3])?;
    let mut plan = String::new();
    let mut queue = vec![];
    let mut seen = HashSet::new();
    let mut packages = json!({});
    for image in images {
        let id = text(image)?;
        if seen.insert(id) {
            queue.push(id)
        }
    }
    for model in list(&q[2])? {
        let ids = keys(&model[1])?;
        let joined = if ids.is_empty() {
            MISSING.to_owned()
        } else {
            ids.join(",")
        };
        plan.push_str(&format!("M\t{}\t{joined}\n", text(&model[0])?));
        for id in ids {
            if seen.insert(id) {
                queue.push(id)
            }
        }
    }
    let mut i = 0;
    while i < queue.len() {
        let id = queue[i];
        i += 1;
        let Some(a) = assets.get(id) else { continue };
        let mut row = vec![
            "X".to_owned(),
            id.to_owned(),
            value(&a["path"]),
            value(&a["packageHash"]),
            value(&a["ref"]),
            value(&a["cached"]),
        ];
        if a["classPath"] == "Engine.Texture" {
            if images.is_empty() {
                row[0] = "T".into();
                row.push(direct(a)?.into())
            } else {
                row[0] = "I".into()
            }
        } else if !images.is_empty() {
            return Err(invalid());
        } else if matches!(
            a["classPath"].as_str(),
            Some("Engine.Shader" | "Engine.FinalBlend")
        ) {
            let source = input(a, &context(a, assets))?;
            if !source.is_null() {
                let key = text(&source["texture"])?;
                row[0] = "S".into();
                row.push(key.into());
                row.push(value(&source["ref"]));
                let key = text(&assets[key]["id"])?;
                if seen.insert(key) {
                    queue.push(key)
                }
            }
        }
        if row[0] != "X" {
            packages[text(&a["packageHash"])?] = json!(id)
        }
        if row.iter().any(|field| field.contains(['\r', '\n', '\t'])) {
            return Err(invalid());
        }
        plan.push_str(&row.join("\t"));
        plan.push('\n');
    }
    plan.pop();
    if plan.is_empty() || plan.len() > 16 * 1024 * 1024 {
        return Err(Error::other("Превышен размер списка моделей"));
    }
    Ok(json!({"plan":plan,"entries":queue,"packages":packages}))
}
pub(super) fn selected(q: &V) -> R<V> {
    let assets = &q[1];
    let mut groups = json!({});
    let mut seen = HashSet::new();
    let mut modes = json!({});
    for key in keys(&q[2])? {
        let mut next = Some(key.to_owned());
        while let Some(id) = next.take() {
            if !seen.insert(id.clone()) {
                break;
            }
            if seen.len() > 128 {
                return Err(Error::other("Слишком много входов модели"));
            }
            let a = &assets[&id];
            if !matches!(
                a["classPath"].as_str(),
                Some("Engine.Texture" | "Engine.Shader" | "Engine.FinalBlend")
            ) {
                return Err(Error::other(
                    "Для этого слота пока нет поддерживаемого материала",
                ));
            }
            let file = text(&a["file"])?;
            if groups[file].is_null() {
                groups[file] = json!([])
            }
            groups[file]
                .as_array_mut()
                .ok_or_else(invalid)?
                .push(json!(id));
            if a["kind"] == "material" {
                let source = input(a, &context(a, assets))?;
                next = Some(
                    source["texture"]
                        .as_str()
                        .ok_or_else(|| {
                            Error::other("Для этого слота пока нет поддерживаемого материала")
                        })?
                        .into(),
                );
            }
        }
        if assets[key]["kind"] == "texture" {
            modes[key] = json!(direct(&assets[key])?)
        }
    }
    if seen.is_empty() {
        return Err(Error::other("Нет назначенных материалов"));
    }
    Ok(json!({"groups":groups,"modes":modes}))
}
#[test]
fn shared_shader_and_texture() {
    let t = json!({"id":"t","kind":"texture","classPath":"Engine.Texture","path":"P.T","ref":1,"packageHash":"h","file":"P.utx","cached":0});
    let a = json!({"id":"a","kind":"material","classPath":"Engine.Shader","path":"P.A","ref":2,"packageHash":"h","file":"P.utx","cached":1,"links":[{"property":"Diffuse","targetId":"t","ref":1}]});
    let links =
        json!([{"ref":0,"status":"null"},{"targetId":"a"},{"targetId":"t"},{"targetId":"a"}]);
    let assets = json!({"a":a,"t":t});
    let plan = batch(&json!([null, assets, [["m", links]], []])).unwrap();
    assert_eq!(
        plan["plan"],
        "M\tm\ta,t,a\nS\ta\tP.A\th\t2\t1\tt\t1\nT\tt\tP.T\th\t1\t0\tunresolved"
    );
    let group = selected(&json!([null, assets, links])).unwrap();
    assert_eq!(group["groups"]["P.utx"], json!(["a", "t"]));
    assert_eq!(group["modes"]["t"], "unresolved");
}
