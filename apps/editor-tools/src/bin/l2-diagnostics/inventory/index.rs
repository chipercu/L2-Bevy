use super::*;
type Row<'a> = (&'a V, &'a V);
#[derive(Default)]
pub struct Index<'a> {
    pub files: Map<String, Vec<&'a V>>,
    pub objects: Map<String, Vec<Row<'a>>>,
    pub classes: Map<String, Vec<&'a V>>,
    declared: Map<(String, i64, String), Vec<Row<'a>>>,
}
pub struct Chain {
    pub names: Vec<String>,
    pub status: &'static str,
    pub at: Option<String>,
}
impl Chain {
    pub fn classification(&self) -> (&'static str, &'static str, Option<&str>) {
        if self
            .names
            .iter()
            .chain(self.at.iter())
            .any(|s| s.eq_ignore_ascii_case("Engine.Material"))
        {
            ("material", "material-root", None)
        } else {
            (
                if self.status == "root" {
                    "other"
                } else {
                    "unknown"
                },
                self.status,
                self.at.as_deref(),
            )
        }
    }
}
fn target((p, e): Row) -> V {
    json!({"file":p["file"],"packageHash":p["sha256"],"ref":e["ref"],"path":e["path"],"classPath":e["classPath"]})
}
impl<'a> Index<'a> {
    pub fn new(packages: &'a [V]) -> Self {
        let mut idx = Self::default();
        for p in packages {
            idx.files.entry(fold(&p["package"])).or_default().push(p);
            for e in list(&p["exports"]) {
                let path = fold(&e["path"]);
                if !path.is_empty() {
                    idx.objects.entry(path.clone()).or_default().push((p, e));
                    if e["classRef"] == 0 {
                        idx.classes.entry(path).or_default().push(e)
                    }
                }
                let ty = fold(&e["classPath"]);
                if let Some(name) = ty
                    .strip_prefix("core.")
                    .and_then(|s| s.strip_suffix("property"))
                    && !name.is_empty()
                    && name.bytes().all(|b| b.is_ascii_alphabetic())
                    && num(&e["outer"]) > 0
                {
                    let owner = &p["exports"][uint(&e["outer"]) - 1];
                    if owner["classRef"] == 0 && !owner["path"].is_null() {
                        idx.declared
                            .entry((
                                text(&p["file"]).to_owned(),
                                num(&owner["ref"]),
                                fold(&e["name"]),
                            ))
                            .or_default()
                            .push((p, e))
                    }
                }
            }
        }
        idx
    }
    fn lookup(&self, id: &str) -> Result<&V, &'static str> {
        let key = id.to_lowercase();
        let count = self
            .files
            .get(key.split('.').next().unwrap())
            .map_or(0, Vec::len);
        if count > 1 {
            return Err("ambiguous-package");
        }
        match self.classes.get(&key).map(Vec::as_slice) {
            Some([e]) => Ok(e),
            Some(_) => Err("ambiguous-class"),
            None => Err(if count > 0 {
                "missing-class"
            } else {
                "missing-package"
            }),
        }
    }
    pub fn chain(&self, id: &str) -> Chain {
        let mut names = vec![];
        let mut seen = Set::new();
        let mut next = id;
        let status = loop {
            if next.is_empty() {
                break "invalid-class";
            }
            let key = next.to_lowercase();
            if !seen.insert(key.clone()) {
                break "cycle";
            }
            if names.len() >= 128 {
                break "depth-limit";
            }
            if matches!(key.as_str(), "core.object" | "core.class") {
                names.push(next.to_string());
                next = "";
                break "root";
            }
            let e = match self.lookup(next) {
                Ok(e) => e,
                Err(reason) => break reason,
            };
            names.push(text(&e["path"]).to_string());
            if text(&e["superPath"]).is_empty() {
                next = text(&e["path"]);
                break "no-super";
            }
            next = text(&e["superPath"]);
        };
        Chain {
            names,
            status,
            at: (!next.is_empty()).then(|| next.to_string()),
        }
    }
    pub fn compatible(&self, actual: &str, expected: &str) -> &'static str {
        if actual.is_empty() || expected.is_empty() {
            return "unknown";
        }
        if actual.to_lowercase() == expected.to_lowercase() {
            return "exact";
        }
        let c = self.chain(actual);
        if c.names
            .iter()
            .any(|s| s.to_lowercase() == expected.to_lowercase())
        {
            "derived"
        } else if c.status == "root" {
            "incompatible"
        } else {
            "unknown"
        }
    }
    pub fn property(&self, chain: &Chain, name: &str) -> V {
        for cls in &chain.names {
            let Ok(owner) = self.lookup(cls) else {
                continue;
            };
            let path = cls.to_lowercase();
            let Some((pkg, _)) = self
                .objects
                .get(&path)
                .and_then(|v| v.iter().find(|(_, e)| e["classRef"] == 0))
            else {
                continue;
            };
            if let Some(rows) = self.declared.get(&(
                text(&pkg["file"]).to_owned(),
                num(&owner["ref"]),
                name.to_lowercase(),
            )) {
                if rows.len() != 1 {
                    return json!({"status":"ambiguous-property","owner":cls});
                }
                let (p, e) = rows[0];
                return json!({"status":"declared","owner":cls,"path":e["path"],"propertyClass":e["classPath"],"source":{"file":p["file"],"packageSha256":p["sha256"],"ref":e["ref"],"offset":e["offset"],"size":e["size"]}});
            }
        }
        json!({"status":if chain.status=="root"{"undeclared"}else{"unknown-inheritance"},"at":chain.at})
    }
    pub fn resolve(&self, p: &V, id: i64) -> V {
        let invalid = json!({"status":"invalid","ref":id});
        if id == 0 {
            return json!({"status":"null","ref":0});
        }
        if id > 0 {
            let e = &p["exports"][id as usize - 1];
            return if e["path"].is_null() {
                invalid
            } else {
                json!({"status":"local","ref":id,"target":target((p,e))})
            };
        }
        let imp = &p["imports"][id.unsigned_abs() as usize - 1];
        let path = text(&imp["path"]);
        if path.is_empty() {
            return invalid;
        }
        let n = self
            .files
            .get(path.split('.').next().unwrap().to_lowercase().as_str())
            .map_or(0, Vec::len);
        let fail = |status: &str| json!({"status":status,"ref":id,"path":path});
        if n > 1 {
            return fail("ambiguous-package");
        }
        if imp["outer"] == 0 && fold(&imp["className"]) == "package" {
            return fail(if n == 0 { "missing-package" } else { "package" });
        }
        let Some(rows) = self.objects.get(&path.to_lowercase()) else {
            return fail(if n == 0 {
                "missing-package"
            } else {
                "missing-object"
            });
        };
        if rows.len() > 1 {
            let mut v = fail("ambiguous-object");
            v["candidates"] = V::Array(rows.iter().copied().map(target).collect());
            return v;
        }
        let expected = format!("{}.{}", text(&imp["classPackage"]), text(&imp["className"]));
        let compatibility = self.compatible(text(&rows[0].1["classPath"]), &expected);
        if matches!(compatibility, "exact" | "derived") {
            json!({"status":"external","compatibility":compatibility,"ref":id,"target":target(rows[0])})
        } else {
            json!({"status":"class-mismatch","compatibility":compatibility,"ref":id,"path":path,"expected":expected,"target":target(rows[0])})
        }
    }
}
pub fn tag_status(decl: &V, kind: i64) -> &str {
    if decl["status"] != "declared" {
        return text(&decl["status"]);
    }
    let good = match fold(&decl["propertyClass"]).as_str() {
        "core.byteproperty" => kind == 1,
        "core.intproperty" => kind == 2,
        "core.boolproperty" => kind == 3,
        "core.floatproperty" => kind == 4,
        "core.objectproperty" => kind == 5,
        "core.nameproperty" => kind == 6,
        "core.structproperty" => (10..=12).contains(&kind),
        _ => return "type-unverified",
    };
    if good {
        "type-matched"
    } else {
        "type-mismatch"
    }
}
