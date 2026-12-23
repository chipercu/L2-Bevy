//! Experimental compiler. Keep output outside published assets.
use super::{R, geometry as bsp, offline::read, put};
use bsp::{compile, mesh_wire};
use std::{fs, io::Write, path::Path};

pub(super) fn run(args: &[String]) -> R<()> {
    let budget: u32 = match std::env::var("L2_BSP_DIAGNOSTIC_BUDGET") {
        Ok(v) => v.parse()?,
        Err(std::env::VarError::NotPresent) => 10_000_000,
        Err(e) => return Err(e.into()),
    };
    if !(1..=100_000_000).contains(&budget) {
        return Err("diagnostic budget limits".into());
    }
    if let [_, flag, path, id] = args
        && flag == "--inspect-brush"
    {
        let id: i32 = id.parse()?;
        let brushes = bsp::import::decode_geometry(&read(path, 64 * 1024 * 1024)?)?;
        let b = brushes
            .iter()
            .find(|b| b.source_ref == id)
            .ok_or("brush not found")?;
        println!(
            "SOURCE UE units: brush={} order={} raw_operation={:?} polygons={}",
            b.source_ref,
            b.order_index,
            b.raw_operation,
            b.polygons.len()
        );
        for p in &b.polygons {
            println!("surface {:?}; vertices={:?}", p.surface, p.vertices);
        }
        match bsp::repair::open_contours(&b.polygons, 100_000) {
            Ok(loops) => {
                println!("exact open contours: {}", loops.len());
                for (i, p) in loops.iter().enumerate() {
                    println!("contour {i}: {:?}", p);
                }
            }
            Err(e) => println!("exact contour inspection rejected: {e}"),
        }
        return Ok(());
    }
    if let [_, flag, path, descriptor] = args
        && flag == "--validate-cap"
    {
        let bytes = read(descriptor, 4096)?;
        let surface = parse_cap(std::str::from_utf8(&bytes)?)?;
        let brushes = bsp::import::decode_geometry(&read(path, 64 * 1024 * 1024)?)?;
        let b = brushes
            .iter()
            .find(|b| b.source_ref == surface.brush_ref)
            .ok_or("brush not found")?;
        let q = bsp::repair::reviewed_cap_candidate(&b.polygons, &surface, 1e-8, 0.0001, 100_000)?;
        println!(
            "brush {}: source polygons {}, repaired polygons {}, volume {}, closed {}",
            b.source_ref,
            b.polygons.len(),
            q.len(),
            bsp::repair::signed_volume(&q)?,
            bsp::csg::validate_closed_edges(&q, 1e-8)
        );
        return Ok(());
    }
    let [_, geometry, overlay, ops, roles, out, flag, options @ ..] = args else {
        return Err("usage: l2-diagnostics bsp-compile-mixed geometry.bsp1 reviewed.bse1 operations.bin roles.bin new-directory --experimental [--repair-source [--reviewed-cap FILE | --checkpoint ID DIR [RESUME]]]".into());
    };
    if flag != "--experimental" {
        return Err("mixed compilation requires --experimental".into());
    }
    let out = Path::new(out);
    if out.try_exists()? {
        return Err("destination exists".into());
    }
    let mut identity = [0u8; 32];
    let mut resume = None;
    let mut cap = None;
    let mut checkpoint_dir = None;
    match options {
        [] => {}
        [repair] if repair == "--repair-source" => {}
        [repair, mode, file] if repair == "--repair-source" && mode == "--reviewed-cap" => {
            cap = Some(parse_cap(std::str::from_utf8(&read(file, 4096)?)?)?);
        }
        [repair, mode, key, dir, rest @ ..]
            if repair == "--repair-source" && mode == "--checkpoint" && rest.len() <= 1 =>
        {
            if budget != 10_000_000 {
                return Err("custom budget requires no checkpoints".into());
            }
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid checkpoint arguments".into());
            }
            for (i, x) in identity.iter_mut().enumerate() {
                *x = u8::from_str_radix(&key[2 * i..2 * i + 2], 16)?;
            }
            if let Some(file) = rest.first() {
                let bytes = read(file, 64 * 1024 * 1024)?;
                resume = Some(bsp::checkpoint::decode(&bytes, identity)?);
            }
            fs::create_dir_all(dir)?;
            checkpoint_dir = Some(Path::new(dir));
        }
        _ => return Err("invalid options for --repair-source".into()),
    }
    let m = compile::compile_mixed_observed_with_cap(
        &read(geometry, 64 * 1024 * 1024)?,
        &read(overlay, 1_000_064)?,
        &read(ops, 10_000)?,
        &read(roles, 10_000)?,
        budget,
        50_000_000,
        !options.is_empty(),
        resume,
        cap.as_ref(),
        |step, remaining, groups| {
            let Some(dir) = checkpoint_dir else {
                return Ok(());
            };
            if step % 10 != 0 {
                return Ok(());
            }
            let c = bsp::checkpoint::Checkpoint {
                identity,
                step: step as u32,
                remaining: remaining as u32,
                groups: groups.to_vec(),
            };
            let bytes = bsp::checkpoint::encode(&c)?;
            let final_path = dir.join(format!("step-{step:05}.bsc1"));
            if final_path.exists() {
                return Err("checkpoint already exists");
            }
            let tmp = dir.join(format!("step-{step:05}.tmp"));
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|_| "checkpoint create failed")?;
            f.write_all(&bytes)
                .and_then(|_| f.sync_all())
                .map_err(|_| "checkpoint write failed")?;
            drop(f);
            fs::rename(&tmp, &final_path).map_err(|_| "checkpoint rename failed")?;
            eprintln!("CSG checkpoint saved: {}", final_path.display());
            Ok(())
        },
    )?;
    let solids = mesh_wire::encode(&m.solids)?;
    let surfaces = mesh_wire::encode(&m.surfaces)?;
    fs::create_dir(out)?;
    for (name, bytes) in [("solids.bsm1", solids), ("surfaces.bsm1", surfaces)] {
        put(out.join(name), &bytes)?;
    }
    put(
        out.join("EXPERIMENTAL_COMPLETE"),
        b"Independent surfaces are not CSG-clipped or collision-approved.\n",
    )?;
    Ok(())
}

