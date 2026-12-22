//! Standalone texture completion and AnimNext import.
use l2_assets::{history, pointer, rollback, safe, store};
use l2_export::{
    catalog::{Selection, animation_report, import_batch},
    content::sync,
};
use serde_json::{Value as V, json};
use std::{cmp::Ordering, fs, path::Path};
type R<T> = Result<T, Box<dyn std::error::Error>>;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CompareStringEx(
        locale: *const u16,
        flags: u32,
        a: *const u16,
        na: i32,
        b: *const u16,
        nb: i32,
        version: *const (),
        reserved: *const (),
        param: isize,
    ) -> i32;
}
pub(super) fn compare(a: &str, b: &str, numeric: bool) -> Ordering {
    let locale = [101, 110, 45, 85, 83, 0u16];
    let x: Vec<_> = a.encode_utf16().collect();
    let y: Vec<_> = b.encode_utf16().collect();
    // SAFETY: the locale is terminated and both UTF-16 slices live through the call.
    let n = unsafe {
        CompareStringEx(
            locale.as_ptr(),
            if numeric { 8 } else { 0 },
            x.as_ptr(),
            x.len() as i32,
            y.as_ptr(),
            y.len() as i32,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if n == 0 { a.cmp(b) } else { n.cmp(&2) }
}
fn optional(path: &Path) -> R<Option<Vec<u8>>> {
    safe(path)?;
    if path.try_exists()? {
        Ok(Some(fs::read(path)?))
    } else {
        Ok(None)
    }
}
fn animations(
    root: &Path,
    source: &Path,
    stage: &Path,
    revision: &str,
    valid: &impl Fn() -> bool,
) -> R<V> {
    let path = root.join("content/.registry/material-editor/library.json");
    let saved = optional(&path)?;
    let mut doc = if let Some(bytes) = &saved {
        serde_json::from_slice(bytes)?
    } else {
        json!({"schema":1,"revision":0,"materials":[],"bindings":{}})
    };
    let old = doc.get("animations").cloned().unwrap_or_else(|| json!([]));
    let (clips, report) =
        animation_report(root, source, revision, &old, |a, b| compare(a, b, true))?;
    if !valid()
        || history(pointer(root)?.as_deref())?["current"] != revision
        || optional(&path)? != saved
    {
        return Err("Источник или библиотека изменились".into());
    }
    if clips != old {
        doc["animations"] = clips;
        doc["revision"] = json!(
            doc["revision"]
                .as_u64()
                .and_then(|n| n.checked_add(1))
                .ok_or("revision")?
        );
        let input = json!({"layoutRequest":true,"animationsOnly":true,"pending":doc});
        sync(root, stage, input.to_string().as_bytes())?;
    }
    Ok(report)
}

pub fn run(
    root: &Path,
    source: &Path,
    stage: &Path,
    rev: &str,
    fill: bool,
    valid: impl Fn() -> bool,
) -> R<V> {
    if !fill {
        return animations(root, source, stage, rev, &valid);
    }
    let placements = root.join("content/Maps/placements.json");
    let saved = optional(&placements)?;
    let mut doc: V = if let Some(b) = &saved {
        serde_json::from_slice(b)?
    } else {
        V::Null
    };
    let before = pointer(root)?.ok_or("missing registry")?;
    let mut report = import_batch(root, source, stage, rev, Selection::Images)?;
    let current = report["revision"].as_str().ok_or("revision")?.to_owned();
    eprintln!("Добавлено текстур · {} · версия {current}", report["added"]);
    if report["added"] == 0 {
        return Ok(report);
    }
    let mut updated = false;
    let result = (|| -> R<()> {
        if !valid()
            || optional(&placements)? != saved
            || history(pointer(root)?.as_deref())?["current"] != current
        {
            return Err("Источник или проект изменился".into());
        }
        if doc["revision"] == rev {
            doc["revision"] = json!(current);
            store(stage, &placements, &serde_json::to_vec(&doc)?, true)?;
            updated = true
        }
        sync(root, stage, br#"{"layoutRequest":true}"#.as_slice())?;
        Ok(())
    })();
    if let Err(error) = result {
        if history(pointer(root)?.as_deref())?["current"] == current {
            rollback(root, stage, &current, &before)?;
            if updated {
                store(
                    stage,
                    &placements,
                    saved.as_ref().ok_or("placements")?,
                    true,
                )?
            }
        }
        return Err(error);
    }
    let scan = animations(root, source, stage, &current, &valid)?;
    report["issues"] = scan["issues"].clone();
    report["clips"] = scan["clips"].clone();
    Ok(report)
}
