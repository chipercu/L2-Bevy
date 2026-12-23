//! Experimental policy is supplied by the operator. Never infer a verified order or orientation.
use super::*;
use l2_assets::hash;
use l2_ue2::brush::{self, Brush, Scale};
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn properties(b: &Brush) -> (V, V) {
    let mut tags = vec![];
    let mut rotation = V::Null;
    let mut raw = V::Null;
    for t in &b.tags {
        let mut tag = json!({"name":t.name,"type":t.ty,"structName":t.structure,"rawHex":hex(&t.data),"objectRef":t.reference});
        if t.ty == 3 {
            tag["boolean"] = json!(t.info & 128 != 0);
            tag["sizeCode"] = json!((t.info >> 4) & 7);
        }
        match t.name.as_str() {
            "Rotation" => rotation = tag.clone(),
            "CsgOper" => raw = tag.clone(),
            _ => {}
        }
        tags.push(tag);
    }
    let scale = |s: &Scale| json!({"scale":s.factors,"shearRate":s.shear,"shearAxis":s.axis});
    (
        json!({"location":b.location,"prePivot":b.pivot,"mainScale":b.main.as_ref().map(scale),"postScale":b.post.as_ref().map(scale),"rotation":rotation,"rawCsg":raw,"verified":false}),
        json!(tags),
    )
}
pub struct Bundle {
    pub report: V,
    pub audit: V,
    pub geometry: Vec<u8>,
    pub review: V,
    pub overlay: Vec<u8>,
    pub ops: Vec<u8>,
    pub topology: V,
    pub roles: V,
}
pub fn bundle(data: &[u8], source: &str, policy: &V, default_region: bool) -> R<Bundle> {
    check(
        policy["rotation"] == "assume-zero"
            && policy["pivot"] == "location-minus-prepivot"
            && policy["order"] == "level-array"
            && policy["operations"].is_object(),
        "explicit experimental policy required",
    )?;
    let origin = match policy.get("origin") {
        Some(v) => vector::<3>(v)?,
        None if default_region => [-81920., 147456., 0.],
        _ => return Err("non-17_22 region requires explicit origin".into()),
    };
    let mut report_rows = vec![];
    let mut audit_rows = vec![];
    let mut decisions = vec![];
    for (i, b) in brush::ordered(data)?.iter().enumerate() {
        let (transform, tags) = properties(b);
        let identity = |s: &Option<Scale>| {
            s.as_ref()
                .is_some_and(|s| s.factors == [1.; 3] && s.shear == 0.)
        };
        check(
            identity(&b.main) && identity(&b.post) && transform["rotation"].is_null(),
            "unsupported candidate transform",
        )?;
        let location = b.location.ok_or("missing location")?;
        let pivot = b.pivot.ok_or("missing pivot")?;
        let mut affine = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];
        for j in 0..3 {
            affine[j + 9] = location[j] - pivot[j];
        }
        let operation = &policy["operations"][json!(b.csg).to_string()];
        decisions.push(json!({"ref":b.id,"operation":operation,"affine":affine}));
        let polygons=b.polygons.iter().map(|p|json!({"base":p.axes[0],"normal":p.axes[1],"textureU":p.axes[2],"textureV":p.axes[3],"vertices":p.vertices,"flags":p.flags,"indexes":p.indexes,"materialRef":p.indexes[1],"tailFloat":p.tail_float,"tailInt":p.tail_int})).collect::<Vec<_>>();
        report_rows.push(json!({"ref":b.id,"orderIndex":i,"name":b.name,"csgOper":b.csg,"sourceProperties":transform,"modelRef":b.model,"polysRef":b.polys,"polygons":polygons}));
        audit_rows.push(json!({"ref":b.id,"orderIndex":i,"modelRef":b.model,"polysRef":b.polys,"transform":transform,"frameHex":hex(&b.frame),"tags":tags,"nativeBytesRemaining":0}));
    }
    let topology = topology(&report_rows)?;
    let report = json!({"schemaVersion":1,"complete":true,"experimental":true,"coordinateSystem":"UE source units","sourceSha256":source,"brushes":report_rows,"csgOrderVerified":false,"transformsVerified":false});
    let audit = json!({"complete":true,"sourceSha256":source,"version":123,"license":37,"brushes":audit_rows});
    let geometry = geometry(&report, None)?;
    let sha = hash(&geometry)?;
    let review = json!({"experimental":true,"transformsVerified":false,"csgOrderVerified":false,"policy":policy,"sourceSha256":source,"geometrySha256":sha,"origin":origin,"brushes":decisions});
    let (overlay, ops) = super::review::overlay(&report, &review, &sha)?;
    let roles = json!({"experimental":true,"geometrySha256":sha,"brushes":rows(&topology["rows"])?.iter().map(|r|json!({"ref":r["ref"],"classification":r["classification"],"role":null})).collect::<Vec<_>>()});
    Ok(Bundle {
        report,
        audit,
        geometry,
        review,
        overlay,
        ops,
        topology,
        roles,
    })
}

pub fn role_candidate(doc: &V, bytes: &[u8], ids: &[i32]) -> R<V> {
    geometry(doc, Some(bytes))?;
    let mut overrides = ids.iter().copied().collect::<HashSet<_>>();
    check(overrides.len() == ids.len(), "duplicate surface override")?;
    let mut result = vec![];
    for b in rows(&doc["brushes"])? {
        let forced = overrides.remove(&signed(&b["ref"])?);
        let mut r = json!({"ref":b["ref"],"role":if forced||rows(&b["polygons"])?.len()==1{"surface"}else{"solid"}});
        if forced {
            r["reason"] = json!("explicit experimental open surface override")
        }
        result.push(r)
    }
    check(overrides.is_empty(), "unknown surface override")?;
    Ok(
        json!({"experimental":true,"geometrySha256":hash(bytes)?,"policy":"polygon-count hypothesis; not verified UE brush semantics","brushes":result}),
    )
}
pub fn roles(doc: &V, bytes: &[u8], review: &V) -> R<Vec<u8>> {
    geometry(doc, Some(bytes))?;
    let bs = rows(&doc["brushes"])?;
    let decisions = rows(&review["brushes"])?;
    check(
        review["experimental"] == true
            && review["geometrySha256"] == hash(bytes)?
            && decisions.len() == bs.len(),
        "invalid role review",
    )?;
    bs.iter()
        .zip(decisions)
        .map(|(b, r)| {
            check(b["ref"] == r["ref"], "role identity mismatch")?;
            match r["role"].as_str() {
                Some("solid") => Ok(0),
                Some("surface") => Ok(1),
                _ => Err("unresolved role".into()),
            }
        })
        .collect()
}
#[test]
fn role_overrides_and_binding() {
    let doc = fixture();
    let b = geometry(&doc, None).unwrap();
    let mut review = role_candidate(&doc, &b, &[7]).unwrap();
    assert_eq!(roles(&doc, &b, &review).unwrap(), [1, 1]);
    assert!(role_candidate(&doc, &b, &[7, 7]).is_err());
    assert!(role_candidate(&doc, &b, &[9]).is_err());
    review["brushes"][0]["ref"] = json!(8);
    assert!(roles(&doc, &b, &review).is_err());
}
