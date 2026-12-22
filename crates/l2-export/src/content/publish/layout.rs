//! Map a committed catalog and editor overrides to working Content files.
use super::*;
use serde_json::json;
const LAYOUT: &str = "by-kind-v1";
fn optional(file: &Path) -> R<V> {
    safe(file)?;
    if !file.try_exists()? {
        return Ok(V::Null);
    }
    Ok(serde_json::from_slice(&read(file, 256 << 20)?)?)
}
fn prefix(s: &str, n: usize) -> String {
    String::from_utf16_lossy(&s.encode_utf16().take(n).collect::<Vec<_>>())
}
fn clean(s: &str) -> R<String> {
    let v = s.replace(|c: char| c < ' ' || "<>:\"/\\|?*".contains(c), "_");
    let v = v.trim().trim_matches(['.', ' ']);
    if component(v) {
        return Ok(v.into());
    }
    let head = prefix(v, 74);
    let head = head.trim_end().trim_end_matches('.');
    Ok(format!(
        "_{}_{}",
        if head.is_empty() { "Object" } else { head },
        &hash(s.as_bytes())?[..8]
    ))
}
pub(crate) fn logical(row: &V) -> R<String> {
    let path = format!(
        "{}/{}{}",
        text(&row["dir"])?,
        text(&row["name"])?,
        text(&row["ext"])?
    );
    if path.is_ascii() {
        return Ok(path.to_ascii_lowercase());
    }
    #[link(name = "Normaliz")]
    unsafe extern "system" {
        fn NormalizeString(form: i32, src: *const u16, n: i32, dst: *mut u16, cap: i32) -> i32;
    }
    let source: Vec<_> = path.encode_utf16().collect();
    let mut buf = vec![0u16; source.len() * 4];
    // SAFETY: both UTF-16 buffers remain live and their explicit lengths fit i32.
    let count = unsafe {
        NormalizeString(
            1,
            source.as_ptr(),
            source.len() as i32,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    if count <= 0 {
        return Err("invalid Unicode path".into());
    }
    Ok(String::from_utf16(&buf[..count as usize])?.to_lowercase())
}
fn assets(root: &Path, db: &Path, revision: &str) -> R<Vec<V>> {
    let mut snapshot: V =
        serde_json::from_slice(&l2_assets::read_catalog(root, "snapshot", revision)?)?;
    let rows = snapshot["assets"].as_array_mut().ok_or("missing assets")?;
    let extra = db.join("attributes");
    let doc = optional(&extra.join(format!("{revision}.json")))?;
    let flags = optional(&extra.join(format!("{revision}.billboards.json")))?;
    if !doc.is_null() || !flags.is_null() {
        let entries: Vec<_> = rows
            .iter()
            .filter(|a| {
                a["kind"] == "mesh" && !flags.is_null()
                    || matches!(
                        a["classPath"].as_str(),
                        Some(
                            "Engine.Cubemap"
                                | "Engine.MaterialSequence"
                                | "Fire.FireTexture"
                                | "Fire.WetTexture"
                        )
                    )
            })
            .collect();
        let request = serde_json::to_vec(&("attributes", entries, doc, flags, revision))?;
        let patches: V = serde_json::from_slice(&l2_materials::editor::process(&request)?)?;
        for a in rows.iter_mut() {
            if let Some(fields) = patches[text(&a["id"])?].as_object() {
                for (k, v) in fields {
                    if k == "ir" {
                        if a[k].is_null() {
                            a[k] = json!({})
                        }
                        for (name, value) in v.as_object().ok_or("invalid attributes")? {
                            a[k][name] = value.clone()
                        }
                    } else {
                        a[k] = v.clone()
                    }
                }
            }
        }
    }
    Ok(std::mem::take(rows))
}
fn key(a: &V) -> String {
    format!(
        "{}:{}",
        a["kind"],
        a["path"].as_str().unwrap_or("").to_lowercase()
    )
}
fn describe(
    db: &Path,
    a: &V,
    primary: &HashSet<String>,
    dirs: &HashMap<String, String>,
) -> R<(V, Option<String>)> {
    let id = text(&a["id"])?;
    if a["frames"].is_array() {
        let dir = dirs
            .get(text(&a["entry"])?)
            .map(String::as_str)
            .unwrap_or("Textures");
        return Ok((
            json!({"id":id,"dir":dir,"name":clean(text(&a["name"])?)?,"ext":".anim.json"}),
            None,
        ));
    }
    if !a["graph"].is_null() {
        return Ok((
            json!({"id":id,"dir":"Materials","name":clean(text(&a["graph"]["name"])?)?,"ext":".material.json"}),
            None,
        ));
    }
    let mut parts: Vec<_> = a["path"]
        .as_str()
        .filter(|x| !x.is_empty())
        .unwrap_or(id)
        .split('.')
        .collect();
    let mut name = clean(parts.pop().unwrap_or(id))?;
    let file = a["file"]
        .as_str()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    let pack = file.rsplit_once('.').map_or(file, |v| v.0);
    let pack = if pack.is_empty() {
        parts.first().copied().unwrap_or("Shared")
    } else {
        pack
    };
    let (folder, mut ext, digest) = match a["kind"].as_str() {
        Some("texture") => ("Textures", ".texture.json", &a["surface"]["digest"]),
        Some("mesh") => ("StaticMeshes", ".object.json", &a["working"]["digest"]),
        Some("material") => ("Materials", ".material.json", &V::Null),
        _ => ("Objects", ".object.json", &V::Null),
    };
    if primary.contains(&key(a)) {
        if folder == "StaticMeshes" && file.to_lowercase().ends_with(".utx") {
            name = clean(&format!("{name} (UTX)"))?
        }
        if folder == "Textures" && file.to_lowercase().ends_with(".usx") {
            name = clean(&format!("{name} (USX)"))?
        }
    }
    let mut dir = format!("{folder}/{}", clean(pack)?);
    for part in parts.iter().skip(1) {
        dir.push('/');
        dir.push_str(&clean(part)?)
    }
    let mut row = json!({"id":id,"dir":dir,"name":name,"ext":ext});
    let surface = &a["surface"];
    let mut source = None;
    if let Some(d) = digest.as_str() {
        if d.len() != 64
            || !d
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("invalid payload digest".into());
        }
        row["digest"] = json!(d);
        let (store, filename) = if folder == "StaticMeshes" {
            ext = ".glb";
            (db.join("meshes"), format!("{d}.glb"))
        } else {
            let store = db.join("textures");
            for k in ["width", "height"] {
                row[k] = json!(surface[k].as_u64().ok_or("missing dimensions")?)
            }
            row["levels"] = json!(surface["levels"].as_u64().unwrap_or(1));
            let suffix = if surface["format"] == "G16" {
                "-g16"
            } else {
                ""
            };
            let file = format!(
                "{d}-{}x{}-{}{suffix}.ktx2",
                row["width"], row["height"], row["levels"]
            );
            if store.join(&file).is_file() {
                ext = ".ktx2";
                (store, file)
            } else {
                ext = if store.join(format!("{d}.rgba")).is_file() {
                    ".rgba"
                } else {
                    ".rgba.zst"
                };
                (store, format!("{d}{ext}"))
            }
        };
        let path = store.join(&filename);
        safe(&path)?;
        if !path.is_file() {
            return Err(format!("Нет файла для {}", a["path"]).into());
        }
        row["ext"] = json!(ext);
        source = Some(filename)
    }
    if surface["format"] == "G16" {
        row["format"] = json!("G16")
    }
    Ok((row, source))
}
// Match JSON.stringify's decimal thresholds in editable files.
fn pretty(value: &V) -> R<String> {
    normalize_json(serde_json::to_string_pretty(value)?)
}
pub fn compact_json(value: &V) -> R<String> {
    normalize_json(serde_json::to_string(value)?)
}
fn normalize_json(mut s: String) -> R<String> {
    if !s.contains('.') && !s.contains("e-") && !s.contains("e+") {
        return Ok(s);
    }
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let (mut i, mut start) = (0, 0);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1
                    }
                    i += 1
                }
                i += 1
            }
            b'-' | b'0'..=b'9' => {
                let at = i;
                while i < b.len() && (b[i].is_ascii_digit() || b".eE-+".contains(&b[i])) {
                    i += 1
                }
                let v = &s[at..i];
                if v.contains(['.', 'e', 'E']) {
                    let x = v.parse::<f64>()?;
                    out.push_str(&s[start..at]);
                    if x == 0. {
                        out.push('0')
                    } else if (1e-6..1e21).contains(&x.abs()) {
                        if v.contains(['e', 'E']) {
                            out.push_str(&x.to_string())
                        } else {
                            out.push_str(v.strip_suffix(".0").unwrap_or(v))
                        }
                    } else {
                        let mut num = format!("{x:e}");
                        if x.abs() >= 1e21 {
                            num = num.replace('e', "e+")
                        }
                        out.push_str(&num)
                    }
                    start = i;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&s[start..]);
    s.clear();
    Ok(out)
}
pub(super) fn prepare(root: &Path, q: &mut V, old: &V, prev: &HashMap<&str, &V>) -> R<bool> {
    let db = root.join("content/.registry");
    let current = &optional(&db.join("registry.json"))?["current"];
    let change = &q["change"];
    let clips = q["animationsOnly"] == true;
    let pending = &q["pending"];
    let mut library = optional(&db.join("material-editor/library.json"))?;
    if library.is_null() {
        library = json!({"revision":0,"materials":[]})
    }
    let custom = if pending.is_null() { &library } else { pending };
    let revision = custom["revision"].as_u64().ok_or("invalid revision")?;
    if q["initial"] == true
        && old["layout"] == LAYOUT
        && old["current"] == *current
        && old["materials"] == revision
    {
        return Ok(false);
    }
    if !change.is_null()
        && (change["generation"] != old["generation"]
            || old["current"] != *current
            || old["materials"] != revision
            || !prev.contains_key(text(&change["id"])?))
    {
        return Err("Каталог изменился. Обновите список.".into());
    }
    if clips
        && (pending.is_null()
            || !change.is_null()
            || old["current"] != *current
            || old["materials"].as_u64().and_then(|n| n.checked_add(1)) != Some(revision))
    {
        return Err("Сначала обновите каталог Content".into());
    }
    let mut items = if !clips && let Some(version) = current.as_str() {
        assets(root, &db, version)?
    } else {
        vec![]
    };
    let primary = items
        .iter()
        .filter(|a| {
            let file = a["file"].as_str().unwrap_or("").to_lowercase();
            a["kind"] == "texture" && file.ends_with(".utx")
                || a["kind"] == "mesh" && file.ends_with(".usx")
        })
        .map(key)
        .collect();
    let mut edits = HashMap::new();
    if !clips {
        for m in custom["materials"].as_array().ok_or("invalid materials")? {
            if m["source"].is_null() {
                items.push(m.clone())
            } else {
                edits.insert(text(&m["id"])?, m);
            }
        }
        items.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    }
    if let Some(v) = custom["animations"].as_array() {
        items.extend(v.iter().cloned())
    }
    let mut used = HashSet::new();
    let mut dirs = HashMap::new();
    let mut rows = vec![];
    let mut candidates = vec![];
    if clips {
        for r in old["rows"]
            .as_array()
            .ok_or("missing tree")?
            .iter()
            .filter(|r| r["ext"] != ".anim.json")
        {
            used.insert(logical(r)?);
            dirs.insert(text(&r["id"])?.to_owned(), text(&r["dir"])?.to_owned());
            rows.push(r.clone())
        }
    }
    for mut a in items {
        let id = text(&a["id"])?.to_owned();
        let before = prev.get(id.as_str()).copied().unwrap_or(&V::Null);
        let (mut row, source) = describe(&db, &a, &primary, &dirs)?;
        let moved = if change["id"] == id {
            json!({"dir":change["dir"],"name":change["name"]})
        } else {
            before["override"].clone()
        };
        if !moved.is_null() {
            row["dir"] = moved["dir"].clone();
            row["name"] = moved["name"].clone();
            row["override"] = moved
        } else if used.contains(&logical(&row)?) && (change.is_null() || a["frames"].is_array()) {
            row["name"] = json!(clean(&format!(
                "{}_{}",
                prefix(text(&row["name"])?, 68),
                prefix(&id, 16)
            ))?)
        }
        let path = logical(&row)?;
        if !used.insert(path.clone()) {
            return Err("Имя занято в этой папке".into());
        }
        if a["kind"] == "texture" {
            dirs.insert(id.clone(), text(&row["dir"])?.into());
        }
        if let Some(edit) = edits.get(id.as_str())
            && a["kind"] == "material"
            && edit["source"]["hash"] == a["packageHash"]
            && edit["source"]["ref"] == a["ref"]
        {
            a["edit"] = (*edit).clone()
        }
        let same = !before.is_null() && logical(before)? == path;
        let data = if source.is_none() {
            Some(pretty(&a)? + "\n")
        } else {
            None
        };
        candidates.push(json!({"same":same,"source":source,"data":data}));
        rows.push(row)
    }
    let layout = if clips {
        old["layout"].clone()
    } else {
        json!(LAYOUT)
    };
    let mut doc = json!({"schema":1,"layout":layout,"current":current,"materials":revision,"generation":q["generation"]});
    doc["rows"] = V::Array(rows);
    let pending = if pending.is_null() {
        None
    } else {
        Some(pretty(pending)?)
    };
    *q = json!({"previous":old["generation"],"force":!change.is_null(),"pending":pending,"animationsOnly":clips});
    q["tree"] = doc;
    q["candidates"] = V::Array(candidates);
    Ok(true)
}
#[test]
fn names_and_numbers() -> R<()> {
    assert!(clean("aux")?.starts_with("_aux_"));
    assert_eq!(clean(".. A:B. ")?, "A_B");
    assert_eq!(
        logical(&json!({"dir":"Textures","name":"E\u{301}","ext":".ktx2"}))?,
        "textures/é.ktx2"
    );
    assert_eq!(
        pretty(&json!([0.000001, 1.0, 1e-8, "1.0"]))?,
        "[\n  0.000001,\n  1,\n  1e-8,\n  \"1.0\"\n]"
    );
    Ok(())
}

#[test]
fn compact_numbers_preserve_surface_hashes() {
    // ECMAScript chooses the even digit for this halfway value.
    let input = json!([1_000_000_000_000_000.25_f64, -0.0, 1.0, "1.0"]);
    assert_eq!(
        compact_json(&input).unwrap(),
        r#"[1000000000000000.2,0,1,"1.0"]"#
    );
}
