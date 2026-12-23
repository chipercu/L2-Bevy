//! Record only serialized evidence. Candidate defaults never overwrite instance properties.
use super::*;
use l2_ue2::Reader;
fn enum_list(r: &mut Reader, names: &[String]) -> R<V> {
    let count = r.compact()?;
    if !(1..=128).contains(&count) {
        return Err("enum count".into());
    }
    let mut values = vec![];
    for _ in 0..count {
        let s = names.get(r.compact()? as usize).ok_or("enum name")?;
        let prefix = s.split_once('_').ok_or("enum name")?.0;
        if !prefix.starts_with(|c: char| c.is_ascii_uppercase())
            || !prefix
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Err("enum name".into());
        }
        if values.contains(&s) {
            return Err("enum extent or duplicate".into());
        }
        values.push(s)
    }
    if r.remaining() != 0 {
        return Err("enum extent or duplicate".into());
    }
    Ok(json!(values))
}
pub(super) fn binding(raw: &[u8], names: &[String], p: &V, ty: &str) -> R<V> {
    let mut r = Reader::new(raw);
    let first = r.compact()?;
    let second = r.compact()?;
    let third = r.compact()?;
    if names.get(first as usize).map(String::as_str) != Some("None")
        || second != 0
        || third < 0
        || third as usize > list(&p["exports"]).len()
    {
        return Err(format!("unsupported {ty} prefix").into());
    }
    if ty == "enum" {
        return Ok(json!({"prefix":[first,second,third],"values":enum_list(&mut r,names)?}));
    }
    let dim = r.word()?;
    let flags = r.word()?;
    let category = names.get(r.compact()? as usize);
    let id = r.compact()?;
    let e = if id > 0 {
        &p["exports"][id as usize - 1]
    } else if id < 0 {
        &p["imports"][id.unsigned_abs() as usize - 1]
    } else {
        &V::Null
    };
    if ty == "byte property" {
        if dim != 1
            || category.is_none()
            || r.remaining() != 0
            || id <= 0
            || e["classPath"] != "Core.Enum"
        {
            return Err("unsupported byte enum binding".into());
        }
        return Ok(
            json!({"enumRef":id,"enumPath":e["path"],"arrayDim":dim,"flags":flags,"category":category}),
        );
    }
    if !(1..=65536).contains(&dim)
        || category.is_none()
        || r.remaining() != 0
        || e["path"].is_null()
        || if id > 0 {
            e["classRef"] != 0
        } else {
            e["className"] != "Class"
        }
    {
        return Err("unsupported object property binding".into());
    }
    Ok(
        json!({"classRef":id,"classPath":e["path"],"arrayDim":dim,"flags":flags,"category":category}),
    )
}
fn layout(raw: &[u8], names: &[String], e: &V, idx: &Index) -> V {
    let offsets = raw
        .windows(5)
        .enumerate()
        .filter(|(_, s)| *s == [2, 1, 2, 130, 3])
        .take(9)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let mut row = json!({"path":e["path"],"ref":e["ref"],"superPath":e["superPath"],"size":e["size"],"markerOffsets":offsets,"status":"unverified"});
    let [offset] = offsets.as_slice() else {
        return row;
    };
    let parse = || -> R<(Vec<&String>, usize, V)> {
        let mut r = Reader::new(&raw[offset + 5..]);
        let n = r.compact()?;
        if !(0..=32).contains(&n) {
            return Err("candidate name list limit".into());
        }
        let mut labels = vec![];
        for _ in 0..n {
            labels.push(
                names
                    .get(r.compact()? as usize)
                    .ok_or("invalid candidate name")?,
            )
        }
        let start = raw.len() - r.remaining();
        let mut props = properties(&raw[start..], names, true)?;
        if props["nativeBytes"] != 0 {
            return Err("candidate tail not consumed".into());
        }
        let chain = idx.chain(text(&e["path"]));
        let mut seen = Set::new();
        for t in props["tags"].as_array_mut().unwrap() {
            let decl = idx.property(&chain, text(&t["name"]));
            if !seen.insert(tag_key(t))
                || tag_status(&decl, num(&t["type"])) != "type-matched"
                || t["decoded"]["kind"] == "unsupported"
            {
                return Err("candidate property mismatch".into());
            }
            t["owner"] = decl["owner"].clone()
        }
        Ok((labels, start, props["tags"].take()))
    };
    match parse() {
        Ok((labels, start, tags)) => {
            row["status"] = json!("candidate");
            row["names"] = json!(labels);
            row["start"] = json!(start);
            row["tags"] = tags
        }
        Err(err) => row["error"] = json!(err.to_string()),
    }
    row
}
fn tag_key(t: &V) -> (String, i64) {
    (fold(&t["name"]), num(&t["index"]))
}
#[derive(Default)]
pub struct Engine<'a> {
    pub source: Option<&'a V>,
    pub evidence: Vec<V>,
    pub layouts: Vec<V>,
    pub bindings: Vec<V>,
    pub enums: Map<String, V>,
    pub links: Map<String, String>,
}
impl<'a> Engine<'a> {
    pub fn inspect(p: &'a V, data: &[u8], names: &[String], idx: &Index) -> Self {
        let mut engine = Self {
            source: Some(p),
            ..Default::default()
        };
        for e in list(&p["exports"]) {
            let path = text(&e["path"]);
            let kind = text(&e["classPath"]);
            let raw = bytes(data, e);
            if e["classRef"] == 0 && idx.chain(path).classification().0 == "material" {
                engine.layouts.push(layout(raw, names, e, idx))
            }
            if kind == "Core.ObjectProperty" && num(&e["outer"]) > 0 {
                let owner = &p["exports"][uint(&e["outer"]) - 1];
                if owner["classRef"] == 0
                    && idx.chain(text(&owner["path"])).classification().0 == "material"
                {
                    let mut source =
                        json!({"path":path,"ref":e["ref"],"owner":owner["path"],"name":e["name"]});
                    source.as_object_mut().unwrap().extend(
                        evidence_or_error(binding(raw, names, p, "object property"))
                            .as_object()
                            .unwrap()
                            .clone(),
                    );
                    engine.bindings.push(source)
                }
            }
            if !(matches!(
                path,
                "Engine.Material"
                    | "Engine.RenderedMaterial"
                    | "Engine.BitmapMaterial"
                    | "Engine.Texture"
                    | "Engine.BitmapMaterial.Format"
                    | "Engine.Texture.Format"
                    | "Engine.Shader"
                    | "Engine.FinalBlend"
                    | "Engine.Combiner"
                    | "Engine.TexModifier"
                    | "Engine.TexModifier.M"
                    | "Engine.TexPanner"
                    | "Engine.Shader.Diffuse"
                    | "Engine.Shader.Opacity"
                    | "Engine.Modifier.Material"
                    | "Engine.Texture.Palette"
                    | "Engine.Material.DefaultMaterial"
                    | "Engine.Shader.ZWrite"
                    | "Engine.Shader.SpecularPower"
                    | "Engine.Texture.DetailScale"
                    | "Engine.Shader.OutputBlending"
                    | "Engine.FinalBlend.FrameBufferBlending"
                    | "Engine.Combiner.CombineOperation"
                    | "Engine.Combiner.AlphaOperation"
                    | "Engine.TexModifier.TexCoordSource"
            ) || kind == "Core.Enum"
                && matches!(
                    path.rsplit('.').next(),
                    Some(
                        "ETextureFormat"
                            | "EOutputBlending"
                            | "EFrameBufferBlending"
                            | "EColorOperation"
                            | "EAlphaOperation"
                            | "ETexCoordSrc"
                    )
                )
                || kind == "Core.Struct" && e["name"] == "Matrix")
            {
                continue;
            }
            let mut item = json!({"path":path,"ref":e["ref"],"classPath":kind,"superPath":e["superPath"],"size":e["size"]});
            if kind == "Core.ByteProperty" {
                let b = evidence_or_error(binding(raw, names, p, "byte property"));
                if let Some(id) = b["enumPath"].as_str() {
                    engine.links.insert(path.into(), id.into());
                }
                item["enumBinding"] = b;
            }
            if kind == "Core.Enum" {
                let mut candidates = vec![];
                for i in 0..9.min(raw.len()) {
                    if let Ok(values) = enum_list(&mut Reader::new(&raw[i..]), names) {
                        candidates.push(json!({"start":i,"values":values}))
                    }
                }
                item["enumCandidates"] = V::Array(candidates);
                let ordered = evidence_or_error(binding(raw, names, p, "enum"));
                if ordered["values"].is_array() {
                    engine.enums.insert(path.into(), ordered["values"].clone());
                }
                item["orderedEnum"] = ordered;
            }
            if e["classRef"] == 0 {
                let declared = list(&p["exports"])
                    .iter()
                    .filter(|v| {
                        v["outer"] == e["ref"] && text(&v["classPath"]).ends_with("Property")
                    })
                    .map(|v| text(&v["name"]))
                    .collect::<Set<_>>();
                let mut candidates = vec![];
                for start in raw.len().saturating_sub(128)..raw.len().saturating_sub(1) {
                    if let Ok(v) = properties(&raw[start..], names, true) {
                        let tags = list(&v["tags"]);
                        if v["nativeBytes"] == 0
                            && !tags.is_empty()
                            && tags.iter().all(|t| {
                                declared.contains(text(&t["name"]))
                                    && t["decoded"]["kind"] != "unsupported"
                            })
                        {
                            let values = tags
                                .iter()
                                .map(|t| json!({"name":t["name"],"decoded":t["decoded"]}))
                                .collect::<Vec<_>>();
                            candidates.push(json!({"start":start,"tags":values}));
                            if candidates.len() == 8 {
                                break;
                            }
                        }
                    }
                }
                item["defaultCandidates"] = V::Array(candidates);
            }
            item["headHex"] = json!(hex(&raw[..96.min(raw.len())]));
            item["tailHex"] = json!(hex(&raw[raw.len().saturating_sub(128)..]));
            engine.evidence.push(item);
        }
        engine
    }
    pub fn defaults(&self, idx: &Index, chain: &index::Chain, m: &mut V, stats: &mut V) {
        let Some(p) = self.source else { return };
        let mut names = chain.names.as_slice();
        let root = names
            .iter()
            .position(|s| s.eq_ignore_ascii_case("engine.material"));
        if let Some(i) = root {
            names = &names[..=i]
        }
        let mut complete = root.is_some();
        let mut values = Map::new();
        for cls in names.iter().rev() {
            let mut rows = self
                .layouts
                .iter()
                .filter(|r| fold(&r["path"]) == cls.to_lowercase());
            let Some(row) = rows
                .next()
                .filter(|r| r["status"] == "candidate" && rows.next().is_none())
            else {
                complete = false;
                continue;
            };
            for t in list(&row["tags"]) {
                let decl = idx.property(&idx.chain(cls), text(&t["name"]));
                let mut item = json!({"name":t["name"],"index":t["index"],"decoded":t["decoded"],"rawHex":t["rawHex"],"type":t["type"],"source":{"file":p["file"],"packageSha256":p["sha256"],"classPath":cls,"classRef":row["ref"],"tagOffset":uint(&row["start"])+uint(&t["offset"]),"declaredBy":decl["owner"]}});
                if t["decoded"]["kind"] == "object" {
                    item["reference"] = idx.resolve(p, num(&t["decoded"]["ref"]))
                }
                values.insert(tag_key(t), item);
            }
        }
        bump(
            stats,
            if complete {
                "materialsWithCompleteChain"
            } else {
                "materialsWithIncompleteChain"
            },
        );
        let explicit = list(&m["properties"]["tags"])
            .iter()
            .map(tag_key)
            .collect::<Set<_>>();
        let mut inherited = vec![];
        for (k, item) in values {
            if explicit.contains(&k) {
                bump(stats, "explicitOverrides");
                continue;
            }
            if let Some(status) = item["reference"]["status"].as_str() {
                bump(&mut stats["objectReferences"], status);
                if !matches!(status, "local" | "external" | "null") {
                    bump(stats, "unresolvedObjectReferences")
                }
            }
            inherited.push(item);
        }
        add(stats, "inheritedCandidates", inherited.len());
        m["defaultsEvidence"] = json!({"status":"candidate-only","completeToMaterialRoot":complete,"chain":names,"inherited":inherited})
    }
    pub fn annotate(&self, idx: &Index, cls: &str, t: &mut V, stats: &mut V) {
        let mut name = cls.to_owned();
        let mut seen = Set::new();
        while !name.is_empty() && seen.len() < 64 && seen.insert(name.to_lowercase()) {
            if let Some(link) = self.links.get(&format!("{}.{}", name, text(&t["name"]))) {
                if let Some(values) = self.enums.get(link) {
                    let ord = uint(&t["decoded"]["value"]);
                    let value = &values[ord];
                    let found = !value.is_null();
                    t["enumEvidence"] = json!({"enumPath":link,"ordinal":ord,"name":value,"status":if found{"serialized-order"}else{"out-of-range"}});
                    bump(stats, if found { "annotated" } else { "outOfRange" });
                }
                break;
            }
            let Some([e]) = idx.classes.get(&name.to_lowercase()).map(Vec::as_slice) else {
                break;
            };
            name = text(&e["superPath"]).to_string();
        }
    }
}
pub fn palette(data: &[u8], names: &[String], p: &V, props: &V) -> R<V> {
    let id = list(&props["tags"])
        .iter()
        .find(|t| t["name"] == "Palette" && t["decoded"]["kind"] == "object")
        .map(|t| num(&t["decoded"]["ref"]))
        .unwrap_or_default();
    if id <= 0 {
        return Err("not a local palette".into());
    }
    let e = &p["exports"][id as usize - 1];
    if e["classPath"] != "Engine.Palette" {
        return Err("not a local palette".into());
    }
    let raw = bytes(data, e);
    let info = properties(raw, names, true)?;
    let mut r = Reader::new(&raw[uint(&info["tagBytes"])..]);
    if r.compact()? != 256 || r.remaining() != 1024 {
        return Err("unsupported palette layout".into());
    }
    Ok(json!({"entries":256,"bytes":1024,"sha256":hash(r.take(1024)?)?}))
}
fn matrix(raw: &[u8], names: &[String]) -> R<V> {
    let parsed = properties(raw, names, true)?;
    let mut fields = vec![];
    for t in list(&parsed["tags"]) {
        let mut children = V::Null;
        if t["type"] == 10 {
            let inner = properties(&unhex(&t["rawHex"])?, names, true)?;
            children = V::Array(
                list(&inner["tags"])
                    .iter()
                    .map(|x| json!({"name":x["name"],"value":x["decoded"]}))
                    .collect(),
            )
        }
        fields.push(json!({"name":t["name"],"structName":t["structName"],"children":children}));
    }
    Ok(json!({"nativeBytes":parsed["nativeBytes"],"fields":fields}))
}
pub fn observe(m: &V, names: &[String], out: &mut V) -> R<()> {
    let tex = &m["texture"];
    let tags = list(&m["properties"]["tags"]);
    if tex.get("format") == Some(&V::Null) {
        let ids = [0, 3, 5, 7, 8, 10]
            .into_iter()
            .filter(|&f| {
                list(&tex["mips"]).iter().all(|x| {
                    tags::expected(f, num(&x["width"]), num(&x["height"])) == Some(num(&x["bytes"]))
                })
            })
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",");
        bump(
            &mut out["missingFormatCandidates"],
            if ids.is_empty() { "none" } else { &ids },
        );
        let field = match tags.iter().find(|t| t["name"] == "Palette") {
            None => "absent",
            Some(t)
                if t["reference"]["status"] == "local"
                    && t["reference"]["target"]["classPath"] == "Engine.Palette" =>
            {
                "localPalette"
            }
            _ => "other",
        };
        bump(&mut out["paletteEvidence"], field);
        if m["paletteEvidence"]["entries"] == 256 {
            bump(&mut out["paletteEvidence"], "validated256")
        } else if !m["paletteEvidence"]["error"].is_null() {
            bump(&mut out["paletteEvidence"], "validationErrors")
        }
    }
    for t in tags
        .iter()
        .filter(|t| t["name"] == "M" && t["structName"] == "Matrix")
    {
        let raw = unhex(&t["rawHex"])?;
        if out["matrixFields"].is_null() {
            out["matrixFields"] = evidence_or_error(matrix(&raw, names))
        }
        bump(&mut out["matrixPayloadSizes"], &raw.len().to_string());
        if list(&out["matrixSamples"]).len() < 4 {
            let floats = if raw.len() <= 128 && raw.len() % 4 == 0 {
                let words = raw
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes(b.try_into().unwrap()) as f64)
                    .collect::<Vec<_>>();
                words.iter().all(|n| n.is_finite()).then_some(words)
            } else {
                None
            };
            push(
                &mut out["matrixSamples"],
                json!({"path":m["path"],"bytes":raw.len(),"rawHex":t["rawHex"],"float32Words":floats}),
            )
        }
    }
    Ok(())
}
