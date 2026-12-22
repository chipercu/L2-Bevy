//! Recover the pinned surface catalog and compare baked charts with the saved mesh.
use super::*;
use l2_assets::{hash, safe};
use l2_export::content::compact_json;
use std::{fs, path::Path};

fn map(region: &str) -> R<Vec<u8>> {
    let sha = match region {
        "17_22" => "c6fb3504f369d07035e456f132d0e4c3923017824d771011d98cdc3bfbbad4b5",
        "17_23" => "04523530e178b8300a0c7c07b3d4d484611892588e11379c5b29d0ebb17a4462",
        _ => return Err("unsupported BSP region".into()),
    };
    let roots = crate::saved_roots(Path::new(".local/editor-settings.ini"))?;
    let dir = crate::local_path(
        roots
            .first()
            .ok_or("Выберите клиент в настройках редактора")?,
    )?;
    let (digest, bytes, _) = l2_export::catalog::package(&dir.join(format!("Maps/{region}.unr")))?;
    if digest != sha {
        return Err("Другая версия UNR".into());
    }
    Ok(bytes)
}
pub(super) fn catalog(root: &Path, mesh: &V) -> R<V> {
    let file = root.join("content/Maps/17_22/BSP/base/surfaces.json");
    safe(&file)?;
    if file.try_exists()? {
        let mut saved: V = serde_json::from_slice(&fs::read(file)?)?;
        let c = saved["catalog"].take();
        if saved["schema"] != 1
            || !c.is_object()
            || saved["checksum"] != hash(compact_json(&c)?.as_bytes())?
        {
            return Err("Повреждены поверхности BSP".into());
        }
        return Ok(c);
    }
    let bytes = map("17_22")?;
    let model = l2_ue2::bsp::model(&bytes, "17_22")?;
    let brushes = list(&mesh["faces"])?
        .iter()
        .map(|f| int(&f["brush"]))
        .collect::<R<HashSet<_>>>()?;
    let cap = include_str!("../../../../../../docs/diagnostics/17_22-brush78-cap.txt")
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<Vec<f64>, _>>()?;
    let polygons = l2_ue2::bsp::polygons(&bytes, &brushes, &cap)?;
    let mut frames = HashMap::new();
    for s in &model.surfaces {
        if frames.insert(s.key.as_str(), s).is_some() {
            return Err("ambiguous compiled frame".into());
        }
    }
    let fragments = model
        .nodes
        .iter()
        .map(|n| json!({"key":model.surfaces[n.surface].key,"points":n.points,"plane":n.plane}))
        .collect::<Vec<_>>();
    let walls = prepare::walls(
        &json!({"points":mesh["points"],"faces":mesh["faces"],"fragments":fragments}),
    )?;
    let mut c = json!({});
    for f in list(&mesh["faces"])? {
        let key = f["key"].as_str().ok_or("face key")?;
        if !c[key].is_null() {
            continue;
        }
        let p = polygons
            .get(key)
            .ok_or_else(|| format!("Нет исходной грани {key}"))?;
        if f.get("material").is_some_and(|v| v != p.material) {
            return Err("Другая поверхность".into());
        }
        let mut row = json!({"material":p.material,"name":p.name,"flags":p.flags});
        let (origin, axes) = if let Some(s) = frames.get(key) {
            if s.material != p.material {
                return Err("surface material mismatch".into());
            }
            row["compiledFlags"] = json!(s.flags);
            (s.origin, s.axes)
        } else {
            (p.origin.ok_or("Нет преобразования кисти BSP")?, p.axes)
        };
        row["origin"] = json!(origin);
        row["axes"] = json!(axes);
        c[key] = row;
    }
    for pair in list(&walls)? {
        c[pair[0].as_str().ok_or("wall key")?]["wall"] = pair[1].clone()
    }
    let checksum = hash(compact_json(&c)?.as_bytes())?;
    let data = compact_json(&json!({"schema":1,"checksum":checksum,"catalog":c}))?;
    fs::create_dir_all(file.parent().unwrap())?;
    fs::File::create_new(file)?.write_all(data.as_bytes())?;
    Ok(c)
}
pub(super) fn lights(region: &str, scene: V) -> R<V> {
    let data = map(region)?;
    let model = l2_ue2::bsp::model(&data, region)?;
    let mut info: V = serde_json::from_str(&l2_ue2::lightmaps::inspect_package(&data, region)?)?;
    let mut lamps = vec![];
    let prefix = (data.len() as u32).to_le_bytes();
    l2_export::environment::lamps(prefix.as_slice().chain(data.as_slice()), &mut lamps)?;
    let rows: Vec<(usize, String)> = serde_json::from_slice(&lamps)?;
    let name = |id: usize| model.names.get(id.wrapping_sub(1)).ok_or("invalid lamp");
    let names = rows
        .iter()
        .map(|(i, _)| name(*i))
        .collect::<Result<Vec<_>, _>>()?;
    let path = Path::new("assets/world/environment/lights.l2e");
    let linked = region == "17_22"
        && path.try_exists()?
        && l2_export::scene_lights::compile(
            &rows
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )? == fs::read(path)?;
    let mut labels = json!({});
    let mut active = HashSet::new();
    for c in info["charts"].as_array_mut().ok_or("missing charts")? {
        let i = int(&c["surface"])? as usize;
        c["key"] = json!(model.surfaces.get(i).ok_or("surface")?.key);
        active.insert(i);
        for pair in list(&c["lamps"])? {
            let id = int(&pair[0])? as usize;
            labels[id.to_string()] = json!(name(id)?)
        }
    }
    if model
        .nodes
        .iter()
        .any(|n| active.contains(&n.surface) && n.uv.iter().flatten().any(|v| !v.is_finite()))
    {
        return Err("invalid chart UV".into());
    }
    let nodes = model
        .nodes
        .iter()
        .filter(|n| active.contains(&n.surface))
        .map(|n| json!({"surface":n.surface,"pair":n.pair,"p":n.plane,"points":n.points,"uv":n.uv}))
        .collect::<Vec<_>>();
    let mut report = prepare::lights(
        &json!({"names":names,"labels":labels,"charts":info["charts"],"nodes":nodes,"scene":scene}),
    )?;
    let h = int(&report["height"])? as usize;
    let mut images = vec![];
    for v in list(&info["variants"])? {
        let at = int(&v[0])? as usize;
        let mip = l2_textures::Mip {
            w: 512,
            h: 512,
            data: data.get(at..at + 131072).ok_or("atlas")?,
        };
        let rgba = mip.rgba(l2_textures::Format::Dxt1, None)?;
        images.push(atlas::base64(&atlas::png(
            512,
            h as u32,
            rgba.get(..h * 2048).ok_or("atlas height")?,
        )?))
    }
    report["model"] = json!(model.name);
    report["names"] = json!(names);
    report["linked"] = json!(linked);
    report["images"] = json!(images);
    Ok(report)
}
