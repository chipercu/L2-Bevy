use super::{binary::Binary, *};
use l2_ue2::fighter::{Clip, Level, Motion};
use std::path::Path;

const PARTS: [(&str, &str); 7] = [
    ("m007_b", "MFighter/Boots/MFighter_m007_t90_b_ori"),
    ("m007_l", "MFighter/LowBody/MFighter_m007_t90_l_ori"),
    ("m007_u", "MFighter/UpBody/MFighter_m007_t90_u_ori"),
    ("m007_g", "MFighter/glove/MFighter_m007_t90_g_ori"),
    ("m000_f", "LineageFaceTex/MFighter/MFighter_m000_t00_f"),
    ("m000_m00_ah", "MFighter/Hair/MFighter_m000_t00_m00_ah_ori"),
    ("m000_m00_bh", "MFighter/Hair/MFighter_m000_t00_m00_bh"),
];
fn texture(root: &Path, path: &str) -> R<(Vec<u8>, bool, Option<f64>)> {
    let mut cutoff = None;
    if let Some(base) = path.strip_suffix("_ori") {
        let material = |key: &str| -> R<V> {
            let p = root.join(format!("Materials/{key}.material.json"));
            l2_assets::safe(&p)?;
            Ok(serde_json::from_slice(&std::fs::read(p)?)?)
        };
        let link = |v: &V, key: &str| {
            v["links"]
                .as_array()?
                .iter()
                .find(|l| l["property"] == key)?["path"]
                .as_str()
                .map(str::to_owned)
        };
        let surface = material(base)?;
        let target = link(&surface, "Material");
        let shader = if target == Some(format!("{}_sh", base.replace('/', "."))) {
            material(&format!("{base}_sh"))?
        } else {
            surface.clone()
        };
        check(
            link(&shader, "Diffuse").or(target) == Some(path.replace('/', ".")),
            "unexpected diffuse link",
        )?;
        if let Some(t) = surface["ir"]["tags"]
            .as_array()
            .and_then(|tags| tags.iter().find(|t| t["name"] == "AlphaRef"))
        {
            cutoff = Some(t["value"].as_f64().ok_or("invalid alpha")? / 255.);
        }
    }
    let file = root.join(format!("Textures/{path}.ktx2"));
    l2_assets::safe(&file)?;
    let data = std::fs::read(file)?;
    check(data.len() >= 28, "short texture")?;
    let w = u32::from_le_bytes(data[20..24].try_into()?);
    let h = u32::from_le_bytes(data[24..28].try_into()?);
    let levels = l2_textures::ktx2::read_rgba(&data, w as usize, h as usize)?;
    let rgba = levels
        .first()
        .ok_or("missing texture")?
        .get(..w as usize * h as usize * 4)
        .ok_or("truncated level")?;
    Ok((
        l2_textures::compressed_png(w, h, rgba)?,
        rgba.chunks_exact(4).any(|p| p[3] < 128),
        cutoff,
    ))
}
fn primitive(bin: &mut Binary, g: &Level, s: f64, sole: f64, index: usize) -> R<V> {
    let rows = || g.vertices.iter();
    let positions = rows()
        .map(|v| rig::translate(v.attributes[..3].try_into().unwrap(), s, sole))
        .collect::<Vec<_>>();
    let normals = rows()
        .map(|v| rig::normal(v.attributes[3..6].try_into().unwrap()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut score = 0.;
    let mut indices = g.indices.clone();
    for tri in indices.chunks_exact(3) {
        let a = tri[0];
        let delta =
            |i: usize| -> [f64; 3] { std::array::from_fn(|k| positions[i][k] - positions[a][k]) };
        let [x, y, z] = delta(tri[1]);
        let [u, v, w] = delta(tri[2]);
        let [i, j, k] = normals[a];
        score += (y * w - z * v) * i + (z * u - x * w) * j + (x * v - y * u) * k;
    }
    check(
        score.is_finite() && score.abs() > 1e-8,
        "degenerate surface",
    )?;
    if score < 0. {
        for tri in indices.chunks_exact_mut(3) {
            tri.swap(1, 2)
        }
    }
    let faces = bin.shorts(indices.into_iter().map(|id| [id]))?;
    let p = bin.floats(positions, true)?;
    let n = bin.floats(normals, false)?;
    let uv = bin.floats(rows().map(|v| [v.attributes[6], v.attributes[7]]), false)?;
    let joints = bin.shorts(rows().map(|v| v.joints))?;
    let weights = bin.floats(rows().map(|v| v.weights), false)?;
    Ok(
        json!({"material":index,"indices":faces,"attributes":{"POSITION":p,"NORMAL":n,"TEXCOORD_0":uv,"JOINTS_0":joints,"WEIGHTS_0":weights}}),
    )
}
fn clip(
    bin: &mut Binary,
    seq: &Clip,
    motion: Motion,
    map: &[usize],
    scale: f64,
    sole: f64,
    repeat: bool,
) -> R<V> {
    let mut samplers = vec![];
    let mut channels = vec![];
    for (node, &index) in map.iter().enumerate() {
        let t = &motion.tracks[index];
        let seconds = t
            .times
            .iter()
            .copied()
            .chain([seq.frames as f64])
            .map(|x| [x / seq.rate]);
        let input = bin.floats(seconds, true)?;
        let keys = || (0..t.times.len()).chain([if repeat { 0 } else { t.times.len() - 1 }]);
        let p = bin.floats(
            keys().map(|i| {
                rig::translate(
                    t.positions[if t.positions.len() == 1 { 0 } else { i }],
                    scale,
                    if node == 0 { sole } else { 0. },
                )
            }),
            false,
        )?;
        let q = bin.floats(
            keys()
                .map(|i| rig::orient(t.rotations[i], node))
                .collect::<Result<Vec<_>, _>>()?,
            false,
        )?;
        for (path, output) in [("translation", p), ("rotation", q)] {
            channels.push(json!({"sampler":samplers.len(),"target":{"node":node,"path":path}}));
            samplers.push(json!({"input":input,"output":output,"interpolation":"LINEAR"}));
        }
    }
    Ok(json!({"name":seq.name,"samplers":samplers,"channels":channels}))
}

pub fn build(data: &[u8], content: &Path) -> R<Vec<u8>> {
    let f = Fighter::new(data)?;
    let anim = f.animation("MFighter_anim")?;
    let parts = PARTS
        .iter()
        .map(|(id, _)| f.part(&format!("MFighter_{id}")))
        .collect::<Result<Vec<_>, _>>()?;
    let base = &parts[0].header;
    for p in &parts {
        check(
            (p.header.reference == 0 || p.header.reference == anim.reference)
                && hierarchy(base, &p.header)
                && delta(base, &p.header) < 0.02,
            "incompatible part",
        )?;
    }
    let bones = &base.bones;
    let map = rig::mapping(bones, &anim.bones, &f.part("MFighter_m000_h")?.header.bones)?;
    let h = &parts[2].header;
    let s = rig::scale(h)?;
    let sole = parts[0].levels[0]
        .vertices
        .iter()
        .map(|v| v.attributes[2])
        .fold(f64::INFINITY, f64::min);
    let mut bin = Binary::new();
    bin.doc["asset"]["extras"] = json!({"master":"MFighter_m007_u","scale":h.scale,"origin":h.origin,"rotation":h.rotation,"unitsPerSceneUnit":100,"soleZ":sole});
    let mut nodes = vec![];
    let mut poses: Vec<rig::Pose> = vec![];
    for (i, b) in bones.iter().enumerate() {
        let pose = rig::Pose {
            p: rig::translate(b.pose[4..].try_into()?, s, if i == 0 { sole } else { 0. }),
            q: rig::orient(b.pose[..4].try_into()?, i)?,
        };
        nodes.push(json!({"name":b.name,"translation":pose.p,"rotation":pose.q}));
        if i != 0 {
            let children = &mut nodes[b.parent]["children"];
            if children.is_null() {
                *children = json!([])
            }
            children.as_array_mut().unwrap().push(json!(i));
            poses.push(poses[b.parent].child(pose)?)
        } else {
            poses.push(pose)
        }
    }
    let body = nodes.len();
    nodes.push(json!({"name":"Body","skin":0,"mesh":0}));
    let bind = bin.floats(poses.into_iter().map(rig::Pose::inverse), false)?;
    bin.doc["nodes"] = V::Array(nodes);
    bin.doc["skins"] =
        json!([{"joints":(0..body).collect::<Vec<_>>(),"skeleton":0,"inverseBindMatrices":bind}]);
    let (mut images, mut textures, mut materials) = (vec![], vec![], vec![]);
    for (index, (name, path)) in PARTS.iter().enumerate() {
        let (image, mask, cutoff) = texture(content, path)?;
        images.push(json!({"mimeType":"image/png","bufferView":bin.view(&image)}));
        textures.push(json!({"source":index}));
        let mut m = json!({"name":name,"doubleSided":true,"alphaMode":if mask{"MASK"}else{"OPAQUE"},"pbrMetallicRoughness":{"baseColorTexture":{"index":index},"metallicFactor":0,"roughnessFactor":0.85}});
        if let Some(v) = cutoff {
            m["alphaCutoff"] = json!(v)
        }
        materials.push(m)
    }
    bin.doc["images"] = V::Array(images);
    bin.doc["textures"] = V::Array(textures);
    bin.doc["materials"] = V::Array(materials);
    let primitives = parts
        .iter()
        .enumerate()
        .map(|(i, p)| primitive(&mut bin, &p.levels[0], s, sole, i))
        .collect::<R<Vec<_>>>()?;
    bin.doc["meshes"] = json!([{"name":"MFighter","primitives":primitives}]);
    bin.doc["scenes"] = json!([{"nodes":[0,body]}]);
    bin.doc["scene"] = json!(0);
    let mut clips = vec![];
    for (i, action) in [
        "wait_Hand",
        "walk_Hand",
        "run_Hand",
        "Atk01_Hand",
        "CastMid",
    ]
    .into_iter()
    .enumerate()
    {
        let index = sequence(&anim, &format!("{action}_MFighter"))?;
        let seq = &anim.clips[index];
        check(seq.start == 0, "unsupported clip start")?;
        clips.push(clip(
            &mut bin,
            seq,
            f.motion(&anim, index)?,
            &map,
            s,
            sole,
            i < 3,
        )?);
    }
    bin.doc["animations"] = V::Array(clips);
    bin.finish()
}

#[test]
fn local_fighter_has_complete_skin_images_and_animation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/characters/MFighter.glb");
    if !path.try_exists().unwrap() {
        return;
    }
    let bytes = std::fs::read(path).unwrap();
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let d: V = serde_json::from_slice(&bytes[20..20 + n]).unwrap();
    let index = |v: &V| v.as_u64().unwrap() as usize;
    assert_eq!(index(&d["buffers"][0]["byteLength"]) + n + 28, bytes.len());
    assert_eq!(d["skins"][0]["joints"].as_array().unwrap().len(), 70);
    let parts = d["meshes"][0]["primitives"].as_array().unwrap();
    assert_eq!(parts.len(), 7);
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for part in parts {
        let a = &d["accessors"][index(&part["attributes"]["POSITION"])];
        lo = lo.min(a["min"][1].as_f64().unwrap());
        hi = hi.max(a["max"][1].as_f64().unwrap());
    }
    assert_eq!(lo, 0.);
    assert!((hi - 0.45913827).abs() < 1e-6);
    assert!((d["nodes"][0]["translation"][1].as_f64().unwrap() - 0.26).abs() < 0.002);
    let images = d["images"].as_array().unwrap();
    assert_eq!(images.len(), 7);
    for image in images {
        let offset = 28 + n + index(&d["bufferViews"][index(&image["bufferView"])]["byteOffset"]);
        assert_eq!(&bytes[offset + 1..offset + 4], b"PNG");
    }
    let clips = d["animations"].as_array().unwrap();
    assert_eq!(clips.len(), 5);
    for clip in clips {
        let mut targets = std::collections::HashSet::new();
        for ch in clip["channels"].as_array().unwrap() {
            let t = &ch["target"];
            assert!(targets.insert((index(&t["node"]), t["path"].as_str().unwrap())));
            let s = &clip["samplers"][index(&ch["sampler"])];
            let input = &d["accessors"][index(&s["input"])];
            let output = &d["accessors"][index(&s["output"])];
            assert_eq!(input["count"], output["count"]);
            assert!(input["max"][0].as_f64().unwrap() > 0.);
        }
        assert_eq!(targets.len(), 140);
    }
}
