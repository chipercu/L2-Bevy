use super::*;
use evidence::Engine;
fn rank(rows: &mut [V], key: &str) {
    rows.sort_by(|a, b| {
        num(&b["count"]).cmp(&num(&a["count"])).then_with(|| {
            text(&a[key])
                .encode_utf16()
                .cmp(text(&b[key]).encode_utf16())
        })
    })
}
fn ranked(v: &V) -> V {
    let mut rows = v
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, count)| json!({"name":name,"count":count}))
        .collect::<Vec<_>>();
    rank(&mut rows, "name");
    V::Array(rows)
}
fn collisions<T>(groups: &Map<String, Vec<T>>) -> V {
    V::Array(
        groups
            .iter()
            .filter(|(_, g)| g.len() > 1)
            .map(|(k, g)| json!({"id":k,"count":g.len()}))
            .collect(),
    )
}
pub(super) fn imports(
    p: &V,
    idx: &Index,
    s: &mut V,
    missing: &mut Map<String, V>,
    audit: bool,
) -> V {
    let mut rows = vec![];
    for imp in list(&p["imports"]) {
        let path = fold(&imp["path"]);
        let root = text(&imp["path"]).split('.').next().unwrap_or("");
        let candidates = if path.is_empty() {
            vec![]
        } else if imp["outer"] == 0 && fold(&imp["className"]) == "package" {
            idx.files
                .get(&path)
                .into_iter()
                .flatten()
                .map(|p| json!({"package":p["file"]}))
                .collect()
        } else {
            idx.objects
                .get(&path)
                .into_iter()
                .flatten()
                .map(
                    |(p, e)| json!({"package":p["file"],"ref":e["ref"],"classPath":e["classPath"]}),
                )
                .collect()
        };
        let status = if path.is_empty() {
            "invalid-path"
        } else {
            match candidates.len() {
                0 => "missing",
                1 => "candidate",
                _ => "ambiguous",
            }
        };
        bump(&mut s["importStatus"], status);
        if status == "missing" {
            bump(&mut s["missingImportRoots"], root)
        }
        let mut entry = imp.clone();
        entry["status"] = json!(status);
        entry["candidates"] = V::Array(candidates);
        if audit {
            let cls = format!("{}.{}", text(&imp["classPackage"]), text(&imp["className"]));
            let stats = &mut s["materialImports"];
            match idx.chain(&cls).classification().0 {
                "unknown" => bump(stats, "unknownClassImports"),
                "material" => {
                    bump(stats, "materialImports");
                    let kind = match text(&p["file"])
                        .rsplit('.')
                        .next()
                        .unwrap()
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "unr" => "world-map",
                        "usx" => "static-mesh",
                        "ukx" | "uix" => "character",
                        "utx" => "texture-package",
                        _ => "script-package",
                    };
                    let r = idx.resolve(p, num(&imp["ref"]));
                    let state = text(&r["status"]);
                    bump(&mut stats["status"], state);
                    let group = &mut stats["bySourceKind"][kind];
                    if group.is_null() {
                        *group = json!({"imports":0,"resolved":0,"unresolved":0,"missingRoots":{}})
                    }
                    bump(group, "imports");
                    if matches!(state, "local" | "external" | "null") {
                        bump(group, "resolved")
                    } else {
                        bump(group, "unresolved");
                        let root = if path.is_empty() { "(invalid)" } else { root };
                        bump(&mut group["missingRoots"], &root.to_lowercase());
                        let issue = missing
                            .entry(root.to_lowercase())
                            .or_insert_with(|| json!({"package":root,"count":0,"examples":[]}));
                        bump(issue, "count");
                        if list(&issue["examples"]).len() < 3 {
                            push(
                                &mut issue["examples"],
                                json!({"from":p["file"],"path":imp["path"],"status":state}),
                            )
                        }
                    }
                    entry["materialReference"] = r;
                }
                _ => (),
            }
        }
        rows.push(entry)
    }
    V::Array(rows)
}
fn metadata(t: &V, v: &mut V) {
    if t.is_null() {
        return;
    }
    bump(v, "total");
    if let Some(err) = t["error"].as_str() {
        bump(v, "errors");
        bump(&mut v["errorReasons"], err);
        return;
    }
    bump(v, "metadataRead");
    bump(
        &mut v["formats"],
        &t["format"]
            .as_u64()
            .map_or("absent".into(), |f| f.to_string()),
    );
    if t["formatSizeChecked"] == true {
        bump(v, "formatSizeChecked")
    }
    for m in list(&t["mips"]) {
        bump(v, "mipLevels");
        add(v, "mipBytes", uint(&m["bytes"]))
    }
}
fn inspect(
    m: &mut V,
    p: &V,
    data: &[u8],
    names: &[String],
    idx: &Index,
    engine: &Engine,
    s: &mut V,
) -> R<()> {
    let cls = text(&m["classPath"]).to_owned();
    let stats = &mut s["materialProperties"];
    bump(stats, "objects");
    if stats["byClass"][&cls].is_null() {
        stats["byClass"][&cls] = json!({"decoded":0,"errors":0})
    }
    let raw = bytes(data, m);
    let mut props = match properties(raw, names, true) {
        Ok(props) => props,
        Err(err) => {
            bump(stats, "errors");
            bump(&mut stats["byClass"][&cls], "errors");
            bump(&mut stats["errorsByReason"], &err.to_string());
            m["properties"] = json!({"error":err.to_string()});
            return evidence::observe(m, names, &mut s["classEvidence"]);
        }
    };
    bump(stats, "decoded");
    bump(&mut stats["byClass"][&cls], "decoded");
    let chain = idx.chain(&cls);
    for t in props["tags"].as_array_mut().unwrap() {
        let name = text(&t["name"]).to_owned();
        let kind = text(&t["decoded"]["kind"]).to_owned();
        if kind == "unsupported" {
            let stats = &mut s["materialProperties"];
            bump(stats, "unsupportedTags");
            let structure = t["structName"]
                .as_str()
                .map(|k| format!(", {k}"))
                .unwrap_or_default();
            bump(
                &mut stats["unsupportedByTag"],
                &format!("{cls}.{name} (type {}{structure})", t["type"]),
            );
        }
        if kind == "object" {
            let r = idx.resolve(p, num(&t["decoded"]["ref"]));
            bump(
                &mut s["materialProperties"]["referenceStatus"],
                text(&r["status"]),
            );
            t["reference"] = r;
        }
        let mut decl = idx.property(&chain, &name);
        let status = tag_status(&decl, num(&t["type"])).to_owned();
        let audit = &mut s["propertyDeclarations"];
        bump(&mut audit["counts"], &status);
        if status != "type-matched" {
            bump(&mut audit["issues"], &format!("{cls}.{name} ({status})"));
            if list(&audit["examples"]).len() < 12 {
                push(
                    &mut audit["examples"],
                    json!({"path":m["path"],"tag":name,"type":t["type"],"declaration":decl}),
                )
            }
        }
        decl["tagStatus"] = json!(status);
        t["declaration"] = decl;
        if kind == "object" {
            let key = fold(&t["declaration"]["path"]);
            let binding = engine
                .bindings
                .iter()
                .rev()
                .find(|b| b["error"].is_null() && fold(&b["path"]) == key)
                .unwrap_or(&V::Null);
            let r = &t["reference"];
            let actual = &r["target"]["classPath"];
            let status = if binding.is_null() {
                "binding-unavailable"
            } else {
                match text(&r["status"]) {
                    "null" => "null",
                    "local" | "external" => {
                        idx.compatible(text(actual), text(&binding["classPath"]))
                    }
                    _ => "unresolved",
                }
            };
            let ev = json!({"status":status,"expected":binding["classPath"],"actual":actual,"declarationRef":binding["ref"]});
            let audit = &mut s["objectTypes"];
            bump(&mut audit["counts"], status);
            if !matches!(status, "exact" | "derived" | "null") && list(&audit["issues"]).len() < 20
            {
                let mut issue = json!({"material":m["path"],"tag":name});
                issue
                    .as_object_mut()
                    .unwrap()
                    .extend(ev.as_object().unwrap().clone());
                push(&mut audit["issues"], issue);
            }
            t["objectTypeEvidence"] = ev;
        }
        if kind == "byte" && t["index"].is_null() {
            engine.annotate(idx, &cls, t, &mut s["classEvidence"]["enumTags"])
        }
    }
    m["properties"] = props;
    if m["texture"].get("format") == Some(&V::Null) {
        m["paletteEvidence"] =
            evidence_or_error(evidence::palette(data, names, p, &m["properties"]))
    }
    m["objectSha256"] = json!(hash(raw)?);
    engine.defaults(idx, &chain, m, &mut s["defaultEvidence"]);
    evidence::observe(m, names, &mut s["classEvidence"])
}
pub(super) fn reopen(root: &Path, p: &V) -> R<(Vec<u8>, Vec<String>)> {
    let (data, meta) = read(&root.join(text(&p["file"])))?;
    if meta["sha256"] != p["sha256"] {
        return Err("source changed between inventory passes".into());
    }
    let package = l2_ue2::parse(&data)?;
    Ok((data, package.names))
}
pub fn assemble(packages: &[V], failures: V, missing: V, root: Option<&Path>) -> R<V> {
    let idx = Index::new(packages);
    let mut engine = Engine::default();
    if let Some(root) = root {
        for p in packages.iter().filter(|p| fold(&p["package"]) == "engine") {
            if list(&p["exports"])
                .iter()
                .any(|e| idx.chain(text(&e["classPath"])).classification().0 == "material")
            {
                let (data, names) = reopen(root, p)?;
                engine = Engine::inspect(p, &data, &names, &idx);
            }
        }
    }
    let mut s = json!({"packages":packages.len(),"failures":list(&failures).len(),"missingRoots":missing,"exports":0,"imports":0,"materialObjects":0,"unknownClassObjects":0,"packageIssues":0,"importStatus":{},"materialCounts":{},"textureMetadata":{"total":0,"metadataRead":0,"formatSizeChecked":0,"errors":0,"mipLevels":0,"mipBytes":0,"formats":{},"errorReasons":{}},"missingImportRoots":{},"unknownClassReasons":{},"topUnknownClasses":[],"packageCollisions":collisions(&idx.files),"objectCollisions":collisions(&idx.objects)});
    if root.is_some() {
        s["materialProperties"] = json!({"objects":0,"decoded":0,"errors":0,"unsupportedTags":0,"unsupportedByTag":{},"referenceStatus":{},"errorsByReason":{},"byClass":{}});
        s["propertyDeclarations"] = json!({"counts":{},"issues":{},"examples":[]});
        s["materialImports"] = json!({"materialImports":0,"status":{},"missingRoots":[],"unknownClassImports":0,"bySourceKind":{}});
        let valid = engine
            .bindings
            .iter()
            .filter(|b| b["error"].is_null())
            .map(|b| fold(&b["path"]))
            .collect::<Set<_>>();
        s["objectTypes"] = json!({"counts":{},"bindings":engine.bindings.len(),"readBindings":valid.len(),"issues":[]});
        let candidates = engine
            .layouts
            .iter()
            .filter(|r| r["status"] == "candidate")
            .collect::<Vec<_>>();
        s["defaultEvidence"] = if engine.source.is_some() {
            json!({"classes":engine.layouts.len(),"candidateClasses":candidates.len(),"candidateTags":candidates.iter().map(|r|list(&r["tags"]).len()).sum::<usize>(),"materialsWithCompleteChain":0,"materialsWithIncompleteChain":0,"explicitOverrides":0,"inheritedCandidates":0,"objectReferences":{},"unresolvedObjectReferences":0})
        } else {
            json!({"status":"engine-unavailable"})
        };
        let mut layout = engine.layouts.clone();
        for row in &mut layout {
            if let Some(tags) = row["tags"].as_array_mut() {
                for t in tags {
                    *t = json!({"name":t["name"],"value":t["decoded"]})
                }
            }
        }
        let errors = engine
            .bindings
            .iter()
            .filter(|b| !b["error"].is_null())
            .collect::<Vec<_>>();
        s["classEvidence"] = json!({"missingFormatCandidates":{},"paletteEvidence":{"localPalette":0,"other":0,"absent":0,"validated256":0,"validationErrors":0},"matrixPayloadSizes":{},"matrixSamples":[],"note":"Mip sizes are candidate evidence only; Matrix float32 words are not validated transform semantics.","engine":engine.evidence,"matrixFields":null,"enumTags":{"annotated":0,"outOfRange":0,"bindings":engine.links.len(),"enumLists":engine.enums.len()},"classLayout":layout,"objectBindingErrors":errors});
    }
    let mut records = vec![];
    let mut missing = Map::new();
    let mut classes = Map::new();
    for p in packages {
        let mut row = json!({});
        for (k, v) in p.as_object().ok_or("invalid package")? {
            if !matches!(k.as_str(), "imports" | "exports" | "issues") {
                row[k] = v.clone()
            }
        }
        row["imports"] = imports(p, &idx, &mut s, &mut missing, root.is_some());
        row["issues"] = p["issues"].clone();
        let exports = list(&p["exports"]);
        row["exportCount"] = json!(exports.len());
        row["importCount"] = json!(list(&p["imports"]).len());
        add(&mut s, "exports", exports.len());
        add(&mut s, "imports", list(&p["imports"]).len());
        add(&mut s, "packageIssues", list(&p["issues"]).len());
        let mut materials = vec![];
        for e in exports {
            let id = e["classPath"].as_str().unwrap_or("(unresolved)");
            let cls = classes.entry(id).or_insert_with(|| {
                let chain = idx.chain(text(&e["classPath"]));
                let (kind, reason, at) = chain.classification();
                json!({"class":id,"kind":kind,"reason":reason,"at":at,"count":0})
            });
            bump(cls, "count");
            metadata(&e["texture"], &mut s["textureMetadata"]);
            if cls["kind"] == "material" {
                materials.push(e.clone());
                bump(&mut s["materialCounts"], id)
            }
        }
        if let Some(root) = root
            && !materials.is_empty()
        {
            let (data, names) = reopen(root, p)?;
            for m in &mut materials {
                inspect(m, p, &data, &names, &idx, &engine, &mut s)?
            }
        }
        add(&mut s, "materialObjects", materials.len());
        row["materials"] = V::Array(materials);
        records.push(row);
    }
    let mut unknown = vec![];
    for c in classes.values().filter(|c| c["kind"] == "unknown") {
        add(&mut s, "unknownClassObjects", uint(&c["count"]));
        add(
            &mut s["unknownClassReasons"],
            text(&c["reason"]),
            uint(&c["count"]),
        );
        unknown.push(c.clone());
    }
    rank(&mut unknown, "class");
    unknown.truncate(20);
    s["topUnknownClasses"] = V::Array(unknown);
    for key in ["unknownClassReasons", "missingImportRoots"] {
        s[key] = ranked(&s[key])
    }
    for key in ["formats", "errorReasons"] {
        s["textureMetadata"][key] = ranked(&s["textureMetadata"][key])
    }
    if root.is_some() {
        let mut roots = missing.into_values().collect::<Vec<_>>();
        rank(&mut roots, "package");
        s["materialImports"]["missingRoots"] = V::Array(roots);
        s["propertyDeclarations"]["issues"] = ranked(&s["propertyDeclarations"]["issues"]);
    }
    let scope = if root.is_some() {
        "available packages; table, texture and explicit instance-tag audit; defaults/native graph semantics not decoded"
    } else {
        "available packages only; table and texture metadata, not property graphs"
    };
    let mut report = json!({"schemaVersion":1,"scope":scope,"summary":s,"failures":failures,"classes":classes.into_values().collect::<Vec<_>>()});
    report["packages"] = V::Array(records);
    Ok(report)
}
