//! Inspect original USX geometry. Do not save generated normals or UVs.
use super::*;
use l2_export::catalog::package;
use l2_mesh::audit::{self, Invalid};
use l2_ue2::mesh::{Mesh, Source};
use std::collections::{HashMap, HashSet};
mod materials;

fn error(mesh: &Mesh, v: Invalid) -> V {
    let problems=v.problems.into_iter().map(|p|{
 let slots=p.affected.iter().map(|&(slot,count)|json!({"slot":slot,"material":mesh.slots[slot].path,"count":count})).collect::<Vec<_>>();
 json!({"channel":p.channel,"invalid":p.invalid,"used":p.used,"affected":slots})
 }).collect::<Vec<_>>();
    let corners=v.corners.map(|[faces,invalid,repeated,non_finite,changed,conflicts]|json!({"faces":faces,"invalid":invalid,"repeated":repeated,"nonFinite":non_finite,"validChanged":changed,"conflictingVertices":conflicts}));
    json!({"path":mesh.path,"problems":problems,"channels":v.channels,"count":v.count,"modelRef":v.model_ref,"cornerAudit":corners})
}
pub fn run(client: &Path, mode: &str) -> R<()> {
    l2_assets::safe(client)?;
    let dir = client.join("StaticMeshes");
    l2_assets::safe(&dir)?;
    let mut files = fs::read_dir(&dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("usx")));
    // Match Win32 directory ordering, including underscores.
    files.sort_by_cached_key(|p| p.to_string_lossy().to_uppercase());
    let mut inputs = if mode == "usx-normal-audit" {
        None
    } else {
        Some(materials::Inputs::load(client)?)
    };
    let mut totals = [0usize; 5];
    let mut paired = 0;
    let mut models = 0;
    let mut rejected = vec![];
    let mut normals = vec![];
    let mut errors = vec![];
    let (mut rows, mut status, mut required, mut overruns) = (vec![], json!({}), 0, 0);
    for file in &files {
        let (_, data, _) = package(file)?;
        let source = Source::new(
            &data,
            file.file_stem()
                .and_then(|n| n.to_str())
                .ok_or("invalid file")?,
        )?;
        for id in source.references()? {
            models += 1;
            let mesh = source.mesh(id)?;
            let stats = audit::collect(
                &mesh,
                mesh.native.as_ptr() as usize - data.as_ptr() as usize,
            )
            .map_err(|e| format!("{}: {e}", mesh.path))?;
            if let Some(err) = stats.invalid {
                rejected.push(mesh.path.clone());
                errors.push(error(&mesh, err));
                continue;
            }
            if let Some(values) = stats.normals {
                let [pairs, short, negative, tangent, none] = values;
                paired += usize::from(pairs != 0);
                for (sum, n) in totals.iter_mut().zip(values) {
                    *sum += n
                }
                normals.push(json!({"path":mesh.path,"oppositePairs":pairs,"short":short,"negative":negative,"nearTangent":tangent,"noDirection":none}));
            }
            let Some(inputs) = inputs.as_mut() else {
                continue;
            };
            let Some(&[first, _]) = stats.partial.first() else {
                continue;
            };
            let (mut need_count, mut over, mut unknown) = (0, 0, false);
            let mut slots = vec![];
            for (slot, hi) in stats.slots {
                let path = mesh.slots[slot].path.as_deref();
                let mut item = inputs.slot(slot, path, hi)?;
                if let Some(n) = item["need"].as_u64() {
                    if n >= first as u64 {
                        need_count += 1;
                        if stats
                            .partial
                            .iter()
                            .any(|&[i, len]| i as u64 == n && hi >= len)
                        {
                            over += 1
                        }
                    }
                } else if item["need"] != "texture" {
                    unknown = true;
                    item["evidence"] = inputs.evidence(path)?;
                }
                slots.push(item);
            }
            let kind = if need_count > 0 {
                "required"
            } else if unknown {
                "unknown"
            } else {
                "no-explicit-use"
            };
            status[kind] = json!(status[kind].as_u64().unwrap_or(0) + 1);
            required += need_count;
            overruns += over;
            rows.push(json!({"restoredUV1":stats.restored,"usage":{"status":kind,"required":need_count,"overruns":over,"unknown":unknown},"path":mesh.path,"count":stats.count,"partial":stats.partial,"slots":slots}));
        }
    }
    let [pairs, short, negative, tangent, none] = totals;
    let normal = json!({"summary":{"packages":files.len(),"models":models,"pairedModels":paired,"oppositePairs":pairs,"short":short,"negative":negative,"nearTangent":tangent,"noDirection":none},"rejected":rejected,"rows":normals});
    let uv=inputs.map(|v|json!({"revision":v.revision,"summary":{"packages":files.len(),"models":models,"required":required,"overruns":overruns,"status":status},"errors":errors,"rows":rows}));
    println!(
        "{}",
        match mode {
            "usx-normal-audit" => normal,
            "usx-uv-audit" => uv.unwrap(),
            _ => json!({"normal":normal,"uv":uv}),
        }
    );
    Ok(())
}
