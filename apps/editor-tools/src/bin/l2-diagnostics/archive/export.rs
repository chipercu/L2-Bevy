use super::*;
use crate::{hash, put};
use std::path::PathBuf;

fn save(dir: &Path, name: &str, value: &V) -> R<()> {
    put(dir.join(name), &serde_json::to_vec_pretty(value)?)
}
fn actors_report(
    dir: &Path,
    p: &l2_ue2::Package,
    data: &[u8],
    report: &mut V,
    reg: &textures::Registry,
    all_objects: bool,
) -> R<()> {
    let objects = actors::objects(p, data, all_objects);
    report["propertyErrors"] = json!(objects.iter().filter(|x| x.get("error").is_some()).count());
    report["warnings"] = json!(["Property decoding is best effort; raw bytes are authoritative."]);
    let all = V::Array(objects);
    if all_objects {
        save(dir, "objects.json", &all)?;
    }
    let terrains: Vec<_> = all
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| {
            x["className"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase()
                .ends_with("terraininfo")
        })
        .collect();
    save(dir, "terrain-properties.json", &json!(terrains))?;
    let mut vegetation = vec![];
    let mut layers = vec![];
    let mut bindings = vec![];
    let mut refs = vec![];
    for t in terrains {
        let props = &t["props"];
        vegetation.push(json!({"index":t["index"],"name":t["name"],"layers":props["DecoLayers"]}));
        layers.push(
            json!({"index":t["index"],"layers":props["Layers"],"decoLayers":props["DecoLayers"]}),
        );
        for group in ["Layers", "DecoLayers"] {
            for layer in props[group].as_array().into_iter().flatten() {
                for key in ["Texture", "AlphaMap", "DensityMap", "ScaleMap", "ColorMap"] {
                    if let Some(s) = layer[key].as_str()
                        && !refs.contains(&s)
                    {
                        refs.push(s);
                        bindings.push(json!({"ref":s,"texture":reg.lookup.get(&s.to_lowercase())}));
                    }
                }
            }
        }
    }
    report["unresolvedTerrainTextures"] = json!(
        bindings
            .iter()
            .filter(|v| v["texture"].is_null() || !v["texture"]["error"].is_null())
            .map(|v| &v["ref"])
            .collect::<Vec<_>>()
    );
    save(dir, "vegetation.json", &V::Array(vegetation))?;
    save(dir, "terrain-layers.json", &V::Array(layers))?;
    save(dir, "texture-bindings.json", &V::Array(bindings))
}

fn region(
    files: &[String],
    path: &Path,
    stage: &Path,
    output: &Path,
    modes: &[String],
    reg: &textures::Registry,
) -> R<V> {
    let name = path.file_name().ok_or("missing name")?;
    let rel = Path::new("source/Maps").join(path.file_stem().ok_or("invalid map")?);
    let dir = stage.join(&rel);
    fs::create_dir_all(&dir)?;
    let original = source(path)?;
    let mut data = original.clone();
    decode(path, &mut data)?;
    let p = l2_ue2::parse(&data)?;
    let mut report = json!({"map":name.to_str(),"output":output.join(rel),"exporterVersion":"0.2.12","decoderRevision":5,"version":p.version&65535,"license":p.version>>16,"names":p.names.len(),"imports":p.imports.len(),"exports":p.exports.len(),"warnings":[],"modes":modes});
    let has = |key: &str| modes.iter().any(|s| s == key);
    if has("raw") {
        let raw = dir.join("raw");
        report["sha256"] = json!(write_raw(path, &raw, &original, &data)?);
    }
    if has("dependencies") {
        let mut scan = walk(
            files,
            &[name.to_str().ok_or("invalid filename")?.into()],
            load,
        )?;
        let results = scan["results"].take();
        let rows = results.as_array().ok_or("missing dependency results")?;
        report["dependencyPackages"] = json!(rows.len());
        report["unresolvedDependencies"] = json!(
            rows.iter()
                .flat_map(|v| v["links"].as_array().into_iter().flatten())
                .filter(|v| v["status"] != "found")
                .count()
        );
        save(&dir, "dependencies.json", &results)?;
    }
    if has("textures") {
        report["textures"] = reg.summary.clone()
    }
    if has("actors") || has("terrain") {
        actors_report(&dir, &p, &data, &mut report, reg, has("actors"))?;
        if has("terrain") {
            terrain(&dir, &data, &p, files, reg, &mut report)?
        }
    }
    save(&dir, "report.json", &report)?;
    Ok(report)
}

