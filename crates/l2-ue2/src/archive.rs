//! Archive exports keep the original extractor's signed flags and unqualified object paths.
use super::*;

pub fn object_name(p: &Package, mut id: i32) -> String {
    let mut parts = Vec::new();
    for _ in 0..=16 {
        let object = match id.cmp(&0) {
            std::cmp::Ordering::Equal => break,
            std::cmp::Ordering::Less => p
                .imports
                .get(id.unsigned_abs() as usize - 1)
                .map(|row| &row.object),
            std::cmp::Ordering::Greater => p.exports.get(id as usize - 1).map(|row| &row.object),
        };
        let Some(row) = object else { break };
        parts.push(p.names[row.name].as_str());
        id = row.outer;
    }
    parts.reverse();
    parts.join(".")
}
pub fn tables(data: &[u8]) -> Result<String> {
    let p = parse(data)?;
    let mut out = String::from(r#"{"names":["#);
    for (i, name) in p.names.iter().enumerate() {
        if i > 0 {
            out.push(',')
        }
        out.push_str(&quoted(name));
        if out.len() > OUTPUT_LIMIT {
            return Err("archive name limit");
        }
    }
    out.push_str(r#"],"imports":["#);
    for (i, row) in p.imports.iter().enumerate() {
        if i > 0 {
            out.push(',')
        }
        write!(
            out,
            r#"{{"classPackage":{},"className":{},"packageRef":{},"name":{}}}"#,
            row.package, row.class, row.object.outer, row.object.name
        )
        .unwrap();
        if out.len() > OUTPUT_LIMIT {
            return Err("archive import limit");
        }
    }
    out.push_str(r#"],"exports":["#);
    for (i, row) in p.exports.iter().enumerate() {
        if i > 0 {
            out.push(',')
        }
        write!(out,concat!(r#"{{"classRef":{},"superRef":{},"packageRef":{},"name":{},"flags":{},"size":{},"dataOffset":{},"#,
 r#""index":{},"nameText":{},"className":{}}}"#),row.class,row.base,row.object.outer,row.object.name,row.flags as i32,row.size,row.offset,i+1,quoted(&p.names[row.object.name]),quoted(&object_name(&p,row.class))).unwrap();
        if out.len() > OUTPUT_LIMIT {
            return Err("archive export limit");
        }
    }
    out.push_str("]}");
    Ok(out)
}
#[test]
fn raw_tables_reject_truncation() {
    let mut data = vec![0; 36];
    data[..4].copy_from_slice(&0x9e2a83c1u32.to_le_bytes());
    data[4] = 123;
    assert_eq!(
        tables(&data).unwrap(),
        r#"{"names":[],"imports":[],"exports":[]}"#
    );
    data[12] = 1;
    assert!(tables(&data).is_err());
}

pub fn roots(data: &[u8]) -> Result<Vec<String>> {
    let p = parse(data)?;
    let mut roots = p
        .imports
        .iter()
        .filter(|i| i.object.outer == 0)
        .map(|i| p.names[i.object.name].as_str())
        .collect::<Vec<_>>();
    roots.sort_unstable_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    roots.dedup();
    Ok(roots.into_iter().map(str::to_owned).collect())
}
