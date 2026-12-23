//! Resolve automatic slots and edited descendants for both scene and catalog views.
use super::*;
type Index<'a> = HashMap<&'a str, &'a V>;
fn index<'a>(rows: &'a V, k: &str) -> R<Index<'a>> {
    list(rows)?.iter().map(|a| Ok((text(&a[k])?, a))).collect()
}
fn key(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
pub(crate) struct Graphs<'a> {
    pub(crate) assets: Index<'a>,
    pub(crate) files: Index<'a>,
    pub(crate) edits: Index<'a>,
    pub(crate) clips: Index<'a>,
}
impl Graphs<'_> {
    fn graph(&self, asset: &V, nested: bool) -> R<(V, V, V)> {
        let mut rows = json!({});
        let mut images = HashMap::new();
        let mut todo = vec![asset];
        while let Some(a) = todo.pop() {
            let id = text(&a["id"])?;
            if !rows[id].is_null() {
                continue;
            }
            let mut row = selected(
                a,
                &[
                    "id",
                    "kind",
                    "classPath",
                    "path",
                    "ir",
                    "links",
                    "surface",
                    "procedural",
                ],
            );
            if row["links"].is_null() {
                row["links"] = json!([])
            }
            if let Some(y) = row["ir"]["tags"]
                .as_array()
                .and_then(|tags| tags.iter().find(|t| t["name"] == "PanDirection"))
                .and_then(|t| t["value"][1].as_f64())
            {
                let rad = y * std::f64::consts::PI / 32768.;
                row["direction"] = json!([rad.cos(), rad.sin()])
            }
            if nested
                && a["id"] != asset["id"]
                && let Some(m) = self.edits.get(id)
            {
                row["edited"] = order(&m["graph"])?;
            } else if a["kind"] == "texture" {
                let mut image = |id: &str| -> Option<String> {
                    let a = self.assets.get(id)?;
                    let digest = self.files.get(id)?["sha256"].as_str()?;
                    if a["kind"] != "texture"
                        || a["surface"].is_null()
                        || a["surface"]["format"] == "G16"
                        || digest.len() != 64
                    {
                        return None;
                    }
                    images.insert(digest, &a["surface"]);
                    Some(digest.to_owned())
                };
                row["sample"] = if let Some(c) = self.clips.get(id) {
                    let mut sample = selected(c, &["fps", "loop", "loopStart"]);
                    sample["frames"] = json!(
                        list(&c["frames"])?
                            .iter()
                            .map(|v| image(key(v)))
                            .collect::<Vec<_>>()
                    );
                    sample
                } else {
                    json!({"image":image(id)})
                }
            } else {
                for l in list(&row["links"])? {
                    if let Some(&a) = self.assets.get(key(&l["targetId"])) {
                        todo.push(a)
                    }
                }
            }
            rows[id] = row;
        }
        let mut graph = op(V::Array(vec![
            json!("sourceGraph"),
            rows,
            asset["id"].clone(),
        ]))?;
        let mut inputs = json!({});
        for v in list(&graph["images"])? {
            let k = text(v)?;
            inputs[k] = (*images.get(k).ok_or("Нет цветовой текстуры")?).clone()
        }
        let compiled = op(json!(["lowerGraph", order(&graph)?]))?;
        if flag(&compiled["sampled"]) {
            graph["size"] = json!(256)
        }
        Ok((graph, inputs, compiled))
    }

    pub(crate) fn compile(&self, job: &Job, asset: &V, nested: bool, world: bool) -> R<V> {
        let (graph, inputs, c) = match self.graph(asset, nested) {
            Ok(x) => x,
            Err(e) => return Ok(json!({"reason":"graph","message":e.to_string()})),
        };
        if nested && list(&graph["applied"])?.is_empty() {
            return Ok(json!({"reason":"unused"}));
        }
        let plan = op(
            json!(["compileMap",c,inputs,{"legacy":!world&&flag(&asset["surface"]),"edited":nested,"size":graph["size"]}]),
        )?;
        if flag(&plan["reason"]) || flag(&plan["legacy"]) {
            return Ok(plan);
        }
        let mut alpha = plan["alpha"] == true;
        let sha = if let Some(s) = plan["hash"].as_str() {
            s.to_owned()
        } else {
            let side = num(&plan["side"])?;
            let raw = list(&plan["raw"])?;
            let mut pixels = HashMap::new();
            let mut load = |k: &str, raw: bool| -> R<Vec<u8>> {
                let s = &inputs[k];
                if s.is_null() && nested && !raw {
                    return job.file("input", k, &[]);
                }
                if !pixels.contains_key(k) {
                    pixels.insert(k.to_owned(), job.levels(s, Some(k))?);
                }
                let bytes = &pixels[k];
                if !raw {
                    return packet(s, bytes);
                }
                let mut out = b"RAW1".to_vec();
                out.extend((side as u32).to_le_bytes());
                out.extend(bytes);
                Ok(out)
            };
            let (bytes, a) = bake(side, raw.len(), flag(&c["layers"]), |i| {
                if let Some(key) = raw[i].as_str() {
                    return load(key, true);
                }
                let nodes = if i > 0 && flag(&c["extra"]) {
                    &c["extra"][i - 1]
                } else {
                    &c["color"]
                };
                encode(nodes, side, i, |k| load(k, false))
            })?;
            alpha |= a;
            let sha = hash(&bytes)?;
            let dest = job.root.join(format!("assets/textures/{sha}.ktx2"));
            store(job.stage, &dest, &bytes, true)?;
            sha
        };
        let mut binding = selected(
            &c,
            &[
                "profile",
                "animation",
                "layers",
                "uvChannel",
                "secondaryUV",
                "maskUV",
            ],
        );
        if binding["profile"][26].as_f64() == Some(-1.) {
            binding["profile"][26] = json!(if asset["classPath"] == "Engine.Shader" || !alpha {
                0
            } else {
                2
            })
        }
        binding["sourceId"] = asset["id"].clone();
        binding["digest"] = json!(sha);
        binding["alpha"] = json!(alpha);
        Ok(json!({"binding":binding,"generated":plan["original"]!=sha}))
    }
}
fn slots(job: &Job, a: &V, m: &V) -> R<Vec<usize>> {
    if flag(&a["surface"]) {
        return list(&a["surface"]["slots"])?.iter().map(num).collect();
    }
    let sha = digest(text(&m["game"]["digest"])?)?;
    let path = job.root.join(format!("assets/meshes/{sha}.l2m"));
    safe(&path)?;
    let bytes = fs::read(path)?;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let id = |at: usize| {
        format!(
            "{:016x}",
            u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
        )
    };
    let links = list(&a["links"])?;
    if hash(&bytes)? != sha
        || bytes.len() < 48 + 24 * links.len()
        || !bytes.starts_with(b"L2M1")
        || id(4) != a["id"]
        || word(20) != links.len()
        || links.len() > 1024
    {
        return Err("invalid mesh slots".into());
    }
    let mut out = vec![];
    for (i, l) in links.iter().enumerate() {
        let at = 48 + i * 24;
        if word(at) != i || l["slot"] != i {
            return Err("slot order".into());
        }
        if word(at + 8) == 0 {
            continue;
        }
        let target = l["targetId"].as_str();
        if word(at + 12) != usize::from(target.is_some())
            || target.unwrap_or("0000000000000000") != id(at + 16)
        {
            return Err("slot target".into());
        }
        out.push(i)
    }
    Ok(out)
}
fn bump(stats: &mut V, k: &str) {
    stats[k] = json!(stats[k].as_u64().unwrap_or(0) + 1)
}
fn override_slot(m: &mut V, k: &str, b: &V) {
    m["overrides"][k] = b.clone();
    if let Some(map) = m["game"]["materialIssues"].as_object_mut() {
        map.shift_remove(k);
    }
    if let Some(missing) = m["game"]["missing"].as_array_mut() {
        missing.retain(|v| v.to_string() != k)
    }
}

