//! Offline placement compiler and editor projection for the two startup maps.
use super::*;
use l2_assets::hash;
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
type Models<'a> = HashMap<(&'a str, i64), &'a V>;
fn array(v: &V) -> R<&[V]> {
    Ok(v.as_array().ok_or_else(invalid)?)
}
fn text(v: &V) -> R<&str> {
    Ok(v.as_str().ok_or_else(invalid)?)
}
fn hex(v: &V, n: usize) -> R<&str> {
    let s = text(v)?;
    if s.len() != n
        || !s
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(invalid().into());
    }
    Ok(s)
}
fn key(v: &V) -> R<(&str, i64)> {
    Ok((
        hex(&v["packageHash"], 64)?,
        v["ref"].as_i64().ok_or_else(invalid)?,
    ))
}
fn pick(v: &V, keys: &[&str]) -> V {
    let mut out = json!({});
    for &k in keys {
        if let Some(value) = v.get(k) {
            out[k] = value.clone()
        }
    }
    out
}
fn height(id: &str) -> R<Vec<u8>> {
    if !matches!(id, "17_22" | "17_23") {
        return Err(invalid().into());
    }
    Ok(fs::read(format!("content/Maps/{id}/Terrain/height.bin"))?)
}
fn builds<'a>(models: &'a [V], packages: &[V]) -> R<Models<'a>> {
    let mut out = Models::new();
    let mut hashes = HashMap::new();
    for p in packages {
        hashes.insert(
            text(&p["file"])?.to_ascii_lowercase(),
            hex(&p["sha256"], 64)?,
        );
    }
    for m in models {
        // A library can contain packages from other maps.
        let Some(expected) = hashes.get(&text(&m["file"])?.to_ascii_lowercase()) else {
            continue;
        };
        let k = key(m)?;
        if k.0 != *expected {
            return Err("Источник изменился. Повторите экспорт GLB.".into());
        }
        let game = &m["game"];
        let digest = hex(&game["digest"], 64)?;
        let id = u64::from_str_radix(hex(&m["assetId"], 16)?, 16)?;
        let bytes = fs::read(format!("assets/meshes/{digest}.l2m"))?;
        if bytes.len() < 12
            || game["bytes"] != bytes.len()
            || &bytes[..4] != b"L2M1"
            || bytes[4..12] != id.to_le_bytes()
            || hash(&bytes)? != digest
        {
            return Err("Повреждена сборка модели".into());
        }
        if out.insert(k, m).is_some() {
            return Err(invalid().into());
        }
    }
    if out.is_empty() {
        return Err("Пересоберите модели".into());
    }
    Ok(out)
}
// Preserve the decimal f32 representation used by the numeric CLI.
fn decimals<const N: usize>(x: [f32; N]) -> R<V> {
    // For ties such as 1.17578125 Debug and serde_json choose different last digits.
    Ok(serde_json::from_str(&format!("{x:?}"))?)
}

#[cfg(test)]
#[test]
fn decimal_tie_matches_legacy_placement_bytes() {
    assert_eq!(decimals([1.17578125]).unwrap(), json!([1.1757813]));
}

#[cfg(test)]
#[test]
fn unrelated_library_packages_do_not_mask_a_changed_source() {
    let packages = [json!({"file":"Level.usx","sha256":"0".repeat(64)})];
    let models = [
        json!({"file":"Other.usx"}),
        json!({"file":"level.USX","ref":1,"packageHash":"1".repeat(64)}),
    ];
    assert!(
        builds(&models, &packages)
            .unwrap_err()
            .to_string()
            .contains("Источник изменился")
    );
}

