use super::*;
use crate::{hash, put};
use l2_textures::{Format, Mip};
use l2_ue2::{
    archive::object_name,
    texture::{ArchiveTexture, archive_texture},
};

fn dds(levels: &[Mip], code: &str) -> Vec<u8> {
    let first = &levels[0];
    let chain = levels.len() > 1;
    let mut data = vec![0; 128];
    data[..4].copy_from_slice(b"DDS ");
    data[84..88].copy_from_slice(code.as_bytes());
    for (i, v) in [
        (4, 124),
        (8, if chain { 0xa1007 } else { 0x81007 }),
        (12, first.h),
        (16, first.w),
        (20, first.data.len()),
        (28, levels.len()),
        (76, 32),
        (80, 4),
        (108, if chain { 0x401008 } else { 0x1000 }),
    ] {
        data[i..i + 4].copy_from_slice(&(v as u32).to_le_bytes())
    }
    for m in levels {
        data.extend_from_slice(m.data)
    }
    data
}
fn write_texture(base: &Path, t: ArchiveTexture, standard: bool, meta: &mut V) -> R<()> {
    let fmt = t.format;
    let code = match fmt {
        Format::Indexed(_) => 0,
        Format::G16 => 10,
        Format::Bgra8 => 5,
        Format::Dxt1 => 3,
        Format::Dxt3 => 7,
        Format::Dxt5 => 8,
    };
    let compressed = matches!(code, 3 | 7 | 8);
    if let Some(p) = &t.palette {
        put(base.with_extension("palette.bin"), p)?
    }
    let mut levels = vec![];
    for (i, m) in t.levels.iter().enumerate() {
        if !standard || !compressed {
            put(base.with_extension(format!("mip{i}.bin")), m.data)?
        }
        levels.push(json!({"w":m.w,"h":m.h,"bytes":m.data.len()}))
    }
    let m = if standard && compressed {
        t.levels
            .iter()
            .find(|m| m.w.max(m.h) <= 256)
            .or_else(|| t.levels.last())
    } else {
        t.levels.first()
    }
    .ok_or("missing mip")?;
    let png = if code == 10 {
        let mut pixels = m.data.to_vec();
        for pair in pixels.chunks_exact_mut(2) {
            pair.swap(0, 1)
        }
        l2_textures::gray16_png(m.w as u32, m.h as u32, &pixels)?
    } else {
        l2_textures::compressed_png(
            m.w as u32,
            m.h as u32,
            &m.archive_rgba(fmt, t.palette.as_ref())?,
        )?
    };
    put(base.with_extension("png"), &png)?;
    if compressed {
        put(base.with_extension("dds"), &dds(&t.levels, fmt.name()))?
    }
    meta["format"] = json!(code);
    meta["mips"] = V::Array(levels);
    meta["profile"] = json!(if standard { "standard" } else { "archive" });
    Ok(())
}
fn package(path: &Path, stage: &Path, standard: bool, records: &mut Vec<V>) -> R<()> {
    let stem = path
        .file_stem()
        .and_then(|v| v.to_str())
        .ok_or("invalid package")?;
    let mut data = source(path)?;
    let sha = hash(&data)?;
    l2_export::interchange::decode_package(path, &mut data)?;
    let p = l2_ue2::parse(&data)?;
    for (i, e) in p.exports.iter().enumerate() {
        if object_name(&p, e.class) != "Engine.Texture" {
            continue;
        }
        let name = format!("{stem}.{}", object_name(&p, i as i32 + 1));
        if !safe(&name) {
            records.push(json!({"ref":name,"error":"Unsafe name"}));
            continue;
        }
        let rel = name.replace('.', "/");
        let base = stage.join("source/Textures").join(&rel);
        fs::create_dir_all(base.parent().unwrap())?;
        let bytes = &data[e.offset as usize..][..e.size as usize];
        if !standard {
            let raw = stage.join("raw/Textures").join(&rel);
            fs::create_dir_all(raw.parent().unwrap())?;
            put(raw.with_extension("bin"), bytes)?
        }
        let mut meta = json!({"ref":name,"packageHash":sha,"objectHash":hash(bytes)?,"index":i+1});
        match archive_texture(&data, &p, stem, i) {
            Ok(t) => {
                write_texture(&base, t, standard, &mut meta)?;
                meta["preview"] = json!(format!("source/Textures/{rel}.png"))
            }
            Err(e) => {
                meta["error"] = json!(if e == "external palette requires batch source" {
                    "Unsupported palette reference"
                } else {
                    e
                })
            }
        }
        put(
            base.with_extension("json"),
            &serde_json::to_vec_pretty(&meta)?,
        )?;
        records.push(meta)
    }
    Ok(())
}
fn safe(name: &str) -> bool {
    name.split('.').all(|s| {
        !s.is_empty()
            && !s.ends_with(' ')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
    })
}