fn publish(src: &Path, dest: &Path, pairs: &mut Vec<(PathBuf, PathBuf)>) -> R<()> {
    if !dest.try_exists()? {
        fs::create_dir(dest)?
    }
    if !fs::symlink_metadata(dest)?.is_dir() {
        return Err("invalid export directory".into());
    }
    for e in fs::read_dir(src)? {
        let e = e?;
        let target = dest.join(e.file_name());
        if e.file_type()?.is_dir() {
            publish(&e.path(), &target, pairs)?
        } else if e.file_type()?.is_file()
            && (!target.try_exists()? || fs::symlink_metadata(&target)?.is_file())
        {
            pairs.push((e.path(), target))
        } else {
            return Err("invalid archive target".into());
        }
    }
    Ok(())
}
fn execute(args: &V) -> R<V> {
    let start = std::time::Instant::now();
    let files: Vec<String> = serde_json::from_value(args["files"].clone())?;
    let modes: Vec<String> = serde_json::from_value(args["modes"].clone())?;
    if modes.is_empty()
        || modes.iter().any(|s| {
            !matches!(
                s.as_str(),
                "raw" | "actors" | "dependencies" | "terrain" | "textures"
            )
        })
    {
        return Err("invalid archive mode".into());
    }
    let maps: Vec<String> = if args["maps"].is_array() {
        serde_json::from_value(args["maps"].clone())?
    } else {
        vec![args["map"].as_str().ok_or("missing map")?.into()]
    };
    let mut paths = vec![];
    for map in maps {
        let path = files
            .iter()
            .map(Path::new)
            .find(|p| {
                p.file_name().and_then(|n| n.to_str()) == Some(&map)
                    && map.to_ascii_lowercase().ends_with(".unr")
            })
            .ok_or("Invalid map selection")?;
        if !paths.contains(&path) {
            paths.push(path)
        }
    }
    if paths.is_empty() || paths.len() > 1000 {
        return Err("Invalid map selection".into());
    }
    let output = std::path::absolute(
        args["output"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing output")?,
    )?;
    fs::create_dir_all(&output)?;
    let stage = output.join(format!(".extract-{}", std::process::id()));
    fs::create_dir(&stage)?;
    let result = (|| -> R<V> {
        let names = paths
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        let reg = if modes.iter().any(|m| m == "textures") {
            textures::export(&files, &names, args, &stage, &output)?
        } else {
            textures::Registry::default()
        };
        let mut reports = vec![];
        for path in &paths {
            println!(
                "{}",
                json!({"phase":"region","map":path.file_name().unwrap().to_str(),"completed":reports.len(),"total":paths.len(),"activeWorkers":1,"cachedPackages":0})
            );
            reports.push(region(&files, path, &stage, &output, &modes, &reg)?);
        }
        let mut pairs = vec![];
        publish(&stage, &output, &mut pairs)?;
        pairs.sort_by_key(|(_, p)| p.ends_with("texture-registry.json"));
        for (src, dest) in pairs {
            fs::rename(src, dest)?
        }
        Ok(
            json!({"reports":reports,"elapsedMs":start.elapsed().as_millis(),"cachedPackages":0,"taskStats":reg.stats,"textureScope":if args["textureScope"]=="all"{"all"}else{"region"}}),
        )
    })();
    let cleaned = fs::remove_dir_all(stage);
    let report = result?;
    cleaned?;
    Ok(report)
}
pub fn job() -> R<()> {
    let args: V = serde_json::from_reader(std::io::stdin())?;
    match execute(&args) {
        Ok(report) => println!("{}", json!({"report":report})),
        Err(e) => {
            println!("{}", json!({"error":e.to_string()}));
            return Err(e);
        }
    }
    Ok(())
}

pub fn raw(path: &Path, out: &Path) -> R<String> {
    let original = source(path)?;
    let mut data = original.clone();
    l2_export::interchange::decode_package(path, &mut data)?;
    write_raw(path, out, &original, &data)
}
fn write_raw(path: &Path, out: &Path, original: &[u8], data: &[u8]) -> R<String> {
    let tables: V = serde_json::from_str(&l2_ue2::archive::tables(data)?)?;
    fs::create_dir(out)?;
    put(
        out.join(path.file_name().ok_or("missing source name")?),
        original,
    )?;
    put(out.join("decoded.bin"), data)?;
    put(
        out.join("tables.json"),
        &serde_json::to_vec_pretty(&tables)?,
    )?;
    hash(original)
}

#[test]
fn publish_only_after_every_map_decodes() -> R<()> {
    let root = std::env::temp_dir().join(format!(
        "l2-archive-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    let a = root.join("a.unr");
    let b = root.join("b.unr");
    let out = root.join("out");
    let mut bytes = vec![0u8; 64];
    bytes[..4].copy_from_slice(&0x9e2a83c1u32.to_le_bytes());
    bytes[4] = 123;
    let encoded: Vec<_> = "Lineage2Ver111"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .chain(bytes.iter().map(|x| x ^ 0xac))
        .collect();
    fs::write(&a, &encoded)?;
    fs::write(&b, b"bad")?;
    let args = json!({"maps":["a.unr","b.unr","a.unr"],"files":[a,b],"output":out,"modes":["raw","actors","dependencies"]});
    let old = out.join("source/Maps/a");
    fs::create_dir_all(&old)?;
    fs::write(old.join("report.json"), b"old")?;
    assert!(execute(&args).is_err());
    assert_eq!(fs::read(old.join("report.json"))?, b"old");
    assert!(!old.join("raw").exists());
    assert_eq!(fs::read_dir(&out)?.count(), 1);
    fs::write(&b, encoded)?;
    let result = execute(&args)?;
    assert_eq!(result["reports"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read(old.join("raw/decoded.bin"))?, bytes);
    assert_eq!(fs::read(old.join("objects.json"))?, b"[]");
    fs::remove_dir_all(root)?;
    Ok(())
}

fn terrain(
    dir: &Path,
    data: &[u8],
    p: &l2_ue2::Package,
    files: &[String],
    reg: &textures::Registry,
    report: &mut V,
) -> R<()> {
    let tile = dir
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("invalid tile")?;
    let name = format!("T_{tile}.utx");
    let mut paths = files
        .iter()
        .map(Path::new)
        .filter(|p| p.file_name().is_some_and(|v| v.eq_ignore_ascii_case(&name)));
    let path = paths
        .next()
        .filter(|_| paths.next().is_none())
        .ok_or("missing or ambiguous height package")?;
    let mut utx = source(path)?;
    decode(path, &mut utx)?;
    let selected = l2_ue2::terrain::archive(data, p, &utx, tile)?;
    let bytes = l2_export::encode_height(&selected.terrain)?;
    let field = l2_world::terrain::format::Heightfield::decode(&bytes)?;
    let h = field.header();
    let (min, max) = field
        .samples()
        .iter()
        .map(|&v| h.origin[2] as f64 + (v as f64 - 32768.) * h.scale[2] as f64 / 256.)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
            (a.min(v), b.max(v))
        });
    report["height"] = json!({"width":h.width,"height":h.height,"zMin":min,"zMax":max});
    let layers: V = serde_json::from_slice(&fs::read(dir.join("terrain-layers.json"))?)?;

    let group = layers
        .as_array()
        .and_then(|list| list.iter().find(|x| x["index"] == selected.index))
        .ok_or("missing terrain layers")?;

    if let Some(doc) = ground::build(
        Path::new("tools/assets"),
        tile,
        p,
        group,
        &selected.layers,
        report["warnings"].as_array_mut().unwrap(),
        reg,
    ) {
        save(dir, "ground-legacy.json", &doc)?
    }
    put(dir.join("height.bin"), &bytes)
}

#[test]
#[ignore = "requires L2_ARCHIVE_CLIENT with the five reference packages"]
fn archive_profiles_and_reexport() -> R<()> {
    let client =
        PathBuf::from(std::env::var_os("L2_ARCHIVE_CLIENT").ok_or("missing L2_ARCHIVE_CLIENT")?);
    let files = [
        "Maps/17_22.unr",
        "Maps/17_23.unr",
        "Textures/T_17_22.utx",
        "Textures/T_17_23.utx",
        "Textures/T_Gludio.utx",
    ]
    .map(|p| client.join(p));
    let output = std::env::temp_dir().join(format!(
        "l2-archive-profiles-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&output)?;
    let mut preview = None;
    for (profile, scope) in [
        ("standard", "region"),
        ("archive", "all"),
        ("standard", "region"),
    ] {
        let result = execute(
            &json!({"files":files,"output":output,"maps":["17_22.unr","17_23.unr"],"modes":["raw","actors","dependencies","textures","terrain"],"textureProfile":profile,"textureScope":scope}),
        )?;
        assert_eq!(result["cachedPackages"], 0);
        assert_eq!(result["taskStats"]["packages"], 3);
        assert_eq!(result["taskStats"]["success"], 36);
        for report in result["reports"].as_array().unwrap() {
            assert_eq!(report["height"]["width"], 256);
            assert_eq!(report["height"]["height"], 256);
            assert!(
                Path::new(report["output"].as_str().unwrap())
                    .join("report.json")
                    .is_file()
            )
        }
        let registry: Vec<V> =
            serde_json::from_slice(&fs::read(output.join("texture-registry.json"))?)?;
        assert_eq!(registry.len(), 36);
        assert!(
            registry.iter().all(|r| r["profile"] == profile
                && output.join(r["preview"].as_str().unwrap()).is_file())
        );
        let path = output.join(registry[0]["preview"].as_str().unwrap());
        if let Some(ref old) = preview {
            assert!(Path::new(old).is_file())
        } else {
            fs::remove_file(&path)?;
            preview = Some(path)
        }
    }
    fs::remove_dir_all(output)?;
    Ok(())
}
