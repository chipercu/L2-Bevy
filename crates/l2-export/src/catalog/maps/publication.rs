use super::*;

fn verify(root: &Path, revision: &str) -> R<()> {
    if l2_assets::history(pointer(root)?.as_deref())?["current"] != revision {
        return Err("Версия изменилась. Обновите библиотеку.".into());
    }
    Ok(())
}

pub fn placements(
    root: &Path,
    client: &Path,
    revision: &str,
    stage: Option<&Path>,
    active: impl Fn() -> bool,
) -> R<String> {
    verify(root, revision)?;
    let mut req = inventory(client, View::Report)?;
    let mut catalog: V = serde_json::from_slice(&editor_view(root, "editor-models", revision)?)?;
    req["revision"] = json!(revision);
    req["models"] = catalog["models"].take();
    let mut report = l2_world::placements::report::build(&req)
        .map_err(|e| format!("Ошибка расчёта размещений · {e}"))?;
    normalize(&mut report);
    let mut bytes = serde_json::to_vec(&report)?;
    bytes.push(b'\n');
    let digest = hash(&bytes)?;
    let dest = root.join("content/Maps/placements.json");
    safe(&dest)?;
    let changed = !dest.try_exists()? || fs::read(&dest)? != bytes;
    if !active() {
        return Err("Источник изменился".into());
    }
    verify(root, revision)?;
    if let Some(dir) = stage {
        if changed {
            l2_assets::store(dir, &dest, &bytes, true)?
        }
        eprintln!(
            "Размещения · {} · {}",
            if changed {
                "отчёт обновлён"
            } else {
                "без изменений"
            },
            &digest[..12]
        );
        for r in array(&report["regions"])? {
            let c = &r["counts"];
            let n = |k: &str| c[k].as_u64().unwrap_or_default();
            eprintln!(
                "{} · в чанках {} из {} · чанков {} · требуют сверки {}",
                text(&r["id"])?,
                n("assigned"),
                n("total"),
                array(&r["chunks"])?.len(),
                n("review")
            );
            eprintln!(
                "Без сборки {} · вне сетки {} · масштаб {} · PrePivot {} · прочие пропуски {}",
                n("missingBuild"),
                n("outside"),
                n("scale"),
                n("pivot"),
                n("total")
                    - n("assigned")
                    - n("missingBuild")
                    - n("outside")
                    - n("scale")
                    - n("pivot")
            );
        }
        for p in array(&report["missingByPackage"])?.iter().take(5) {
            eprintln!(
                "{} ({}/{}) · без сборки {}",
                text(&p["file"])?,
                p["version"],
                p["license"],
                p["count"]
            )
        }
        eprintln!("Черновик · content/Maps/placements.json");
        Ok(json!({"changed":changed,"digest":digest}).to_string())
    } else {
        Ok(String::from_utf8(bytes[..bytes.len() - 1].to_vec())?)
    }
}

// Values originally passed through JSON.stringify before publication.
pub(super) fn normalize(value: &mut V) {
    match value {
        V::Array(items) => items.iter_mut().for_each(normalize),
        V::Object(obj) => obj.values_mut().for_each(normalize),
        V::Number(num) if num.is_f64() => {
            let x = num.as_f64().unwrap();
            if x.fract() == 0.0 && x.abs() <= 9007199254740991.0 {
                *value = json!(x as i64)
            }
        }
        _ => {}
    }
}
#[test]
fn placement_numbers_match_legacy_digest_input() {
    let mut value = json!({"origin":[-0.0,1.0,3.25],"id":17});
    normalize(&mut value);
    assert_eq!(value.to_string(), r#"{"origin":[0,1,3.25],"id":17}"#);
}
