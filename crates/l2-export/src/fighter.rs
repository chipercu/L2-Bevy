//! Read-only Fighter audit and private editor export.
use l2_mesh::fighter as rig;
use l2_ue2::fighter::{Animation, Fighter, Header};
use serde_json::{Value as V, json};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn check(ok: bool, msg: &str) -> R<()> {
    if !ok {
        return Err(msg.to_owned().into());
    }
    Ok(())
}
fn hierarchy(a: &Header, b: &Header) -> bool {
    a.bones.len() == b.bones.len()
        && a.bones
            .iter()
            .zip(&b.bones)
            .all(|(x, y)| x.parent == y.parent && x.name == y.name)
}
fn delta(a: &Header, b: &Header) -> f64 {
    a.bones
        .iter()
        .zip(&b.bones)
        .flat_map(|(x, y)| x.pose.iter().zip(y.pose).map(|(x, y)| (x - y).abs()))
        .fold(0f64, f64::max)
}
fn sequence(a: &Animation, name: &str) -> R<usize> {
    let mut clips = a.clips.iter().enumerate().filter(|(_, c)| c.name == name);
    let (index, clip) = clips.next().ok_or("missing clip")?;
    check(
        clips.next().is_none() && clip.frames > 0 && clip.rate > 0.,
        "invalid clip",
    )?;
    Ok(index)
}
pub fn audit(data: &[u8]) -> R<V> {
    let source = Fighter::new(data)?;
    let headers = source.headers().collect::<Result<Vec<_>, _>>()?;
    let mut result = vec![];
    for actor in ["MFighter", "FFighter"] {
        let anim = source.animation(&format!("{actor}_anim"))?;
        let bones = &anim.bones;
        let mut selected = vec![];
        for action in ["wait", "walk", "run"] {
            let i = sequence(&anim, &format!("{action}_Hand_{actor}"))?;
            let c = &anim.clips[i];
            let motion = source.motion(&anim, i)?;
            let t = &motion.tracks;
            selected.push(json!({"name":c.name,"start":c.start,"frames":c.frames,"rate":c.rate,"index":i,"motion":{"tracks":t.len(),"rotationKeys":t.iter().map(|t|t.rotations.len()).sum::<usize>(),"positionKeys":t.iter().map(|t|t.positions.len()).sum::<usize>(),"sparse":t.iter().filter(|t|t.times.len()>1&&t.times.len()<c.frames as usize).count(),"maxNormError":motion.max_error,"sampledPoses":2*c.frames+1}}));
        }
        let mut parts = vec![];
        let mut repeated = vec![];
        let mut moved = vec![];
        let mut unresolved = vec![];
        let base = source.part(&format!("{actor}_m007_b"))?.header;
        let mapping = rig::compare(&base.bones, bones);
        for (i, b) in bones.iter().enumerate() {
            if bones
                .iter()
                .enumerate()
                .any(|(j, s)| j != i && b.name == s.name)
            {
                repeated.push(json!({"name":b.name,"index":i,"parent":b.parent}))
            }
        }
        for (i, b) in base.bones.iter().enumerate() {
            match mapping[i] {
                Some(j) if j != i => moved.push(json!({"index":i,"name":b.name,"target":j})),
                None => unresolved.push(json!({"index":i,"name":b.name})),
                _ => {}
            }
        }
        for part in ["b", "g", "l", "u"] {
            let name = format!("{actor}_m007_{part}");
            let p = source.part(&name)?;
            check(
                hierarchy(&base, &p.header)
                    && (p.header.reference == 0 || p.header.reference == anim.reference),
                "part hierarchy mismatch",
            )?;
            let levels=p.levels.iter().map(|l|json!({"vertices":l.vertices.len(),"blended":l.blended,"maxError":l.max_error,"unresolvedWeightedBones":l.used.iter().filter(|&&i|mapping[i].is_none()).collect::<Vec<_>>()})).collect::<Vec<_>>();
            parts.push(json!({"name":name,"animationRef":p.header.reference,"maxBindDelta":delta(&base,&p.header),"levels":levels}));
        }
        let mut links = json!({});
        for h in headers.iter().filter(|h| hierarchy(h, &base)) {
            let id = h.reference.to_string();
            links[&id] = json!(links[&id].as_u64().unwrap_or(0) + 1);
        }
        result.push(json!({"actor":actor,"meshBones":base.bones.len(),"animationBones":bones.len(),"repeated":repeated,"moved":moved,"unresolved":unresolved,"animationRef":anim.reference,"sameHierarchyLinks":links,"sequences":anim.clips.len(),"selected":selected,"parts":parts}));
    }
    Ok(json!(result))
}

#[cfg(windows)]
mod binary;
#[cfg(windows)]
mod glb;
#[cfg(windows)]
pub use glb::build;
