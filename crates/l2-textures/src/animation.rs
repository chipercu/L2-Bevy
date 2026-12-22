//! AnimNext is a functional graph, independent of material dependencies.
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Error},
};
fn invalid() -> Error {
    Error::other("Неверная запись анимации")
}
fn text(v: &V) -> io::Result<&str> {
    v.as_str().ok_or_else(invalid)
}
fn merge(old: &[V], new: &[V]) -> io::Result<Vec<u8>> {
    let mut edited = HashMap::new();
    for a in old.iter().filter(|a| a["edited"] == true) {
        edited.insert(text(&a["id"])?, a);
    }
    let mut out = vec![];
    for a in new {
        if let Some(prev) = edited.remove(text(&a["id"])?) {
            if prev["source"] != a["source"] {
                return Err(Error::other(format!(
                    "Изменился источник правки {}",
                    prev["name"]
                )));
            }
            out.push(prev)
        } else {
            out.push(a)
        }
    }
    for a in old {
        if edited.contains_key(text(&a["id"])?) {
            if a["source"].as_array().is_some_and(|v| !v.is_empty()) {
                return Err(Error::other(format!(
                    "Изменился источник правки {}",
                    a["name"]
                )));
            }
            out.push(a)
        }
    }
    Ok(serde_json::to_vec(&out)?)
}

pub fn resolve(input: &[u8]) -> io::Result<Vec<u8>> {
    let (assets, rows, order): (Vec<V>, Vec<V>, Option<Vec<usize>>) =
        serde_json::from_slice(input)?;
    let Some(order) = order else {
        return merge(&assets, &rows);
    };
    let mut refs = HashMap::new();
    let mut paths = HashMap::new();
    let mut issues = vec![];
    let mut clips = vec![];
    for (i, a) in assets.iter().enumerate() {
        refs.insert(
            (text(&a["file"])?, a["ref"].as_i64().ok_or_else(invalid)?),
            i,
        );
        paths
            .entry(text(&a["path"])?.to_lowercase())
            .and_modify(|v| *v = None)
            .or_insert(Some(i));
    }
    let mut nodes = HashMap::new();
    let mut incoming = HashSet::new();
    let mut keys = vec![];
    for r in &rows {
        let file = text(&r["file"])?;
        let i = *refs
            .get(&(file, r["ref"].as_i64().ok_or_else(invalid)?))
            .ok_or_else(invalid)?;
        if assets[i]["path"] != r["path"] || nodes.contains_key(&i) {
            return Err(Error::other(format!(
                "Изменились данные AnimNext · {}",
                r["path"]
            )));
        }
        let link = r["next"].as_i64().unwrap_or(0);
        let target = r["target"].as_str().unwrap_or("").to_lowercase();
        let next = if link > 0 {
            refs.get(&(file, link)).copied()
        } else if link < 0 {
            paths.get(&target).copied().flatten()
        } else {
            None
        };
        let broken = link != 0
            && next
                .is_none_or(|j| assets[j]["path"].as_str().unwrap_or("").to_lowercase() != target);
        if broken {
            issues.push(
                json!({"path":r["path"],"target":r["target"],"ref":link,"reason":"unresolved"}),
            )
        } else if let Some(j) = next {
            incoming.insert(j);
        }
        nodes.insert(i, (r, if broken { None } else { next }, broken));
        keys.push(i);
    }
    let mut seen = HashSet::new();
    for roots in [true, false] {
        'walk: for &index in &order {
            let start = *keys.get(index).ok_or_else(invalid)?;
            if roots && incoming.contains(&start)
                || seen.contains(&start)
                || nodes[&start].1.is_none()
            {
                continue;
            }
            let first = &assets[start];
            let path = text(&first["path"])?;
            let mut chain = vec![];
            let mut at = HashMap::new();
            let mut cursor = Some(start);
            while let Some(i) = cursor {
                if at.contains_key(&i) {
                    break;
                }
                let (row, next, broken) = nodes.get(&i).copied().unwrap_or((&V::Null, None, false));
                if broken || chain.len() >= 4096 {
                    issues.push(
                        json!({"path":path,"reason":if broken{"broken-chain"}else{"length"}}),
                    );
                    continue 'walk;
                }
                seen.insert(i);
                at.insert(i, chain.len());
                chain.push((&assets[i], row));
                cursor = next;
            }

            if chain.len() < 2 {
                issues.push(json!({"path":path,"reason":"self"}));
                continue;
            }
            let torch =
                cursor.is_none() && path.eq_ignore_ascii_case("fx_e_t.flameset.de_fire_0000");
            let mut flags = vec![];
            let mut frames = vec![];
            let mut source = vec![];
            let mut rates = vec![];
            for &(a, r) in &chain {
                frames.push(&a["id"]);
                let mut row = json!({});
                for (v, fields) in [
                    (a, ["id", "file", "packageHash", "ref"].as_slice()),
                    (r, ["next", "target", "min", "max", "prime"].as_slice()),
                ] {
                    for &key in fields {
                        if let Some(value) = v.get(key) {
                            row[key] = value.clone()
                        }
                    }
                }
                source.push(row);
                if r.get("min").is_some() || r.get("max").is_some() {
                    rates.push(r)
                }
            }
            let r = rates.first().copied().unwrap_or(&V::Null);
            if torch {
                flags.push("loop-playback")
            }
            if rates.is_empty() {
                flags.push("no-rate")
            }
            if r["min"] != r["max"] {
                flags.push("range")
            }
            if let (Some(min), Some(max)) = (r["min"].as_f64(), r["max"].as_f64())
                && min > max
            {
                flags.push("inverted")
            }
            if rates
                .iter()
                .any(|v| v["min"] != r["min"] || v["max"] != r["max"])
            {
                flags.push("per-frame")
            }
            if chain
                .iter()
                .any(|(_, r)| r["prime"].as_f64().is_some_and(|x| x != 0.))
            {
                flags.push("prime")
            }
            if chain
                .iter()
                .any(|(a, _)| a["surface"].is_null() || a["surface"]["format"] == "G16")
            {
                flags.push("missing-pixels")
            }
            if chain.iter().any(|(a, _)| {
                ["width", "height"]
                    .iter()
                    .any(|k| a["surface"][*k] != first["surface"][*k])
            }) {
                flags.push("dimensions")
            }
            let fps = ["max", "min"]
                .into_iter()
                .map(|k| &r[k])
                .find(|v| v.as_f64().is_some_and(|v| v > 0. && v <= 240.))
                .cloned()
                .unwrap_or_else(|| {
                    flags.push("preview-rate");
                    json!(10)
                });
            let name = path.rsplit('.').next().unwrap_or(path);
            let mut stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
            if stem != name && stem.ends_with(['_', '-']) {
                stem = &stem[..stem.len() - 1]
            }
            clips.push(json!({"schema":1,"id":format!("anim-{}",text(&first["id"])?),"entry":first["id"],"name":if stem.is_empty(){name}else{stem},"frames":frames,"fps":fps,"loop":cursor.is_some()||torch,"loopStart":cursor.map(|i|at[&i]).unwrap_or(0),"source":source,"flags":flags}));
        }
    }
    Ok(serde_json::to_vec(&json!({"clips":clips,"issues":issues}))?)
}
