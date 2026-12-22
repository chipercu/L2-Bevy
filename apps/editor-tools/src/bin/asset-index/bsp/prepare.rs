//! Model400 surface preparation, wall replacement and baked-light diagnostics.
use super::*;
mod walls;
type P = [f64; 3];
fn name(v: &V) -> R<&str> {
    v.as_str().ok_or("invalid BSP key".into())
}
fn index(v: &V) -> R<usize> {
    Ok(int(v)?.try_into()?)
}
fn point_at(points: &[P], id: &V) -> R<P> {
    points
        .get(index(id)?)
        .copied()
        .ok_or("invalid BSP point".into())
}
fn triangle(points: &[P], face: &V) -> R<[P; 3]> {
    let ids = &face["vertices"];
    Ok([
        point_at(points, &ids[0])?,
        point_at(points, &ids[1])?,
        point_at(points, &ids[2])?,
    ])
}
fn norm(n: P) -> f64 {
    n[0].hypot(n[1]).hypot(n[2])
}
fn area(p: &[P]) -> f64 {
    (2..p.len())
        .map(|i| norm(normal([p[0], p[i - 1], p[i]])) / 2.)
        .sum()
}

// Only the pinned V188 source uses these repair limits.
pub(super) fn walls(q: &V) -> R<V> {
    let points = list(&q["points"])?
        .iter()
        .map(vec3)
        .collect::<R<Vec<_>>>()?;
    let mut originals: HashMap<&str, Vec<[P; 3]>> = HashMap::new();
    let mut keys = vec![];
    for f in list(&q["faces"])? {
        if f["kind"] != "solid" {
            continue;
        }
        let key = name(&f["key"])?;
        let group = originals.entry(key).or_default();
        if group.is_empty() {
            keys.push(key)
        }
        group.push(triangle(&points, f)?);
    }
    let mut loops: HashMap<&str, Vec<usize>> = HashMap::new();
    let fragments = list(&q["fragments"])?;
    for (i, f) in fragments.iter().enumerate() {
        if list(&f["points"])?.len() >= 3 {
            loops.entry(name(&f["key"])?).or_default().push(i);
        }
    }
    let mut selected = vec![];
    let mut total = 0;
    for key in keys {
        let faces = &originals[key];
        let [x, _, z] = faces[0][0];
        if x <= -80.8 || x >= 49.2 || z <= 5.44 || z >= 85.44 {
            continue;
        }
        let n = normal(faces[0]);
        let original = faces.iter().map(|p| area(p)).sum::<f64>();
        let ids = loops.get(key).map(Vec::as_slice).unwrap_or_default();
        if n[1].abs() >= 0.999 * norm(n) {
            if ids.is_empty() && original < 0.002 {
                selected.push(json!([key, []]))
            }
            continue;
        }
        let mut compiled = 0.;
        for &i in ids {
            let p = list(&fragments[i]["points"])?
                .iter()
                .map(vec3)
                .collect::<R<Vec<_>>>()?;
            compiled += area(&p) / 10000.;
        }
        if original - compiled > 0.025 {
            let mut triangles = vec![];
            for &i in ids {
                walls::append(&fragments[i], &mut triangles)?;
            }
            total += triangles.len();
            selected.push(json!([key, triangles]))
        }
    }
    if total != 381 || selected.len() != 141 {
        return Err("Изменилась выборка стен Глудина".into());
    }
    Ok(V::Array(selected))
}
pub(super) fn install(q: &V) -> R<V> {
    let mut points = list(&q["points"])?.to_vec();
    let mut faces = list(&q["faces"])?.to_vec();
    let mut seen = HashSet::new();
    let mut replacements = vec![];
    for face in &mut faces {
        let key = name(&face["key"])?.to_owned();
        let saved = &q["catalog"][&key];
        if let Some(fields) = saved.as_object() {
            for (k, v) in fields {
                if k == "wall" || k == "flags" && !face["flags"].is_null() {
                    continue;
                }
                face[k] = v.clone();
            }
        }
        if let Some(wall) = saved.get("wall").filter(|v| !v.is_null()) {
            if seen.insert(key) {
                replacements.push((face.clone(), list(wall)?))
            }
            face["retired"] = json!(true);
        }
    }
    let mut added = HashMap::new();
    for (source, wall) in replacements {
        for tri in wall {
            if list(tri)?.len() != 3 {
                return Err("invalid wall".into());
            }
            let mut vertices = vec![];
            for p in list(tri)? {
                let key = point(p)?.map(|x| if x == 0. { 0 } else { x.to_bits() });
                vertices.push(*added.entry(key).or_insert_with(|| {
                    points.push(p.clone());
                    points.len() - 1
                }));
            }
            let mut face = source.clone();
            face["vertices"] = json!(vertices);
            face["retired"] = json!(false);
            faces.push(face)
        }
    }
    Ok(json!({"points":points,"faces":faces,"walls":!added.is_empty()}))
}

