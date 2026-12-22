//! Rebuild derived mesh files directly from immutable Content GLBs.
use super::*;

pub(super) fn profile(data: &[u8], doc: &V, bin: &[u8], model: &V) -> R<()> {
    let n = number(&model["vertices"])?;
    let triangles = number(&model["triangles"])?;
    let uv = if model["uvSets"].is_null() {
        1
    } else {
        number(&model["uvSets"])?
    };
    if n > 65536
        || triangles > data.len() / 6
        || !(1..=4).contains(&uv)
        || data.len() != number(&model["bytes"])?
        || data.len() > 16 * 1024 * 1024
    {
        return Err("GLB size".into());
    }
    let count = triangles * 3;
    let start = n * 32 + count.div_ceil(2) * 4;
    let offset = data.len() - bin.len();
    let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    if word(0) != 0x46546c67
        || word(4) != 2
        || word(8) != data.len()
        || word(16) != 0x4e4f534a
        || offset % 4 != 0
        || word(offset - 4) != 0x004e4942
        || word(offset - 8) != bin.len()
    {
        return Err("GLB header".into());
    }
    let mesh = &doc["meshes"][0];
    let source = &mesh["extras"]["source"];
    let views = array(&doc["bufferViews"])?;
    let accessors = &doc["accessors"];
    if doc["asset"]["generator"] != "L2-Bevy Static Mesh 1"
        || array(&doc["meshes"])?.len() != 1
        || array(&doc["buffers"])?.len() != 1
        || !doc["buffers"][0]["uri"].is_null()
        || doc["buffers"][0]["byteLength"] != bin.len()
        || bin.len() != start + (uv - 1) * n * 8
        || views.len() != 3 + uv
        || ["packageHash", "ref", "path"]
            .iter()
            .any(|k| source[*k] != model[*k])
    {
        return Err("GLB profile".into());
    }
    let parts = array(&mesh["primitives"])?;
    for (i, v) in views.iter().enumerate() {
        let (off, len) = match i {
            0 => (0, n * 12),
            1 => (n * 12, n * 12),
            2 => (n * 24, n * 8),
            3 => (n * 32, count * 2),
            _ => (start + (i - 4) * 8 * n, 8 * n),
        };
        if v["buffer"] != 0 || v["byteOffset"] != off || v["byteLength"] != len {
            return Err("GLB view".into());
        }
        if i == 3 {
            continue;
        }
        let ix = if i < 3 { i } else { i - 1 };
        let a = &accessors[ix];
        if a["bufferView"] != i
            || a["count"] != n
            || a["componentType"] != 5126
            || a["type"] != if i < 2 { "VEC3" } else { "VEC2" }
        {
            return Err("GLB accessor".into());
        }
        let name = match i {
            0 => "POSITION".to_owned(),
            1 => "NORMAL".to_owned(),
            _ => format!("TEXCOORD_{}", ix - 2),
        };
        if parts.iter().any(|p| p["attributes"][&name] != ix) {
            return Err("GLB attribute".into());
        }
    }
    let mut end = 0;
    let mut iter = parts.iter();
    for (i, s) in array(&mesh["extras"]["sections"])?.iter().enumerate() {
        let faces = number(&s["faces"])?;
        if faces == 0 {
            continue;
        }
        let part = iter.next().ok_or("missing GLB primitive")?;
        let a = &accessors[number(&part["indices"])?];
        if faces > triangles
            || part["extras"]["sourceSlot"] != i
            || a["bufferView"] != 3
            || a["byteOffset"] != end * 2
            || a["componentType"] != 5123
            || a["type"] != "SCALAR"
            || a["count"] != faces * 3
        {
            return Err("GLB primitive".into());
        }
        end += faces * 3;
    }
    if end != count || iter.next().is_some() {
        return Err("GLB index count".into());
    }
    Ok(())
}

