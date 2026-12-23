//! L2PK v1: deterministic digest-prefix buckets and complete transport coverage.
use super::*;
use std::collections::{BTreeMap, HashMap};
const MAX: usize = 16 << 20;
const COUNT: usize = 4096;
fn emit(
    out: &Path,
    root: &Path,
    rows: Vec<&V>,
    depth: usize,
    limit: usize,
    packs: &mut Vec<V>,
) -> R<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let len = 16
        + rows
            .iter()
            .map(|r| 48 + r["bytes"].as_u64().unwrap() as usize)
            .sum::<usize>();
    if len > limit || rows.len() > COUNT {
        let mut buckets = BTreeMap::<u8, Vec<_>>::new();
        for row in rows {
            buckets
                .entry(
                    *field(row, "sha256")?
                        .as_bytes()
                        .get(depth)
                        .ok_or("pack split")?,
                )
                .or_default()
                .push(row)
        }
        for part in buckets.into_values() {
            emit(out, root, part, depth + 1, limit, packs)?
        }
        return Ok(());
    }
    let (buf, names) = encode(rows, |digest, size| {
        let path = blob(root, digest)?;
        safe(&path)?;
        ensure(fs::metadata(&path)?.len() == size, "Blob size mismatch")?;
        Ok(fs::read(path)?)
    })?;
    let id = hash(&buf)?;
    install(&out.join(format!("{id}.l2pack")), &buf, &id)?;
    packs.push(json!({"sha256":id,"bytes":buf.len(),"blobs":names}));
    Ok(())
}
pub(super) fn encode(
    mut rows: Vec<&V>,
    mut load: impl FnMut(&str, u64) -> R<Vec<u8>>,
) -> R<(Vec<u8>, Vec<String>)> {
    rows.sort_by_key(|r| r["sha256"].as_str().unwrap());
    let mut buf = b"L2PK\x01\0\0\0".to_vec();
    buf.extend((rows.len() as u32).to_le_bytes());
    buf.resize(16 + 48 * rows.len(), 0);
    let mut names = vec![];
    for (i, row) in rows.iter().enumerate() {
        let digest = field(row, "sha256")?;
        let size = integer(&row["bytes"])?;
        let data = load(digest, size)?;
        ensure(data.len() as u64 == size, "Blob size mismatch")?;
        ensure(hash(&data)? == digest, "Blob digest mismatch")?;
        let p = 16 + 48 * i;
        let offset = buf.len() as u64;
        buf[p..p + 32].copy_from_slice(&decode(digest, 32)?);
        buf[p + 32..p + 40].copy_from_slice(&offset.to_le_bytes());
        buf[p + 40..p + 48].copy_from_slice(&size.to_le_bytes());
        buf.extend(data);
        names.push(digest.to_owned());
    }
    Ok((buf, names))
}
pub fn compile(root: &Path, out: &Path, m: &V, max: usize, small: usize, report: bool) -> R<V> {
    ensure(
        (64..=MAX).contains(&max) && stored_content(m)? == m["contentVersion"],
        "Manifest version mismatch",
    )?;
    let mut index = HashMap::new();
    let mut groups = vec![];
    for row in list(&m["assets"])? {
        index.insert(field(row, "path")?, row);
    }
    if m["schema"] == 1 {
        for opt in [false, true] {
            groups.push(
                index
                    .keys()
                    .copied()
                    .filter(|p| {
                        (p.starts_with("world/prepared-v1/") || p.contains("/terrain/chunks/"))
                            == opt
                    })
                    .collect::<Vec<_>>(),
            )
        }
    } else {
        for required in [true, false] {
            for pkg in list(&m["packages"])?
                .iter()
                .filter(|p| p["required"] == required)
            {
                groups.push(
                    list(&pkg["paths"])?
                        .iter()
                        .map(|p| p.as_str().unwrap())
                        .collect(),
                )
            }
        }
    }
    let mut seen = HashSet::new();
    let mut loose = vec![];
    let mut packs = vec![];
    for mut group in groups {
        group.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let mut rows = vec![];
        for path in group {
            let row = index[path];
            let digest = field(row, "sha256")?;
            if !seen.insert(digest) {
                continue;
            }
            let len = row["bytes"].as_u64().unwrap() as usize;
            if len > small || len + 64 > max {
                loose.push(digest)
            } else {
                rows.push(row)
            }
        }
        emit(out, root, rows, 0, max, &mut packs)?;
    }
    loose.sort();
    let mut doc =
        json!({"schema":1,"contentVersion":m["contentVersion"],"packs":packs,"loose":loose});
    if report {
        let total = seen.len();
        let packed = total - loose.len();
        doc["metrics"] = json!({"uniqueBlobs":total,"packedBlobs":packed,"requestsBefore":total,"requestsAfter":packs.len()+loose.len(),"indexOverhead":16*packs.len()+48*packed,"packBytes":packs.iter().map(|p|p["bytes"].as_u64().unwrap()).sum::<u64>()});
        pretty(&out.join("transport.experimental.json"), &doc)?;
    }
    Ok(doc)
}

