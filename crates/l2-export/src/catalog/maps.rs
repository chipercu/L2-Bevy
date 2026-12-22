//! Join signed map references to package exports. Never send raw tags to HTTP.
use super::*;
mod publication;
mod tags;
pub use publication::placements;

struct Package {
    meta: V,
    tables: V,
}
impl Package {
    fn target(&self, e: &V) -> V {
        json!({"file":self.meta["file"],"packageHash":self.meta["sha256"],"ref":e["ref"],"path":e["path"],"classPath":e["classPath"]})
    }
    fn import(&self, id: i32) -> &V {
        &self.tables["imports"][(!id) as usize]
    }
    fn stem(&self) -> String {
        self.meta["file"]
            .as_str()
            .unwrap()
            .rsplit_once('.')
            .unwrap()
            .0
            .to_lowercase()
    }
}
struct Map {
    package: Package,
    level: usize,
    actors: Vec<inventory::Actor>,
}

#[derive(Default)]
struct Index {
    packages: HashMap<String, usize>,
    paths: HashMap<String, Vec<V>>,
}
impl Index {
    fn add(&mut self, p: &Package) -> R<()> {
        *self.packages.entry(p.stem()).or_default() += 1;
        for e in array(&p.tables["exports"])? {
            self.paths
                .entry(text(&e["path"])?.to_lowercase())
                .or_default()
                .push(p.target(e));
        }
        Ok(())
    }
    fn link(&self, p: &Package, id: Option<i32>, class: &str) -> V {
        let Some(id) = id else {
            return json!({"status":"absent"});
        };
        if id == 0 {
            return json!({"status":"null","ref":0});
        }
        let invalid = || json!({"status":"invalid","ref":id,"path":null});
        let mismatch = |path: &V| json!({"status":"class-mismatch","ref":id,"path":path});
        if id > 0 {
            let e = &p.tables["exports"][id as usize - 1];
            if e.is_null() {
                return invalid();
            }
            if !matches_class(e, class) {
                return mismatch(&e["path"]);
            }
            return json!({"status":"local","ref":id,"target":p.target(e),"path":e["path"]});
        }
        let imp = p.import(id);
        let Some(path) = imp["path"].as_str() else {
            return invalid();
        };
        if !format!(
            "{}.{}",
            imp["classPackage"].as_str().unwrap_or(""),
            imp["className"].as_str().unwrap_or("")
        )
        .eq_ignore_ascii_case(class)
        {
            return mismatch(&imp["path"]);
        }
        let key = path.to_lowercase();
        let count = self
            .packages
            .get(key.split('.').next().unwrap())
            .copied()
            .unwrap_or_default();
        let status = |s: &str| json!({"status":s,"ref":id,"path":path});
        if count > 1 {
            return status("ambiguous-package");
        }
        match self.paths.get(&key).map(Vec::as_slice).unwrap_or_default() {
            [] => status(if count == 0 {
                "missing-package"
            } else {
                "missing-object"
            }),
            [t] if matches_class(t, class) => {
                json!({"status":"external","compatibility":"exact","ref":id,"target":t,"path":path})
            }
            [_] => mismatch(&imp["path"]),
            many => json!({"status":"ambiguous-object","ref":id,"path":path,"candidates":many}),
        }
    }
}
fn matches_class(e: &V, class: &str) -> bool {
    e["classPath"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(class))
}

