//! Validate the browser's graph before lowering it. nodes.json mirrors web/material-model.mjs.
use super::*;
use std::collections::{HashMap, HashSet};
pub fn order(doc: &V) -> R<V> {
    static RULES: std::sync::OnceLock<V> = std::sync::OnceLock::new();
    let rules = RULES.get_or_init(|| serde_json::from_str(include_str!("nodes.json")).unwrap());
    let name = text(&doc["name"])?;
    let items = list(&doc["nodes"])?;
    if doc["schema"] != 1
        || name.trim().is_empty()
        || name.encode_utf16().count() > 80
        || !matches!(doc["size"].as_u64(), Some(256 | 512 | 1024))
        || items.len() > 48
    {
        return Err(invalid());
    }
    let mut nodes = HashMap::new();
    let mut output = None;
    for n in items {
        let k = text(&n["type"])?;
        let rule = list(&rules[k])?;
        let id = n["id"]
            .as_u64()
            .filter(|x| (1..=9007199254740991).contains(x))
            .ok_or_else(invalid)?;
        let values = list(&n["values"])?;
        if nodes.insert(id, n).is_some()
            || rule[0] != list(&n["inputs"])?.len()
            || rule.len() != values.len() + 1
            || ["x", "y"]
                .iter()
                .any(|&key| !n[key].as_f64().is_some_and(|x| x.abs() <= 32000.))
        {
            return Err(invalid());
        }
        for (v, r) in values.iter().zip(&rule[1..]) {
            if r == "color" {
                let c = text(v)?;
                if c.len() != 7
                    || !c.starts_with('#')
                    || !c[1..].bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(invalid());
                }
            } else {
                let x = v.as_f64().ok_or_else(invalid)?;
                if x < r[0].as_f64().unwrap()
                    || x > r[1].as_f64().unwrap()
                    || r[2] == true && x.fract() != 0.
                {
                    return Err(invalid());
                }
            }
        }
        match k {
            "output" if output.replace(id).is_some() => return Err(invalid()),
            "texture" if !hex(&n["image"], 64) => return Err(invalid()),
            "fire" if !n["ramp"].is_null() && !hex(&n["ramp"], 2048) => return Err(invalid()),
            "animated" => {
                let frames = list(&n["frames"])?;
                if !(2..=256).contains(&frames.len())
                    || frames.iter().any(|x| !hex(x, 64))
                    || !values[7].as_u64().is_some_and(|x| x <= frames.len() as u64)
                {
                    return Err(invalid());
                }
            }
            "checker" | "channel" if values.last().and_then(V::as_i64).is_none() => {
                return Err(invalid());
            }
            _ => {}
        }
    }
    let mut active = HashSet::new();
    let mut visited = HashSet::new();
    let mut result = vec![];
    let output = output.ok_or_else(invalid)?;
    for root in std::iter::once(output).chain(nodes.keys().copied()) {
        let used = root == output;
        let mut stack = vec![(root, false)];
        while let Some((id, exit)) = stack.pop() {
            if visited.contains(&id) {
                continue;
            }
            let n = *nodes.get(&id).ok_or_else(invalid)?;
            if exit {
                active.remove(&id);
                visited.insert(id);
                if used {
                    result.push(n.clone())
                }
                continue;
            }
            if !active.insert(id) {
                return Err(Error::other("Цикл в графе"));
            }
            stack.push((id, true));
            let k = text(&n["type"])?;
            let v = &n["values"];
            let inputs = list(&n["inputs"])?;
            if used && k == "combine" && (v[0] == 8 || v[1] == 5) {
                return Err(invalid());
            }
            for (i, port) in inputs.iter().enumerate().rev() {
                if !port.is_null() {
                    let child = port.as_u64().ok_or_else(invalid)?;
                    if child == output {
                        return Err(invalid());
                    }
                    stack.push((child, false));
                    continue;
                }
                if used
                    && !match k {
                        "userTexture" => i != 0 && v[0] != i,
                        "step" => i >= 2 && v[0] != i,
                        "sequence" => {
                            i >= 2
                                && v[1 + 2 * i].as_f64() == Some(0.)
                                && inputs[i + 1..].iter().all(V::is_null)
                        }
                        "combine" => i == 2 && v[0].as_f64().is_some_and(|x| x < 5.) && v[1] != 0,
                        "mix" | "combiner" => i == 2,
                        "output" => i == 1,
                        _ => false,
                    }
                {
                    return Err(Error::other("Подключите вход узла"));
                }
            }
        }
    }
    Ok(V::Array(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_cycles_even_when_disconnected() {
        let mut graph = json!({"schema":1,"size":256,"name":"Test","nodes":[{"id":2,"type":"output","values":[],"inputs":[1,null],"x":1,"y":2},{"id":1,"type":"color","values":["#ffeeaa",1],"inputs":[],"x":0,"y":0}]});
        assert_eq!(order(&graph).unwrap()[0]["id"], 1);
        graph["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":3,"type":"output","values":[],"inputs":[1,null],"x":0,"y":0}));
        assert!(order(&graph).is_err());
        graph["nodes"][2] =
            json!({"id":3,"type":"coordinates","values":[0],"inputs":[3],"x":0,"y":0});
        assert!(order(&graph).is_err());
        graph["nodes"][2]["inputs"][0] = json!(1);
        assert_eq!(order(&graph).unwrap().as_array().unwrap().len(), 2);
        graph["nodes"][1]["values"][1] = json!(2);
        assert!(order(&graph).is_err());
    }
}
