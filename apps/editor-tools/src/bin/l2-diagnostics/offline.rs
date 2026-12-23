//! File diagnostics share the same bounded input and exclusive output rules.
use super::{R, geometry as bsp, put};
use bsp::{
    collision::CollisionMesh,
    compile, mesh_wire,
    repair::{closed_candidate, strict_candidate},
    spatial,
};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const MAX_INPUT: u64 = 64 * 1024 * 1024;
pub(super) fn read(path: &str, limit: u64) -> R<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err("input limit".into());
    }
    Ok(bytes)
}

pub(super) fn run(cmd: &str, args: &[String]) -> R<()> {
    match (cmd, args) {
        ("bsp-collision", [path, x, y, z, dx, dy, dz, max]) => {
            let meshes = mesh_wire::decode(&read(path, MAX_INPUT)?)?;
            let c = CollisionMesh::from_meshes(&meshes, |_| true, 1_000_000)?;
            let hit = c.raycast(
                [x.parse()?, y.parse()?, z.parse()?],
                [dx.parse()?, dy.parse()?, dz.parse()?],
                max.parse()?,
                2_000_000,
            )?;
            println!("triangles: {}; hit: {:?}", c.len(), hit);
            Ok(())
        }
        ("bsp-compile", [geometry, overlay, ops, out]) => {
            let meshes = compile::compile(
                &read(geometry, MAX_INPUT)?,
                &read(overlay, 1_000_064)?,
                &read(ops, 10_000)?,
                10_000_000,
                50_000_000,
            )?;
            let bytes = mesh_wire::encode(&meshes)?;
            put(out, &bytes)?;
            println!("{} material batches, {} bytes", meshes.len(), bytes.len());
            Ok(())
        }
        ("bsp-partition", [path, out, size]) => partition(path, Path::new(out), size.parse()?),
        ("bsp-repair-audit", [path, out, rest @ ..]) if rest.len() <= 1 => {
            repair_audit(path, out, rest.first().map(|s| s.parse()).transpose()?)
        }
        ("bsp-diagnose", [path, out]) => diagnose(path, out),
        ("bsp-inspect-failures", [path]) => inspect(path),
        _ => Err(format!("invalid arguments for {cmd}, see apps/editor-tools/BSP.md").into()),
    }
}

fn partition(path: &str, dir: &Path, size: f64) -> R<()> {
    let chunks = spatial::partition(
        &mesh_wire::decode(&read(path, MAX_INPUT)?)?,
        size,
        1_000_000,
    )?;
    fs::create_dir(dir)?;
    let mut index = String::from("BSI1\n");
    for (id, chunk) in chunks {
        put(
            dir.join(format!("{}_{}.bsm1", id.0, id.1)),
            &mesh_wire::encode(&chunk.meshes)?,
        )?;
        let [a, b] = chunk.bounds;
        index.push_str(&format!(
            "{} {} {} {} {} {} {} {}\n",
            id.0, id.1, a[0], a[1], a[2], b[0], b[1], b[2]
        ));
    }
    put(dir.join("index.bsi1"), index.as_bytes())
}