fn region(r: &V, models: &Models) -> R<V> {
    let file = text(&r["map"]["file"])?;
    let name = file.to_ascii_lowercase();
    let id = name.strip_suffix(".unr").ok_or_else(invalid)?;
    let bytes = height(id)?;
    let h = Heightfield::decode(&bytes).map_err(Error::other)?;
    let actors = array(&r["actors"])?;
    if actors.len() > 50000
        || !array(&r["issues"])?.is_empty()
        || h.header().scale[..2].contains(&0.)
    {
        return Err(invalid().into());
    }
    let (x, y) = id.split_once('_').ok_or_else(invalid)?;
    let prefix = format!("{:04x}{:04x}", x.parse::<u16>()?, y.parse::<u16>()?);
    let mut targets = HashMap::new();
    for m in array(&r["models"])? {
        targets.insert(&m["ref"], &m["target"]);
    }
    let mut seen = HashSet::new();
    let mut rejected = vec![];
    let mut failed = vec![];
    let mut chunks = BTreeMap::new();
    let mut reviewed = 0;
    for a in actors {
        let n = u32::try_from(a["ref"].as_u64().ok_or_else(invalid)?)?;
        if n == 0 || !seen.insert(n) {
            return Err(invalid().into());
        }
        let target = targets.get(&a["meshRef"]).copied().filter(|t| !t.is_null());
        let model = target
            .map(key)
            .transpose()?
            .and_then(|k| models.get(&k).copied());
        let mut entry = json!({"instanceId":format!("{prefix}{n:08x}"),"ref":n});
        for k in ["levelIndex", "meshRef"] {
            if let Some(v) = a.get(k) {
                entry[k] = v.clone()
            }
        }
        if let Some(m) = model {
            entry["assetId"] = m["assetId"].clone()
        }
        entry["source"] = pick(
            a,
            &[
                "location",
                "rotation",
                "drawScale",
                "drawScale3D",
                "prePivot",
            ],
        );
        let reason = if a["invalid"] == true {
            Some("invalid")
        } else if a["levelIndex"].is_null() {
            Some("outsideLevel")
        } else if target.is_none() {
            Some("unresolved")
        } else if model.is_none() {
            Some("missingBuild")
        } else {
            None
        };
        if let Some(reason) = reason {
            entry["reason"] = json!(reason);
            if let Some(t) = target {
                entry["package"] = t["file"].clone();
                entry["path"] = t["path"].clone()
            }
            rejected.push(entry);
            continue;
        }
        if model.ok_or_else(invalid)?["path"] != target.ok_or_else(invalid)?["path"] {
            return Err("Изменилась привязка модели".into());
        }
        let angle: [i32; 3] =
            serde_json::from_value::<Option<_>>(a["rotation"].clone())?.unwrap_or_default();
        let input = TransformInput {
            source: serde_json::from_value(a["location"].clone())?,
            angle,
            uniform: serde_json::from_value::<Option<_>>(a["drawScale"].clone())?.unwrap_or(1.),
            axes: serde_json::from_value::<Option<_>>(a["drawScale3D"].clone())?.unwrap_or([1.; 3]),
            pivot: serde_json::from_value::<Option<_>>(a["prePivot"].clone())?.unwrap_or_default(),
        };
        let mut review = vec![];
        if angle[0] != 0 {
            review.push("pitch")
        }
        if angle[2] != 0 {
            review.push("roll")
        }
        if a["rotationRate"] == true {
            review.push("rotationRate")
        }
        if angle.iter().any(|v| v % 4 != 0) {
            review.push("anglePrecision")
        }
        let pose = match transform(&h, input)? {
            Ok(p) => p,
            Err(reason) => {
                entry["review"] = json!(review);
                entry["reason"] = json!(reason);
                failed.push(entry);
                continue;
            }
        };
        if pose.scale.iter().product::<f32>() < 0. {
            review.push("mirror")
        }
        reviewed += usize::from(!review.is_empty());
        entry["review"] = json!(review);
        entry["position"] = decimals(pose.position)?;
        entry["rotation"] = decimals(pose.rotation)?;
        entry["scale"] = decimals(pose.scale)?;
        let [cx, cy] = pose.chunk;
        let group = chunks
            .entry((cy, cx))
            .or_insert_with(|| json!({"index":pose.chunk,"origin":pose.origin,"instances":[]}));
        group["instances"]
            .as_array_mut()
            .ok_or_else(invalid)?
            .push(entry);
    }
    rejected.extend(failed);
    let mut counts =
        json!({"total":actors.len(),"assigned":actors.len()-rejected.len(),"review":reviewed});
    for row in &rejected {
        let k = text(&row["reason"])?;
        counts[k] = json!(counts[k].as_u64().unwrap_or_default() + 1)
    }
    rejected.sort_by_key(|e| e["ref"].as_u64());
    Ok(
        json!({"id":id,"mapHash":hex(&r["map"]["sha256"],64)?,"heightHash":hash(&bytes)?,"counts":counts,"chunks":chunks.into_values().collect::<Vec<_>>(),"rejected":rejected}),
    )
}

