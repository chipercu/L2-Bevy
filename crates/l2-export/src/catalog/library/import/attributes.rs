//! Supplemental streams for one immutable catalog. All references are package-local.
use super::*;
use l2_ue2::{material_attributes as ma, texture::attributes::Tables};
fn reference(v: &V) -> R<i32> {
    Ok(v.as_i64().ok_or("missing reference")?.try_into()?)
}
fn sequence(hex: &str, names: &[String], resolve: impl Fn(i32) -> Option<V>) -> R<Option<V>> {
    if !hex.is_ascii() || hex.len() % 2 != 0 {
        return Err("invalid sequence".into());
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()?;
    let mut steps = vec![];
    for (id, t, action) in ma::sequence(&bytes, names)? {
        let Some(target) = resolve(id) else {
            return Ok(None);
        };
        steps.push(json!({"targetId":target,"seconds":t as f64,"action":action}));
    }
    Ok((!steps.is_empty()).then(|| V::Array(steps)))
}
fn flags(file: &str, list: &[&V], data: &[u8], boards: &mut Vec<V>) -> R<()> {
    let wanted: Vec<_> = list
        .iter()
        .filter(|a| a["kind"] == "mesh" && a.get("billboard").is_none())
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let roots = wanted
        .iter()
        .map(|a| Ok(format!("{}:@", reference(&a["ref"])?)))
        .collect::<R<Vec<_>>>()?;
    let header = format!(
        "{file}\t{}\t{}",
        text(&wanted[0]["packageHash"])?,
        roots.join(";")
    );
    let graph: V = serde_json::from_str(&l2_ue2::registry::file_graph(&[header], |_| {
        Ok(data.to_owned())
    })?)?;
    let rows = array(&graph["assets"])?;
    let refs = rows
        .iter()
        .map(|a| Ok((reference(&a["ref"])?, a)))
        .collect::<R<HashMap<_, _>>>()?;
    if refs.len() != wanted.len() {
        return Err("billboard count".into());
    }
    for a in wanted {
        let row = refs.get(&reference(&a["ref"])?).ok_or("missing mesh")?;
        if row["kind"] != "mesh" || row["path"] != a["path"] {
            return Err("wrong mesh".into());
        }
        if row["billboard"].as_bool().ok_or("missing billboard flag")? {
            boards.push(a["id"].clone())
        }
    }
    Ok(())
}
pub fn import_attributes(
    root: &Path,
    source: &Path,
    stage: &Path,
    revision: &str,
    valid: impl Fn() -> bool,
) -> R<V> {
    let before = pointer(root)?;
    if history(before.as_deref())?["current"] != revision {
        return Err("Версия изменилась".into());
    }
    let state: V = serde_json::from_slice(&read_catalog(root, "snapshot", revision)?)?;
    let assets = array(&state["assets"])?;
    let mut ids = HashSet::new();
    let mut refs = HashMap::new();
    let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
    for a in assets {
        let id = text(&a["id"])?;
        if a["classPath"] == "Engine.VertexColor" {
            ids.insert(id);
        }
        if a["kind"] == "material" || a["kind"] == "texture" {
            if let (Some(hash), Ok(r)) = (a["packageHash"].as_str(), reference(&a["ref"])) {
                refs.insert((hash, r), a);
            }
            if a["kind"] == "material" {
                for link in array(&a["links"])? {
                    if let Some(t) = link["targetId"].as_str() {
                        parents.entry(t).or_default().push(id)
                    }
                }
            }
        }
    }
    let mut todo = ids.iter().copied().collect::<Vec<_>>();
    while let Some(id) = todo.pop() {
        for &p in parents.get(id).into_iter().flatten() {
            if ids.insert(p) {
                todo.push(p)
            }
        }
    }

    let vertex = |a: &V| {
        a["kind"] == "mesh"
            && a["working"]["digest"].is_string()
            && a["links"].as_array().is_some_and(|ls| {
                ls.iter()
                    .any(|l| l["targetId"].as_str().is_some_and(|s| ids.contains(s)))
            })
    };
    let mut groups = BTreeMap::new();
    let mut recovered = false;
    let mut boards = vec![];
    let mut count = 0;
    for a in assets {
        let old = a["kind"] == "mesh" && a["working"].is_object() && a.get("billboard").is_none();
        recovered |= old;
        if a["kind"] == "mesh" && a["billboard"] == true {
            count += 1;
        }
        if old
            || vertex(a)
            || matches!(
                a["classPath"].as_str(),
                Some(
                    "Engine.Cubemap"
                        | "Engine.MaterialSequence"
                        | "Fire.FireTexture"
                        | "Fire.WetTexture"
                )
            )
        {
            groups
                .entry(text(&a["file"])?)
                .or_insert_with(Vec::new)
                .push(a)
        }
    }
    let dir = root.join("content/.registry/attributes");
    let mut cubes = json!({});
    let mut meshes = json!({});
    let mut sequences = json!({});
    let mut procedural = json!({});
    let mut missing = vec![];
    for (file, list) in groups {
        eprintln!("Атрибуты · {file}");
        let digest = text(&list[0]["packageHash"])?;
        if list.iter().any(|a| a["packageHash"] != digest) {
            return Err("conflicting package hashes".into());
        }
        let data = transport::load(source, list[0])?;
        flags(file, &list, &data, &mut boards)?;
        let pkg = Tables::new(
            &data,
            Path::new(file)
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("package name")?,
        )?;
        let lookup = |r| refs.get(&(digest, r)).copied();
        let texture = |r| {
            lookup(r)
                .filter(|a| a["kind"] == "texture" && a["surface"]["digest"].is_string())
                .map(|a| a["id"].clone())
        };
        let mut streams = vec![];
        for a in list {
            let id = text(&a["id"])?;
            match a["classPath"].as_str() {
                Some("Engine.MaterialSequence") => {
                    if let Some(hex) = array(&a["ir"]["tags"])?
                        .iter()
                        .find(|t| t["name"] == "SequenceItems")
                        .and_then(|t| t["hex"].as_str())
                        && let Some(steps) =
                            sequence(hex, pkg.names(), |r| lookup(r).map(|a| a["id"].clone()))?
                    {
                        sequences[id] = steps
                    }
                }
                Some("Fire.FireTexture" | "Fire.WetTexture") => {
                    let (class, path, bytes) = pkg.object(reference(&a["ref"])?)?;
                    if a["classPath"] != class || a["path"] != path {
                        continue;
                    }
                    let fields = ma::effects(bytes, pkg.names())?;
                    if class == "Fire.WetTexture" {
                        if let Some(source) = fields.get("SourceTexture").and_then(|&r| texture(r))
                        {
                            procedural[id] = json!({"source":source})
                        }
                    } else if let Some(&r) = fields.get("Palette")
                        && r > 0
                    {
                        let (class, _, bytes) = pkg.object(r)?;
                        if class == "Engine.Palette"
                            && let Some(raw) = ma::ramp(bytes, pkg.names())?
                        {
                            let mut params = json!({});
                            for k in [
                                "RenderHeat",
                                "FX_Heat",
                                "FX_Area",
                                "FX_Frequency",
                                "FX_Phase",
                                "SparkType",
                            ] {
                                if let Some(n) = fields.get(k) {
                                    params[k] = json!(n)
                                }
                            }
                            procedural[id] = json!({"ramp":raw.iter().map(|v|format!("{v:02x}")).collect::<String>(),"params":params});
                        }
                    }
                }
                Some("Engine.Cubemap") => streams.push(a),
                _ if vertex(a) => streams.push(a),
                _ => {}
            }
        }

        for chunk in streams.chunks(128) {
            let selection = chunk
                .iter()
                .map(|a| {
                    Ok(format!(
                        "{}:{}",
                        reference(&a["ref"])?,
                        a["working"]["vertices"].as_u64().unwrap_or(0)
                    ))
                })
                .collect::<R<Vec<_>>>()?;
            let doc: V = serde_json::from_str(&pkg.attributes(&selection.join(","))?)?;
            let objects = array(&doc["objects"])?;
            if objects.len() != chunk.len() {
                return Err("attribute count".into());
            }
            for (row, a) in objects.iter().zip(chunk) {
                let id = text(&a["id"])?;
                if row["ref"] != a["ref"] {
                    return Err("attribute reference".into());
                }
                if let Some(faces) = row["faces"].as_array() {
                    let linked = faces
                        .iter()
                        .filter_map(|f| texture(reference(f).ok()?))
                        .collect::<Vec<_>>();
                    if linked.len() == 6 {
                        cubes[id] = V::Array(linked)
                    } else {
                        missing.push(id)
                    }
                } else {
                    if row["vertices"] != a["working"]["vertices"] {
                        return Err("vertex count mismatch".into());
                    }
                    let offset = number(&row["offset"])?;
                    let bytes = data
                        .get(offset..)
                        .and_then(|s| s.get(..number(&row["vertices"]).ok()?.checked_mul(4)?))
                        .ok_or("color bounds")?;
                    let sha = hash(bytes)?;
                    store(stage, &dir.join(format!("{sha}.bgra")), bytes, false)?;
                    meshes[id] = json!(sha);
                }
            }
        }
    }
    if !valid() || pointer(root)? != before {
        return Err("Источник или версия изменились".into());
    }
    if recovered {
        store(
            stage,
            &dir.join(format!("{revision}.billboards.json")),
            &serde_json::to_vec(&json!({"schema":1,"revision":revision,"ids":boards}))?,
            true,
        )?;
    }
    let report = json!({"billboards":count+boards.len(),"meshes":meshes.as_object().unwrap().len(),"cubes":cubes.as_object().unwrap().len(),"missing":missing});
    let doc = json!({"schema":1,"revision":revision,"cubes":cubes,"meshes":meshes,"sequences":sequences,"procedural":procedural,"missing":missing});
    store(
        stage,
        &dir.join(format!("{revision}.json")),
        &serde_json::to_vec(&doc)?,
        true,
    )?;
    Ok(report)
}
