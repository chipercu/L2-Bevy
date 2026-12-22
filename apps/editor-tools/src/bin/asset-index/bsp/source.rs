//! Load the pinned Model400 base and replay edits in source vertex order.
use super::*;
const INDEX: &str = include_str!("../../../../../../web/bsp-edit-index.mjs");
pub(super) fn load(data: &[u8], sheets: &[u8]) -> R<Vec<u8>> {
    let digest = INDEX
        .split("meshHash = \"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .ok_or("missing mesh hash")?;
    if l2_assets::hash(data)? != digest {
        return Err("Для этой сборки BSP нет проверенной привязки граней".into());
    }
    if l2_assets::hash(sheets)?
        != "7572b63953383cd04d418c4ed93c00302771c73c3f7473c6afb1dc379a639cff"
    {
        return Err("Другая версия открытых поверхностей".into());
    }
    let count = read(data, 8)? as usize;
    let triangles = read(data, 12)? as usize;
    let mut points = Vec::<[f64; 3]>::new();
    for p in data[16..16 + count * 24].chunks_exact(24) {
        let number = |i: usize| f64::from_le_bytes(p[i..i + 8].try_into().unwrap());
        points.push([number(0), number(8), number(16)]);
    }
    let runs = INDEX
        .split("runs = [")
        .nth(1)
        .and_then(|s| s.split_once(']'))
        .ok_or("missing runs")?
        .0
        .split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::parse::<usize>)
        .collect::<Result<Vec<_>, _>>()?;
    let mut faces = vec![];
    if !runs.len().is_multiple_of(3) {
        return Err("invalid BSP index".into());
    }
    for run in runs.chunks_exact(3) {
        let [brush, polygon] = [run[1], run[2]];
        for _ in 0..run[0] {
            let pos = 16 + count * 24 + 12 * faces.len();
            let ids = [read(data, pos)?, read(data, pos + 4)?, read(data, pos + 8)?];
            if ids.iter().any(|&i| i as usize >= count) {
                return Err("invalid BSP vertex".into());
            }
            faces.push(json!({"brush":brush,"polygon":polygon,"key":format!("{brush}/{polygon}"),"kind":"solid","vertices":ids}));
        }
    }
    if faces.len() != triangles {
        return Err("Неверная таблица граней".into());
    }
    let mut seen = HashMap::new();
    for line in std::str::from_utf8(sheets)?.trim().lines().skip(1) {
        let row: Vec<_> = line.split(',').collect();
        if row.len() != 13 {
            return Err("invalid BSP sheet".into());
        }
        let brush = row[0].parse::<i32>()?;
        let polygon = row[1].parse::<i32>()?;
        let material = row[2].parse::<i32>()?;
        let flags = u32::from_str_radix(row[3], 16)?;
        let key = format!("{brush}/{polygon}");
        let kind = if key == "392/0" || flags & 0x04000001 == 0x04000001 {
            "portal"
        } else {
            match material {
                -118 => "portal",
                -93 => "anti",
                -261 => "waterAnti",
                -316 => "water",
                -368 => "sky",
                -129 => "sheet",
                _ => return Err("Неизвестный тип поверхности".into()),
            }
        };
        let mut vertices = vec![];
        for xyz in row[4..].chunks_exact(3) {
            let p = [xyz[0].parse::<f64>()?, xyz[1].parse()?, xyz[2].parse()?];
            let bits = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
            vertices.push(*seen.entry((brush, bits)).or_insert_with(|| {
                points.push(p);
                points.len() - 1
            }));
        }
        faces.push(json!({"brush":brush,"polygon":polygon,"key":key,"kind":kind,"vertices":vertices,"material":material,"flags":flags}));
    }
    Ok(serde_json::to_vec(
        &json!({"base":"17_22-v1-bf618e63c3ab2c7d","points":points,"faces":faces}),
    )?)
}

