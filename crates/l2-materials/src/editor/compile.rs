//! Decide which source maps can be reused and which frames require rendering.
use super::{R, V, invalid, json, list};
fn single(nodes: &[V]) -> Option<&V> {
    if nodes.len() != 2
        || !matches!(nodes[0]["type"].as_str(), Some("texture" | "animated"))
        || !nodes[1]["inputs"].get(1)?.is_null()
    {
        return None;
    }
    [1., 1., 0., 0., 0.]
        .iter()
        .enumerate()
        .all(|(i, v)| nodes[0]["values"][i].as_f64() == Some(*v))
        .then_some(&nodes[0])
}
fn image(node: &V, i: usize) -> &V {
    if node["image"].is_null() {
        &node["frames"][i]
    } else {
        &node["image"]
    }
}
fn enabled(v: &V) -> bool {
    match v {
        V::Null => false,
        V::Bool(x) => *x,
        V::Number(x) => x.as_f64() != Some(0.),
        V::String(x) => !x.is_empty(),
        _ => true,
    }
}
pub(super) fn plan(q: &V) -> R<V> {
    let g = &q[1];
    let sources = &q[2];
    let options = &q[3];
    if enabled(&g["missingUV"]) {
        return Ok(json!({"reason":"uv"}));
    }
    if enabled(&g["normal"]) {
        return Ok(json!({"reason":"normal"}));
    }
    let color = list(&g["color"])?;
    let layers = &g["layers"];
    let profile = &g["profile"];
    let edited = options["edited"] == true;
    let output = color.last().ok_or_else(invalid)?;
    if options["legacy"] == true
        && !edited
        && !enabled(&g["uvChannel"])
        && layers.is_null()
        && !enabled(&output["inputs"][1])
        && !profile
            .as_array()
            .is_some_and(|a| a.iter().take(4).any(enabled))
        && profile[26] != 4
    {
        return Ok(json!({"legacy":true}));
    }
    let direct = single(color);
    let base = direct
        .and_then(|node| image(node, 0).as_str())
        .and_then(|key| sources.get(key));
    let original = direct.and_then(|node| node["image"].as_str());
    let mut result = json!({"alpha":base.is_some_and(|s|s["hasAlpha"]==true),"original":original});
    if base.is_some() && original.is_some() && layers.is_null() && g["animation"].is_null() {
        result["hash"] = json!(original);
        return Ok(result);
    }
    let sequence = layers[0].as_f64() == Some(-23.)
        || color
            .iter()
            .any(|n| matches!(n["type"].as_str(), Some("sequence" | "fire" | "sampleUV")));
    let limit = if sequence { 256 } else { 1024 };
    let mut side = if edited {
        options["size"].as_u64().ok_or_else(invalid)?
    } else {
        128
    };
    for meta in sources.as_object().ok_or_else(invalid)?.values() {
        for key in ["width", "height"] {
            side = side.max(meta[key].as_u64().ok_or_else(invalid)?)
        }
    }
    side = side.min(limit);
    // JSON inputs may come from either the graph IR or a saved editor document.
    // An explicit count must never silently fall back to a single 2D texture.
    let count = if !layers.is_null() {
        &layers[2]
    } else if !g["animation"].is_null() {
        &g["animation"]["count"]
    } else {
        &json!(1)
    };
    let count = count
        .as_f64()
        .filter(|n| n.fract() == 0. && *n >= 1.)
        .ok_or_else(invalid)? as u64;
    if side == 0 || count == 0 || count > 64 * 1024 * 1024 / (side * side * 4) {
        return Ok(json!({"reason":"budget"}));
    }
    let mut raw = vec![];
    for i in 0..count as usize {
        let nodes = if i != 0 && !g["extra"].is_null() {
            list(&g["extra"][i - 1])?
        } else {
            color
        };
        let key = single(nodes).map(|node| image(node, i)).unwrap_or(&V::Null);
        let meta = &sources[key.as_str().unwrap_or_default()];
        raw.push(if meta["width"] == side && meta["height"] == side {
            key.clone()
        } else {
            V::Null
        });
    }
    result["side"] = json!(side);
    result["raw"] = V::Array(raw);
    Ok(result)
}
#[test]
fn reuse_or_render() {
    let mut q = json!(["compileMap",{"color":[{"type":"texture","values":[1,1,0,0,0],"image":"a"},{"inputs":["a",null]}]},{"a":{"width":512,"height":512,"hasAlpha":true}},{}]);
    assert_eq!(plan(&q).unwrap()["hash"], "a");
    q[1]["layers"] = json!([0, 0, 1]);
    assert_eq!(plan(&q).unwrap()["raw"], json!(["a"]));
    q[1]["layers"][2] = json!(65);
    assert_eq!(plan(&q).unwrap()["reason"], "budget");
    q[1]["layers"] = json!([-23, 0, 1]);
    assert_eq!(plan(&q).unwrap()["side"], 256);
    assert_eq!(plan(&q).unwrap()["raw"], json!([null]));
}

#[test]
fn integral_shader_parameters_do_not_collapse_texture_arrays() {
    let mut q =
        json!(["compileMap",{"color":[{}],"extra":[[{}],[{}]],"layers":[-1.0,1.0,3.0,0.0]}, {},{}]);
    assert_eq!(plan(&q).unwrap()["raw"], json!([null, null, null]));
    q[1]["layers"][2] = json!(2.5);
    assert!(plan(&q).is_err());
    q[1]["layers"] = json!([-23.0, 1.0, 3.0, 0.0]);
    q[2] = json!({"test":{"width":512,"height":512}});
    assert_eq!(plan(&q).unwrap()["side"], 256);
}