fn repair_audit(path: &str, dest: &str, weld: Option<f64>) -> R<()> {
    if weld.is_some_and(|t| !t.is_finite() || t <= 0.) {
        return Err("invalid tolerance".into());
    }
    let brushes = bsp::import::decode_geometry(&read(path, MAX_INPUT)?)?;
    let mut out = fs::File::create_new(dest)?;
    writeln!(
        out,
        "ref\torder\tpolygons\tstatus\tvertices_before\tvertices_after\tstrict_csg_candidate"
    )?;
    for b in brushes {
        let before: usize = b.polygons.iter().map(|p| p.vertices.len()).sum();
        match closed_candidate(&b.polygons, 1e-8, weld, 100_000) {
            Ok((kind, p)) => writeln!(
                out,
                "{}\t{}\t{}\t{:?}\t{}\t{}\t{}",
                b.source_ref,
                b.order_index,
                b.polygons.len(),
                kind,
                before,
                p.iter().map(|p| p.vertices.len()).sum::<usize>(),
                strict_candidate(&b.polygons, 1e-8, weld, 100_000).is_ok()
            )?,
            Err(e) => writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t-\tfalse",
                b.source_ref,
                b.order_index,
                b.polygons.len(),
                e,
                before
            )?,
        }
    }
    Ok(())
}
fn diagnose(path: &str, dest: &str) -> R<()> {
    let brushes = bsp::import::decode_geometry(&read(path, MAX_INPUT)?)?;
    let mut out = fs::File::create_new(dest)?;
    writeln!(
        out,
        "ref\torder\tpolygons\traw_operation\tstatus\tsigned_volume_ue3\tstrict_faces\tfirst_invalid_face\tmax_plane_error_ue\tpass_1e-6\tpass_1e-4\tpass_1e-2\twarp_1e-2\tcandidate_method\tcandidate_volume_ue3\tcandidate_faces"
    )?;
    for b in &brushes {
        let op = b
            .raw_operation
            .map(|v| v.to_string())
            .unwrap_or_else(|| "null".into());
        let (status, volume, faces) = if b.polygons.len() == 1 {
            ("single-surface".to_string(), "-".into(), 0)
        } else {
            match bsp::repair::strict_candidate(&b.polygons, 1e-8, None, 100_000) {
                Ok(q) => match bsp::repair::signed_volume(&q) {
                    Ok(v) => (
                        if v > 0. {
                            "positive-volume"
                        } else if v < 0. {
                            "negative-volume"
                        } else {
                            "zero-volume"
                        }
                        .into(),
                        v.to_string(),
                        q.len(),
                    ),
                    Err(e) => (e.into(), "-".into(), q.len()),
                },
                Err(e) => (e.into(), "-".into(), 0),
            }
        };
        let invalid = b
            .polygons
            .iter()
            .find_map(|p| {
                p.boundary_error(1e-8, true)
                    .map(|e| format!("{}:{}", p.surface.polygon_index, e))
            })
            .unwrap_or_else(|| "-".into());
        let mut residual = 0.0_f64;
        for p in &b.polygons {
            let n = p.surface.normal;
            let len = n[0].hypot(n[1]).hypot(n[2]);
            if len > 0. && len.is_finite() {
                for v in &p.vertices {
                    let d = (0..3)
                        .map(|k| (v[k] - p.vertices[0][k]) * n[k] / len)
                        .sum::<f64>();
                    residual = residual.max(d.abs());
                }
            }
        }
        let passes = [1e-6, 1e-4, 1e-2].map(|e| {
            b.polygons.len() > 1
                && bsp::repair::strict_candidate(&b.polygons, e, None, 100_000).is_ok()
        });
        let (method, cv, cf) = match bsp::repair::diagnose_candidate(&b.polygons, 100_000) {
            Ok((m, q)) => (
                format!("{m:?}"),
                bsp::repair::signed_volume(&q)?.to_string(),
                q.len(),
            ),
            Err(e) => (e.into(), "-".into(), 0),
        };
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            b.source_ref,
            b.order_index,
            b.polygons.len(),
            op,
            status,
            volume,
            faces,
            invalid,
            residual,
            passes[0],
            passes[1],
            passes[2],
            b.polygons.len() > 1
                && bsp::repair::warped_candidate(&b.polygons, 1e-8, 0.01, 100_000).is_ok(),
            method,
            cv,
            cf
        )?;
    }
    out.flush()?;
    println!("Diagnosed {} brushes; no source changes", brushes.len());
    Ok(())
}
fn inspect(path: &str) -> R<()> {
    let brushes = bsp::import::decode_geometry(&read(path, MAX_INPUT)?)?;
    for b in brushes {
        if b.polygons.len() < 2 {
            continue;
        }
        if bsp::repair::diagnose_candidate(&b.polygons, 100_000).is_ok() {
            continue;
        }
        println!(
            "BRUSH {} order {} operation {:?}",
            b.source_ref, b.order_index, b.raw_operation
        );
        for t in [0.0001, 0.01, 0.02] {
            match bsp::repair::combined_candidate(&b.polygons, 1e-8, t, 100_000) {
                Ok(q) => println!("combined {t}: volume {:?}", bsp::repair::signed_volume(&q)),
                Err(e) => println!("combined {t}: {e}"),
            }
        }
        match bsp::repair::open_contours(&b.polygons, 100_000) {
            Ok(loops) => {
                for c in loops {
                    println!("contour {} vertices {:?}", c.len(), c);
                }
            }
            Err(e) => println!("contours: {e}"),
        }
        let mut edges = std::collections::BTreeMap::new();
        let key = |v: [f64; 3]| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
        for p in &b.polygons {
            for i in 0..p.vertices.len() {
                let a = key(p.vertices[i]);
                let z = key(p.vertices[(i + 1) % p.vertices.len()]);
                *edges.entry((a, z)).or_insert(0usize) += 1;
            }
        }
        for ((a, z), count) in &edges {
            if edges.get(&(*z, *a)).copied().unwrap_or(0) != *count {
                println!(
                    "unmatched {:?} -> {:?}",
                    a.map(f64::from_bits),
                    z.map(f64::from_bits)
                );
            }
        }
        for p in &b.polygons {
            println!(
                "face {} normal {:?} vertices {:?} error {:?}",
                p.surface.polygon_index,
                p.surface.normal,
                p.vertices,
                p.boundary_error(1e-8, true)
            );
        }
    }
    Ok(())
}
