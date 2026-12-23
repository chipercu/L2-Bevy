//! Bounded trial workspaces. Never publish to the editor's active registry.
use l2_assets::{history, pointer};
use l2_export::catalog::{Selection, import, import_batch};
use serde_json::{Value as V, json};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read},
    path::Path,
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn reserve() -> R<()> {
    if super::inventory::available()? < 512 << 20 {
        return Err("Осталось менее 512 МиБ".into());
    }
    Ok(())
}
fn measure(base: &Path, dir: &Path, files: &mut HashMap<String, u64>) -> R<()> {
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        let path = e.path();
        if e.file_type()?.is_dir() {
            measure(base, &path, files)?
        } else if e.file_type()?.is_file() {
            files.insert(
                path.strip_prefix(base)?
                    .to_string_lossy()
                    .replace('\\', "/"),
                e.metadata()?.len(),
            );
        } else {
            return Err("Неожиданный файл в пробной сборке".into());
        }
    }
    Ok(())
}
fn footprint(files: &HashMap<String, u64>) -> V {
    let mut out = json!({"glb":0,"mesh":0,"levels":0,"ktx":0,"other":0,"total":0});
    for (f, n) in files {
        let key = if f.ends_with(".glb") {
            "glb"
        } else if f.ends_with(".l2m") {
            "mesh"
        } else if f.ends_with(".ktx2") {
            if f.starts_with("content/") {
                "levels"
            } else {
                "ktx"
            }
        } else if f.ends_with(".rgba") || f.ends_with(".rgba.zst") {
            "levels"
        } else {
            "other"
        };
        out[key] = json!(out[key].as_u64().unwrap() + n);
    }
    out["total"] = json!(files.values().sum::<u64>());
    out
}
pub fn run(client: &Path, selection: &[String], valid: impl Fn() -> bool) -> R<()> {
    let start = std::time::Instant::now();
    let mut bytes = vec![];
    io::stdin().take((64 << 20) + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 64 << 20 {
        return Err("trial plan limit".into());
    }
    let mut plan: V = serde_json::from_slice(&bytes)?;
    plan["selection"] = json!(selection);
    let packages = plan["packages"].as_array_mut().ok_or("packages")?;
    let mut order: Vec<_> = (0..packages.len()).collect();
    order.sort_by(|&i, &j| {
        super::textures::compare(
            packages[i]["file"].as_str().unwrap_or(""),
            packages[j]["file"].as_str().unwrap_or(""),
            false,
        )
    });
    for (rank, i) in order.into_iter().enumerate() {
        packages[i]["rank"] = json!(rank)
    }
    let groups = l2_export::import_plan::trial_groups(&plan)?;
    let root = std::env::current_dir()?;
    let before = pointer(&root)?;
    if history(before.as_deref())?["current"] != plan["revision"] {
        return Err("Библиотека изменилась. Повторите расчёт.".into());
    }
    let mut rows = vec![];
    let mut outputs = HashMap::new();
    let temp = root.join("temp");
    l2_assets::safe(&temp)?;
    fs::create_dir_all(&temp)?;

    for (i, group) in groups.iter().enumerate() {
        reserve()?;
        if !valid() || pointer(&root)? != before {
            return Err("Источник или проект изменился".into());
        }
        let files: Vec<_> = group
            .iter()
            .map(|&j| {
                let p = &plan["packages"][j];
                json!({"file":p["file"],"hash":p["hash"],"bytes":p["bytes"],"mesh":p["mesh"]})
            })
            .collect();
        let p = files.first().ok_or("empty trial")?;
        eprintln!(
            "{} / {} · {} · моделей {}",
            i + 1,
            groups.len(),
            p["file"],
            p["mesh"]
        );
        let mut row = json!({"file":p["file"],"hash":p["hash"],"source":files.iter().filter_map(|p|p["bytes"].as_u64()).sum::<u64>(),"packages":files.len(),"selected":p["mesh"],"models":0,"ready":0,"peak":0,"stage":0});
        let workspace = temp.join(format!(
            "trial-{}-{}-{i}",
            std::process::id(),
            start.elapsed().as_nanos()
        ));
        fs::create_dir(&workspace)?;
        let result = (|| -> R<()> {
            let built = import(&workspace, client, Some(&serde_json::to_vec(&files)?))?;
            for k in ["errors", "warnings", "issues", "models"] {
                row[k] = built[k].clone()
            }
            if row["models"] == 0 {
                return Ok(());
            }
            reserve()?;
            let stage = workspace.join("stage");
            fs::create_dir(&stage)?;
            let result = import_batch(
                &workspace,
                client,
                &stage,
                built["revision"].as_str().ok_or("revision")?,
                Selection::All,
            )?;
            row["rejected"] = result["rejected"].clone();
            row["ready"] =
                json!(result["added"].as_u64().unwrap() + result["ready"].as_u64().unwrap());
            let mut data = HashMap::new();
            measure(&workspace, &workspace, &mut data)?;
            row["peak"] = json!(data.values().sum::<u64>());
            row["stage"] = json!(
                data.iter()
                    .filter(|(k, _)| k.starts_with("stage/"))
                    .map(|(_, n)| *n)
                    .sum::<u64>()
            );
            data.retain(|k, _| k.starts_with("assets/") || k.starts_with("content/"));
            row["bytes"] = footprint(&data);
            for (file, n) in data {
                let key = if ["assets/", "content/.registry/"].iter().any(|p| {
                    file.strip_prefix(p).is_some_and(|s| {
                        matches!(
                            s.split('/').next(),
                            Some("meshes" | "textures" | "materials")
                        )
                    })
                }) {
                    file
                } else {
                    format!("{i}/{file}")
                };
                if outputs.insert(key, n).is_some_and(|old| old != n) {
                    return Err("Размер ресурса изменился".into());
                }
            }
            Ok(())
        })();
        fs::remove_dir_all(&workspace)?;
        reserve()?;
        if let Err(e) = result {
            if e.is::<io::Error>() {
                return Err(e);
            }
            eprintln!("Пропуск · {e}");
            row["error"] = json!(e.to_string())
        }
        rows.push(row)
    }

    if !valid() || pointer(&root)? != before {
        return Err("Проект изменился во время проверки".into());
    }
    let mut totals = json!({"bytes":footprint(&outputs),"failed":rows.iter().filter(|r|r["error"].is_string()).count(),"elapsedMs":start.elapsed().as_millis()});
    for k in ["selected", "models", "ready"] {
        totals[k] = json!(rows.iter().filter_map(|r| r[k].as_u64()).sum::<u64>())
    }
    for (k, key) in [("peak", "peak"), ("staging", "stage")] {
        totals[k] = json!(
            rows.iter()
                .filter_map(|r| r[key].as_u64())
                .max()
                .unwrap_or(0)
        )
    }
    eprintln!(
        "Пробная сборка · пакетов {} · ошибок {}\nГеометрия {} из {} · с материалами {}\nБиблиотека сохранена без изменений.",
        rows.len(),
        totals["failed"],
        totals["models"],
        totals["selected"],
        totals["ready"]
    );
    println!("{}", json!({"totals":totals,"rows":rows}));
    if totals["failed"] != 0 || totals["selected"] != totals["ready"] {
        std::process::exit(2)
    }
    Ok(())
}

#[test]
fn trial_counts_working_files_and_game_outputs() -> R<()> {
    let root = std::env::temp_dir().join(format!(
        "l2-footprint-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    let mut files = HashMap::new();
    let result = (|| -> R<()> {
        for (name, size) in [
            ("a.rgba.zst", 2),
            ("b.rgba", 3),
            ("c.glb", 4),
            ("d.l2m", 5),
            ("e.ktx2", 6),
            ("f.json", 2),
        ] {
            fs::write(root.join(name), vec![0; size])?;
        }
        measure(&root, &root, &mut files)
    })();
    fs::remove_dir_all(&root)?;
    result?;
    assert_eq!(
        footprint(&files),
        json!({"glb":4,"mesh":5,"levels":5,"ktx":6,"other":2,"total":22})
    );
    Ok(())
}
