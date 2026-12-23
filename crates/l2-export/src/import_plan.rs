//! Conservative import planning. Typed references count every candidate for budgeting.
mod trial;
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::{self, Error, Read, Write},
};
pub use trial::groups as trial_groups;
fn list(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn s(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn n(v: &V) -> u64 {
    v.as_u64().unwrap_or_default()
}
fn stem(p: &V) -> String {
    let file = s(&p["file"]).rsplit(['/', '\\']).next().unwrap_or_default();
    file.rsplit_once('.').map_or(file, |t| t.0).to_lowercase()
}
fn add(v: &mut V, count: u64) {
    *v = json!(n(v).saturating_add(count))
}
fn totals() -> V {
    json!({"mesh":0,"material":0,"texture":0,"other":0,"new":0,"changed":0,"verified":0,
 "registered":0,"repair":0,"qualified":0,"conflict":0,"unsupported":0,"working":0,"runtime":0})
}
fn closure(start: Vec<usize>, edges: &[Vec<usize>]) -> HashSet<usize> {
    let mut stack = start;
    let mut seen = HashSet::new();
    while let Some(i) = stack.pop() {
        if seen.insert(i) {
            stack.extend(&edges[i])
        }
    }
    seen
}
fn analyze(q: &V) -> io::Result<V> {
    let packages = q["packages"]
        .as_array()
        .ok_or_else(|| Error::other("Нет списка пакетов"))?;
    let library = &q["entries"];
    let mut stems = HashMap::<String, Vec<usize>>::new();
    let mut exports = HashMap::<String, Vec<(usize, &V)>>::new();
    let mut files = HashMap::new();
    for (i, p) in packages.iter().enumerate() {
        files.insert(s(&p["file"]), i);
        stems.entry(stem(p)).or_default().push(i);
        for o in list(&p["objects"]) {
            exports
                .entry(s(&o["path"]).to_lowercase())
                .or_default()
                .push((i, o));
        }
    }
    let mut identities = HashMap::new();
    for candidates in exports.values() {
        for (_, o) in candidates {
            let id = s(&o[if candidates.len() > 1 { "scoped" } else { "id" }]);
            if !id.is_empty() {
                *identities.entry(id).or_insert(0usize) += 1;
            }
        }
    }
    let mut present = HashSet::new();
    let mut total = totals();
    let mut rows = vec![];
    let mut forward = vec![vec![]; packages.len()];
    let mut reverse = forward.clone();
    let (mut blocked, mut dirty, mut roots) = (vec![], vec![], vec![]);
    let (mut source, mut unreadable, mut large, mut imports, mut issues) = (0u64, 0, 0, 0, 0);
    for (i, p) in packages.iter().enumerate() {
        let file = s(&p["file"]);
        if file.to_lowercase().ends_with(".usx") {
            roots.push(i)
        }
        let mut row = totals();
        for k in ["file", "bytes", "hash", "other"] {
            if let Some(value) = p.get(k) {
                row[k] = value.clone()
            }
        }
        source = source.saturating_add(n(&p["bytes"]));
        row["large"] = json!(n(&p["bytes"]) > 64 * 1024 * 1024);
        if row["large"] == true {
            large += 1
        }
        let mut deps = BTreeSet::new();
        let mut warnings = vec![];
        let mut revisit = vec![];
        let mut formats = json!({});
        let mut duplicates = json!({});
        if !s(&p["error"]).is_empty() {
            unreadable += 1;
            warnings.push(json!({"reason":"unreadable","detail":p["error"]}));
        }
        if stems[&stem(p)].len() != 1 {
            warnings.push(json!({"reason":"duplicate-package"}))
        }
        for o in list(&p["objects"]) {
            let kind = s(&o["kind"]);
            add(&mut row[kind], 1);
            let key = s(&o["path"]).to_lowercase();
            let repeat = exports[&key].len() > 1;
            let id = s(&o[if repeat { "scoped" } else { "id" }]);
            let conflict = if id.is_empty() {
                repeat
            } else {
                identities.get(id) != Some(&1)
            };
            let lookup = if repeat {
                format!("@{id}")
            } else {
                key.clone()
            };
            let prev = &library[&lookup];
            present.insert(lookup);
            let palette = s(&o["palette"]);
            let mut partner = &V::Null;
            if !palette.is_empty() {
                let outer = palette.split('.').next().unwrap_or_default().to_lowercase();
                let mut matches = stems
                    .get(&outer)
                    .into_iter()
                    .flatten()
                    .map(|&j| &packages[j])
                    .filter(|t| s(&t["file"]).to_lowercase().ends_with(".utx"));
                match (matches.next(),matches.next()){
        (Some(t),None)=>{partner=t;deps.insert(s(&t["file"]));}
        (first,_)=>warnings.push(json!({"reason":if first.is_some(){"ambiguous"}else{"missing"},"path":palette,"expected":"Engine.Palette"}))
       }
            }
            let pal = &prev["palette"];
            let stale = !pal.is_null()
                && (partner.is_null()
                    || partner["hash"] != pal["packageHash"]
                    || partner["file"] != pal["file"]
                    || o["palette"] != pal["path"]);
            let state = if conflict {
                "conflict"
            } else if prev.is_null() {
                "new"
            } else if stale
                || prev["hash"] != p["hash"]
                || prev["ref"] != o["ref"]
                || prev["classPath"] != o["classPath"]
                || s(&prev["file"]).to_lowercase() != file.to_lowercase()
            {
                "changed"
            } else {
                s(&prev["state"])
            };
            add(&mut row[state], 1);
            if repeat && !conflict {
                add(&mut row["qualified"], 1)
            }
            if conflict {
                if duplicates[&key].is_null() {
                    duplicates[&key] =
                        json!({"reason":"duplicate-object","path":o["path"],"count":0})
                }
                add(&mut duplicates[&key]["count"], 1);
            }
            if matches!(state, "repair" | "changed") {
                revisit.push(json!({"path":o["path"],"state":state}))
            }
            if kind == "texture" {
                let problem = s(&o["problem"]);
                if !problem.is_empty() {
                    add(&mut row["unsupported"], 1);
                    add(&mut formats[problem], 1)
                } else if state != "verified" {
                    for k in ["working", "runtime"] {
                        add(&mut row[k], n(&o[k]))
                    }
                }
            }
        }
        warnings.extend(duplicates.as_object().unwrap().values().cloned());
        row["formats"] = V::Array(
            formats
                .as_object()
                .unwrap()
                .iter()
                .map(|(reason, count)| json!({"reason":reason,"count":count}))
                .collect(),
        );
        for import in list(&p["imports"]) {
            imports += 1;
            let found = exports.get(&s(&import[0]).to_lowercase());
            let expected = s(&import[1]).to_lowercase();
            let mut count = 0;
            for &(j, o) in found.into_iter().flatten() {
                if s(&o["classPath"]).to_lowercase() == expected {
                    count += 1;
                    if j != i {
                        deps.insert(s(&packages[j]["file"]));
                    }
                }
            }
            if count != 1 {
                warnings.push(json!({"reason":if found.is_none(){"missing"}else if count==0{"class"}else{"ambiguous"},"path":import[0],"expected":import[1]}))
            }
        }
        for dep in &deps {
            let j = files[dep];
            forward[i].push(j);
            reverse[j].push(i);
        }
        if warnings.iter().any(|w| w["reason"] != "duplicate-package") || n(&row["unsupported"]) > 0
        {
            blocked.push(i)
        }
        if !revisit.is_empty() {
            dirty.push(i)
        }
        issues += warnings.len();
        row["issues"] = V::Array(warnings);
        row["dependencies"] = json!(deps);
        row["revisit"] = V::Array(revisit);
        for (key, v) in total.as_object_mut().unwrap() {
            add(v, n(&row[key]))
        }
        rows.push(row);
    }
    let review = closure(blocked, &reverse);
    let recheck = closure(dirty, &reverse);
    let scope = closure(roots, &forward);
    let mut meshes =
        json!({"count":scope.len(),"working":0,"runtime":0,"unsupported":0,"review":0,"large":0});
    for (i, row) in rows.iter_mut().enumerate() {
        row["review"] = json!(review.contains(&i));
        row["recheck"] = json!(recheck.contains(&i));
        if scope.contains(&i) {
            row["meshScope"] = json!(true);
            for k in ["working", "runtime", "unsupported", "large", "review"] {
                add(&mut meshes[k], n(&row[k]) + u64::from(row[k] == true))
            }
        }
    }
    let absent: Vec<_> = library
        .as_object()
        .ok_or_else(|| Error::other("Нет каталога"))?
        .keys()
        .filter(|k| !present.contains(*k))
        .collect();
    let mut report = json!({"schema":1,"revision":q["revision"],"free":q["free"],"total":total,"meshes":meshes,"absent":absent,
 "source":source,"unreadable":unreadable,"large":large,"imports":imports,"issues":issues,"review":review.len(),"recheck":recheck.len()});
    report["packages"] = V::Array(rows);
    Ok(report)
}
pub fn run(input: impl Read, out: impl Write) -> io::Result<()> {
    let mut bytes = Vec::new();
    input.take(512 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 512 * 1024 * 1024 {
        return Err(Error::other("План превышает 512 МиБ"));
    }
    let q: V = serde_json::from_slice(&bytes)?;
    drop(bytes);
    if q["operation"] == "trial" {
        serde_json::to_writer(out, &trial::groups(&q)?)?;
        return Ok(());
    }
    serde_json::to_writer(out, &report(q)?)?;
    Ok(())
}
pub fn report(mut q: V) -> io::Result<V> {
    if q.get("entries").is_none() {
        q["entries"] = json!({});
        #[cfg(windows)]
        if let Some(revision) = q["revision"].as_str() {
            q["entries"] = crate::catalog::plan_entries(&std::env::current_dir()?, revision)
                .map_err(|e| Error::other(e.to_string()))?;
        }
    }
    analyze(&q)
}
#[test]
fn cycle_propagates_review_and_recheck() {
    let q = json!({"entries":{"b.t":{"hash":"old"}},"packages":[
 {"file":"A.usx","objects":[{"kind":"mesh","path":"A.M","classPath":"M"}],"imports":[["B.T","T"]]},
 {"file":"B.utx","objects":[{"kind":"texture","path":"B.T","classPath":"T","problem":"format"}],"imports":[["A.M","M"]]}]});
    let report = analyze(&q).unwrap();
    for k in ["review", "recheck"] {
        assert_eq!(report[k], 2)
    }
    assert_eq!(report["meshes"]["count"], 2);
}

#[cfg(test)]
mod tests;
