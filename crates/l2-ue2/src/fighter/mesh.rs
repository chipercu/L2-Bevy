use super::*;
pub struct Vertex {
    pub attributes: [f64; 8],
    pub joints: [usize; 4],
    pub weights: [f64; 4],
}
pub struct Level {
    pub indices: Vec<usize>,
    pub vertices: Vec<Vertex>,
    pub blended: usize,
    pub max_error: f64,
    pub used: Vec<usize>,
}
pub struct Header {
    pub bones: Vec<Bone>,
    pub reference: i32,
    pub scale: [f64; 3],
    pub origin: [f64; 3],
    pub rotation: [i32; 3],
}
pub struct Part {
    pub header: Header,
    pub levels: Vec<Level>,
}
pub(super) fn header(r: &mut Cursor) -> Result<Header> {
    check(r.name()? == "None", "mesh properties")?;
    r.skip(41)?;
    check(r.int()? == 5, "mesh version")?;
    r.skip(4)?;
    r.array(4)?;
    for _ in 0..r.count(8192)? {
        r.r.compact()?;
    }
    let scale = r.vec()?;
    let origin = r.vec()?;
    let rotation = [r.int()?, r.int()?, r.int()?];
    for width in [2, 8, 2, 10, 8] {
        r.array(width)?
    }
    r.skip(28)?;
    r.r.compact()?;
    r.skip(60)?;
    r.array(12)?;
    Ok(Header {
        scale,
        origin,
        rotation,
        bones: r.skeleton(true)?,
        reference: r.r.compact()?,
    })
}
pub(super) fn read(r: &mut Cursor) -> Result<Part> {
    let header = header(r)?;
    r.skip(4)?;
    for _ in 0..r.count(8192)? {
        r.array(2)?;
        r.skip(4)?;
    }
    r.array(4)?;
    let n = r.list(8192, |r| r.name())?.len();
    check(
        n == r.list(8192, |r| r.name())?.len() && n == r.count(8192)?,
        "alias count",
    )?;
    r.skip(n * 48)?;
    let levels = r.list(16, |r| level(r, header.bones.len()))?;
    check(!levels.is_empty(), "missing LOD")?;
    Ok(Part { header, levels })
}
fn level(r: &mut Cursor, bones: usize) -> Result<Level> {
    r.array(4)?;
    r.array(16)?;
    let n = r.int()? as usize;
    check((1..=65536).contains(&n), "vertex count")?;
    let sections = r.list(256, |r| {
        r.skip(14)?;
        let first = r.word()?;
        let faces = r.word()?;
        let palette = r.list(255, |r| {
            let bone = r.int()? as usize;
            check(bone < bones, "palette bone")?;
            Ok(bone)
        })?;
        Ok((first, faces, palette))
    })?;
    check(r.count(0)? == 0, "rigid sections unsupported")?;
    let indices = r.list(1_000_000, |r| r.word())?;
    let mut maps = vec![None; n];
    let mut cursor = 0;
    for (id, (first, faces, _)) in sections.iter().enumerate() {
        check(
            first * 3 == cursor && cursor + faces * 3 <= indices.len(),
            "face range",
        )?;
        for &v in &indices[cursor..cursor + 3 * faces] {
            check(
                v < n && maps[v].replace(id).is_none_or(|prev| prev == id),
                "vertex palette",
            )?;
        }
        cursor += 3 * faces;
    }
    check(cursor == indices.len(), "unused indices")?;
    r.skip(4)?;
    r.count(0)?;
    r.skip(16)?;
    r.count(0)?;
    for width in [8, 10, 8, 12] {
        let end = r.int()? as usize;
        r.array(width)?;
        check(end == r.pos(), "lazy array end")?;
    }
    r.skip(28)?;
    check(r.count(n)? == n, "soft stream size")?;
    let mut out = Level {
        indices,
        vertices: vec![],
        blended: 0,
        max_error: 0.,
        used: vec![],
    };
    for id in maps {
        let palette = &sections[id.ok_or("unreferenced vertex")?].2;
        vertex(r, palette, &mut out)?;
    }
    Ok(out)
}
fn vertex(r: &mut Cursor, palette: &[usize], out: &mut Level) -> Result<()> {
    let attributes = r.vec()?;
    let slots = r.r.take(4)?;
    let mut joints = [0; 4];
    let weights: [f64; 4] = r.vec()?;
    let mut active = 0;
    for (i, w) in weights.iter().enumerate() {
        check((0.0..=1.0).contains(w), "weight range")?;
        if *w > 0. {
            let id = *palette.get(slots[i] as usize).ok_or("invalid bone slot")?;
            joints[i] = id;
            active += 1;
            if !out.used.contains(&id) {
                out.used.push(id)
            }
        }
    }
    let sum = weights.iter().sum::<f64>();
    let err = (sum - 1.).abs();
    check(err <= 0.0001, "weight sum")?;
    out.max_error = out.max_error.max(err);
    out.blended += usize::from(active > 1);
    out.vertices.push(Vertex {
        attributes,
        joints,
        weights: weights.map(|w| w / sum),
    });
    Ok(())
}
#[test]
fn weight_sum_and_sentinel() {
    let mut b = [0; 52];
    b[32..36].copy_from_slice(&[1, 0, 255, 255]);
    b[36..40].copy_from_slice(&0.25f32.to_le_bytes());
    b[40..44].copy_from_slice(&0.75f32.to_le_bytes());
    let read = |b: &[u8]| {
        let mut o = Level {
            indices: vec![],
            vertices: vec![],
            used: vec![],
            max_error: 0.,
            blended: 0,
        };
        vertex(
            &mut Cursor {
                r: Reader::new(b),
                end: b.len(),
                names: &[],
            },
            &[5, 9],
            &mut o,
        )?;
        Ok::<_, &str>(o.used)
    };
    assert_eq!(read(&b).unwrap(), [9, 5]);
    b[32] = 255;
    assert!(read(&b).is_err());
    b[32] = 1;
    b[36..40].copy_from_slice(&0.4f32.to_le_bytes());
    assert!(read(&b).is_err());
    b[36..40].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(read(&b).is_err());
}