impl Graphs<'_> {
    fn resolve(&self, job: &Job, doc: &mut V, cache: &mut V) -> R<()> {
        let mut stats = json!({"slots":0,"graphs":0,"upgraded":0,"recovered":0,"unassigned":0,"missing":0,"rgb":0});
        let mut skipped = json!({});
        let mut affected: HashSet<_> = self.edits.keys().copied().collect();
        if !affected.is_empty() {
            let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
            for (&id, &a) in &self.assets {
                if a["kind"] == "material" && !affected.contains(id) {
                    for l in list(&a["links"])? {
                        parents.entry(key(&l["targetId"])).or_default().push(id)
                    }
                }
            }
            let mut todo: Vec<_> = affected.iter().copied().collect();
            while let Some(id) = todo.pop() {
                for &p in parents.get(id).into_iter().flatten() {
                    if affected.insert(p) {
                        todo.push(p)
                    }
                }
            }
        }
        for m in doc["models"].as_array_mut().ok_or("models")? {
            let id = text(&m["assetId"])?.to_owned();
            let a = *self.assets.get(id.as_str()).ok_or("missing mesh")?;
            if a["kind"] != "mesh"
                || self
                    .files
                    .get(id.as_str())
                    .is_none_or(|f| f["sha256"] != m["game"]["digest"])
            {
                return Err("mesh mismatch".into());
            }
            let existing = flag(&a["surface"]);
            let mut surfaces = vec![];
            let mut missing = vec![];
            for slot in slots(job, a, m)? {
                bump(&mut stats, "slots");
                let l = &a["links"][slot];
                let k = slot.to_string();
                if l["status"] == "null" && l["ref"] == 0 && l["targetId"].is_null() {
                    bump(&mut stats, "unassigned");
                    continue;
                }
                let target = key(&l["targetId"]);
                let t = self.assets.get(target).copied().unwrap_or(&V::Null);
                if existing && t["kind"] == "texture" {
                    continue;
                }
                if t["kind"] == "material" && cache[target].is_null() {
                    cache[target] = self.compile(job, t, false, false)?
                }
                let r = &cache[target];
                let b = &r["binding"];
                let fallback = flag(&t["surface"])
                    && self
                        .files
                        .get(target)
                        .is_some_and(|f| f["sha256"].is_string())
                    && t["surface"]["format"] != "G16";
                let reason = r.get("reason").unwrap_or(&l["status"]);
                let decision = op(
                    json!(["meshSlots",[{"bound":flag(b),"layer":b["layers"][0],"colors":flag(&m["game"]["colors"]),"uvSets":m["uvSets"],"channels":[b["uvChannel"],b["secondaryUV"],b["maskUV"]],"existing":existing,"fallback":fallback,"transparent":fallback&&t["kind"]=="texture"&&t["surface"]["hasAlpha"]==true,"ir":t["ir"],"reason":reason,"message":r["message"]}]]),
                )?;
                match text(&decision[0]["action"])? {
                    "graph" => {
                        bump(&mut stats, "graphs");
                        bump(&mut stats, if existing { "upgraded" } else { "recovered" });
                        override_slot(m, &k, b)
                    }
                    "keep" => {}
                    "rgb" => {
                        bump(&mut stats, "rgb");
                        bump(&mut stats, "recovered");
                        surfaces.push(json!({"slot":slot,"id":target,"texture":target,"digest":self.files[target]["sha256"],"preview":"textureRgb"}))
                    }
                    "surface" => {
                        let row = l2_export::catalog::binding(
                            a,
                            &json!(slot),
                            &self.assets,
                            &self.files,
                        )?;
                        surfaces.push(
                            l2_materials::editor::catalog_bindings(&json!([row]))?[0].clone(),
                        );
                        bump(&mut stats, "recovered")
                    }
                    _ => {
                        missing.push(slot);
                        bump(&mut stats, "missing");
                        m["game"]["materialIssues"][&k] = decision[0]["label"].clone()
                    }
                }
            }
            if !surfaces.is_empty() {
                m["game"]["surfaces"] = V::Array(surfaces);
                m["game"]["partial"] = json!(true)
            }
            if !missing.is_empty() {
                m["game"]["missing"] = json!(missing)
            }
            if !affected.is_empty() {
                for l in list(&a["links"])? {
                    let target = key(&l["targetId"]);
                    if !affected.contains(target) || self.edits.contains_key(target) {
                        continue;
                    }
                    let k = num(&l["slot"])?.to_string();
                    let name = format!("edit-{target}");
                    if cache[&name].is_null() {
                        cache[&name] = self.compile(job, self.assets[target], true, false)?
                    }
                    let r = &cache[&name];
                    if r["reason"] == "unused" {
                        continue;
                    }
                    let b = &r["binding"];
                    let problem = if b.is_null() {
                        Some(r["message"].as_str().unwrap_or(key(&r["reason"])))
                    } else if ["uvChannel", "secondaryUV", "maskUV"]
                        .iter()
                        .any(|&f| b[f].as_u64().unwrap_or(0) >= m["uvSets"].as_u64().unwrap_or(1))
                    {
                        Some("Нет подходящих UV")
                    } else if vertex(b) && !flag(&m["game"]["colors"]) {
                        Some("Нет цвета вершин")
                    } else {
                        None
                    };
                    if let Some(problem) = problem {
                        skipped[target] = json!(problem);
                        m["game"]["materialIssues"][&k] =
                            json!(format!("Вложенная правка не применена · {problem}"))
                    } else {
                        override_slot(m, &k, b)
                    }
                }
            }
        }
        if !skipped.as_object().unwrap().is_empty() {
            doc["nestedIssues"] = skipped
        }
        doc["autoMaterials"] = stats;
        Ok(())
    }
}

