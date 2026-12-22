//! Two-step conversion of old named RGBA trees to verified working KTX2.
use super::*;
use l2_textures::stream::process;
const DB: &str = ".registry/textures";
const EDITOR: &str = ".registry/material-editor";
const DIRS: [&str; 3] = ["Textures", "SysTextures", "StaticMeshes"];
fn state(root: &Path) -> R<(V, String)> {
    let ptr = bytes(&root.join("content/.registry/registry.json"))?;
    let manifest = bytes(&root.join(TREE))?;
    let tree: V = serde_json::from_slice(&manifest)?;
    let current = &serde_json::from_slice::<V>(&ptr)?["current"];
    ensure(hex(text(current)?, 64) && tree["current"] == *current)?;
    Ok((tree, hash(&ptr)? + &hash(&manifest)?))
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn transform(header: &[u32], data: &[u8]) -> R<Vec<u8>> {
    let mut v = header
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect::<Vec<_>>();
    v.extend(data);
    Ok(process(&v)?)
}
fn space(root: &Path, n: u64) -> R<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            p: *const u16,
            free: *mut u64,
            total: *mut u64,
            left: *mut u64,
        ) -> i32;
    }
    let path: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: path is terminated, optional outputs may be null.
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
        || free <= n
    {
        return Err("Недостаточно свободного места".into());
    }
    Ok(())
}
fn save(file: &Path, data: &[u8], expected: &str) -> R<()> {
    fresh(file, data)?;
    ensure(digest(file)? == expected)
}
fn editor(src: &Path, dest: &Path) -> R<()> {
    folder(dest)?;
    for e in fs::read_dir(src)? {
        let path = e?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("editor path")?;
        let packet = bytes(&path)?;
        if let Some(id) = name.strip_suffix(".rgba").filter(|id| hex(id, 64)) {
            ensure(packet.len() >= 8 && hash(&packet)? == id)?;
            let w = u32::from_le_bytes(packet[..4].try_into()?);
            let h = u32::from_le_bytes(packet[4..8].try_into()?);
            let image = transform(&[0, w, h, 1, 1, 1], &packet[8..])?;
            ensure(transform(&[2, w, h, 1, 1, 1], &image)? == packet[8..])?;
            save(
                &dest.join(format!("{id}.input.ktx2")),
                &image,
                &hash(&image)?,
            )?;
        } else {
            save(&dest.join(name), &packet, &hash(&packet)?)?
        }
    }
    Ok(())
}
struct Job {
    index: usize,
    row: V,
    texture: Option<(String, String, bool)>,
}
fn convert(root: &Path, stage: &Path, j: &mut Job) -> R<u64> {
    let row = &mut j.row;
    let src = location(root, row)?;
    let mut data = bytes(&src)?;
    ensure(hash(&data)? == text(&row["sha"])?)?;
    let mut count = 0;
    if let Some((file, build, first)) = &j.texture {
        let dir = root.join("content").join(DB);
        let id = text(&row["digest"])?;
        let old = dir.join(format!("{id}.rgba"));
        let pixels = if old.try_exists()? {
            ensure(bytes(&old)? == data)?;
            data
        } else {
            ensure(bytes(&old.with_extension("rgba.zst"))? == data)?;
            transform(&[4], &data)?
        };
        ensure(hash(&pixels)? == id)?;
        let number =
            |k: &str| -> R<u32> { Ok(row[k].as_u64().ok_or("texture metadata")?.try_into()?) };
        let (w, h, n) = (number("width")?, number("height")?, number("levels")?);
        ensure(n > 0 && n <= 13)?;
        let output = root.join(format!("assets/textures/{build}.ktx2"));
        data = if output.try_exists()? {
            bytes(&output)?
        } else {
            transform(&[0, w, h, n, 1, 0], &pixels)?
        };
        let decoded = transform(&[2, w, h, n, 1, 0], &data)?;
        let size = (0..n)
            .map(|i| (w >> i).max(1) as usize * (h >> i).max(1) as usize * 4)
            .sum::<usize>();
        ensure(
            hash(&data)? == *build
                && pixels.len() == size
                && decoded.get(..size) == Some(pixels.as_slice()),
        )?;
        if *first {
            save(&stage.join("content").join(DB).join(file), &data, build)?
        }
        row["ext"] = json!(".ktx2");
        row["sha"] = json!(build);
        count = n as u64;
    }
    save(&location(stage, row)?, &data, text(&row["sha"])?)?;
    Ok(count)
}
fn seal(content: &Path, roots: &[String]) -> R<String> {
    let mut all = Inventory::new();
    for name in roots.iter().map(String::as_str).chain([DB]) {
        walk(content, &content.join(name), &mut all)?
    }
    all.insert(
        ".registry/tree.json".into(),
        digest(&content.join(".registry/tree.json"))?,
    );
    hash(&serde_json::to_vec(&all)?)
}
pub fn prepare(root: &Path, workers: usize) -> R<String> {
    ensure((1..=12).contains(&workers))?;
    let (mut tree, stamp) = state(root)?;
    let current = tree["current"].clone();
    let content = root.join("content");
    let sources: V =
        serde_json::from_slice(&l2_assets::read_catalog(root, "inputs", text(&current)?)?)?;
    let index = |a: &V| -> R<HashMap<String, V>> {
        a.as_array()
            .ok_or("inputs")?
            .iter()
            .map(|v| Ok((text(&v["id"])?.to_owned(), v.clone())))
            .collect()
    };
    let assets = index(&sources[0]["assets"])?;
    let outputs = index(&sources[1])?;
    let mut roots = vec![];
    let mut files = Inventory::new();
    for name in DIRS {
        let path = content.join(name);
        if path.try_exists()? {
            walk(&content, &path, &mut files)?;
            roots.push(name.to_string())
        }
    }
    let mut jobs = vec![];
    let mut used = HashSet::new();
    let mut ready = HashSet::new();
    let mut digests = HashSet::new();
    let mut required = 2u64 << 30;
    for (index, r) in rows(&tree)?.iter().enumerate() {
        let raw = matches!(r["ext"].as_str(), Some(".rgba" | ".rgba.zst"));
        if !DIRS.contains(&text(&r["dir"])?.split('/').next().unwrap_or("")) {
            ensure(!raw)?;
            continue;
        }
        let id = text(&r["id"])?;
        ensure(hex(id, 16) && hex(text(&r["sha"])?, 64))?;
        let src = location(root, r)?;
        ensure(files.remove(src.strip_prefix(&content)?).as_deref() == r["sha"].as_str())?;
        let mut row = r.clone();
        let texture = if raw {
            let s = &assets.get(id).ok_or("asset")?["surface"];
            let out = outputs.get(id).ok_or("output")?;
            let build = text(&out["sha256"])?;
            let d = text(&s["digest"])?;
            ensure(
                hex(d, 64)
                    && hex(build, 64)
                    && s["digest"] == row["digest"]
                    && s["width"] == row["width"]
                    && s["height"] == row["height"]
                    && s["format"] != "G16",
            )?;
            row["levels"] = s.get("levels").cloned().unwrap_or_else(|| json!(1));
            let file = format!(
                "{}-{}x{}-{}.ktx2",
                d,
                s["width"].as_u64().ok_or("width")?,
                s["height"].as_u64().ok_or("height")?,
                row["levels"].as_u64().ok_or("levels")?
            );
            let first = ready.insert(file.clone());
            digests.insert(d.to_string());
            required = required
                .checked_add(
                    out["bytes"]
                        .as_u64()
                        .ok_or("size")?
                        .checked_mul(if first { 2 } else { 1 })
                        .ok_or("size")?,
                )
                .ok_or("size")?;
            Some((file, build.to_owned(), first))
        } else {
            None
        };
        let mut target = row.clone();
        if raw {
            target["ext"] = json!(".ktx2")
        }
        ensure(used.insert(super::super::publish::logical(&target)?))?;
        jobs.push(Job {
            index,
            row,
            texture,
        });
    }
    if !files.is_empty() {
        return Err("Неучтённый файл Content".into());
    }
    if ready.is_empty() {
        return Err("Нет старых текстур для переноса".into());
    }
    space(root, required)?;
    for entry in fs::read_dir(content.join(DB))? {
        let p = entry?.path();
        let id = p.file_name().and_then(|n| n.to_str()).and_then(|s| {
            s.strip_suffix(".rgba")
                .or_else(|| s.strip_suffix(".rgba.zst"))
        });
        if !p.is_file() || !id.is_some_and(|s| digests.contains(s)) {
            return Err(format!("Сохраните архивный ресурс {}", p.display()).into());
        }
    }
    if content.join(EDITOR).try_exists()? {
        roots.push(EDITOR.to_owned())
    }
    let before = seal(&content, &roots)?;
    let stage = root.join(format!("temp/ktx-stage-{}", &token()?[..6]));
    plain(&stage)?;
    fs::create_dir(&stage)?;
    let next = stage.join("content");
    for dir in roots.iter().map(String::as_str).chain([DB]) {
        folder(&next.join(dir))?
    }
    if roots.iter().any(|s| s == EDITOR) {
        editor(&content.join(EDITOR), &next.join(EDITOR))?
    }
    let chunk = jobs.len().div_ceil(workers);
    let dest = &stage;
    let counters = std::thread::scope(|scope| -> R<_> {
        let handles = jobs
            .chunks_mut(chunk)
            .map(|batch| {
                scope.spawn(move || -> Result<_, String> {
                    let mut count = 0;
                    let mut levels = 0;
                    for (i, j) in batch.iter_mut().enumerate() {
                        if i % 2500 == 0 {
                            space(root, 1 << 30).map_err(|e| e.to_string())?
                        }
                        let n =
                            convert(root, dest, j).map_err(|e| format!("{}: {e}", j.row["id"]))?;
                        levels += n;
                        count += usize::from(n > 0);
                    }
                    Ok((count, levels))
                })
            })
            .collect::<Vec<_>>();
        let mut total = (0, 0);
        for h in handles {
            let (n, m) = h.join().map_err(|_| "migration worker")??;
            total.0 += n;
            total.1 += m
        }
        Ok(total)
    })?;
    for j in jobs {
        tree["rows"][j.index] = j.row
    }
    tree["generation"] = json!(token()?);
    fresh(&stage.join(TREE), &serde_json::to_vec(&tree)?)?;
    ensure(state(root)?.1 == stamp && seal(&content, &roots)? == before)?;
    let report = json!({
        "stage":stage,
        "current": current,
        "inventory": stamp,
        "generation": tree["generation"],
        "roots": roots,
        "unique": ready.len(),
        "jobs": workers,
        "count": counters.0,
        "levels": counters.1,
        "source": before,
        "prepared": seal(&next,&roots)?
    });
    fresh(&stage.join("ready.json"), &serde_json::to_vec(&report)?)?;
    Ok(report.to_string())
}
fn unchanged(dir: &Path, time: SystemTime) -> R<()> {
    plain(dir)?;
    let meta = fs::metadata(dir)?;
    ensure(meta.modified()? <= time)?;
    if meta.is_dir() {
        for entry in fs::read_dir(dir)? {
            unchanged(&entry?.path(), time)?
        }
    }
    Ok(())
}
pub fn activate(root: &Path, name: &str) -> R<String> {
    ensure(
        name.strip_prefix("ktx-stage-")
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric())),
    )?;
    let tmp = root.join("temp").join(name);
    let stage = if tmp.try_exists()? {
        tmp.clone()
    } else {
        root.join("data").join(name)
    };
    let plan = doc(&stage.join("ready.json"))?;
    let (original, stamp) = state(root)?;
    let tree = doc(&stage.join(TREE))?;
    let content = root.join("content");
    let next = stage.join("content");
    ensure(
        plan["inventory"] == stamp
            && original["current"] == plan["current"]
            && tree["current"] == plan["current"]
            && tree["generation"].is_string()
            && tree["generation"] == plan["generation"],
    )?;
    let roots: Vec<String> = serde_json::from_value(plan["roots"].clone())?;
    let mut seen = HashSet::new();
    for dir in &roots {
        ensure((DIRS.contains(&dir.as_str()) || dir == EDITOR) && seen.insert(dir))?
    }
    for dir in DIRS.into_iter().chain([EDITOR]) {
        ensure(content.join(dir).try_exists()? == roots.iter().any(|r| r == dir))?
    }
    if plan["source"].is_string() {
        ensure(
            plan["source"] == seal(&content, &roots)? && plan["prepared"] == seal(&next, &roots)?,
        )?;
    } else {
        // Stages produced by the previous CLI used a job plan timestamp.
        let old = stage.join("plan.json");
        ensure(doc(&old)?["inventory"] == stamp)?;
        let time = fs::metadata(old)?.modified()?;
        for dir in &roots {
            unchanged(&content.join(dir), time)?
        }
        for row in rows(&tree)? {
            if DIRS.contains(&text(&row["dir"])?.split('/').next().unwrap_or("")) {
                ensure(digest(&location(&stage, row)?)? == text(&row["sha"])?)?
            }
        }
    }
    let old = backup(root, "ktx")?;
    folder(&old.join(".registry"))?;
    let mut pairs = vec![];
    for d in roots
        .iter()
        .map(String::as_str)
        .chain([DB, ".registry/tree.json"])
    {
        let src = content.join(d);
        pairs.push((src.clone(), old.join(d)));
        pairs.push((next.join(d), src));
    }
    let result = swap(&pairs, || {
        ensure(state(root)?.0["generation"] == plan["generation"])?;
        fresh(&old.join("migration.json"), &serde_json::to_vec(&plan)?)?;
        Ok(json!({"backup":old}).to_string())
    })?;
    if stage == tmp {
        for d in [next.join(".registry"), next] {
            let _ = fs::remove_dir(d);
        }
        let _ = fs::remove_file(stage.join("ready.json"));
        let _ = fs::remove_dir(stage);
    }
    Ok(result)
}