fn validate(regions: &[V]) -> R<()> {
    let ids: HashSet<_> = regions.iter().map(|r| r["id"].as_str()).collect();
    if regions.len() != 2 || ids != HashSet::from([Some("17_22"), Some("17_23")]) {
        return Err(invalid().into());
    }
    Ok(())
}
pub fn build(req: &V) -> R<V> {
    hex(&req["revision"], 64)?;
    if !array(&req["warnings"])?.is_empty() || array(&req["regions"])?.len() != 2 {
        return Err("Проверьте карты и пакеты активного источника".into());
    }
    let packages = array(&req["packages"])?;
    let models = builds(array(&req["models"])?, packages)?;
    let regions = array(&req["regions"])?
        .iter()
        .map(|r| region(r, &models))
        .collect::<R<Vec<_>>>()?;
    validate(&regions)?;
    let mut missing: Vec<V> = vec![];
    for r in &regions {
        for e in array(&r["rejected"])? {
            if e["reason"] != "missingBuild" {
                continue;
            }
            let file = &e["package"];
            if let Some(m) = missing.iter_mut().find(|v| v["file"] == *file) {
                m["count"] = json!(m["count"].as_u64().ok_or_else(invalid)? + 1)
            } else {
                let p = packages
                    .iter()
                    .find(|v| v["file"] == *file)
                    .ok_or_else(invalid)?;
                missing.push(
                    json!({"file":file,"version":p["version"],"license":p["license"],"count":1}),
                )
            }
        }
    }
    missing.sort_by_key(|m| std::cmp::Reverse(m["count"].as_u64()));
    Ok(
        json!({"schema":2,"transformsReviewed":false,"revision":req["revision"],"missingByPackage":missing,"regions":regions}),
    )
}
fn select(models: &[V], mut ids: HashSet<String>, scene: bool) -> R<Vec<V>> {
    let mut result = vec![];
    for m in models {
        hex(&m["game"]["digest"], 64)?;
        let used = ids.remove(text(&m["assetId"])?);
        if used || !scene {
            result.push(pick(
                m,
                &["assetId", "vertices", "triangles", "game", "uvSets"],
            ))
        }
    }
    if scene && !ids.is_empty() {
        return Err("Нет модели для размещения".into());
    }
    Ok(result)
}
pub fn snapshot(req: &V) -> R<V> {
    let report: V = serde_json::from_slice(&fs::read("content/Maps/placements.json")?)?;
    if report["schema"] != 2 || report["revision"] != req["revision"] {
        return Err("Версия изменилась. Обновите библиотеку.".into());
    }
    let maps = array(&report["regions"])?;
    validate(maps)?;
    let mut regions = vec![];
    let mut ids = HashSet::new();
    for r in maps {
        let id = text(&r["id"])?;
        if r["heightHash"] != hash(&height(id)?)? {
            return Err("Изменился рельеф".into());
        }
        let mut chunks = vec![];
        for c in array(&r["chunks"])? {
            let mut instances = vec![];
            for i in array(&c["instances"])? {
                ids.insert(text(&i["assetId"])?.to_owned());
                instances.push(pick(
                    i,
                    &["instanceId", "assetId", "position", "rotation", "scale"],
                ));
            }
            chunks.push(json!({"index":c["index"],"origin":c["origin"],"instances":instances}));
        }
        regions.push(json!({"id":id,"chunks":chunks}));
    }
    let models = select(array(&req["models"])?, ids, req["scene"] == true)?;
    Ok(json!({"revision":req["revision"],"regions":regions,"models":models}))
}
pub fn run(scene_snapshot: bool) -> R<()> {
    let mut bytes = vec![];
    const MAX: u64 = 128 << 20;
    io::stdin().lock().take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX as usize {
        return Err(invalid().into());
    }
    let req: V = serde_json::from_slice(&bytes)?;
    hex(&req["revision"], 64)?;
    let result = if scene_snapshot {
        snapshot(&req)?
    } else {
        build(&req)?
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut out, &result)?;
    out.flush()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_models_keep_catalog_order_and_require_all_ids() {
        let models =
            ["a", "b", "unused"].map(|id| json!({"assetId":id,"game":{"digest":"0".repeat(64)}}));
        let ids = HashSet::from(["b".to_owned(), "a".to_owned()]);
        assert_eq!(select(&models, ids.clone(), true).unwrap(), models[..2]);
        assert!(select(&models[..1], ids, true).is_err());
        assert!(select(&models, HashSet::new(), true).unwrap().is_empty());
        assert_eq!(select(&models, HashSet::new(), false).unwrap(), models);
    }
    #[test]
    fn require_both_maps_once() {
        assert!(validate(&[json!({"id":"17_22"}), json!({"id":"17_22"})]).is_err());
        assert!(validate(&[json!({"id":"17_23"}), json!({"id":"17_22"})]).is_ok());
        assert!(height("../").is_err());
    }
}

