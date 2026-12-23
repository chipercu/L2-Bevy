//! Stable field order preserves Content hashes across the exporter migration.
use super::geometry::Geometry;
use l2_ue2::{mesh::Mesh, quoted};
use std::fmt::Write;

fn bounds(v: [f32; 3]) -> String {
    // JSON.stringify expands f32 values to double before formatting.
    let values = v.map(|x| {
        let n = f64::from(x);
        if n == 0. {
            "0".to_owned()
        } else if n.abs() < 1e-6 {
            format!("{n:e}")
        } else if n.abs() >= 1e21 {
            format!("{n:e}").replace('e', "e+")
        } else {
            // Display picks the higher decimal for exact halfway cases.
            // At the shortest precision JSON.stringify selects the even one.
            let shortest = n.to_string();
            if let Some((_, tail)) = shortest.split_once('.') {
                format!("{:.*}", tail.len(), n)
            } else {
                shortest
            }
        }
    });
    format!("[{}]", values.join(","))
}

#[test]
fn bounds_use_even_decimal_ties_and_canonical_zero() {
    assert_eq!(bounds([-2.5772781, -0.0, 1.0]), "[-2.5772781372070312,0,1]");
}

fn view(start: usize, length: usize, target: usize) -> String {
    format!(r#"{{"buffer":0,"byteOffset":{start},"byteLength":{length},"target":{target}}}"#)
}

pub fn encode(
    file: &str,
    hash: &str,
    id: i32,
    mesh: &Mesh<'_>,
    g: Geometry,
) -> Result<Vec<u8>, &'static str> {
    let n = g.count;
    let mut views = vec![
        view(0, 12 * n, 34962),
        view(12 * n, 12 * n, 34962),
        view(24 * n, 8 * n, 34962),
        view(32 * n, 2 * g.indices, 34963),
    ];
    let mut accessors = Vec::new();
    let mut attributes = r#"{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2"#.to_owned();
    let extra = 32 * n + (2 * g.indices).next_multiple_of(4);
    for i in 0..2 + g.channels {
        let ty = if i < 2 { "VEC3" } else { "VEC2" };
        let range = if i == 0 {
            format!(r#","min":{},"max":{}"#, bounds(g.min), bounds(g.max))
        } else {
            String::new()
        };
        let index = if i < 3 {
            i
        } else {
            views.push(view(extra + (i - 3) * 8 * n, 8 * n, 34962));
            write!(attributes, r#","TEXCOORD_{}":{i}"#, i - 2).unwrap();
            i + 1
        };
        accessors.push(format!(
            r#"{{"type":"{ty}","bufferView":{index},"count":{n},"componentType":5126{range}}}"#
        ));
    }
    attributes.push('}');
    let mut materials = Vec::new();
    let mut primitives = Vec::new();
    let mut sections = Vec::new();
    for (slot, (s, link)) in g.sections.iter().zip(&mesh.slots).enumerate() {
        let reference = link
            .reference
            .map_or_else(|| "null".to_owned(), |r| r.to_string());
        let path = link
            .path
            .as_deref()
            .map_or_else(|| "null".to_owned(), quoted);
        let original = s.original.map_or_else(String::new, |[lo, hi]| {
            format!(r#","sourceBounds":[{lo},{hi}]"#)
        });
        sections.push(format!(r#"{{"slot":{slot},"material":{{"ref":{reference},"path":{path}}},"first":{},"lo":{},"hi":{},"aux":{},"faces":{}{original}}}"#, s.first,s.lo,s.hi,s.aux,s.faces));
        if s.faces == 0 {
            continue;
        }
        let indices = accessors.len();
        accessors.push(format!(
            r#"{{"bufferView":3,"byteOffset":{},"count":{},"componentType":5123,"type":"SCALAR"}}"#,
            2 * s.first,
            3 * s.faces
        ));
        let material = materials.len();
        let label = if link.path.is_some() {
            path
        } else {
            format!("\"Slot {slot}\"")
        };
        materials.push(format!(r#"{{"name":{label},"doubleSided":true,"pbrMetallicRoughness":{{"baseColorFactor":[0.56,0.58,0.6,1],"metallicFactor":0,"roughnessFactor":0.8}}}}"#));
        primitives.push(format!(r#"{{"attributes":{attributes},"indices":{indices},"material":{material},"extras":{{"sourceSlot":{slot}}}}}"#));
    }
    let name = quoted(&mesh.path);
    let source = format!(
        r#"{{"file":{},"packageHash":"{hash}","ref":{id},"path":{name},"classPath":"Engine.StaticMesh"}}"#,
        quoted(file)
    );
    let zeros = g
        .zero
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut notes = String::new();
    if g.model_ref != 0 {
        write!(notes, r#","modelRef":{}"#, g.model_ref).unwrap();
    }
    if !g.partial_uv.is_empty() {
        write!(notes, r#","partialUV":{:?}"#, g.partial_uv).unwrap();
    }
    if !g.generated.is_empty() {
        write!(notes, r#","faceNormals":{:?}"#, g.generated).unwrap();
    }
    if !g.short_normals.is_empty() {
        write!(notes, r#","shortNormals":{:?}"#, g.short_normals).unwrap();
    }
    let extras = format!(
        r#"{{"source":{source},"sections":[{}],"zeroNormals":[{zeros}],"renderEnd":{},"opaqueBytes":{}{notes}}}"#,
        sections.join(","),
        mesh.size - g.opaque,
        g.opaque
    );
    let mut json = r#"{"asset":{"version":"2.0","generator":"L2-Bevy Static Mesh 1"},"scene":0,"scenes":[{"nodes":[0]}],"#.to_owned();
    write!(json,r#""nodes":[{{"name":{name},"mesh":0}}],"meshes":[{{"name":{name},"primitives":[{}],"extras":{extras}}}],"#,primitives.join(",")).unwrap();
    write!(
        json,
        r#""buffers":[{{"byteLength":{}}}],"bufferViews":[{}],"accessors":[{}],"materials":[{}]}}"#,
        g.bin.len(),
        views.join(","),
        accessors.join(","),
        materials.join(",")
    )
    .unwrap();
    binary(&json, g.bin, 16 << 20)
}
pub fn binary(json: &str, bin: Vec<u8>, max: usize) -> Result<Vec<u8>, &'static str> {
    let size = json.len().next_multiple_of(4);
    let total = 28 + size + bin.len();
    if total > max || total > u32::MAX as usize || bin.len() % 4 != 0 {
        return Err("GLB size");
    }
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    for field in [2, total, size] {
        out.extend((field as u32).to_le_bytes());
    }
    out.extend(b"JSON");
    out.extend(json.as_bytes());
    out.resize(20 + size, b' ');
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    Ok(out)
}
