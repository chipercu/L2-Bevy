//! Model400 runtime cells and L2BSP001. Keep first-use order for cells and images.
mod materials;
pub mod offline;
mod project;
mod worker;
pub use worker::serve;
mod atlas;
mod model;
mod prepare;
mod source;
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Write},
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
const CUSTOM: i32 = 0x10000000;
const MAX: usize = 256 * 1024 * 1024;
fn list(v: &V) -> R<&[V]> {
    Ok(v.as_array().ok_or("expected array")?)
}
fn num(v: &V) -> R<f64> {
    v.as_f64().ok_or("invalid number".into())
}
fn int(v: &V) -> R<i32> {
    Ok(v.as_i64().ok_or("invalid BSP id")?.try_into()?)
}
fn vec3(v: &V) -> R<[f64; 3]> {
    if list(v)?.len() != 3 {
        return Err("expected XYZ".into());
    }
    Ok([num(&v[0])?, num(&v[1])?, num(&v[2])?])
}
fn point(v: &V) -> R<[f64; 3]> {
    let p = vec3(v)?;
    if p.iter().any(|v| v.abs() > 100000.) {
        return Err("Координата вне региона".into());
    }
    Ok(p)
}
fn split(x: f64) -> f64 {
    let h = x as f32 as f64;
    h + (x - h) as f32 as f64
}
fn normal([a, b, c]: [[f64; 3]; 3]) -> [f64; 3] {
    let delta = |p: [f64; 3]| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let (u, v) = (delta(b), delta(c));
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn word(buf: &mut Vec<u8>, x: u32) {
    buf.extend(x.to_le_bytes())
}
fn float(buf: &mut Vec<u8>, x: f64) -> R<()> {
    let x = x as f32;
    if !x.is_finite() {
        return Err("invalid BSP float".into());
    }
    buf.extend(x.to_le_bytes());
    Ok(())
}
fn blob(buf: &mut Vec<u8>, b: &[u8]) -> R<()> {
    word(buf, b.len().try_into()?);
    buf.extend(b);
    Ok(())
}

fn params(p: &V, key: &str, n: usize) -> R<Vec<f64>> {
    let values = list(&p[key])?;
    if values.len() != n {
        return Err("Профиль материала".into());
    }
    values.iter().map(num).collect()
}
fn effect(p: &V, id: i32, sized: bool) -> R<(u32, Vec<f64>)> {
    if !p["profile"].is_null() {
        if !(CUSTOM..2 * CUSTOM).contains(&id) {
            return Err("Профиль материала".into());
        }
        let mut fields = vec![0.; 10];
        if !p["layers"].is_null() {
            fields[..4].copy_from_slice(&params(p, "layers", 4)?)
        } else if let Some(a) = p.get("animation").filter(|a| !a.is_null()) {
            fields[..3].copy_from_slice(&[
                num(&a["fps"])?,
                num(&a["loopStart"])?,
                num(&a["count"])?,
            ])
        }
        fields.extend(params(p, "profile", 28)?);
        return Ok((5, fields));
    }
    let mode = match p["kind"].as_str() {
        Some("wavePreview") => 1,
        Some("tintAlpha") => 2,
        Some("staticPanPreview") => 3,
        Some("panAlpha") => 4,
        _ => return Err("Некорректный профиль BSP".into()),
    };
    let mut fields = params(p, "tint", 4)?;
    let motion = params(p, "motion", 6)?;
    if !sized
        || (mode == 1) != (id == -316)
        || fields.iter().any(|x| !(0.0..=1.).contains(x))
        || motion.iter().any(|x| x.abs() > 64.)
    {
        return Err("Некорректный профиль BSP".into());
    }
    fields.extend(motion);
    Ok((mode, fields))
}
fn compile(q: &V) -> R<Vec<u8>> {
    let source = list(&q["source"])?
        .iter()
        .map(point)
        .collect::<R<Vec<_>>>()?;
    let (points, offsets) = source::replay(q, &source)?;
    let mut chunks = Vec::<Vec<u8>>::new();
    let mut names = vec!["vertices.bin".to_owned()];
    let mut cells = HashMap::new();
    let mut effects = Vec::new();
    let mut seen = HashMap::new();
    let (mut shown, mut textured) = (0, 0);
    for (index, f) in list(&q["faces"])?.iter().enumerate() {
        let key = f["key"].as_str().ok_or("missing face key")?;
        let kind = f["kind"].as_str().ok_or("missing face kind")?;
        let service = matches!(kind, "portal" | "anti" | "waterAnti");
        let retired = f["retired"] == true;
        let binding = q["bindings"]
            .get(format!("b:{key}"))
            .filter(|v| !v.is_null())
            .unwrap_or(&f["defaultBinding"]);
        let custom = !retired
            && !service
            && !binding.is_null()
            && !f["axes"].is_null()
            && !f["origin"].is_null();
        let mat = f
            .get("material")
            .filter(|v| !v.is_null())
            .map(int)
            .transpose()?
            .unwrap_or(0);
        let sized = custom || !f["size"].is_null();
        let draw = if retired {
            7
        } else if service {
            0
        } else if custom {
            let id = int(&binding["ref"])?;
            if !(CUSTOM..2 * CUSTOM).contains(&id) {
                return Err("Неверная привязка BSP".into());
            }
            id
        } else if kind == "water" {
            if sized { 6 } else { 3 }
        } else if sized {
            4
        } else if kind == "solid" {
            1
        } else {
            2
        };
        if draw != 0 && !retired {
            shown += 1
        }
        if matches!(draw, 4 | 6) || custom {
            textured += 1
        }
        let id = if custom { draw } else { mat };
        let profile = if !custom {
            f.get("program")
                .filter(|v| !v.is_null())
                .map(|p| effect(p, id, sized))
                .transpose()?
        } else if !binding["profile"].is_null() {
            Some(effect(binding, id, true)?)
        } else if binding["alpha"] == true {
            Some((2, vec![1., 1., 1., 1., 0., 0., 0., 0., 0., 0.]))
        } else {
            None
        };
        if let Some(row) = profile {
            if let Some(old) = seen.get(&id) {
                if old != &row {
                    return Err("Конфликт профилей BSP".into());
                }
            } else {
                effects.push(id);
                seen.insert(id, row);
                if effects.len() > 256 {
                    return Err("Слишком много профилей BSP".into());
                }
            }
        }
        let mut ids = [0usize; 3];
        for (j, i) in ids.iter_mut().enumerate() {
            *i = usize::try_from(int(&f["vertices"][j])?)?;
            if *i >= points.len() {
                return Err("invalid BSP vertex".into());
            }
        }
        let corners = ids.map(|i| points[i]);
        if dot(normal(corners), normal(corners.map(|p| p.map(split)))) <= 0. {
            return Err(format!("Вырождение треугольника {index}").into());
        }
        let [x, z] = [0, 2]
            .map(|k| ((corners[0][k] + corners[1][k] + corners[2][k]) / 3. / 64.).floor() as i16);
        let n = *cells.entry((x, z)).or_insert_with(|| {
            names.push(format!("{x}_{z}.bin"));
            chunks.push(vec![]);
            chunks.len() - 1
        });
        let out = &mut chunks[n];
        let flags = f
            .get("flags")
            .filter(|v| !v.is_null())
            .map(|v| v.as_i64().ok_or("invalid flags"))
            .transpose()?
            .unwrap_or(0);
        for v in [index as u32, mat as u32, flags as u32, draw as u32] {
            word(out, v)
        }
        for i in ids {
            word(out, i as u32)
        }
        if sized {
            let origin = vec3(&f["origin"])?;
            for i in ids {
                let [x, y, z] = source[i];
                let d = [
                    100. * x - 81920. - origin[0],
                    100. * z + 147456. - origin[1],
                    100. * y - origin[2],
                ];
                for k in 0..2 {
                    let scale = num(if f["size"].is_null() {
                        &binding["size"]
                    } else {
                        &f["size"][k]
                    })?;
                    let off = offsets.get(key).map_or(0., |v| v[k]);
                    float(out, (dot(vec3(&f["axes"][k])?, d) + off) / scale)?;
                }
            }
        } else {
            out.extend([0; 24])
        }
        out.extend(x.to_le_bytes());
        out.extend(z.to_le_bytes());
    }

    let walls = q["walls"] == true;
    let wide = walls || seen.values().any(|(m, _)| *m == 5);
    let magic = if walls {
        b"BSPED277"
    } else if wide {
        b"BSPED254"
    } else if effects.is_empty() {
        b"BSPED228"
    } else {
        b"BSPED252"
    };
    let mut header = magic.to_vec();
    word(&mut header, points.len() as u32);
    for p in points {
        for x in p {
            header.extend(x.to_le_bytes())
        }
    }
    if walls || !effects.is_empty() {
        word(&mut header, effects.len() as u32);
        for id in effects {
            let start = header.len();
            let (mode, values) = &seen[&id];
            word(&mut header, id as u32);
            word(&mut header, *mode);
            for &v in values {
                float(&mut header, v)?
            }
            header.resize(start + if wide { 160 } else { 48 }, 0);
        }
    }
    let mut hashes = json!({});
    for (name, data) in names
        .iter()
        .zip(std::iter::once(&header).chain(chunks.iter()))
    {
        hashes[name] = json!(l2_assets::hash(data)?);
    }
    if let Some(files) = q.get("expected") {
        let entries = files.as_object().ok_or("Нет таблицы вершин")?;
        if entries.keys().next().map(String::as_str) != Some("vertices.bin") {
            return Err("Нет таблицы вершин".into());
        }
        if entries.len() != names.len() {
            return Err("Изменилось число чанков BSP".into());
        }
        let mut by_name: HashMap<_, _> = names
            .into_iter()
            .zip(std::iter::once(header).chain(chunks))
            .collect();
        let mut joined = vec![];
        for (name, digest) in entries {
            let chunk = by_name
                .remove(name)
                .ok_or_else(|| format!("Нет чанка {name}"))?;
            if hashes[name] != *digest {
                return Err(format!("Повреждён чанк {name}").into());
            }
            joined.extend(chunk);
        }
        return Ok(joined);
    }
    let mut out = vec![];
    blob(
        &mut out,
        &serde_json::to_vec(
            &json!({"names":names,"hashes":hashes,"shown":shown,"textured":textured}),
        )?,
    )?;
    blob(&mut out, &header)?;
    for chunk in chunks {
        blob(&mut out, &chunk)?
    }
    Ok(out)
}
fn read(b: &[u8], i: usize) -> R<u32> {
    Ok(u32::from_le_bytes(
        b.get(i..i + 4).ok_or("short BSP field")?.try_into()?,
    ))
}
fn take<'a>(input: &mut &'a [u8]) -> R<&'a [u8]> {
    let n = read(input, 0)? as usize;
    let (head, tail) = input[4..].split_at_checked(n).ok_or("short BSP frame")?;
    *input = tail;
    Ok(head)
}
fn images(cells: &[u8], normals: &[i32]) -> R<Vec<i32>> {
    let mut pos = 12 + 24 * read(cells, 8)? as usize;
    let magic = cells.get(..8).ok_or("short BSP header")?;
    if magic != b"BSPED228" {
        let stride = match magic {
            b"BSPED252" => 48,
            b"BSPED254" | b"BSPED277" => 160,
            _ => return Err("Неизвестная версия BSP".into()),
        };
        let n = read(cells, pos)? as usize;
        if n > 256 || n == 0 && magic != b"BSPED277" {
            return Err("Размер таблицы BSP".into());
        }
        pos += 4 + stride * n;
    }
    let records = cells.get(pos..).ok_or("short BSP cells")?.chunks_exact(56);
    if !records.remainder().is_empty() {
        return Err("Размер таблицы BSP".into());
    }
    let mut ids = vec![];
    let mut unique = HashSet::new();
    for face in records {
        let draw = read(face, 12)? as i32;
        let id = if (CUSTOM..2 * CUSTOM).contains(&draw) {
            draw
        } else if matches!(draw, 4 | 6) {
            read(face, 4)? as i32
        } else {
            continue;
        };
        if unique.insert(id) {
            ids.push(id)
        }
    }
    for &id in normals {
        if !(CUSTOM..2 * CUSTOM).contains(&id) {
            return Err("invalid normal reference".into());
        }
        if unique.contains(&id) && unique.insert(id + CUSTOM) {
            ids.push(id + CUSTOM)
        }
    }
    if ids.len() > 256 {
        return Err("Превышен лимит 256 карт BSP".into());
    }
    Ok(ids)
}
fn process(mode: &str, mut input: &[u8]) -> R<Vec<u8>> {
    if mode == "--bsp-prepare" {
        return prepare::run(input);
    }
    if mode == "--bsp-source" {
        let data = take(&mut input)?;
        return source::load(data, input);
    }
    if mode == "--bsp-legacy" {
        return l2_export::bsp::Project::local()?.legacy_cells(std::str::from_utf8(input)?);
    }
    if mode == "--bsp-runtime" {
        let q = serde_json::from_slice(take(&mut input)?)?;
        return l2_export::bsp::Project::local()?.runtime(&q, input);
    }
    if matches!(mode, "--bsp-state" | "--bsp-recover" | "--bsp-commit") {
        let project = l2_export::bsp::Project::local()?;
        let result = if mode == "--bsp-commit" {
            let q: V = serde_json::from_slice(take(&mut input)?)?;
            project.commit(&q, input)?
        } else {
            project.state(mode == "--bsp-recover")?
        };
        return Ok(serde_json::to_vec(&result)?);
    }
    if mode == "--bsp-compile" {
        return compile(&serde_json::from_slice(input)?);
    }
    let normals: Vec<i32> = serde_json::from_slice(take(&mut input)?)?;
    let cells = take(&mut input)?;
    let ids = images(cells, &normals)?;
    if mode == "--bsp-images" {
        return Ok(serde_json::to_vec(&ids)?);
    }
    let topology = take(&mut input)?;
    let zones = take(&mut input)?;
    if l2_assets::hash(zones)? != "eb74c1f5fba99dba8cf5228802f7cd82b1c8548e2b0f8786457a11485a34612f"
    {
        return Err("Другая версия зон Model400".into());
    }
    let mut out = b"L2BSP001".to_vec();
    for b in [topology, cells, zones] {
        blob(&mut out, b)?
    }
    word(&mut out, ids.len() as u32);
    for id in ids {
        let image = take(&mut input)?;
        if image.is_empty() {
            return Err("empty BSP image".into());
        }
        word(&mut out, id as u32);
        blob(&mut out, image)?;
    }
    if !input.is_empty() {
        return Err("unexpected BSP data".into());
    }
    Ok(out)
}
pub fn run(mode: &str) -> io::Result<()> {
    let mut input = vec![];
    io::stdin()
        .lock()
        .take(MAX as u64 + 1)
        .read_to_end(&mut input)?;
    if input.len() > MAX {
        return Err(io::Error::other("BSP size limit"));
    }
    let result = process(mode, &input).map_err(|e| io::Error::other(e.to_string()))?;
    io::stdout().lock().write_all(&result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_order_and_legacy_bounds() {
        let mut b = b"BSPED228".to_vec();
        word(&mut b, 0);
        for (id, style) in [(-316, 6), (3, CUSTOM + 1), (-316, 6), (4, 0)] {
            let start = b.len();
            b.resize(start + 56, 0);
            b[start + 4..start + 8].copy_from_slice(&i32::to_le_bytes(id));
            b[start + 12..start + 16].copy_from_slice(&style.to_le_bytes());
        }
        assert_eq!(
            images(&b, &[CUSTOM + 1, CUSTOM + 2]).unwrap(),
            [-316, CUSTOM + 1, 2 * CUSTOM + 1]
        );
        b.pop();
        assert!(images(&b, &[]).is_err());
        b.truncate(8);
        assert!(images(&b, &[]).is_err());
    }
    #[test]
    fn invalid_cells_and_frames() {
        let points = json!([[0, 0, 0], [1, 0, 0], [0, 0, 1]]);
        let mut q = json!({"points":points,"source":points,"faces":[{"kind":"solid","key":"1/0","vertices":[0,1,2]}]});
        assert!(compile(&q).is_ok());
        q["faces"][0]["vertices"] = json!([0, 2, 2]);
        assert!(compile(&q).is_err());
        q["faces"][0]["vertices"] = json!([0, 1, 3]);
        assert!(compile(&q).is_err());
        for n in 0..32 {
            assert!(process("--bsp-pack", &vec![255; n]).is_err())
        }
    }
}