pub(super) fn materials(q: &V) -> R<V> {
    let mut nodes = vec![];
    let mut images = vec![];
    let mut jobs = vec![];
    let mut refs = HashSet::new();
    let mut visited = HashSet::new();
    let mut roots = json!({});
    let mut content = json!({});
    for (key, f) in q["catalog"].as_object().ok_or("invalid BSP catalog")? {
        let Some(id) = q["names"][name(&f["name"])?.to_lowercase()].as_str() else {
            continue;
        };
        let reference = int(&f["material"])?;
        content[key] = json!(id);
        roots[reference.to_string()] = json!(id);
        if !refs.insert(reference) {
            continue;
        }
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            let a = &q["assets"][next];
            if a.is_null() || !visited.insert(next) {
                continue;
            }
            nodes.push(next);
            if a["kind"] == "texture" && a["surface"]["format"] != "G16" {
                images.push(next)
            }
            let profile = &a["ir"]["profile"];
            for item in [&profile["opacity"], &profile["image"]]
                .into_iter()
                .chain(list(&a["links"])?.iter().rev().map(|l| &l["targetId"]))
            {
                if let Some(target) = item.as_str() {
                    stack.push(target)
                }
            }
        }
        let a = &q["assets"][id];
        let profile = &a["ir"]["profile"];
        let image = if a["kind"] == "texture" && a["surface"]["format"] != "G16" {
            id
        } else {
            profile["image"]
                .as_str()
                .or_else(|| a["surface"]["texture"].as_str())
                .unwrap_or("")
        };
        let mode = if reference == -316 && profile["kind"] == "wavePreview" {
            "water"
        } else if a["kind"] == "material" || list(&q["clips"])?.iter().any(|x| x == id) {
            if !(-65535..0).contains(&reference) {
                return Err("Недопустимая ссылка BSP".into());
            }
            "graph"
        } else {
            "direct"
        };
        jobs.push(json!({"key":key,"id":id,"mode":mode,"image":image,"draw":0x1fffffff_i64+i64::from(reference)}));
    }
    Ok(json!({"nodes":nodes,"roots":roots,"content":content,"jobs":jobs,"images":images}))
}