/// Binary placement stream shared by release builds and browser preview.
pub fn placement_packet(snapshot: &V) -> R<(Vec<u8>, HashSet<String>)> {
    let mut bytes = vec![];
    let mut ids = HashSet::new();
    for region in array(&snapshot["regions"])? {
        let id = text(&region["id"])?;
        let (x, y) = id.split_once('_').ok_or_else(invalid)?;
        if x.len() != 2 || y.len() != 2 || !x.bytes().chain(y.bytes()).all(|b| b.is_ascii_digit()) {
            return Err(invalid().into());
        }
        for chunk in array(&region["chunks"])? {
            let idx = array(&chunk["index"])?;
            if idx.len() != 2 {
                return Err(invalid().into());
            }
            for instance in array(&chunk["instances"])? {
                for k in ["instanceId", "assetId"] {
                    let id = hex(&instance[k], 16)?;
                    bytes.extend(u64::from_str_radix(id, 16)?.to_le_bytes());
                    if k == "assetId" {
                        ids.insert(id.to_owned());
                    }
                }
                for v in [x, y] {
                    bytes.extend(v.parse::<u16>()?.to_le_bytes())
                }
                for v in idx {
                    bytes.extend(u16::try_from(v.as_u64().ok_or_else(invalid)?)?.to_le_bytes())
                }
                for (v, n) in [
                    (&chunk["origin"], 3),
                    (&instance["position"], 3),
                    (&instance["rotation"], 4),
                    (&instance["scale"], 3),
                ] {
                    let values = array(v)?;
                    if values.len() != n {
                        return Err(invalid().into());
                    }
                    for f in values {
                        let f = f.as_f64().ok_or_else(invalid)? as f32;
                        if !f.is_finite() {
                            return Err(invalid().into());
                        }
                        bytes.extend(f.to_le_bytes())
                    }
                }
            }
        }
    }
    Ok((bytes, ids))
}
#[test]
fn release_transform_layout() {
    let mut doc = json!({"regions":[{"id":"17_22","chunks":[{"index":[2,3],"origin":[1,2,3],"instances":[{"assetId":"0100000000000001","instanceId":"0000000000000002","position":[4,5,6],"rotation":[0,0,0,1],"scale":[1,1,1]}]}]}]});
    let (data, ids) = placement_packet(&doc).unwrap();
    assert_eq!(data.len(), 76);
    assert_eq!(ids.len(), 1);
    assert_eq!(&data[16..24], &[17, 0, 22, 0, 2, 0, 3, 0]);
    assert_eq!(data[36..40], 4f32.to_le_bytes());
    doc["regions"][0]["chunks"][0]["index"][0] = json!(-1);
    assert!(placement_packet(&doc).is_err());
}
