use l2_export::catalog::{Selection, import_batch};
use std::{fs, io, path::Path};
pub fn run(
    source: &Path,
    args: &[String],
    valid: impl Fn() -> bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (revision, selection) = match args {
        [cmd, rev] if matches!(cmd.as_str(), "--textures" | "--animations" | "--attributes") => {
            (rev, Selection::Images)
        }
        [cmd, rev] if cmd == "--batch" => (rev, Selection::All),
        [cmd, rev, id] if cmd == "--model-materials" => (rev, Selection::One(id)),
        _ => return Err("invalid import arguments".into()),
    };
    let root = std::env::current_dir()?;
    let tmp = root.join("temp");
    l2_assets::safe(&tmp)?;
    fs::create_dir_all(&tmp)?;
    let stage = tmp.join(format!(
        "import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&stage)?;
    let images = matches!(selection, Selection::Images);
    let result = if args[0] == "--attributes" {
        l2_export::catalog::import_attributes(&root, source, &stage, revision, valid)
    } else if images {
        super::textures::run(
            &root,
            source,
            &stage,
            revision,
            args[0] == "--textures",
            valid,
        )
    } else {
        import_batch(&root, source, &stage, revision, selection)
    };
    if !stage.join("transaction").exists() {
        fs::remove_dir_all(&stage)?;
    }
    let report = result?;
    if std::env::var_os("L2_IMPORT_JSON").is_some() {
        println!("{report}");
        return Ok(());
    }
    if args[0] == "--attributes" {
        let missing = report["missing"].as_array().unwrap().len();
        println!(
            "Цвет вершин · {} моделей, билбордов · {}, Cubemap · {}, неполных карт · {missing}",
            report["meshes"], report["billboards"], report["cubes"]
        );
        if missing > 0 {
            std::process::exit(2)
        }
        return Ok(());
    }
    if images {
        if let Some(issues) = report["issues"].as_array() {
            println!("Анимации · {} · проблем {}", report["clips"], issues.len());
            if !issues.is_empty() {
                std::process::exit(2)
            }
        }
        return Ok(());
    }
    let rejected = report["rejected"]
        .as_array()
        .ok_or_else(|| io::Error::other("invalid import report"))?;
    println!(
        "Моделей {} · новых {} · ранее готовых {} · без материалов {}\nПакетов {} · обработано ресурсов {} · собрано файлов {}\nВерсия {}",
        report["total"],
        report["added"],
        report["ready"],
        rejected.len(),
        report["packages"],
        report["decoded"],
        report["built"],
        revision_label(&report)
    );
    for r in rejected {
        println!("{} → {} · {}", r["path"], r["input"], r["reason"])
    }
    if !rejected.is_empty() {
        std::process::exit(2)
    }
    Ok(())
}
fn revision_label(v: &serde_json::Value) -> &str {
    v["revision"].as_str().unwrap_or_default()
}