pub fn validate(m: &V, t: &V, mut fetch: impl FnMut(&V) -> R<Vec<u8>>) -> R<()> {
    index(m, t)?;
    let sizes = list(&m["assets"])?
        .iter()
        .map(|r| (r["sha256"].as_str().unwrap(), r["bytes"].as_u64().unwrap()))
        .collect::<HashMap<_, _>>();
    for p in list(&t["packs"])? {
        let names = list(&p["blobs"])?;
        let data = fetch(p)?;
        let mut offset = 16 + 48 * names.len();
        ensure(
            data.len() >= offset
                && data.len() <= MAX
                && data.starts_with(b"L2PK\x01\0\0\0")
                && data[8..12] == (names.len() as u32).to_le_bytes()
                && data[12..16] == [0; 4],
            "Pack header",
        )?;

        for (i, name) in names.iter().enumerate() {
            let id = name.as_str().ok_or("digest")?;
            let size = sizes[id];
            let at = 16 + 48 * i;
            ensure(
                data[at..at + 32] == decode(id, 32)?
                    && data[at + 32..at + 40] == (offset as u64).to_le_bytes()
                    && data[at + 40..at + 48] == size.to_le_bytes(),
                "Pack index",
            )?;
            let end = offset + size as usize;
            ensure(
                hash(data.get(offset..end).ok_or("Pack size")?)? == id,
                "Blob digest",
            )?;
            offset = end;
        }
        ensure(offset == data.len(), "Trailing pack data")?
    }
    Ok(())
}
pub(super) fn index(m: &V, t: &V) -> R<()> {
    ensure(
        t["schema"] == 1 && t["contentVersion"] == m["contentVersion"],
        "Invalid transport",
    )?;
    let mut sizes = HashMap::new();
    for a in list(&m["assets"])? {
        sizes.insert(field(a, "sha256")?, a["bytes"].as_u64().ok_or("size")?);
    }
    let mut unique = HashSet::new();
    for p in list(&t["packs"])? {
        let names = list(&p["blobs"])?;
        ensure(
            !names.is_empty()
                && names.len() <= COUNT
                && hex(field(p, "sha256")?, 64)
                && unique.insert(field(p, "sha256")?)
                && p["bytes"].as_u64().is_some_and(|n| n <= MAX as u64),
            "Invalid pack record",
        )?;
        let mut previous = "";
        let mut len = 16u64;
        for name in names {
            let id = name.as_str().ok_or("digest")?;
            let size = sizes.remove(id).ok_or("Invalid transport membership")?;
            len = len.checked_add(48 + size).ok_or("pack length")?;
            ensure(
                id > previous && len <= MAX as u64,
                "Invalid pack order or size",
            )?;
            previous = id;
        }
        ensure(p["bytes"] == len, "Pack size mismatch")?;
    }
    for id in list(&t["loose"])? {
        sizes
            .remove(id.as_str().ok_or("digest")?)
            .ok_or("Invalid loose blob")?;
    }
    ensure(sizes.is_empty(), "Incomplete transport coverage")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage_includes_each_distinct_digest_once() {
        let id = "a".repeat(64);
        let m = json!({"contentVersion":"v","assets":[{"sha256":id,"bytes":3},{"sha256":id,"bytes":3}]});
        let mut index = json!({"schema":1,"contentVersion":"v","packs":[],"loose":[id]});
        assert!(validate(&m, &index, |_| unreachable!()).is_ok());
        for loose in [json!([]), json!([id, id]), json!(["b".repeat(64)])] {
            index["loose"] = loose;
            assert!(validate(&m, &index, |_| unreachable!()).is_err());
        }
    }
}
