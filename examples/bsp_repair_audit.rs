//! Read-only per-brush topology repair diagnostic in original UE units.
use l2_bevy::bsp::{
    import::decode_geometry,
    repair::{closed_candidate, strict_candidate},
};
use std::io::Write;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args().collect();
    if a.len() != 3 && a.len() != 4 {
        return Err("usage: bsp_repair_audit geometry.bsp1 new.tsv [weld-tolerance-ue]".into());
    }
    let weld = a.get(3).map(|s| s.parse::<f64>()).transpose()?;
    if weld.is_some_and(|t| !t.is_finite() || t <= 0.) {
        return Err("invalid tolerance".into());
    }
    if std::fs::metadata(&a[1])?.len() > 64 * 1024 * 1024 {
        return Err("input limit".into());
    }
    let brushes = decode_geometry(&std::fs::read(&a[1])?)?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&a[2])?;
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
