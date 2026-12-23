//! Read-only inventory of the original packages. Never publish source bytes.
use super::{Path, R, V, audit, fs, hash, json};
#[cfg(test)]
mod tests;
use std::collections::{BTreeMap as Map, BTreeSet as Set};
mod evidence;
mod index;
mod summary;
mod tags;
use index::{Index, tag_status};
use tags::{hex, properties, unhex};
fn text(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn num(v: &V) -> i64 {
    v.as_i64().unwrap_or_default()
}
fn uint(v: &V) -> usize {
    v.as_u64().unwrap_or_default() as usize
}
fn fold(v: &V) -> String {
    text(v).to_lowercase()
}
fn list(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn add(v: &mut V, k: &str, n: usize) {
    v[k] = json!(uint(&v[k]) + n)
}
fn bump(v: &mut V, k: &str) {
    add(v, k, 1)
}
fn push(v: &mut V, x: V) {
    v.as_array_mut().expect("internal report array").push(x)
}
fn evidence_or_error(v: R<V>) -> V {
    v.unwrap_or_else(|e| json!({"error":e.to_string()}))
}
fn bytes<'a>(data: &'a [u8], e: &V) -> &'a [u8] {
    let i = uint(&e["offset"]);
    &data[i..i + uint(&e["size"])]
}
fn read(path: &Path) -> R<(Vec<u8>, V)> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > 256 << 20 {
        return Err("package size limit".into());
    }
    let mut data = fs::read(path)?;
    let digest = hash(&data)?;
    let wrapper = if data.starts_with(&0x9e2a83c1u32.to_le_bytes()) {
        "raw".to_owned()
    } else {
        String::from_utf16_lossy(
            &data[..data.len().min(28)]
                .chunks_exact(2)
                .map(|x| u16::from_le_bytes([x[0], x[1]]))
                .collect::<Vec<_>>(),
        )
    };
    let size = data.len();
    l2_export::interchange::decode_package(path, &mut data)
        .map_err(|_| format!("unsupported package wrapper: {}", json!(wrapper)))?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("invalid package name")?;
    Ok((
        data,
        json!({"package":stem,"bytes":size,"sha256":digest,"wrapper":wrapper}),
    ))
}
fn scan(root: &Path, file: &str) -> R<V> {
    let (data, meta) = read(&root.join(file))?;
    let p = l2_ue2::parse(&data)?;
    let stem = text(&meta["package"]);
    let mut issues = vec![];
    let mut path = |id: i32, owner: i32, key: &str| -> Option<String> {
        if id == 0 {
            return None;
        }
        p.path(stem, id)
            .map_err(|err| {
                issues
                    .push(json!({"owner":owner,"field":key,"ref":id,"error":format!("{err} {id}")}))
            })
            .ok()
    };
    let mut imports = vec![];
    for (i, e) in p.imports.iter().enumerate() {
        let id = -(i as i32) - 1;
        imports.push(json!({"ref":id,"classPackage":p.names[e.package],"className":p.names[e.class],"outer":e.object.outer,"name":p.names[e.object.name],"path":path(id,id,"path")}));
    }
    let mut exports = vec![];
    for (i, e) in p.exports.iter().enumerate() {
        let id = i as i32 + 1;
        let mut row = json!({"ref":id,"classRef":e.class,"superRef":e.base,"outer":e.object.outer,"name":p.names[e.object.name],"flags":e.flags,"size":e.size,"offset":e.offset,"path":path(id,id,"path"),"classPath":if e.class==0{Some("Core.Class".to_string())}else{path(e.class,id,"classRef")},"superPath":path(e.base,id,"superRef")});
        if fold(&row["classPath"]) == "engine.texture" {
            row["texture"] = evidence_or_error(tags::texture(
                bytes(&data, &row),
                &p.names,
                p.version,
                e.offset as usize,
            ))
        }
        exports.push(row)
    }
    let mut row = json!({"file":file});
    row.as_object_mut()
        .unwrap()
        .extend(meta.as_object().unwrap().clone());
    row["version"] = json!(p.version & 65535);
    row["license"] = json!(p.version >> 16);
    row["flags"] = json!(p.flags);
    row["nameCount"] = json!(p.names.len());
    row["imports"] = V::Array(imports);
    row["exports"] = V::Array(exports);
    row["issues"] = V::Array(issues);
    Ok(row)
}
fn walk(root: &Path, folder: &str, files: &mut Vec<String>) -> R<()> {
    for item in fs::read_dir(root.join(folder))? {
        let item = item?;
        let kind = item.file_type()?;
        let name = format!(
            "{folder}/{}",
            item.file_name()
                .into_string()
                .map_err(|_| "invalid file name")?
        );
        if kind.is_dir() {
            walk(root, &name, files)?
        } else if kind.is_file()
            && matches!(
                name.rsplit('.').next().unwrap().to_lowercase().as_str(),
                "u" | "utx" | "usx" | "ukx" | "unr" | "uix"
            )
        {
            files.push(name)
        }
    }
    Ok(())
}
fn inventory(root: &Path, only: &[String], graphs: bool) -> R<V> {
    let mut files = vec![];
    let mut missing = vec![];
    for dir in [
        "System-ru",
        "Textures",
        "StaticMeshes",
        "Animations",
        "Maps",
    ] {
        if fs::symlink_metadata(root.join(dir)).is_ok_and(|m| m.is_dir()) {
            walk(root, dir, &mut files)?
        } else {
            missing.push(dir)
        }
    }
    files.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let mut packages = vec![];
    let mut failures = vec![];
    for file in files {
        if !only.is_empty()
            && !only
                .iter()
                .any(|name| name.to_lowercase() == file.to_lowercase())
        {
            continue;
        }
        match scan(root, &file) {
            Ok(p) => packages.push(p),
            Err(e) => failures.push(json!({"file":file,"error":e.to_string()})),
        }
    }
    let mut report = summary::assemble(&packages, json!(failures), json!(missing), Some(root))?;
    drop(packages);
    let mut catalog = audit::build(&report)?;
    report["summary"]["materialCatalog"] = catalog["summary"].clone();
    let mut deps = catalog["dependencyDiagnostics"].clone();
    deps["cycles"].as_array_mut().unwrap().truncate(10);
    report["summary"]["materialDependencies"] = deps;
    if graphs {
        report["materialCatalog"] = catalog.take()
    }
    Ok(report)
}
pub fn run(args: &[String]) -> R<()> {
    use std::io::Write;
    let mut root = None;
    let mut mode = "";
    let mut only = vec![];
    for arg in args {
        match arg.as_str() {
            "--graphs" | "--summary" | "--full" if mode.is_empty() => mode = arg.as_str(),
            s if s.starts_with("--only=") && s.len() > 7 => only.push(s[7..].to_owned()),
            s if !s.starts_with('-') && root.is_none() => root = Some(s.to_owned()),
            _ => {
                return Err(
                    "material-inventory [root] [--summary | --graphs | --full] [--only=file]"
                        .into(),
                );
            }
        }
    }
    #[cfg(windows)]
    if root.is_none() {
        root = l2_editor_tools::saved_roots(Path::new(".local/editor-settings.ini"))?
            .first()
            .cloned();
    }
    let root = root.ok_or("missing client root")?;
    let mut report = inventory(
        Path::new(&root),
        &only,
        matches!(mode, "--graphs" | "--full"),
    )?;
    let s = &report["summary"];
    let failed = s["packages"] == 0
        || s["failures"] != 0
        || !list(&s["missingRoots"]).is_empty()
        || s["packageIssues"] != 0
        || s["materialProperties"]["errors"] != 0
        || s["materialCatalog"]["identityConflicts"] != 0
        || s["materialDependencies"]["brokenTargets"] != 0;
    let v = match mode {
        "--graphs" => report["materialCatalog"].take(),
        "--summary" => json!({"summary":s,"failures":report["failures"]}),
        _ => report,
    };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    serde_json::to_writer_pretty(&mut out, &v)?;
    writeln!(out)?;
    out.flush()?;
    if failed {
        return Err("incomplete inventory".into());
    }
    Ok(())
}

pub fn brush_operations(file: &Path) -> R<()> {
    let parent = file.parent().ok_or("missing package directory")?;
    let name = file
        .file_name()
        .and_then(|x| x.to_str())
        .ok_or("invalid package file")?;
    let p = scan(parent, name)?;
    let (data, names) = summary::reopen(parent, &p)?;
    let mut found = list(&p["exports"])
        .iter()
        .filter(|e| e["path"] == "Engine.Brush.CsgOper" && e["classPath"] == "Core.ByteProperty");
    let prop = found
        .next()
        .filter(|_| found.next().is_none())
        .ok_or("Expected one Brush.CsgOper")?;
    let b = evidence::binding(bytes(&data, prop), &names, &p, "byte property")?;
    if b["enumPath"] != "Engine.Brush.ECsgOper" {
        return Err("Unexpected CsgOper binding".into());
    }
    let e = &p["exports"][uint(&b["enumRef"]) - 1];
    let v = evidence::binding(bytes(&data, e), &names, &p, "enum")?;
    println!("{}", v["values"]);
    Ok(())
}
