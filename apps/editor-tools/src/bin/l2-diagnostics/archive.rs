//! Archive dependency traversal follows only unambiguous package roots.
mod actors;
mod export;
mod textures;
use super::{R, V, json};
pub use export::{job, raw};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::Path,
};

fn source(path: &Path) -> R<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > 256 * 1024 * 1024 + 28 {
        return Err("invalid archive input".into());
    }
    Ok(fs::read(path)?)
}
fn decode(path: &Path, data: &mut Vec<u8>) -> R<()> {
    let header = data.get(..28).ok_or("short wrapper")?;
    let wrapper = String::from_utf16_lossy(
        &header
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect::<Vec<_>>(),
    );
    if !matches!(wrapper.as_str(), "Lineage2Ver111" | "Lineage2Ver121") {
        return Err(format!("Unsupported header: {wrapper}").into());
    }
    l2_export::interchange::decode_package(path, data)?;
    Ok(())
}
fn load(path: &Path) -> R<Vec<String>> {
    let mut data = source(path)?;
    decode(path, &mut data)?;
    Ok(l2_ue2::archive::roots(&data)?)
}

fn walk(files: &[String], maps: &[String], mut read: impl FnMut(&Path) -> R<Vec<String>>) -> R<V> {
    let mut index: HashMap<String, Vec<&str>> = HashMap::new();
    let mut queue = VecDeque::new();
    for f in files {
        let path = Path::new(f);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid archive name")?;
        index.entry(stem.to_lowercase()).or_default().push(f);
        if f.to_ascii_lowercase().ends_with(".unr")
            && maps.iter().any(|m| path.file_name() == Some(m.as_ref()))
        {
            queue.push_back(f.as_str())
        }
    }
    let mut seen = HashSet::new();
    let mut textures = vec![];
    let mut issues = vec![];
    let mut results = vec![];
    while let Some(file) = queue.pop_front() {
        if !seen.insert(file) {
            continue;
        }
        if file.to_ascii_lowercase().ends_with(".utx") {
            textures.push(file)
        }
        let names = match read(Path::new(file)) {
            Ok(names) => names,
            Err(e) => {
                let issue = json!({"file":file,"error":e.to_string()});
                issues.push(issue.clone());
                results.push(issue);
                continue;
            }
        };
        let mut links = vec![];
        for name in names {
            let matches = index
                .get(&name.to_lowercase())
                .map(Vec::as_slice)
                .unwrap_or_default();
            let status = match matches {
                [] => "missing",
                [path] => {
                    queue.push_back(*path);
                    "found"
                }
                _ => "ambiguous",
            };
            if status != "found" {
                issues.push(json!({"file":file,"name":name,"status":status}))
            }
            links.push(json!({"name":name,"matches":matches,"status":status}));
        }
        results.push(json!({"file":file,"links":links}));
    }
    Ok(json!({"region":{"files":textures,"issues":issues,"visited":seen.len()},"results":results}))
}
pub fn run() -> R<()> {
    let (files, maps): (Vec<String>, Vec<String>) =
        serde_json::from_reader(std::io::stdin().lock())?;
    let results = walk(&files, &maps, load)?;
    serde_json::to_writer(std::io::stdout().lock(), &results)?;
    Ok(())
}

#[test]
fn ambiguous_roots_do_not_expand_and_cycles_stop() {
    let files = ["Maps/A.unr", "Tex/B.utx", "Tex/C.utx", "Sys/c.u"].map(String::from);
    let out = walk(&files, &["A.unr".into()], |p| {
        Ok(if p.ends_with("A.unr") {
            vec!["B".into(), "C".into(), "D".into()]
        } else {
            vec!["A".into()]
        })
    })
    .unwrap();
    assert_eq!(out["region"]["visited"], 2);
    assert_eq!(out["region"]["files"], json!(["Tex/B.utx"]));
    assert_eq!(out["region"]["issues"][0]["status"], "ambiguous");
    assert_eq!(out["region"]["issues"][1]["status"], "missing");
}
