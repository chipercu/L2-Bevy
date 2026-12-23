//! Standalone diagnostics. Never use live editor state as a test destination.
use l2_export::diagnostic as bsp;
use serde_json::{Value as V, json};
use std::{env, fs, io::Write, path::Path};
mod archive;
mod audit;
mod frames;
mod inventory;
#[cfg(windows)]
mod pipeline;
mod validate;
#[cfg(windows)]
use l2_assets::hash;
#[cfg(not(windows))]
fn hash(data: &[u8]) -> R<String> {
    Ok(ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
#[cfg(windows)]
mod bundle;
#[cfg(windows)]
mod profile;
#[cfg(windows)]
mod usx;
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn put(path: impl AsRef<Path>, bytes: &[u8]) -> R<()> {
    fs::File::create_new(path)?.write_all(bytes)?;
    Ok(())
}
fn doc(path: &str) -> R<V> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn grid(out: &Path) -> R<()> {
    fs::create_dir(out)?;
    let mut index = String::from("BSI1\n");
    for x in -2..=2 {
        for z in -2..=2 {
            let (a, b) = (x * 128, z * 128);
            let mut buf = b"BSM1".to_vec();
            for n in [1i32, -1, 3, 3] {
                buf.extend(n.to_le_bytes())
            }
            for n in [
                a,
                0,
                b,
                a,
                0,
                b + 20,
                a + 20,
                0,
                b,
                0,
                1,
                0,
                0,
                1,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                1,
                1,
                0,
            ] {
                buf.extend((n as f32).to_le_bytes())
            }
            for n in 0u32..3 {
                buf.extend(n.to_le_bytes())
            }
            put(out.join(format!("{x}_{z}.bsm1")), &buf)?;
            index.push_str(&format!("{x} {z} {a} 0 {b} {} 0 {}\n", a + 20, b + 20));
        }
    }
    put(out.join("index.bsi1"), index.as_bytes())
}
fn main() -> R<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    #[cfg(windows)]
    let args = match args.as_slice() {
        [c] if matches!(
            c.as_str(),
            "usx-audit" | "usx-normal-audit" | "usx-uv-audit" | "character-glb" | "character-audit"
        ) =>
        {
            let roots = l2_editor_tools::saved_roots(Path::new(".local/editor-settings.ini"))?;
            let mut path = std::path::PathBuf::from(
                roots
                    .first()
                    .ok_or("Выберите оригинальный клиент в настройках редактора")?,
            );
            if c.starts_with("character-") {
                path.push("Animations/Fighter.ukx");
            }
            l2_assets::safe(&path)?;
            vec![
                c.clone(),
                path.into_os_string()
                    .into_string()
                    .map_err(|_| "invalid source path")?,
            ]
        }
        _ => args,
    };
    #[cfg(windows)]
    if args
        .first()
        .is_some_and(|s| s == "profile-memory" || s == "profile-lighting")
    {
        return profile::run(&args);
    }
    match args.as_slice() {
        #[cfg(windows)]
        [c] if c == "bsp-run" || c == "bsp-install" => pipeline::run(c == "bsp-install"),
        [c, file] if c == "brush-operations" => inventory::brush_operations(Path::new(file)),
        [c, rest @ ..] if c == "material-inventory" => inventory::run(rest),
        [c] if c == "bsp-validate" => validate::run(),
        [c, mode] if c == "bsp-frames" => frames::run(mode),
        [c] if c == "archive-dependencies" => archive::run(),
        [c, file, out] if c == "archive-raw" => {
            let path = Path::new(file);
            let out = Path::new(out);
            let meta = fs::symlink_metadata(path)?;
            if !meta.is_file() || meta.len() > 256 * 1024 * 1024 + 28 {
                return Err("invalid archive input".into());
            }
            let original = fs::read(path)?;
            let sha = hash(&original)?;
            let mut data = original.clone();
            l2_export::interchange::decode_package(path, &mut data)?;
            let tables: V = serde_json::from_str(&l2_ue2::archive::tables(&data)?)?;
            fs::create_dir(out)?;
            put(
                out.join(path.file_name().ok_or("missing source name")?),
                &original,
            )?;
            put(out.join("decoded.bin"), &data)?;
            put(
                out.join("tables.json"),
                &serde_json::to_vec_pretty(&tables)?,
            )?;
            println!("{sha}");
            Ok(())
        }
        [c, rest @ ..] if c == "material-graphs" => audit::run(rest),
        #[cfg(windows)]
        [c, file, out @ ..] if c == "character-glb" && out.len() <= 1 => {
            let (_, data, _) = l2_export::catalog::package(Path::new(file))?;
            let bytes = l2_export::fighter::build(&data, Path::new("content"))?;
            if let Some(path) = out.first() {
                put(path, &bytes)?;
            } else {
                let path = Path::new("content/characters/MFighter.glb");
                l2_assets::safe(path)?;
                let dir = env::current_dir()?
                    .join("temp")
                    .join(format!("fighter-{}", std::process::id()));
                l2_assets::safe(&dir)?;
                fs::create_dir_all(dir.parent().unwrap())?;
                fs::create_dir(&dir)?;
                let result = l2_assets::store(&dir, path, &bytes, true);
                let _ = fs::remove_file(dir.join("write.tmp"));
                let _ = fs::remove_dir(&dir);
                result?;
                println!("{} {}", path.display(), bytes.len());
            }
            Ok(())
        }
        #[cfg(windows)]
        [c, file] if c == "character-audit" => {
            let (_, data, _) = l2_export::catalog::package(Path::new(file))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&l2_export::fighter::audit(&data)?)?
            );
            Ok(())
        }
        #[cfg(windows)]
        [c, client]
            if matches!(
                c.as_str(),
                "usx-audit" | "usx-normal-audit" | "usx-uv-audit"
            ) =>
        {
            usx::run(Path::new(client), c)
        }
        #[cfg(windows)]
        [c, report, geom, out] if c == "bsp-review-template" => put(
            out,
            &bundle::pretty(bsp::review::template(&doc(report)?, &fs::read(geom)?)?)?,
        ),
        #[cfg(windows)]
        [c, input, out] if c == "bsp-material-catalog" => {
            put(out, &bsp::review::catalog(&doc(input)?)?)
        }
        #[cfg(windows)]
        [c, report, geom, review, out, flags @ ..]
            if c == "bsp-resolve" && (flags.is_empty() || flags == ["--experimental"]) =>
        {
            let (overlay, ops) = bsp::review::resolve(
                &doc(report)?,
                &fs::read(geom)?,
                &doc(review)?,
                !flags.is_empty(),
            )?;
            fs::create_dir(out)?;
            put(Path::new(out).join("reviewed.bse1"), &overlay)?;
            put(Path::new(out).join("operations.bin"), &ops)
        }
        [c, out] if c == "bsp-fixture" => put(out, &bsp::geometry(&bsp::fixture(), None)?),
        [c, out] if c == "bsp-grid" => grid(Path::new(out)),
        [c, input, out] if c == "bsp-binary" && out.ends_with(".bsp1") => {
            put(out, &bsp::geometry(&doc(input)?, None)?)
        }
        #[cfg(windows)]
        [c, map, policy, out, flag] if c == "bsp-prepare" && flag == "--experimental" => {
            bundle::prepare(Path::new(map), &doc(policy)?, Path::new(out))
        }
        #[cfg(windows)]
        [c, report, geom, out, flag, rest @ ..]
            if c == "bsp-role-candidate" && flag == "--experimental" =>
        {
            let ids = rest
                .iter()
                .map(|s| -> R<i32> {
                    let value = s
                        .strip_prefix("--surface=")
                        .ok_or("expected --surface=ID")?;
                    let n = value.parse::<i32>()?;
                    if n <= 0 || n.to_string() != value {
                        return Err("invalid surface".into());
                    }
                    Ok(n)
                })
                .collect::<R<Vec<_>>>()?;
            put(
                out,
                &serde_json::to_vec_pretty(&bsp::role_candidate(
                    &doc(report)?,
                    &fs::read(geom)?,
                    &ids,
                )?)?,
            )
        }
        #[cfg(windows)]
        [c, report, geom, review, out] if c == "bsp-roles" => put(
            out,
            &bsp::roles(&doc(report)?, &fs::read(geom)?, &doc(review)?)?,
        ),
        _ => Err("unsupported diagnostic or invalid arguments".into()),
    }
}