impl Job<'_> {
    fn animate(&self, doc: &mut V, clips: &Index) -> R<()> {
        if clips.is_empty() {
            return Ok(());
        }
        let mut members = HashMap::new();
        for &clip in clips.values() {
            for id in list(&clip["frames"])? {
                members
                    .entry(text(id)?)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(clip));
            }
        }
        let tree = self.tree()?;
        let rows = index(&tree["rows"], "id")?;
        let mut packed = HashMap::new();
        for m in doc["models"].as_array_mut().ok_or("models")? {
            let overrides = m["overrides"].clone();
            let Some(surfaces) = m["game"]["surfaces"].as_array_mut() else {
                continue;
            };
            for s in surfaces {
                let id = key(&s["texture"]);
                if id.is_empty() || !overrides[s["slot"].to_string()].is_null() {
                    continue;
                }
                let Some(c) = clips
                    .get(id)
                    .copied()
                    .or_else(|| members.get(id).copied().flatten())
                else {
                    continue;
                };
                if rows.get(id).is_none_or(|r| r["sha"] != s["digest"]) {
                    continue;
                }
                let mut ids = list(&c["frames"])?.clone();
                let start = if c["loop"] == true {
                    num(&c["loopStart"])? as i64
                } else {
                    -1
                };
                if !clips.contains_key(id)
                    && let Some(i) = ids.iter().position(|a| a == id)
                    && i > 0
                {
                    if start == 0 {
                        ids.rotate_left(i)
                    } else if start < 0 {
                        ids.drain(..i);
                    } else {
                        continue;
                    }
                }
                if ids.len() < 2 {
                    continue;
                }
                let cache_key = ids.iter().map(|v| key(v)).collect::<Vec<_>>().join(",");
                if !packed.contains_key(&cache_key) {
                    let mut data = vec![];
                    let Some(first) = rows.get(key(&ids[0])) else {
                        continue;
                    };
                    let w = num(&first["width"])?;
                    let h = num(&first["height"])?;
                    if ids.len() > 256
                        || w * h * ids.len() > 16 << 20
                        || ids.iter().any(|id| {
                            rows.get(key(id)).is_none_or(|r| {
                                r["ext"] != ".ktx2"
                                    || r["format"] == "G16"
                                    || r["width"] != w
                                    || r["height"] != h
                            })
                        })
                    {
                        continue;
                    }
                    for frame in &ids {
                        let r = rows[key(frame)];
                        data.extend(self.levels(r, Some(text(&r["sha"])?))?)
                    }
                    let bytes = texture(
                        &[
                            0,
                            w as u32,
                            h as u32,
                            w.max(h).ilog2() + 1,
                            ids.len() as u32,
                            16,
                        ],
                        &data,
                    )?;
                    packed.insert(cache_key.clone(), self.blob(&bytes)?);
                }
                s["digest"] = json!(packed[&cache_key]);
                s["animation"] = json!({"fps":c["fps"],"count":ids.len(),"loopStart":start})
            }
        }
        Ok(())
    }
    pub(super) fn scene(&self, action: &str, data: &[u8]) -> R<Vec<u8>> {
        let request: V = if data.is_empty() {
            V::Null
        } else {
            serde_json::from_slice(data)?
        };
        let mode = if request.is_null() && action == "catalog" {
            "editor-textures"
        } else {
            "editor-models"
        };
        let mut doc: V = if action == "decorate" {
            request.clone()
        } else {
            serde_json::from_slice(&editor_view(
                self.root,
                mode,
                request.as_str().unwrap_or("current"),
            )?)?
        };
        if request.is_string() && doc["revision"] != doc["current"] {
            return Ok(serde_json::to_vec(&doc)?);
        }
        let rev = key(&doc["revision"]).to_owned();
        if action == "placements" {
            doc = l2_world::placements::report::snapshot(
                &json!({"revision":rev,"models":doc["models"].take(),"scene":true}),
            )?;
        }
        let state = self.library()?;
        if !rev.is_empty() && list(&doc["models"])?.iter().any(|m| m["game"].is_object()) {
            let input: V = serde_json::from_slice(&editor_view(self.root, "mesh-inputs", &rev)?)?;
            let assets = index(&input[0]["assets"], "id")?;
            let files = index(&input[1], "id")?;
            let mut edits = HashMap::new();
            for m in list(&state["materials"])? {
                let id = text(&m["id"])?;
                if let Some(a) = assets.get(id)
                    && m["source"]["id"] == id
                    && a["kind"] == "material"
                    && m["source"]["hash"] == a["packageHash"]
                    && m["source"]["ref"] == a["ref"]
                {
                    edits.insert(id, m);
                }
            }
            let mut clips = HashMap::new();
            if let Some(rows) = state["animations"].as_array() {
                for c in rows {
                    if c["source"].as_array().is_some_and(|v| !v.is_empty()) {
                        clips.insert(text(&c["entry"])?, c);
                    }
                }
            }
            let graphs = Graphs {
                assets,
                files,
                edits,
                clips,
            };
            let attrs = self
                .root
                .join(format!("content/.registry/attributes/{rev}.json"));
            safe(&attrs)?;
            let extra = if attrs.try_exists()? {
                hash(&fs::read(attrs)?)?
            } else {
                String::new()
            };
            // V1 could cache a 2D map for a multi-layer shader.
            let version = hash(&serde_json::to_vec(&(
                2,
                &rev,
                extra,
                &state["animations"],
                &state["materials"],
            ))?)?;
            let path = self
                .root
                .join(format!(".local/material-cache/{action}.json"));
            safe(&path)?;
            let mut cache = if path.try_exists()? {
                serde_json::from_slice::<V>(&fs::read(&path)?).unwrap_or(V::Null)
            } else {
                V::Null
            };
            if cache["version"] != version || !cache["entries"].is_object() {
                cache = json!({"version":version,"entries":{}})
            }
            cache["entries"].as_object_mut().unwrap().retain(|_, r| {
                if r["generated"] != true {
                    return true;
                }
                let h = key(&r["binding"]["digest"]);
                digest(h).is_ok()
                    && self
                        .root
                        .join(format!("assets/textures/{h}.ktx2"))
                        .is_file()
            });
            graphs.resolve(self, &mut doc, &mut cache["entries"])?;
            store(self.stage, &path, &serde_json::to_vec(&cache)?, true)?;
            let bindings = targets(self.root, &state, &terrain_keys()?, false)?;
            let mut models: HashMap<_, _> = doc["models"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .map(|m| (key(&m["assetId"]).to_string(), m))
                .collect();
            for (k, v) in bindings.as_object().ok_or("bindings")? {
                if let Some((id, slot)) = k.strip_prefix("m:").and_then(|k| k.split_once(':'))
                    && let Some(m) = models.get_mut(id)
                {
                    m["overrides"][slot] = v.clone()
                }
            }
            self.animate(&mut doc, &graphs.clips)?;
        }
        Ok(serde_json::to_vec(&doc)?)
    }
}