type Replay = (Vec<[f64; 3]>, HashMap<String, [f64; 2]>);
pub(super) fn replay(q: &V, source: &[[f64; 3]]) -> R<Replay> {
    let mut points = source.to_vec();
    let mut offsets = HashMap::new();
    let Some(rows) = q.get("moves") else {
        return Ok((points, offsets));
    };
    let moves = list(rows)?;
    if moves.len() > 512 || serde_json::to_vec(rows)?.len() > 2 << 20 {
        return Err("Превышен лимит правок".into());
    }
    if moves.is_empty() {
        return Ok((points, offsets));
    }
    let faces = list(&q["faces"])?;
    let mut triangles = vec![];
    let mut adjacent = vec![vec![]; points.len()];
    for (n, f) in faces.iter().enumerate() {
        let mut ids = [0; 3];
        for (k, id) in ids.iter_mut().enumerate() {
            *id = usize::try_from(int(&f["vertices"][k])?)?;
            adjacent.get_mut(*id).ok_or("invalid BSP vertex")?.push(n);
        }
        triangles.push(ids);
    }
    for (step, row) in moves.iter().enumerate() {
        let r = list(row)?;
        if row[0] == "uv" {
            let key = row[1].as_str().ok_or("invalid UV key")?;
            let shift = [num(&row[2])?, num(&row[3])?];
            if r.len() != 4
                || shift.iter().any(|x| x.abs() > 16384.)
                || !faces
                    .iter()
                    .any(|f| f["key"] == key && f["kind"] == "solid" && !f["size"].is_null())
            {
                return Err("Проверьте грань и смещение UV до 16 384 текселей".into());
            }
            offsets.insert(key.to_owned(), shift);
            continue;
        }
        if !(5..=6).contains(&r.len()) {
            return Err("Неверная запись правки".into());
        }
        let tri = triangles
            .get(usize::try_from(int(&r[0])?)?)
            .ok_or("invalid face")?;
        let op = if r.len() == 5 {
            "move"
        } else {
            r[5].as_str().ok_or("invalid operation")?
        };
        let values = [num(&r[2])?, num(&r[3])?, num(&r[4])?];
        if !values.iter().all(|x| match op {
            "scale" => (0.01..=100.).contains(x),
            "move" => x.abs() <= 10000.,
            "rotate" => x.abs() <= 360.,
            _ => false,
        }) || values == [if op == "scale" { 1. } else { 0. }; 3]
        {
            return Err("Проверьте параметры трансформации".into());
        }
        let ids = if let Some(items) = r[1].as_array() {
            let ids = items
                .iter()
                .map(|v| Ok(usize::try_from(int(v)?)?))
                .collect::<R<Vec<_>>>()?;
            if ids.is_empty()
                || ids.windows(2).any(|w| w[0] >= w[1])
                || ids.last().is_some_and(|i| *i >= points.len())
            {
                return Err("Неверные номера вершин".into());
            }
            ids
        } else {
            match int(&r[1])? {
                3 => tri.to_vec(),
                n @ 0..=2 => vec![tri[n as usize]],
                _ => return Err("Неверные номера вершин".into()),
            }
        };
        let touched: HashSet<_> = ids.iter().copied().collect();
        let mut guard = HashMap::new();
        let pivot = [0, 1, 2].map(|k| {
            let coords = ids.iter().map(|&i| points[i][k]);
            (coords.clone().fold(f64::INFINITY, f64::min)
                + coords.fold(f64::NEG_INFINITY, f64::max))
                / 2.
        });
        for &i in &ids {
            for &face in &adjacent[i] {
                let t = triangles[face];
                if !t.iter().all(|v| touched.contains(v)) {
                    guard.insert(face, normal(t.map(|j| points[j])));
                }
            }
        }
        for i in ids {
            let mut p = points[i];
            if op == "rotate" {
                for k in 0..3 {
                    p[k] -= pivot[k]
                }
                for (k, angle) in values.iter().enumerate() {
                    let (a, b) = ((k + 1) % 3, (k + 2) % 3);
                    let radians = angle * std::f64::consts::PI / 180.;
                    let (mut s, mut c) = radians.sin_cos();
                    // V8 and the platform math library may differ by one ulp.
                    if let Some(pair) = q["rotation"][step].get(k) {
                        let (x, y) = (num(&pair[0])?, num(&pair[1])?);
                        if (x - s).abs() > 1e-14 || (y - c).abs() > 1e-14 {
                            return Err("invalid rotation".into());
                        }
                        (s, c) = (x, y);
                    }
                    (p[a], p[b]) = (p[a] * c - p[b] * s, p[a] * s + p[b] * c);
                }
                for k in 0..3 {
                    p[k] += pivot[k]
                }
            } else {
                for k in 0..3 {
                    p[k] = if op == "move" {
                        p[k] + values[k] / 1000.
                    } else {
                        pivot[k] + (p[k] - pivot[k]) * values[k]
                    }
                }
            }
            points[i] = p;
        }
        for (face, n) in guard {
            if dot(n, normal(triangles[face].map(|j| points[j]))) <= 0. {
                return Err("Изменение переворачивает соседнюю грань".into());
            }
        }
    }
    for p in &points {
        if p.iter().any(|x| !x.is_finite() || x.abs() > 100000.) {
            return Err("Координата вне региона".into());
        }
    }
    Ok((points, offsets))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_reject_invalid_selection_and_flipped_neighbors() {
        let p = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let mut q = json!({"faces":[{"vertices":[0,1,2],"key":"0/0","kind":"solid","size":[1,1]}]});
        for row in [
            json!([0, [1, 1], 1, 0, 0]),
            json!([0, 1, -2000, 0, 0]),
            json!([0, 3, 0, 1, 1, "scale"]),
            json!(["uv", "0/0", 16385, 0]),
        ] {
            q["moves"] = json!([row]);
            assert!(replay(&q, &p).is_err());
        }
        q["moves"] = json!([[0, 3, 0, 0, 90, "rotate"], ["uv", "0/0", 1, -1]]);
        let (points, offsets) = replay(&q, &p).unwrap();
        assert!((points[0][0] - 1.).abs() < 1e-14);
        assert_eq!(offsets["0/0"], [1., -1.]);
        assert!(load(&[], &[]).is_err());
    }
}