pub fn rebuild_assets(root: &Path, stage: &Path, input: impl Read) -> R<String> {
    use std::io::BufRead;
    let mut reader = std::io::BufReader::new(input);
    let mut rows = vec![];
    let mut ids = HashSet::new();
    loop {
        let mut line = vec![];
        let size = (&mut reader)
            .take(16 * 1024 * 1024)
            .read_until(b'\n', &mut line)?;
        if size == 0 {
            break;
        }
        if line.last() != Some(&b'\n') {
            return Err("invalid rebuild frame".into());
        }
        let a: V = serde_json::from_slice(&line)?;
        let id = text(&a["id"])?;
        if id.len() != 16
            || !id.bytes().all(|x| x.is_ascii_hexdigit())
            || !ids.insert(id.to_owned())
        {
            return Err("invalid AssetId".into());
        }
        let (folder, ext, bytes) = match text(&a["kind"])? {
            "mesh" => {
                let m = &a["model"];
                let digest = text(&m["digest"])?;
                if digest.len() != 64
                    || !digest.bytes().all(|x| x.is_ascii_hexdigit())
                    || m["assetId"] != id
                    || ["path", "ref", "packageHash"]
                        .iter()
                        .any(|k| a[*k] != m[*k])
                    || text(&a["path"])?.contains('\t')
                {
                    return Err("Неверная привязка GLB".into());
                }
                let path = root.join(format!("content/.registry/meshes/{digest}.glb"));
                ("meshes", "l2m", compile_glb(m, &a, &path)?)
            }
            "material" => {
                let raw = text(&a["descriptor"])?;
                let descriptor: V = serde_json::from_str(raw)?;
                if descriptor["schema"] != 1 || !descriptor["type"].is_string() {
                    return Err("invalid material".into());
                }
                ("materials", "json", raw.as_bytes().to_vec())
            }
            _ => return Err("unsupported rebuild kind".into()),
        };
        let sha = hash(&bytes)?;
        let file = format!("{folder}/{sha}.{ext}");
        l2_assets::store(stage, &root.join("assets").join(&file), &bytes, true)?;
        rows.push(json!([id,{"file":file,"sha256":sha,"bytes":bytes.len()}]));
    }
    Ok(serde_json::to_string(&rows)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_layout_and_source_slots() {
        let model =
            json!({"vertices":3,"triangles":1,"bytes":132,"path":"p.m","ref":1,"packageHash":"x"});
        let mut bytes = vec![0u8; 132];
        for (i, v) in [0x46546c67u32, 2, 132, 0, 0x4e4f534a, 104, 0x004e4942]
            .into_iter()
            .enumerate()
        {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        let mut doc = json!({
        "asset":{"generator":"L2-Bevy Static Mesh 1"},
        "buffers":[{"byteLength":104}],
        "meshes":[{"extras":{"source":model,"sections":[{"faces":0},{"faces":1}]},"primitives":[{"indices":3,"extras":{"sourceSlot":1},"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2}}]}],
        "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},{"buffer":0,"byteOffset":72,"byteLength":24},{"buffer":0,"byteOffset":96,"byteLength":6}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"},{"bufferView":3,"componentType":5123,"byteOffset":0,"count":3,"type":"SCALAR"}]
        });
        let valid = |doc: &V| profile(&bytes, doc, &bytes[28..], &model).is_ok();
        assert!(valid(&doc));
        doc["meshes"][0]["primitives"][0]["extras"]["sourceSlot"] = json!(0);
        assert!(!valid(&doc));
        doc["meshes"][0]["primitives"][0]["extras"]["sourceSlot"] = json!(1);
        doc["bufferViews"][2]["byteOffset"] = json!(74);
        assert!(!valid(&doc));
    }
    #[test]
    fn incomplete_row_cannot_publish() {
        let root = Path::new(".");
        assert!(rebuild_assets(root, root, &b"{}"[..]).is_err());
    }
}
