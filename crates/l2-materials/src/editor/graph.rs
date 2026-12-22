//! Compile validated editor nodes to the maps and scalar profile consumed by MAT1.
use super::*;
use std::collections::{HashMap, HashSet};
mod layers;
type Id = u64;
fn id(n: &V) -> Id {
    n["id"].as_u64().unwrap_or(0)
}
fn port(n: &V, i: usize) -> Id {
    n["inputs"][i].as_u64().unwrap_or(0)
}
fn kind(n: &V) -> &str {
    n["type"].as_str().unwrap_or_default()
}
fn val(n: &V, i: usize) -> f64 {
    n["values"][i].as_f64().unwrap_or_default()
}
fn slot(i: Id) -> V {
    if i == 0 { V::Null } else { json!(i) }
}
fn stage(n: &V) -> Option<usize> {
    let t = match kind(n) {
        "spin" | "wave" => "oscillate",
        "fadeLinear" => "fade",
        k => k,
    };
    [
        "scale",
        "rotate",
        "oscillate",
        "pan",
        "environment",
        "overlay",
        "specular",
        "envOpacity",
        "fade",
        "normal",
        "shader",
        "emissive",
        "blend",
    ]
    .iter()
    .position(|&k| k == t)
}
fn local(n: &V) -> bool {
    matches!(
        kind(n),
        "scale" | "pan" | "rotate" | "oscillate" | "wave" | "spin"
    )
}
struct Graph {
    map: HashMap<Id, V>,
    original: HashMap<Id, V>,
    out: Id,
    required: Vec<u64>,
}
impl Graph {
    fn node(&self, i: Id) -> &V {
        self.map.get(&i).unwrap_or(&V::Null)
    }
    fn channels(&self, i: Id) -> R<Vec<u64>> {
        let mut stack = vec![(i, None)];
        let mut seen = HashSet::new();
        let mut result = vec![];
        while let Some((key, mut channel)) = stack.pop() {
            if key == 0 || !seen.insert((key, channel)) {
                continue;
            }
            let n = self.original.get(&key).ok_or_else(invalid)?;
            if kind(n) == "coordinates" {
                let uv = val(n, 0) as u64;
                if channel.is_some_and(|v| v != uv) {
                    return Err(Error::other("Конфликт UV в цепочке"));
                }
                channel = Some(uv)
            }
            if matches!(kind(n), "texture" | "animated" | "checker") {
                let uv = channel.unwrap_or(0);
                if !result.contains(&uv) {
                    result.push(uv)
                }
            }
            for v in list(&n["inputs"])?.iter().rev() {
                stack.push((v.as_u64().unwrap_or(0), channel))
            }
        }
        Ok(result)
    }
    fn channel(&self, i: Id) -> R<Option<u64>> {
        let c = self.channels(i)?;
        Ok(if c.len() == 1 { Some(c[0]) } else { None })
    }
    fn new(active: &V) -> R<Self> {
        let nodes = list(active)?;
        if nodes.len() > 48 {
            return Err(invalid());
        }
        let out = id(nodes.last().ok_or_else(invalid)?);
        let mut map = HashMap::new();
        let mut selected = HashMap::new();
        for row in nodes {
            if id(row) == 0 || map.contains_key(&id(row)) || selected.contains_key(&id(row)) {
                return Err(invalid());
            }
            let mut n = row.clone();
            for input in n["inputs"].as_array_mut().ok_or_else(invalid)? {
                if let Some(k) = input.as_u64() {
                    let resolved = *selected.get(&k).unwrap_or(&k);
                    if !map.contains_key(&resolved) {
                        return Err(invalid());
                    }
                    *input = slot(resolved)
                }
            }
            if matches!(kind(&n), "userTexture" | "step" | "trigger") {
                selected.insert(id(&n), port(&n, val(&n, 0) as usize));
            } else {
                map.insert(id(&n), n);
            }
        }
        let mut g = Self {
            original: map.clone(),
            map,
            out,
            required: vec![],
        };
        g.required = g.channels(out)?;
        let mut aliases = HashMap::new();
        for n in nodes {
            if let Some(m) = g.map.get_mut(&id(n)) {
                for v in m["inputs"].as_array_mut().ok_or_else(invalid)? {
                    if let Some(k) = v.as_u64() {
                        *v = slot(*aliases.get(&k).unwrap_or(&k))
                    }
                }
                if kind(m) == "coordinates" {
                    aliases.insert(id(m), port(m, 0));
                }
            }
        }
        Ok(g)
    }
    fn visit(&self, key: Id, seen: &mut HashSet<Id>, rows: &mut Vec<V>) -> R<()> {
        if key == 0 || !seen.insert(key) {
            return Ok(());
        }
        let n = self.node(key);
        for input in list(&n["inputs"])? {
            self.visit(input.as_u64().unwrap_or(0), seen, rows)?
        }
        rows.push(n.clone());
        Ok(())
    }
    fn bake(&self, color: Id, alpha: Id, vertex: bool, sampled: Option<&mut V>) -> R<Vec<V>> {
        let mut rows = vec![];
        let mut seen = HashSet::new();
        self.visit(color, &mut seen, &mut rows)?;
        self.visit(alpha, &mut seen, &mut rows)?;
        let mut out = self.node(self.out).clone();
        out["inputs"] = json!([slot(color), slot(alpha)]);
        rows.push(out);
        if let Some(clip) = sampled
            && rows.iter().any(local)
            && rows
                .iter()
                .any(|n| matches!(kind(n), "combine" | "multiply" | "add" | "mix" | "combiner"))
        {
            rows = self.branches(rows, clip)?;
        }
        for n in &mut rows {
            if stage(n).is_some() {
                return Err(Error::other(format!(
                    "{} · подключите после смешивания, перед выходом",
                    kind(n)
                )));
            }
            match kind(n) {
                "vertex" if vertex && id(n) == color => {
                    n["type"] = json!("color");
                    n["values"] = json!(["#ffffff", 1])
                }
                "vertex" | "vertexMix" => {
                    return Err(Error::other(
                        "Используйте VertexColor как маску Combiner или цвет поверхности",
                    ));
                }
                "cube"
                    if list(&n["inputs"])?.iter().any(|v| {
                        !matches!(
                            kind(self.node(v.as_u64().unwrap_or(0))),
                            "texture" | "animated"
                        )
                    }) =>
                {
                    return Err(Error::other("Для каждой грани Cubemap подключите текстуру"));
                }
                "combiner" => {
                    let op = val(n, 0) as usize;
                    let k = val(n, 1);
                    if op != 2 && port(n, 2) != 0 {
                        return Err(Error::other("Маска доступна в режиме смешивания"));
                    }
                    if op == 2 && k > 1. {
                        return Err(Error::other("Доля смешивания от 0 до 1"));
                    }
                    n["type"] = json!(
                        ["multiply", "add", "mix", "subtract"]
                            .get(op)
                            .ok_or_else(invalid)?
                    );
                    n["values"] = json!([k])
                }
                _ => {}
            }
        }
        Ok(rows)
    }
    fn branches(&self, rows: Vec<V>, clip: &mut V) -> R<Vec<V>> {
        let mut rates = Vec::new();
        let mut used = HashSet::new();
        for n in rows.iter().filter(|n| !local(n)) {
            for v in list(&n["inputs"])? {
                used.insert(v.as_u64().unwrap_or(0));
            }
        }
        let mut result = vec![];
        for n in rows {
            if !used.contains(&id(&n)) && kind(&n) != "output" {
                continue;
            }
            if !local(&n) {
                result.push(n);
                continue;
            }
            let mut t = &n;
            let mut transforms = vec![];
            while local(t) {
                if transforms.len() >= 48 {
                    return Err(invalid());
                }
                transforms.push(t.clone());
                match kind(t) {
                    "pan" | "oscillate" => rates.extend([val(t, 0), val(t, 1)]),
                    "rotate" => rates.push(val(t, 0)),
                    "spin" => rates.push(match val(t, 0) as i32 {
                        1 => val(t, 1),
                        2 => val(t, 4),
                        _ => 0.,
                    }),
                    "wave" => {
                        if val(t, 0) == 3. || val(t, 1) == 3. {
                            return Err(Error::other("Дрожание требует отдельного слоя"));
                        }
                        rates.extend([val(t, 2), val(t, 3)])
                    }
                    _ => {}
                }
                t = self.node(port(t, 0));
            }
            if kind(t) != "texture" {
                return Err(Error::other(
                    "Для вложенного движения нужна отдельная карта",
                ));
            }
            let mut tex = t.clone();
            tex["type"] = json!("sampleUV");
            tex["id"] = n["id"].clone();
            tex["transforms"] = V::Array(transforms);
            result.push(tex)
        }
        let max = rates.iter().fold(0f64, |m, r| m.max(r.abs()));
        let (count, fps) = if max < 1e-7 {
            (1, 1.)
        } else {
            let period = (1..=256)
                .map(|i| i as f64 / max)
                .take_while(|&s| s <= 60.)
                .find(|s| {
                    rates
                        .iter()
                        .all(|v| (v * s - (v * s).round()).abs() < 0.0001)
                })
                .unwrap_or(0.);
            if period < 1. / 15. || max * period > 16. {
                return Err(Error::other("Нет общего периода UV в пределах бюджета"));
            }
            let count = (period * 12.).ceil().clamp(8., 32.) as usize;
            let fps = count as f64 / period;
            *clip = json!({"count":count,"fps":fps,"loopStart":0});
            (count, fps)
        };
        for n in result.iter_mut().filter(|n| kind(n) == "sampleUV") {
            n["fps"] = json!(fps);
            for i in 0..count {
                let values = frame::sample(n, i)?;
                if count == 1 {
                    n["values"] = values;
                    n.as_object_mut().ok_or_else(invalid)?.remove("fps");
                    n["type"] = json!("texture")
                }
            }
        }
        Ok(result)
    }
}
pub(super) fn lower(active: &V) -> R<V> {
    Graph::new(active)?.compile()
}