#[derive(Default)]
pub(super) struct Registry {
    pub lookup: HashMap<String, V>,
    pub stats: V,
    pub summary: V,
}
pub(super) fn export(
    files: &[String],
    maps: &[String],
    args: &V,
    stage: &Path,
    out: &Path,
) -> R<Registry> {
    let paths: Vec<String> = if args["textureScope"] == "all" {
        files
            .iter()
            .filter(|s| s.to_ascii_lowercase().ends_with(".utx"))
            .cloned()
            .collect()
    } else {
        serde_json::from_value(walk(files, maps, load)?["region"]["files"].take())?
    };
    let mut seen = HashSet::new();
    let mut records = vec![];
    for file in &paths {
        let path = Path::new(file);
        let name = path
            .file_stem()
            .ok_or("invalid package name")?
            .to_string_lossy()
            .to_lowercase();
        if !seen.insert(name) {
            return Err("ambiguous texture package".into());
        }
    }
    // Bound peak memory on large levels and preserve package order in the registry.
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let standard = args["textureProfile"] == "standard";
    for (i, group) in paths.chunks(workers).enumerate() {
        println!(
            "{}",
            json!({"phase":"textures","completed":i*workers,"total":paths.len(),"activeWorkers":group.len(),"cachedPackages":0})
        );
        std::thread::scope(|scope| -> R<()> {
            let tasks: Vec<_> = group
                .iter()
                .map(|file| {
                    scope.spawn(move || {
                        let mut result = vec![];
                        package(Path::new(file), stage, standard, &mut result)
                            .map_err(|e| format!("{file}: {e}"))
                            .map(|_| result)
                    })
                })
                .collect();
            for task in tasks {
                records.extend(task.join().map_err(|_| "texture thread failed")??);
            }
            Ok(())
        })?;
    }
    let errors: Vec<_> = records.iter().filter(|r| !r["error"].is_null()).collect();
    let total = records.len();
    let success = total - errors.len();
    let stats = json!({"packages":paths.len(),"cachedPackages":0,"total":total,"success":success,"failed":errors.len()});
    let summary = json!({"total":total,"success":success,"errors":errors});
    let key = |v: &V| v["ref"].as_str().unwrap_or_default().to_lowercase();
    let fresh: HashSet<_> = records
        .iter()
        .map(|v| key(v).split('.').next().unwrap().to_owned())
        .collect();
    let name = "texture-registry.json";
    let old = out.join(name);
    let mut merged: Vec<V> = if old.try_exists()? {
        if !fs::symlink_metadata(&old)?.is_file() {
            return Err("invalid registry".into());
        }
        serde_json::from_slice(&fs::read(old)?)?
    } else {
        vec![]
    };
    merged.retain(|v| !fresh.contains(key(v).split('.').next().unwrap()));
    let offset = merged.len();
    merged.extend(records);
    put(stage.join(name), &serde_json::to_vec(&merged)?)?;
    let lookup = merged
        .into_iter()
        .skip(offset)
        .map(|v| (key(&v), v))
        .collect();
    Ok(Registry {
        lookup,
        stats,
        summary,
    })
}
#[test]
fn archive_dds_and_names() {
    let m = Mip {
        w: 4,
        h: 4,
        data: &[1; 8],
    };
    let bytes = dds(&[m], "DXT1");
    assert_eq!(&bytes[84..88], b"DXT1");
    assert_eq!(&bytes[128..], &[1; 8]);
    assert!(safe("pkg.A-B.x_1"));
    assert!(!safe("pkg..bad"));
    assert!(!safe("pkg.x/y"))
}

#[test]
fn registry_preserves_unselected_packages_and_rejects_duplicates() -> R<()> {
    let root = std::env::temp_dir().join(format!(
        "archive-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    let stage = root.join("stage");
    fs::create_dir(&stage)?;
    let args = json!({"textureScope":"all"});
    let name = "texture-registry.json";
    let prior = json!([{"ref":"Keep.X"}]);
    fs::write(root.join(name), prior.to_string())?;
    assert!(
        export(
            &["a/X.utx".into(), "b/x.utx".into()],
            &[],
            &args,
            &stage,
            &root
        )
        .is_err()
    );
    assert!(!stage.join(name).exists());
    let result = export(&[], &[], &args, &stage, &root)?;
    assert_eq!(result.stats["total"], 0);
    assert!(result.lookup.is_empty());
    assert_eq!(
        serde_json::from_slice::<V>(&fs::read(stage.join(name))?)?,
        prior
    );
    fs::remove_dir_all(root)?;
    Ok(())
}
