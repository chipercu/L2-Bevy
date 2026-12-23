//! Offline build and distribution tools for the Windows editor.
use serde_json::{Value as V, json};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn hash(data: &[u8]) -> R<String> {
    Ok(ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
fn safe(path: &Path) -> R<()> {
    for p in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(p) {
            Ok(meta) => {
                #[cfg(windows)]
                let link = {
                    use std::os::windows::fs::MetadataExt;
                    meta.file_attributes() & 0x400 != 0
                };
                #[cfg(not(windows))]
                let link = meta.is_symlink();
                if link {
                    return Err("Unexpected symlink".into());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
mod distribution;
const BSP: &str = "world/regions/17_22/bsp/scene.l2b";
const SHADER: &str = "shaders/bsp_split.wgsl";

fn missing(root: &Path) -> bool {
    let input = root.join("content");
    let output = root.join("assets");
    if ![
        ".registry/registry.json",
        "Maps/environment.json",
        "Maps/placements.json",
    ]
    .iter()
    .all(|n| input.join(n).is_file())
    {
        return false;
    }
    let mut missing = [
        BSP,
        "world/environment/lights.l2e",
        "world/environment/sky.ktx2",
        "textures/terrain/diffuse.ktx2",
        "meshes",
        "registry",
    ]
    .iter()
    .any(|n| !output.join(n).exists());
    for id in ["17_22", "17_23"] {
        if !input
            .join(format!("Maps/{id}/Terrain/height.bin"))
            .is_file()
        {
            return false;
        }
        for file in [
            "height.bin",
            "layers.l2t",
            "weights.ktx2",
            "chunks/manifest.json",
        ] {
            missing |= !output
                .join(format!("world/regions/{id}/terrain/{file}"))
                .is_file();
        }
    }
    missing
}
fn build(startup: bool) -> R<()> {
    if startup && !missing(Path::new(".")) {
        return Ok(());
    }
    for name in [
        "Maps/environment.json",
        "Maps/17_22/BSP/base/zones.bzp1",
        ".registry/registry.json",
        "Maps/placements.json",
        "Maps/17_22/Terrain/height.bin",
        "Maps/17_23/Terrain/height.bin",
    ] {
        let path = Path::new("content").join(name);
        safe(&path)?;
        if !path.is_file() {
            return Err(format!("Missing Content input: {name}").into());
        }
    }
    let tasks: &[(&str, &[&str])] = &[
        (".local/editor-tools/asset-index.exe", &["--build-world"]),
        (".local/editor-tools/asset-index.exe", &["--build-library"]),
        (".local/editor-tools/asset-index.exe", &["--build-terrain"]),
        (".local/editor-tools/prepare-chunks.exe", &[]),
        (".local/editor-tools/asset-index.exe", &["--build-scene"]),
    ];
    for (exe, args) in tasks {
        let status = Command::new(exe).args(*args).status()?;
        if !status.success() {
            return Err(format!("Build failed: {exe} {args:?} ({status})").into());
        }
    }
    if missing(Path::new(".")) {
        return Err("Incomplete build outputs".into());
    }
    Ok(())
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
fn pair(s: &str, signed: bool) -> bool {
    s.split_once('_').is_some_and(|(x, y)| {
        [x, y].iter().all(|n| {
            digits(if signed {
                n.strip_prefix('-').unwrap_or(n)
            } else {
                n
            })
        })
    })
}
fn runtime(name: &str, bsp: bool, scene: bool) -> bool {
    if matches!(
        name,
        "manifest.json"
            | "registry.bin"
            | "shaders/terrain_height.wgsl"
            | "shaders/terrain_reference.wgsl"
            | "shaders/sky.wgsl"
            | "shaders/world_light.wgsl"
            | "world/environment/sky.ktx2"
            | "world/environment/lights.l2e"
            | "textures/terrain/diffuse.ktx2"
    ) {
        return true;
    }
    if name == BSP {
        return bsp;
    }
    if name == SHADER {
        return bsp || scene;
    }
    let Some((region, tail)) = name
        .strip_prefix("world/regions/")
        .and_then(|s| s.split_once("/terrain/"))
    else {
        return false;
    };
    if !pair(region, true) {
        return false;
    }
    if matches!(
        tail,
        "height.bin" | "layers.l2t" | "weights.ktx2" | "chunks/manifest.json"
    ) {
        return true;
    }
    let Some(chunk) = tail
        .strip_prefix("chunks/")
        .and_then(|s| s.strip_suffix(".l2c"))
    else {
        return false;
    };
    match chunk.split_once("_lod") {
        None => pair(chunk, false),
        Some((xy, lod)) => pair(xy, false) && matches!(lod, "1" | "2" | "3"),
    }
}
fn walk(dir: &Path, prefix: &str, bsp: bool, scene: bool, out: &mut Vec<String>) -> R<()> {
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let Some(part) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let name = format!("{prefix}{part}");
        let ty = entry.file_type()?;
        if name == "distribution" || ty.is_symlink() {
            continue;
        }
        if ty.is_dir() {
            walk(&entry.path(), &format!("{name}/"), bsp, scene, out)?
        } else if ty.is_file() && runtime(&name, bsp, scene) {
            out.push(name)
        }
    }
    Ok(())
}
fn main() -> R<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd] if cmd == "needs-build" => println!("{}", missing(Path::new("."))),
        [cmd] if cmd == "build" => build(false)?,
        [cmd, flag] if cmd == "build" && flag == "--if-missing" => build(true)?,
        [cmd, mode] if cmd == "inventory" => {
            let (_, _, scene) = distribution::mode(mode)?;
            let root = Path::new("assets");
            safe(root)?;
            let bsp = root.join(BSP).is_file();
            let mut files = vec![];
            walk(root, "", bsp, scene, &mut files)?;
            println!("{}", json!({"files":files,"hasBsp":bsp,"hasStatic":scene}))
        }
        [cmd, mode] if cmd == "publish-stream" => distribution::publish(mode, io::stdin().lock())?,
        [cmd, mode] if cmd == "verify" => distribution::verify(mode, None)?,
        [cmd, mode] if cmd == "verify-candidate" => {
            let doc = serde_json::from_reader(io::stdin().lock().take(256 << 20))?;
            distribution::verify(mode, Some(doc))?
        }
        _ => return distribution::command(&args),
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inventory_excludes_private_files() {
        for tail in [
            "chunks/1_2_lod3.l2c",
            "chunks/manifest.json",
            "height.bin",
            "layers.l2t",
            "weights.ktx2",
        ] {
            assert!(runtime(
                &format!("world/regions/-1_22/terrain/{tail}"),
                false,
                false
            ))
        }
        for tail in [
            "chunks/1_2_lod0.l2c",
            "chunks/1_2_lod4.l2c",
            "chunks/1_2.l2c.bak",
            "chunks/_2.l2c",
            "edits.json",
        ] {
            assert!(!runtime(
                &format!("world/regions/17_22/terrain/{tail}"),
                true,
                true
            ))
        }
        assert!(!runtime(SHADER, false, false));
        assert!(runtime(SHADER, false, true));
        assert!(!runtime("materials/foo.json", true, true));
    }
}