fn load(folder: &Path, file: &str, view: Option<View>) -> R<(Package, Option<inventory::Map>)> {
    let (sha, data, bytes) = package(&folder.join(file))?;
    let stem = file.rsplit_once('.').ok_or("package extension")?.0;
    let mut scan = if view.is_some() {
        Some(inventory::scan(&data, stem)?)
    } else {
        None
    };
    let mut tables: V = serde_json::from_str(&match &mut scan {
        Some(m) => std::mem::take(&mut m.tables),
        None => inventory::tables(&data, stem)?,
    })?;
    if view == Some(View::Diagnostic) {
        let m = scan.as_ref().ok_or("map")?;
        let mut budget = 128usize << 20;
        for a in &m.actors {
            let e = &mut tables["exports"][a.id - 1];
            let offset = number(&e["offset"])?;
            let size = number(&e["size"])?;
            budget = budget.checked_sub(size).ok_or("diagnostic size limit")?;
            let body = data
                .get(offset..offset + size)
                .ok_or("invalid actor extent")?;
            e["diagnostic"] = match &a.fields {
                Ok(fields) => tags::decode(body, fields.frame_bytes, &m.names)?,
                Err(_) => json!({"rawHex":tags::hex(body)}),
            };
        }
    }
    let meta = json!({"file":file,"version":tables["version"],"license":tables["license"],"sha256":sha,"bytes":bytes});
    Ok((Package { meta, tables }, scan))
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum View {
    Inspector,
    Report,
    Diagnostic,
}
fn region(map: Map, index: &Index, view: View) -> V {
    let p = map.package;
    let mut actors = vec![];
    let mut models = vec![];
    let mut seen = HashMap::new();
    let (mut in_level, mut resolved, mut invalid, mut instances) = (0, 0, 0, 0);
    for actor in map.actors {
        let id = actor.id;
        let e = &p.tables["exports"][id - 1];
        let mut row = json!({"ref":id,"name":e["name"],"path":e["path"],"levelIndex":actor.index,"offset":e["offset"],"size":e["size"],"flags":e["flags"]});
        let identity = format!("{}:{id}", p.meta["sha256"].as_str().unwrap());
        in_level += usize::from(actor.index.is_some());
        match actor.fields {
            Ok(a) => {
                let at = *seen.entry(a.mesh).or_insert_with(|| {
                    models.push(index.link(&p, a.mesh, "Engine.StaticMesh"));
                    models.len() - 1
                });
                let status = if actor.index.is_none() {
                    "outside-level"
                } else {
                    models[at]["status"].as_str().unwrap()
                };
                let instance = index.link(&p, a.instance, "Engine.StaticMeshInstance");
                resolved += usize::from(matches!(status, "external" | "local"));
                instances += usize::from(instance["status"] == "local");
                let fields = json!({"location":a.location,"rotation":a.rotation,"prePivot":a.pivot,"drawScale":a.scale,"drawScale3D":a.scale3,"meshRef":a.mesh,"instanceRef":a.instance,"levelInfoRef":a.level,"id":identity,"status":status,"instance":instance});
                row.as_object_mut()
                    .unwrap()
                    .extend(fields.as_object().unwrap().clone());
                if view == View::Report {
                    row["rotationRate"] = json!(a.rotation_rate)
                }
            }
            Err(error) => {
                invalid += 1;
                row["error"] = json!(error);
                row["id"] = json!(identity);
                row["status"] = json!("invalid-actor");
                if view == View::Report {
                    row["invalid"] = json!(true)
                }
            }
        }
        if view == View::Diagnostic {
            row.as_object_mut()
                .unwrap()
                .extend(e["diagnostic"].as_object().unwrap().clone());
        }
        actors.push(row)
    }
    let n = actors.len();
    json!({"map":p.meta,"levelRef":map.level,"issues":[],"actors":actors,"models":models,"summary":{"actors":n,"inLevel":in_level,"located":n-invalid,"resolved":resolved,"invalid":invalid,"instances":instances}})
}
pub fn inventory(client: &Path, view: View) -> R<V> {
    let mut warnings = vec![];
    let mut maps = vec![];
    let mut wanted = HashSet::new();
    let mut index = Index::default();
    for file in ["17_22.unr", "17_23.unr"] {
        match load(&client.join("Maps"), file, Some(view)) {
            Ok((p, Some(m))) => {
                for a in &m.actors {
                    if let Some(id) = a
                        .fields
                        .as_ref()
                        .ok()
                        .and_then(|v| v.mesh)
                        .filter(|v| *v < 0)
                        && let Some(path) = p.import(id)["path"].as_str()
                    {
                        wanted.insert(path.split('.').next().unwrap().to_lowercase());
                    }
                }
                index.add(&p)?;
                maps.push(Map {
                    package: p,
                    actors: m.actors,
                    level: m.level,
                })
            }
            Ok(_) => unreachable!(),
            Err(e) => warnings.push(format!("{file} · {e}")),
        }
    }
    if maps.is_empty() {
        return Err(warnings.join(", ").into());
    }
    let dir = client.join("StaticMeshes");
    let mut packages = vec![];
    let mut seen = HashSet::new();
    let files = names(&dir, ".usx").unwrap_or_else(|_| {
        warnings.push("Нет доступа к каталогу StaticMeshes".into());
        vec![]
    });
    for file in files {
        if !wanted.contains(&file[..file.len() - 4].to_lowercase()) {
            continue;
        }
        match load(&dir, &file, None) {
            Ok((p, _)) => {
                if seen.insert((p.stem(), p.meta["sha256"].clone())) {
                    index.add(&p)?;
                    packages.push(p.meta)
                }
            }
            Err(e) => warnings.push(format!("{file} · {e}")),
        }
    }
    let regions = maps
        .into_iter()
        .map(|m| region(m, &index, view))
        .collect::<Vec<_>>();
    let mut result = json!({"schemaVersion":1,"geometryDecoded":false,"transformsReviewed":false,"packages":packages,"regions":regions,"warnings":warnings});
    publication::normalize(&mut result);
    Ok(result)
}
pub fn diagnostic(client: &Path, file: &str) -> R<V> {
    let b = file.as_bytes();
    if b.len() != 9
        || &b[5..] != b".unr"
        || b[2] != b'_'
        || !b[..2].iter().chain(&b[3..5]).all(u8::is_ascii_digit)
    {
        return Err("invalid map name".into());
    }
    let (p, scan) = load(&client.join("Maps"), file, Some(View::Diagnostic))?;
    let scan = scan.ok_or("missing map")?;
    let mut index = Index::default();
    index.add(&p)?;
    let mut result = region(
        Map {
            package: p,
            actors: scan.actors,
            level: scan.level,
        },
        &index,
        View::Diagnostic,
    );
    publication::normalize(&mut result);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolve_only_unique_typed_imports() {
        let map = Package {
            meta: json!({"file":"r.unr"}),
            tables: json!({"imports":[{"path":"Trees.Group.Elm","classPackage":"Engine","className":"StaticMesh"}]}),
        };
        let model = |entries: V| Package {
            meta: json!({"file":"trees.usx","sha256":"hash"}),
            tables: json!({"exports":entries}),
        };
        let link = |packages: &[Package], id| {
            let mut index = Index::default();
            for p in packages {
                index.add(p).unwrap()
            }
            index.link(&map, id, "Engine.StaticMesh")["status"].clone()
        };
        let e = json!({"ref":1,"path":"trees.group.elm","classPath":"Engine.StaticMesh"});
        assert_eq!(link(&[], None), "absent");
        assert_eq!(link(&[], Some(0)), "null");
        assert_eq!(link(&[], Some(-2)), "invalid");
        let status = |p: &[Package]| link(p, Some(-1));
        assert_eq!(status(&[]), "missing-package");
        assert_eq!(status(&[model(json!([]))]), "missing-object");
        assert_eq!(status(&[model(json!([e]))]), "external");
        assert_eq!(status(&[model(json!([e, e]))]), "ambiguous-object");
        assert_eq!(
            status(&[model(json!([e])), model(json!([e]))]),
            "ambiguous-package"
        );
        assert_eq!(
            status(&[model(
                json!([{"path":"trees.group.elm","classPath":"Engine.Texture"}])
            )]),
            "class-mismatch"
        );
    }
}
