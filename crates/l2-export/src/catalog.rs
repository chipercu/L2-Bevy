//! Native regional USX import. The registry pointer is the final commit.
use super::{mesh_plan, usx};
use l2_ue2::inventory;
mod publication;
mod selection;
use publication::{pointer, publish};
use selection::{boundaries, select};
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{Error, Read, Write},
    path::Path,
};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn hash(data: &[u8]) -> R<String> {
    let mut out = [0u8; 32];
    // SAFETY: both buffers stay alive and their exact sizes are passed to CNG.
    let n = data.len().try_into()?;
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            n,
            out.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return Err("SHA-256 failed".into());
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}
fn text(v: &V) -> R<&str> {
    v.as_str().ok_or("missing string".into())
}
fn array(v: &V) -> R<&Vec<V>> {
    v.as_array().ok_or("missing array".into())
}
fn number(v: &V) -> R<usize> {
    Ok(v.as_u64().ok_or("missing integer")?.try_into()?)
}
fn safe(p: &Path) -> R<()> {
    for a in p.ancestors().filter(|a| !a.as_os_str().is_empty()) {
        match fs::symlink_metadata(a) {
            Ok(m) if m.is_symlink() => return Err("symlink in export path".into()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => (),
        }
    }
    Ok(())
}
fn read(p: &Path) -> R<Vec<u8>> {
    safe(p)?;
    if fs::metadata(p)?.len() > 256 * 1024 * 1024 {
        return Err("package size limit".into());
    }
    Ok(fs::read(p)?)
}
fn package(path: &Path) -> R<(String, Vec<u8>, usize)> {
    let mut data = read(path)?;
    let bytes = data.len();
    let digest = hash(&data)?;
    if !data.starts_with(&0x9e2a83c1u32.to_le_bytes()) {
        let header = data.get(..28).ok_or("short wrapper")?;
        let wrapper = String::from_utf16(
            &header
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )?;
        let key = match wrapper.as_str() {
            "Lineage2Ver111" => 0xac,
            "Lineage2Ver121" => path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_lowercase()
                .encode_utf16()
                .fold(0u8, |a, b| a.wrapping_add(b as u8)),
            _ => return Err("unsupported package wrapper".into()),
        };
        data.drain(..28);
        for b in &mut data {
            *b ^= key
        }
    }
    Ok((digest, data, bytes))
}
fn names(folder: &Path, ext: &str) -> R<Vec<String>> {
    safe(folder)?;
    let mut files = Vec::new();
    if folder.try_exists()? {
        for item in fs::read_dir(folder)? {
            let name = item?.file_name().into_string().map_err(|_| "file name")?;
            if name.to_lowercase().ends_with(ext) {
                files.push(name)
            }
        }
    }
    files.sort();
    Ok(files)
}
struct Source {
    file: String,
    hash: String,
    bytes: usize,
    decoded: usize,
    models: Vec<(i32, String)>,
}
fn word(v: &mut Vec<u8>, x: usize) {
    v.extend((x as u32).to_le_bytes())
}
fn frame(v: &mut Vec<u8>, data: &[u8]) {
    word(v, data.len());
    v.extend(data)
}
fn take(r: &mut &[u8]) -> R<usize> {
    let mut n = [0; 4];
    r.read_exact(&mut n)?;
    Ok(u32::from_le_bytes(n) as usize)
}

#[derive(Default)]
struct Catalog {
    assets: BTreeMap<String, V>,
    models: Vec<V>,
    errors: Vec<V>,
    warnings: Vec<String>,
}
struct Batch {
    bytes: Vec<u8>,
    wanted: HashSet<String>,
}
impl Batch {
    fn add(&mut self, file: &str, sha: &str, roots: &str, data: &[u8]) -> R<()> {
        if self.bytes.len() + data.len() > 256 * 1024 * 1024 {
            return Err("asset batch size limit".into());
        }
        frame(
            &mut self.bytes,
            format!("{file}\t{sha}\t{roots}").as_bytes(),
        );
        frame(&mut self.bytes, data);
        Ok(())
    }
    fn finish(&mut self, client: &Path, catalog: &mut Catalog) -> R<()> {
        if self.bytes.is_empty() {
            return Ok(());
        }
        let mut files = vec![];
        for folder in ["Textures", "SysTextures"] {
            for name in names(&client.join(folder), ".utx")? {
                files.push((
                    name[..name.len() - 4].to_lowercase(),
                    format!("{folder}/{name}"),
                ));
            }
        }
        let mut last = None;
        for _ in 0..16 {
            let mut added = false;
            for (stem, file) in &files {
                if !self.wanted.contains(stem) {
                    continue;
                }
                let (sha, data, _) = package(&client.join(file))?;
                self.add(file, &sha, "", &data)?;
                added = true;
            }
            if !added && last.is_some() {
                break;
            }
            files.retain(|(stem, _)| !self.wanted.contains(stem));
            self.wanted.clear();
            self.bytes.extend([0; 4]);
            let raw = l2_ue2::registry::graph(&self.bytes[..])?;
            self.bytes.truncate(self.bytes.len() - 4);
            let graph: V = serde_json::from_str(&raw)?;
            for a in array(&graph["assets"])? {
                for l in array(&a["links"])? {
                    if l["status"] == "missing-package" {
                        self.wanted
                            .insert(text(&l["path"])?.split('.').next().unwrap().to_lowercase());
                    }
                }
            }
            last = Some(graph);
            if self.wanted.is_empty() {
                break;
            }
        }
        let graph = last.ok_or("empty graph")?;
        merge(catalog, graph)?;
        self.bytes.clear();
        self.wanted.clear();
        Ok(())
    }
}

fn merge(catalog: &mut Catalog, mut graph: V) -> R<()> {
    for a in graph["assets"].as_array_mut().ok_or("graph")?.drain(..) {
        let id = text(&a["id"])?.to_owned();
        if let Some(old) = catalog.assets.get(&id)
            && old != &a
        {
            return Err(format!("Различаются связи {}", a["path"]).into());
        }
        catalog.assets.insert(id, a);
    }
    Ok(())
}
fn glb(data: &[u8]) -> R<(V, &[u8])> {
    let mut r = data.get(12..).ok_or("GLB header")?;
    let n = take(&mut r)?;
    let json = serde_json::from_slice(data.get(20..20 + n).ok_or("GLB JSON")?)?;
    Ok((json, data.get(28 + n..).ok_or("GLB BIN")?))
}
fn encode(client: &Path, stage: &Path, s: &Source, batch: &mut Batch, c: &mut Catalog) -> R<bool> {
    let (sha, data, _) = package(&client.join("StaticMeshes").join(&s.file))?;
    if sha != s.hash || data.len() != s.decoded {
        return Err("USX changed during export".into());
    }
    let mut roots = vec![];
    for chunk in s.models.chunks(256) {
        let mut head = vec![];
        word(&mut head, data.len());
        word(&mut head, chunk.len());
        let mut refs = vec![];
        for (id, _) in chunk {
            refs.extend(id.to_le_bytes())
        }
        let mut names = chunk.iter();
        let reader = (&head[..]).chain(&data[..]).chain(&refs[..]);
        l2_mesh::visit(&s.file, &sha, reader, |id, path, result| {
            let (_, name) = names.next().ok_or(Error::other("missing row"))?;
            if path.is_some_and(|p| p != name) {
                return Err(Error::other("mesh identity"));
            }
            match result {
                Err(e) if usx::excluded(&sha, id, path, e) => c.warnings.push(format!(
                    "{name} · исключено из импорта: повреждён UV0 (ADR 146)"
                )),
                Err(e) => c
                    .errors
                    .push(json!({"path":name,"error":format!("Invalid USX {e}")})),
                Ok((bytes, notes)) => {
                    for line in usx::warnings(&notes).lines() {
                        c.warnings.push(format!("{name} · {line}"))
                    }
                    let digest = hash(&bytes).map_err(|e| Error::other(e.to_string()))?;
                    let (doc, _) = glb(&bytes).map_err(|e| Error::other(e.to_string()))?;
                    let mut links = vec![];
                    let mut faces = 0;
                    for part in doc["meshes"][0]["extras"]["sections"]
                        .as_array()
                        .ok_or(Error::other("sections"))?
                    {
                        faces += part["faces"].as_u64().ok_or(Error::other("faces"))?;
                        let mat = &part["material"];
                        let reference = mat["ref"].as_i64();
                        if reference.is_some_and(|r| r < 0) {
                            batch.wanted.insert(
                                mat["path"]
                                    .as_str()
                                    .ok_or(Error::other("material path"))?
                                    .split('.')
                                    .next()
                                    .unwrap()
                                    .to_lowercase(),
                            );
                        }
                        links.push(reference.map(|r| r.to_string()).unwrap_or_default());
                    }
                    roots.push(format!("{id}:{}", links.join(",")));
                    let mut model = json!({"file":s.file,"packageHash":sha,"ref":id,"path":name,"classPath":"Engine.StaticMesh","digest":digest});
                    if notes.channels > 1 {
                        model["uvSets"] = json!(notes.channels)
                    }
                    model["vertices"] = json!(notes.vertices);
                    model["triangles"] = json!(faces);
                    model["bytes"] = json!(bytes.len());
                    fs::write(stage.join(format!("{digest}.glb")), bytes)?;
                    c.models.push(model);
                }
            }
            Ok(())
        })?;
    }
    if roots.is_empty() {
        return Ok(false);
    }
    batch.add(
        &format!("StaticMeshes/{}", s.file),
        &sha,
        &roots.join(";"),
        &data,
    )?;
    Ok(true)
}

fn runtime(model: &V, a: &V, stage: &Path) -> R<(String, usize)> {
    let digest = text(&model["digest"])?;
    let b = fs::read(stage.join(format!("{digest}.glb")))?;
    if hash(&b)? != digest || a["path"] != model["path"] {
        return Err("GLB identity".into());
    }
    let (doc, bin) = glb(&b)?;
    let parts = array(&doc["meshes"][0]["extras"]["sections"])?;
    let links = array(&a["links"])?;
    if links.len() != parts.len() {
        return Err("material slots".into());
    }
    let mut identity = text(&a["path"])?.to_owned();
    if a["qualified"] == true {
        identity.push_str(&format!("\0{}\0{}", text(&a["packageHash"])?, a["ref"]))
    }
    let mut meta = format!(
        "{identity}\t{}\t{}\t{}",
        text(&a["id"])?,
        model["vertices"],
        number(&model["triangles"])? * 3
    );
    for (i, (s, l)) in parts.iter().zip(links).enumerate() {
        if l["slot"] != i
            || s["slot"] != i
            || l["ref"] != s["material"]["ref"]
            || l["path"] != s["material"]["path"]
        {
            return Err("material identity".into());
        }
        meta.push_str(&format!(
            "\t{},{},{}",
            s["first"],
            number(&s["faces"])? * 3,
            l["targetId"].as_str().unwrap_or("")
        ));
    }
    let bytes = l2_mesh::runtime::compile(&meta, bin)?;
    let sha = hash(&bytes)?;
    fs::write(stage.join(format!("{sha}.l2m")), &bytes)?;
    Ok((sha, bytes.len()))
}

fn trial(client: &Path, stage: &Path, group: &V, c: &mut Catalog) -> R<()> {
    let files = array(group)?;
    if files.is_empty() || files.len() > 128 {
        return Err("graph package limit".into());
    }
    let mut paths = vec![];
    for (i, row) in files.iter().enumerate() {
        let name = text(&row["file"])?;
        let (dir, file) = name.split_once('/').ok_or("package path")?;
        if !matches!(dir, "StaticMeshes" | "Textures" | "SysTextures")
            || file.contains(['/', ':', '\\'])
            || file.chars().any(char::is_control)
            || !(file.to_lowercase().ends_with(".usx") || file.to_lowercase().ends_with(".utx"))
            || (i == 0 && dir != "StaticMeshes")
        {
            return Err("package path".into());
        }
        paths.push(client.join(dir).join(file));
    }
    let load = |i: usize| -> R<Vec<u8>> {
        let (sha, data, n) = package(&paths[i])?;
        if sha != files[i]["hash"] || n != number(&files[i]["bytes"])? {
            return Err("package changed since plan".into());
        }
        Ok(data)
    };
    let file = paths[0].file_name().unwrap().to_str().ok_or("file name")?;
    let data = load(0)?;
    let models = inventory::meshes(&data, &file[..file.len() - 4])?;
    if models.len() != number(&files[0]["mesh"])? {
        return Err("model count changed".into());
    }
    let s = Source {
        file: file.into(),
        models,
        bytes: number(&files[0]["bytes"])?,
        hash: text(&files[0]["hash"])?.into(),
        decoded: data.len(),
    };
    drop(data);
    let mut batch = Batch {
        bytes: vec![],
        wanted: HashSet::new(),
    };
    if !encode(client, stage, &s, &mut batch, c)? {
        return Ok(());
    }
    let mut r = &batch.bytes[..];
    let size = take(&mut r)?;
    let mut headers = vec![std::str::from_utf8(&r[..size])?.to_owned()];
    drop(batch);
    for row in &files[1..] {
        headers.push(format!(
            "{}\t{}\t",
            text(&row["file"])?,
            text(&row["hash"])?
        ))
    }
    let raw = l2_ue2::registry::file_graph(&headers, |i| {
        load(i).map_err(|e| Error::other(e.to_string()))
    })?;
    merge(c, serde_json::from_str(&raw)?)
}
pub fn import(root: &Path, client: &Path, group: Option<&[u8]>) -> R<V> {
    let initial = pointer(root)?;
    let temp = root.join("temp");
    safe(&temp)?;
    fs::create_dir_all(&temp)?;
    let stage = temp.join(format!(
        "usx-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&stage)?;
    let result = (|| {
        let mut c = Catalog::default();
        if let Some(group) = group {
            trial(client, &stage, &serde_json::from_slice(group)?, &mut c)?;
            if c.models.is_empty() {
                return Ok(json!({"models":0,"errors":c.errors,"warnings":c.warnings}));
            }
            return publish(root, &stage, c, 0, initial, true);
        }
        let (mut sources, unlinked) = select(client, &mut c.warnings)?;
        let mut batch = Batch {
            bytes: vec![],
            wanted: HashSet::new(),
        };
        let mut starts = boundaries(&sources)?;
        let mut changed = false;
        for i in 0..sources.len() {
            if starts[i] != 0 && changed {
                starts = boundaries(&sources)?;
                changed = false;
            }
            if starts[i] != 0 {
                batch.finish(client, &mut c)?
            }
            if !encode(client, &stage, &sources[i], &mut batch, &mut c)? {
                sources[i].decoded = 0;
                changed = true;
            }
        }
        batch.finish(client, &mut c)?;
        publish(root, &stage, c, unlinked, initial, false)
    })();
    safe(&stage)?;
    fs::remove_dir_all(stage)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflicting_graph_rows_are_not_overwritten() {
        let mut c = Catalog::default();
        let g = json!({"assets":[{"id":"ab","path":"A.B"}]});
        merge(&mut c, g.clone()).unwrap();
        merge(&mut c, g).unwrap();
        assert_eq!(c.assets.len(), 1);
        assert!(merge(&mut c, json!({"assets":[{"id":"ab","path":"A.C"}]})).is_err());
    }
    #[test]
    fn batch_failure_preserves_pointer() {
        let dir = std::env::temp_dir().join(format!("usx-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir_all(dir.join("content/.registry")).unwrap();
        fs::write(dir.join("content/.registry/registry.json"), b"original").unwrap();
        assert!(import(&dir, &dir, Some(b"[]")).is_err());
        assert_eq!(pointer(&dir).unwrap().unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.join("temp")).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }
}