fn projected(chart: &V, p: P) -> R<[f64; 2]> {
    let m = &chart["matrix"];
    let mut uv = [0.; 2];
    for i in 0..2 {
        uv[i] = num(&chart["rect"][i])?
            + num(&m[12 + i])?
            + p[0] * num(&m[i])?
            + p[1] * num(&m[4 + i])?
            + p[2] * num(&m[8 + i])?
    }
    Ok(uv)
}
fn contains(n: [f64; 4], poly: &[P], tri: &[P]) -> bool {
    if poly.len() < 3
        || tri
            .iter()
            .any(|&p| (dot([n[0], n[1], n[2]], p) - n[3]).abs() > 0.02)
    {
        return false;
    }
    let mut axis = 0;
    for k in 1..3 {
        if n[k].abs() > n[axis].abs() {
            axis = k
        }
    }
    let (x, y) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut sign = 0.;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let (dx, dy) = (b[x] - a[x], b[y] - a[y]);
        let len = dx.hypot(dy);
        if len == 0. {
            return false;
        }
        let side = |p: &P| (dx * (p[y] - a[y]) - dy * (p[x] - a[x])) / len;
        for p in poly {
            let d = side(p);
            if d.abs() <= 1e-7 {
                continue;
            }
            if sign == 0. {
                sign = d.signum()
            }
            if sign * d < 0. {
                return false;
            }
        }
        if sign == 0. || tri.iter().any(|p| sign * side(p) < -0.02) {
            return false;
        }
    }
    true
}
fn plane(p: &V) -> R<[f64; 4]> {
    Ok([num(&p[0])?, num(&p[1])?, num(&p[2])?, num(&p[3])?])
}
pub(super) fn lights(q: &V) -> R<V> {
    let charts = list(&q["charts"])?;
    let mut by_surface: HashMap<usize, Vec<usize>> = HashMap::new();
    let (mut local, mut sun, mut height) = (0, 0, 0);
    let mut out = vec![];
    let names = list(&q["names"])?;
    for (i, c) in charts.iter().enumerate() {
        by_surface.entry(index(&c["surface"])?).or_default().push(i);
        sun += index(&c["sun"])?;
        let r = &c["rect"];
        height = height.max(index(&r[1])? + index(&r[3])?);
        let mut sources = vec![];
        for lamp in list(&c["lamps"])? {
            let label = &q["labels"][lamp[0].to_string()];
            let mut matches = names.iter().enumerate().filter(|(_, n)| *n == label);
            let (id, _) = matches.next().ok_or("Неизвестный источник")?;
            if matches.next().is_some() {
                return Err("Неоднозначный источник".into());
            }
            local += index(&lamp[1])?;
            sources.push(json!([id, lamp[1]]));
        }
        out.push(json!({"key":c["key"],"rect":r,"zone":c["zone"],"sources":sources,"sun":c["sun"],"triangles":0}));
    }
    let mut used = HashSet::new();
    let mut groups = HashMap::new();
    let nodes = list(&q["nodes"])?;
    let mut corners = 0;
    let mut error = 0_f64;
    for node in nodes {
        let pair = list(&node["pair"])?;
        let mut candidates = by_surface
            .get(&index(&node["surface"])?)
            .ok_or("unknown surface")?
            .iter()
            .filter(|&&i| pair.contains(&charts[i]["zone"]));
        let &i = candidates.next().ok_or("Неоднозначная зона BSP")?;
        if candidates.next().is_some() {
            return Err("Неоднозначная зона BSP".into());
        }
        used.insert(i);
        let c = &charts[i];
        let poly = list(&node["points"])?
            .iter()
            .map(vec3)
            .collect::<R<Vec<_>>>()?;
        for (k, &p) in poly.iter().enumerate() {
            for (axis, u) in projected(c, p)?.iter().enumerate() {
                let saved = num(&node["uv"][k][axis])?;
                let lo = num(&c["rect"][axis])?;
                let delta = (u - saved).abs();
                if delta > 0.0001 || saved < lo || saved > lo + num(&c["rect"][axis + 2])? {
                    return Err("UV карты освещения за границей участка".into());
                }
                error = error.max(delta)
            }
            corners += 1;
        }
        groups
            .entry(name(&c["key"])?)
            .or_insert_with(Vec::new)
            .push((i, plane(&node["p"])?, poly));
    }
    if used.len() != charts.len() {
        return Err("Нет привязки к узлам BSP".into());
    }
    let mut report = json!({"nodes":nodes.len(),"corners":corners,"error":error,"local":local,"sun":sun,"height":height});
    if let Some(scene) = q.get("scene").filter(|v| !v.is_null()) {
        let source = list(&scene["source"])?
            .iter()
            .map(point)
            .collect::<R<Vec<_>>>()?;
        let (mut points, _) = source::replay(scene, &source)?;
        for p in &mut points {
            *p = [100. * p[0] - 81920., 100. * p[2] + 147456., 100. * p[1]]
        }
        let (mut total, mut matched, mut without, mut uncertain) = (0, 0, 0, 0);
        for face in list(&scene["faces"])? {
            if face["retired"] == true
                || matches!(face["kind"].as_str(), Some("portal" | "anti" | "waterAnti"))
            {
                continue;
            }
            total += 1;
            let Some(group) = groups.get(name(&face["key"])?) else {
                without += 1;
                continue;
            };
            let tri = triangle(&points, face)?;
            let hits = group
                .iter()
                .filter(|(_, n, p)| contains(*n, p, &tri))
                .map(|(i, _, _)| *i)
                .collect::<HashSet<_>>();
            if hits.len() != 1 {
                uncertain += 1;
                continue;
            }
            let i = *hits.iter().next().unwrap();
            out[i]["triangles"] = json!(index(&out[i]["triangles"])? + 1);
            matched += 1;
        }
        report["comparison"] =
            json!({"total":total,"matched":matched,"withoutChart":without,"uncertain":uncertain});
    }
    report["charts"] = V::Array(out);
    Ok(report)
}
pub(super) fn run(input: &[u8]) -> R<Vec<u8>> {
    let q: V = serde_json::from_slice(input)?;
    let result = match q["op"].as_str() {
        Some("walls") => walls(&q)?,
        Some("install") => install(&q)?,
        Some("materials") => materials(&q)?,
        Some("lights") => lights(&q)?,
        Some("project") => json!(projected(&q["chart"], vec3(&q["p"])?)?),
        Some("contains") => json!(contains(
            plane(&q["p"])?,
            &list(&q["poly"])?.iter().map(vec3).collect::<R<Vec<_>>>()?,
            &list(&q["points"])?
                .iter()
                .map(vec3)
                .collect::<R<Vec<_>>>()?
        )),
        _ => return Err("invalid BSP operation".into()),
    };
    Ok(serde_json::to_vec(&result)?)
}
