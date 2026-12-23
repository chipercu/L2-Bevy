//! Offline audit of explicit object references. No shader evaluation or inferred defaults.
use super::{R, V, json};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

fn array<'a>(v: &'a V, key: &str) -> R<&'a Vec<V>> {
    v[key]
        .as_array()
        .ok_or_else(|| format!("missing array {key}").into())
}
fn field<'a>(v: &'a V, key: &str) -> R<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| format!("missing string {key}").into())
}
fn pick(v: &V, keys: &str) -> V {
    let mut result = json!({});
    for k in keys.split_whitespace() {
        if let Some(value) = v.get(k) {
            result[k] = value.clone()
        }
    }
    result
}
fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.to_lowercase().bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char)
        } else {
            write!(out, "%{b:02X}").unwrap()
        }
    }
    out
}
fn key(p: &V, m: &V) -> R<String> {
    Ok(serde_json::to_string(&(
        field(p, "file")?,
        m["ref"].as_i64().ok_or("missing ref")?,
    ))?)
}
fn bump(v: &mut V, name: &str) {
    v[name] = json!(v[name].as_u64().unwrap() + 1)
}
pub fn build(report: &V) -> R<V> {
    let mut packages = array(report, "packages")?.iter().collect::<Vec<_>>();
    packages.sort_by(|a, b| {
        a["file"]
            .as_str()
            .unwrap_or("")
            .encode_utf16()
            .cmp(b["file"].as_str().unwrap_or("").encode_utf16())
    });
    let mut sources = vec![];
    let mut ids = Map::new();
    let mut counts = Map::new();
    let mut names = Map::new();
    let mut entries = vec![];
    for p in packages {
        let name = field(p, "package")?.to_lowercase();
        *names.entry(name.clone()).or_insert(0usize) += 1;
        sources.push(pick(p, "file package sha256 version license"));
        let mut materials = array(p, "materials")?.iter().collect::<Vec<_>>();
        materials.sort_by_key(|m| m["ref"].as_i64());
        for m in materials {
            let k = key(p, m)?;
            let candidate = m["path"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| format!("{}/{}", encode(&name), encode(s)));
            if let Some(id) = &candidate {
                *counts.entry(id.clone()).or_insert(0usize) += 1;
            }
            if ids.insert(k.clone(), None).is_some() {
                return Err(format!("duplicate source object {k}").into());
            }
            entries.push((p, m, k, candidate, name.clone()));
        }
    }
    for (_, _, k, candidate, name) in &entries {
        if let Some(id) = candidate
            && names[name] == 1
            && counts[id] == 1
        {
            ids.insert(k.clone(), Some(id.clone()));
        }
    }
    let mut stats = json!({"objects":entries.len(),"identified":0,"identityConflicts":0,"propertyErrors":0,"edges":0,"materialEdges":0,"otherObjectEdges":0,"nullEdges":0,"unresolvedEdges":0});
    let mut nodes = vec![];
    for (p, m, k, candidate, _) in entries {
        let id = &ids[&k];
        bump(
            &mut stats,
            if id.is_some() {
                "identified"
            } else {
                "identityConflicts"
            },
        );
        let props = &m["properties"];
        if props.is_null() || !props["error"].is_null() {
            bump(&mut stats, "propertyErrors")
        }
        let mut edges = vec![];
        for t in props["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["decoded"]["kind"] == "object")
        {
            bump(&mut stats, "edges");
            let r = &t["reference"];
            let status = r["status"].as_str().unwrap_or("unresolved");
            let mut e = json!({"property":t["name"]});
            for field in ["index", "offset"] {
                if let Some(value) = t.get(field) {
                    e[field] = value.clone()
                }
            }
            e["signedRef"] = t["decoded"]["ref"].clone();
            e["status"] = json!(status);
            let target = &r["target"];
            let kind = match status {
                "null" => "null",
                "local" | "external" if target.is_object() => {
                    e["targetSource"] = target.clone();
                    match ids.get(&key(target, target)?) {
                        Some(Some(id)) => {
                            e["kind"] = json!("material");
                            e["targetId"] = json!(id);
                            "material"
                        }
                        Some(None) => {
                            e["kind"] = json!("unresolved");
                            e["reason"] = json!("target identity conflict");
                            "unresolved"
                        }
                        None => "non-catalog-object",
                    }
                }
                _ => {
                    e["kind"] = json!("unresolved");
                    e["reason"] = json!(r["status"].as_str().unwrap_or("reference not resolved"));
                    if !r.is_null() {
                        e["reference"] = r.clone()
                    }
                    "unresolved"
                }
            };
            e["kind"] = json!(kind);
            bump(
                &mut stats,
                match kind {
                    "material" => "materialEdges",
                    "null" => "nullEdges",
                    "unresolved" => "unresolvedEdges",
                    _ => "otherObjectEdges",
                },
            );
            edges.push(e);
        }
        let mut src = json!({"file":p["file"],"package":p["package"],"packageSha256":p["sha256"],"version":p["version"],"license":p["license"]});
        src.as_object_mut().unwrap().append(
            pick(m, "ref path classPath offset size objectSha256")
                .as_object_mut()
                .unwrap(),
        );
        let mut node =
            json!({"id":id,"candidateId":candidate,"sourceKey":k,"source":src,"properties":props});
        if props.is_null() {
            node["properties"] = json!({"error":"not inspected"})
        }
        if let Some(d) = m.get("defaultsEvidence") {
            node["defaultsEvidence"] = d.clone()
        }
        node["edges"] = edges.into();
        for key in ["texture", "paletteEvidence"] {
            if let Some(v) = m.get(key) {
                node[key] = v.clone()
            }
        }
        nodes.push(node);
    }
    let diagnostics = dependencies(&nodes)?;
    let mut result = json!({"schemaVersion":1,"kind":"l2-original-material-audit","runtimeReady":false,"identityPolicy":"case-folded package/full object path, percent encoded; ambiguous IDs are withheld","defaultsStatus":"not-authoritative","sources":sources,"nodes":null,"dependencyDiagnostics":diagnostics});
    result["nodes"] = V::Array(nodes);
    let bytes = l2_export::interchange::compact_json(&result)?;
    stats["catalogSha256"] = json!(super::hash(bytes.as_bytes())?);
    result["summary"] = stats;
    Ok(result)
}

// Iterative Kosaraju avoids recursion on arbitrarily long chains.
fn components(next: &[Set<usize>], back: &[Set<usize>]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; next.len()];
    let mut order = vec![];
    for start in 0..next.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![(start, next[start].iter())];
        while let Some((u, it)) = stack.last_mut() {
            if let Some(&v) = it.next() {
                if !seen[v] {
                    seen[v] = true;
                    stack.push((v, next[v].iter()))
                }
            } else {
                order.push(*u);
                stack.pop();
            }
        }
    }
    seen.fill(false);
    let mut result = vec![];
    for start in order.into_iter().rev() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut group = vec![];
        while let Some(u) = stack.pop() {
            group.push(u);
            for &v in &back[u] {
                if !seen[v] {
                    seen[v] = true;
                    stack.push(v)
                }
            }
        }
        if group.len() > 1 || next[start].contains(&start) {
            group.sort_unstable();
            result.push(group)
        }
    }
    result.sort_unstable();
    result
}
fn material_edges(n: &V) -> impl Iterator<Item = &V> {
    n["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == "material")
}
fn dependencies(nodes: &[V]) -> R<V> {
    let mut by_id = Map::new();
    for n in nodes {
        if let Some(id) = n["id"].as_str()
            && by_id.insert(id, n).is_some()
        {
            return Err("duplicate material id".into());
        }
    }
    let ids = by_id.keys().copied().collect::<Vec<_>>();
    let index = ids
        .iter()
        .enumerate()
        .map(|(i, &s)| (s, i))
        .collect::<Map<_, _>>();
    let mut next = vec![Set::new(); ids.len()];
    let mut back = next.clone();
    let (mut explicit, mut broken, mut this) = (0usize, 0usize, 0usize);
    for (u, n) in by_id.values().enumerate() {
        for e in material_edges(n) {
            explicit += 1;
            if let Some(&v) = e["targetId"].as_str().and_then(|id| index.get(id)) {
                next[u].insert(v);
                back[v].insert(u);
                if u == v {
                    this += 1
                }
            } else {
                broken += 1
            }
        }
    }
    let mut shared = back
        .iter()
        .enumerate()
        .filter(|(_, s)| s.len() > 1)
        .map(|(i, s)| (std::cmp::Reverse(s.len()), ids[i]))
        .collect::<Vec<_>>();
    shared.sort_unstable();
    let top = shared
        .iter()
        .take(10)
        .map(|(count, id)| json!({"id":id,"users":count.0}))
        .collect::<Vec<_>>();
    let mut cycles = vec![];
    let mut details = vec![];
    let mut cyclic = 0usize;
    for group in components(&next, &back) {
        cyclic += group.len();
        let members = group.iter().map(|&i| ids[i]).collect::<Set<_>>();
        let mut classes = Set::new();
        let mut counts = Map::new();
        for id in &members {
            let node = by_id[id];
            classes.insert(node["source"]["classPath"].as_str().unwrap_or("(unknown)"));
            for e in material_edges(node) {
                if e["targetId"]
                    .as_str()
                    .is_some_and(|id| members.contains(id))
                {
                    *counts
                        .entry(e["property"].as_str().unwrap_or("(unknown)"))
                        .or_insert(0usize) += 1;
                }
            }
        }
        let animation = classes.len() == 1
            && classes.contains("Engine.Texture")
            && !counts.is_empty()
            && counts
                .keys()
                .all(|&k| matches!(k, "AnimNext" | "AnimCurrent"));
        let props = counts
            .into_iter()
            .map(|(property, count)| json!({"property":property,"count":count}))
            .collect::<Vec<_>>();
        let class = if animation {
            "texture-animation-links"
        } else {
            "unclassified-reference-cycle"
        };
        details.push(json!({"nodes":group.len(),"firstId":ids[group[0]],"classes":classes,"properties":props,"classification":class}));
        cycles.push(members);
    }
    Ok(
        json!({"nodes":ids.len(),"explicitMaterialEdges":explicit,"uniqueMaterialEdges":next.iter().map(Set::len).sum::<usize>(),"brokenTargets":broken,"selfEdges":this,"cyclicComponents":cycles.len(),"cyclicNodes":cyclic,"sharedTargets":shared.len(),"topSharedTargets":top,"cycles":cycles,"cycleDetails":details}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity() {
        assert_eq!(encode("Ä A/!"), "%C3%A4%20a%2F!");
        let p = json!({"file":"a","package":"A","materials":[{"path":"A.S","ref":1}]});
        let mut b = p.clone();
        b["file"] = json!("b");
        let out = build(&json!({"packages":[p,b]})).unwrap();
        assert_eq!(out["summary"]["identityConflicts"], 2);
        assert!(build(&json!({"packages":[p,p]})).is_err());
    }
    #[test]
    fn cycles() {
        let n = |id: &str, targets: &[&str]| json!({"id":id,"source":{"classPath":"Engine.Texture"},"edges":targets.iter().map(|t|json!({"kind":"material","targetId":t,"property":"AnimNext"})).collect::<Vec<_>>()});
        let v = dependencies(&[
            n("a", &["b", "b"]),
            n("b", &["a", "c"]),
            n("c", &["c"]),
            n("d", &["b", "missing"]),
        ])
        .unwrap();
        assert_eq!(v["cycles"], json!([["a", "b"], ["c"]]));
        assert_eq!(v["sharedTargets"], 2);
        assert_eq!(v["brokenTargets"], 1);
        assert_eq!(
            v["cycleDetails"][0]["classification"],
            "texture-animation-links"
        );
    }
}

/// Follow explicit references only, bounding traversal even for cyclic inputs.
pub fn closure(nodes: &[V], root: &str, limit: usize) -> R<V> {
    if !(1..=65536).contains(&limit) {
        return Err("closure limit".into());
    }
    let mut lookup = Map::new();
    for n in nodes {
        if let Some(id) = n["id"].as_str()
            && lookup.insert(id, n).is_some()
        {
            return Err("duplicate material id".into());
        }
    }
    if !lookup.contains_key(root) {
        return Ok(json!({"status":"unknown-root","ids":[]}));
    }
    let mut seen = Set::from([root]);
    let mut stack = vec![root];
    let mut unresolved = 0usize;
    let mut truncated = false;
    'search: while let Some(id) = stack.pop() {
        let n = lookup[id];
        let mut targets = vec![];
        for edge in array(n, "edges")? {
            if edge["kind"] == "material" {
                match edge["targetId"].as_str().filter(|s| lookup.contains_key(s)) {
                    Some(target) => targets.push(target),
                    None => unresolved += 1,
                }
            } else if edge["kind"] == "unresolved" {
                unresolved += 1
            }
        }
        for target in targets {
            if seen.contains(target) {
                continue;
            }
            if seen.len() == limit {
                truncated = true;
                break 'search;
            }
            seen.insert(target);
            stack.push(target);
        }
    }
    let status = if truncated {
        "limit"
    } else if unresolved > 0 {
        "incomplete"
    } else {
        "complete"
    };
    Ok(json!({"status":status,"ids":seen,"unresolved":unresolved}))
}
pub fn run(args: &[String]) -> R<()> {
    use std::io::Write;
    let input: V = serde_json::from_reader(std::io::stdin().lock())?;
    let v = match args {
        [] => build(&input)?,
        [flag] if flag == "--summary" => pick(&build(&input)?, "summary dependencyDiagnostics"),
        [flag] if flag == "--dependencies" => dependencies(array(&input, "nodes")?)?,
        [flag, id, limit] if flag == "--closure" => {
            closure(array(&input, "nodes")?, id, limit.parse()?)?
        }
        _ => return Err("invalid material-graphs arguments".into()),
    };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    serde_json::to_writer(&mut out, &v)?;
    out.flush()?;
    Ok(())
}