// Strict whitespace-separated record: IDs, flags, base, U, V.
// Normal is derived from the reviewed contour, not supplied by the file.
fn parse_cap(s: &str) -> Result<bsp::polygon::Surface, Box<dyn std::error::Error>> {
    let t: Vec<_> = s.split_whitespace().collect();
    if t.len() != 13 {
        return Err("cap requires brush_ref polygon_index material_ref flags base[3] texture_u[3] texture_v[3]".into());
    }
    let mut v = [0_f64; 9];
    for (x, t) in v.iter_mut().zip(&t[4..]) {
        *x = t.parse()?;
        if !x.is_finite() {
            return Err("nonfinite cap attribute".into());
        }
    }
    Ok(bsp::polygon::Surface {
        brush_ref: t[0].parse()?,
        polygon_index: t[1].parse()?,
        material_ref: t[2].parse()?,
        flags: t[3].parse()?,
        base: [v[0], v[1], v[2]],
        normal: [0.; 3],
        texture_u: [v[3], v[4], v[5]],
        texture_v: [v[6], v[7], v[8]],
    })
}

#[cfg(test)]
#[test]
fn cap_descriptor_validation() {
    let s = parse_cap("78 54 -9 0 0 0 0 1 0 0 0 1 0").unwrap();
    assert_eq!((s.brush_ref, s.polygon_index, s.material_ref), (78, 54, -9));
    assert_eq!(s.texture_u, [1., 0., 0.]);
    assert_eq!(s.texture_v, [0., 1., 0.]);
    assert!(parse_cap("78 54").is_err());
    assert!(parse_cap("78 54 -9 0 NaN 0 0 1 0 0 0 1 0").is_err());
    assert!(parse_cap("78 -1 -9 0 0 0 0 1 0 0 0 1 0").is_err());
}
