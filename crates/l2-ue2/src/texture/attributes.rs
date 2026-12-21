//! Read only the vertex streams of USX exports already matched to a compiled model.
use super::*;
fn streams(r: &mut Reader<'_>, n: usize) -> Result<(usize, usize)> {
    let bounds = r.take(25)?;
    r.take(16)?;
    let slots = r.compact()?;
    if !(1..=1024).contains(&slots) {
        return Err("invalid slots");
    }
    r.take(slots as usize * 14)?;
    if r.take(25)? != bounds || !(3..=65536).contains(&n) || r.compact()? != n as i32 {
        return Err("mesh layout mismatch");
    }
    r.take(24 * n + 4)?;
    let mut offsets = [0; 2];
    for offset in &mut offsets {
        let size = r.compact()?;
        if size != 0 && size != n as i32 {
            return Err("color count");
        }
        if size != 0 {
            *offset = r.data.len()
        }
        r.take(size as usize * 4 + 4)?;
    }
    let channels = r.compact()?;
    if !(1..=4).contains(&channels) {
        return Err("invalid UV stream count");
    }
    let mut partial = false;
    for channel in 0..channels {
        let size = r.compact()? as usize;
        if size == 0 || size > n || (channel == 0 && size != n) || (partial && size == n) {
            return Err("UV count mismatch");
        }
        partial = size < n;
        r.take(8 * size)?;
        if r.word()? != channel as u32 {
            return Err("wrong UV stream order");
        }
        r.take(4)?;
    }
    Ok((offsets[0], offsets[1]))
}

fn scan(stem: &str, size: usize, selection: &str) -> Result<String> {
    let (input, out) = (&mut io::stdin().lock(), &mut io::stdout().lock());
    let p = streamed(input, out, size)?;
    let mut rows = Vec::new();
    for pair in selection.split(',') {
        let (id, n) = pair.split_once(':').ok_or("selection")?;
        let id: i32 = id.parse().map_err(|_| "export id")?;
        let n: usize = n.parse().map_err(|_| "vertex count")?;
        if id <= 0 || rows.len() >= 1024 {
            return Err("export limit");
        }
        let e = p.exports.get(id as usize - 1).ok_or("missing export")?;
        let class = p.path(stem, e.class)?;
        let len = e.size as usize;
        if len == 0 || len > 32 * 1024 * 1024 {
            return Err("export size");
        }
        let bytes = request(input, out, e.offset as usize, len)?;
        let mut r = Reader { data: &bytes };
        let props = properties(&mut r, &p, false)?;
        if class == "Engine.Cubemap" && n == 0 {
            rows.push(format!(r#"{{"ref":{id},"faces":{:?}}}"#, props.faces));
        } else if class == "Engine.StaticMesh" && n > 0 {
            let (a, b) = streams(&mut r, n)?;
            if a == 0 || b == 0 {
                return Err("missing color streams");
            }
            let first = &bytes[len - a..][..4 * n];
            let second = &bytes[len - b..][..4 * n];
            if first
                .chunks_exact(4)
                .zip(second.chunks_exact(4))
                .any(|(x, y)| x[3] != y[3])
            {
                return Err("vertex alpha conflict");
            }
            let offset = e.offset as usize + len - a;
            rows.push(format!(
                r#"{{"ref":{id},"offset":{offset},"vertices":{n}}}"#
            ));
        } else {
            return Err("unexpected stream class");
        }
    }
    Ok(format!(r#"{{"objects":[{}]}}"#, rows.join(",")))
}
pub fn inspect(stem: &str, size: &str, selection: &str) -> io::Result<()> {
    let n = size.parse().map_err(|_| io::Error::other("size"))?;
    let s = scan(stem, n, selection).map_err(io::Error::other)?;
    writeln!(io::stdout().lock(), "{s}")
}
#[test]
fn check_stream_boundaries() {
    let mut b = vec![0; 41];
    b.push(1);
    b.extend([0; 39]);
    b.push(3);
    b.extend([0; 76]);
    for _ in 0..2 {
        b.push(3);
        b.extend([1; 16]);
    }
    b.extend([1, 3]);
    b.extend([0; 32]);
    assert!(streams(&mut Reader { data: &b }, 3).is_ok());
    assert!(streams(&mut Reader { data: &b }, 4).is_err());
    for len in 0..b.len() {
        assert!(streams(&mut Reader { data: &b[..len] }, 3).is_err());
    }
}
