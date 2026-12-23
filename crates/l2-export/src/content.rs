//! Content projections read only committed tree.json and immutable texture levels.
use l2_assets::{hash, safe};
use serde_json::Value as V;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::SystemTime,
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
const TREE: &str = "content/.registry/tree.json";
fn text(v: &V) -> R<&str> {
    v.as_str().ok_or("invalid Content row".into())
}
fn read(p: &Path, limit: u64) -> R<Vec<u8>> {
    safe(p)?;
    let file = fs::File::open(p)?;
    let m = file.metadata()?;
    if !m.is_file() || m.len() > limit {
        return Err("invalid Content file".into());
    }
    let mut bytes = Vec::with_capacity(m.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != m.len() {
        return Err("Content changed during read".into());
    }
    Ok(bytes)
}
pub fn tree(root: &Path) -> R<Vec<u8>> {
    let file = root.join(TREE);
    safe(&file)?;
    if !file.try_exists()? {
        return Ok(br#"{"rows":[],"generation":null}"#.to_vec());
    }
    read(&file, 256 << 20)
}
struct Index {
    stamp: (PathBuf, SystemTime, u64),
    generation: String,
    rows: HashMap<String, std::ops::Range<usize>>,
    raw: Vec<u8>,
}
fn lookup(root: &Path, id: &str) -> R<Option<(String, V)>> {
    static CACHE: OnceLock<Mutex<Option<Index>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| "index unavailable")?;
    let path = root.join(TREE);
    safe(&path)?;
    let stat = fs::metadata(&path)?;
    let stamp = (path, stat.modified()?, stat.len());
    if cache.as_ref().is_none_or(|v| v.stamp != stamp) {
        // Keep one byte buffer. Only the requested row needs a long-lived decoded value.
        use serde_json::value::RawValue;
        let raw = tree(root)?;
        let doc: HashMap<String, &RawValue> = serde_json::from_slice(&raw)?;
        let field = |k: &str| doc.get(k).map(|v| v.get()).ok_or("invalid Content tree");
        if field("schema")? != "1" {
            return Err("invalid Content schema".into());
        }
        let generation: String = serde_json::from_str(field("generation")?)?;
        let records: Vec<&RawValue> = serde_json::from_str(field("rows")?)?;
        let mut rows = HashMap::with_capacity(records.len());
        for record in records {
            let value = record.get();
            let start = value.as_ptr() as usize - raw.as_ptr() as usize;
            let range = start..start + value.len();
            let row: V = serde_json::from_str(value)?;
            if rows
                .insert(text(&row["id"])?.to_owned(), range.clone())
                .is_some()
            {
                return Err("duplicate AssetId".into());
            }
            if row["ext"] == ".ktx2"
                && let Some(sha) = row["sha"].as_str()
            {
                rows.insert(format!("ktx:{sha}"), range);
            }
        }
        *cache = Some(Index {
            stamp,
            generation,
            rows,
            raw,
        });
    }
    let idx = cache.as_ref().ok_or("missing index")?;
    let Some(range) = idx.rows.get(id) else {
        return Ok(None);
    };
    Ok(Some((
        idx.generation.clone(),
        serde_json::from_slice(&idx.raw[range.clone()])?,
    )))
}
fn process(words: &[u32], payload: &[u8]) -> R<Vec<u8>> {
    let mut request = Vec::with_capacity(words.len() * 4 + payload.len());
    request.extend(words.iter().flat_map(|x| x.to_le_bytes()));
    request.extend(payload);
    Ok(l2_textures::stream::process(&request)?)
}
fn preview(root: &Path, row: &V, small: bool, encoded: bool) -> R<Vec<u8>> {
    let d = text(&row["digest"])?;
    if !matches!(text(&row["ext"])?, ".ktx2" | ".rgba" | ".rgba.zst")
        || d.len() != 64
        || !d
            .bytes()
            .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase())
    {
        return Err("invalid texture".into());
    }
    let size = |v: &V| {
        v.as_u64()
            .filter(|x| (1..=4096).contains(x))
            .map(|x| x as u32)
            .ok_or("invalid dimensions")
    };
    let (w, h) = (size(&row["width"])?, size(&row["height"])?);
    let n = row.get("levels").map(size).transpose()?.unwrap_or(1);
    if w * h > 2048 * 2048 || n > w.max(h).ilog2() + 1 {
        return Err("invalid mip levels".into());
    }
    let g16 = row["format"] == "G16";
    let suffix = if g16 { "-g16" } else { "" };
    let dir = root.join("content/.registry/textures");
    let file = dir.join(format!("{d}-{w}x{h}-{n}{suffix}.ktx2"));
    if encoded {
        let bytes = read(&file, 24 << 20)?;
        if hash(&bytes)? != text(&row["sha"])? {
            return Err("KTX2 changed".into());
        }
        return Ok(bytes);
    }
    let mut pixels = if file.try_exists()? || g16 {
        let bytes = read(&file, 24 << 20)?;
        let verify = row["sha"].as_str();
        if let Some(sha) = verify
            && hash(&bytes)? != sha
        {
            return Err("KTX2 changed".into());
        }
        let flags = if g16 { 2 } else { 0 } | if verify.is_some() { 4 } else { 0 };
        let data = process(&[2, w, h, n, 1, flags], &bytes)?;
        if verify.is_none() {
            let stride = if g16 { 2 } else { 4 };
            let len = (0..n)
                .map(|i| (w >> i).max(1) * (h >> i).max(1) * stride)
                .sum::<u32>();
            if hash(data.get(..len as usize).ok_or("short mip data")?)? != d {
                return Err("invalid texture digest".into());
            }
        }
        if g16 { process(&[5], &data)? } else { data }
    } else {
        let raw = dir.join(format!("{d}.rgba"));
        let data = if raw.try_exists()? {
            read(&raw, 24 << 20)?
        } else {
            process(&[4], &read(&raw.with_extension("rgba.zst"), 24 << 20)?)?
        };
        if hash(&data)? != d {
            return Err("invalid legacy texture".into());
        }
        data
    };
    let len = (w * h * 4) as usize;
    if pixels.len() < len {
        return Err("short texture".into());
    }
    pixels.truncate(len);
    if !small {
        return Ok(pixels);
    }
    let mut out = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let i = ((y * h / 64 * w + x * w / 64) * 4) as usize;
            out.extend(&pixels[i..i + 4]);
        }
    }
    Ok(out)
}
pub fn pixels(root: &Path, id: &str, digest: Option<&str>) -> Result<Vec<u8>, u16> {
    let (_, row) =
        lookup(root, id)
            .ok()
            .flatten()
            .ok_or(if digest.is_some() { 409u16 } else { 404 })?;
    if let Some(d) = digest
        && row["digest"] != d
    {
        return Err(409);
    }
    preview(root, &row, digest.is_none(), false).map_err(|_| 404)
}

pub fn image(root: &Path, sha: &str) -> R<Option<Vec<u8>>> {
    if !root.join(TREE).try_exists()? {
        return Ok(None);
    }
    let Some((_, row)) = lookup(root, &format!("ktx:{sha}"))? else {
        return Ok(None);
    };
    if row["sha"] != sha {
        return Err("invalid KTX2 reference".into());
    }
    Ok(Some(preview(root, &row, false, true)?))
}
fn component(name: &str) -> bool {
    let device = name.split('.').next().unwrap_or("").to_uppercase();
    let numbered = device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "123456789¹²³".contains(n));
    !name.is_empty()
        && name.encode_utf16().count() <= 100
        && name.trim() == name
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !numbered
        && !matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !name.chars().any(|c| c < ' ' || "<>:\"/\\|?*".contains(c))
}
pub mod migrate;
mod publish;
pub use publish::compact_json;
pub use publish::sync;
fn location(root: &Path, row: &V) -> R<PathBuf> {
    let (dir, name, ext) = (text(&row["dir"])?, text(&row["name"])?, text(&row["ext"])?);
    if !matches!(
        dir.split('/').next(),
        Some("StaticMeshes" | "Textures" | "SysTextures" | "Materials" | "Objects")
    ) || dir.split('/').count() > 12
        || !dir.split('/').all(component)
        || !component(name)
        || dir.encode_utf16().count() + name.encode_utf16().count() > 190
        || !matches!(
            ext,
            ".anim.json"
                | ".material.json"
                | ".texture.json"
                | ".object.json"
                | ".glb"
                | ".ktx2"
                | ".rgba"
                | ".rgba.zst"
        )
    {
        return Err("invalid Content location".into());
    }
    let file = root.join("content").join(dir).join(format!("{name}{ext}"));
    safe(&file)?;
    for p in file.ancestors().take_while(|p| *p != root) {
        use std::os::windows::fs::MetadataExt;
        if !p.try_exists()? {
            continue;
        }
        if fs::symlink_metadata(p)?.file_attributes() & 0x400 != 0 {
            return Err("reparse point".into());
        }
    }
    Ok(file)
}
fn target(root: &Path, row: &V) -> R<PathBuf> {
    let file = location(root, row)?;
    if row["sha"] != hash(&read(&file, 256 << 20)?)? {
        return Err("Файл изменён вне редактора".into());
    }
    Ok(file)
}
pub fn reveal(root: &Path, id: &str, generation: &str) -> R<()> {
    let (current, row) = lookup(root, id)?.ok_or("missing asset")?;
    if current != generation {
        return Err("Обновите каталог".into());
    }
    let file = target(root, &row)?;
    let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("missing Windows")?)
        .join("explorer.exe");
    let mut child = std::process::Command::new(exe)
        .arg("/select,")
        .arg(file)
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_invalidates_lookup_and_stale_digests() {
        let root = std::env::temp_dir().join(format!(
            "l2-tree-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("content/.registry/textures");
        fs::create_dir_all(&dir).unwrap();
        let raw = [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let digest = hash(&raw).unwrap();
        let file = dir.join(format!("{digest}-2x2-1.ktx2"));
        let ktx = process(&[0, 2, 2, 1, 1, 0], &raw).unwrap();
        fs::write(&file, &ktx).unwrap();
        let id = "00000000000000ff";
        let doc = serde_json::json!({"schema":1,"generation":"one","rows":[{"id":id,"digest":digest,"sha":hash(&ktx).unwrap(),"width":2,"height":2,"ext":".ktx2"}]});
        fs::write(root.join(TREE), doc.to_string()).unwrap();
        assert_eq!(pixels(&root, id, Some(&digest)).unwrap(), raw);
        assert_eq!(image(&root, &hash(&ktx).unwrap()).unwrap(), Some(ktx));
        let tile = pixels(&root, id, None).unwrap();
        assert_eq!(tile.len(), 64 * 64 * 4);
        assert_eq!(&tile[tile.len() - 4..], &raw[12..]);
        assert_eq!(pixels(&root, id, Some("wrong")), Err(409));
        fs::write(&file, b"broken").unwrap();
        assert_eq!(pixels(&root, id, None), Err(404));
        fs::write(
            root.join(TREE),
            br#"{"schema":1,"generation":"two","rows":[]}"#,
        )
        .unwrap();
        assert_eq!(pixels(&root, id, Some(&digest)), Err(409));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn content_names() {
        for name in [
            "..",
            ".registry",
            "CON.txt",
            "Lpt²",
            "X:",
            "a/b",
            "dir\\file",
            "x.",
            " name",
        ] {
            assert!(!component(name))
        }
        assert!(component("Дорожка 2"));
    }
}

#[test]
fn working_levels_are_immutable_and_support_legacy_rgba() -> R<()> {
    let dir = std::env::temp_dir().join(format!(
        "l2-content-levels-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let pixels = vec![147; 65536];
    let digest = hash(&pixels)?;
    let row =
        serde_json::json!({"digest":digest,"width":128,"height":128,"levels":1,"ext":".ktx2"});
    let data = process(&[0, 128, 128, 1, 1, 0], &pixels)?;
    assert!(data.len() < pixels.len());
    let folder = dir.join("content/.registry/textures");
    let dest = folder.join(format!("{digest}-128x128-1.ktx2"));
    let stage = dir.join("stage");
    fs::create_dir(&stage)?;
    for _ in 0..2 {
        l2_assets::store(&stage, &dest, &data, false)?;
        assert!(preview(&dir, &row, false, false)? == pixels);
    }
    fs::write(&dest, [0; 5])?;
    assert!(preview(&dir, &row, false, false).is_err());
    assert!(l2_assets::store(&stage, &dest, &data, false).is_err());
    fs::remove_file(&dest)?;
    fs::write(folder.join(format!("{digest}.rgba")), &pixels)?;
    assert!(preview(&dir, &row, false, false)? == pixels);
    l2_assets::store(&stage, &dest, &data, false)?;
    assert!(preview(&dir, &row, false, false)? == pixels);
    assert!(process(&[0, 128, 128, 1, 1, 0], &[0; 12]).is_err());
    Ok(())
}
