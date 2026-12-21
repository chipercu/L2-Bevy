use l2_ue2::{Reader, mesh::Mesh};

type Result<T> = std::result::Result<T, &'static str>;

pub struct Section {
    pub first: usize,
    pub lo: usize,
    pub hi: usize,
    pub aux: usize,
    pub faces: usize,
}

pub struct Geometry {
    pub count: usize,
    pub indices: usize,
    pub channels: usize,
    pub sections: Vec<Section>,
    pub zero: Vec<usize>,
    pub opaque: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub bin: Vec<u8>,
}

fn short(r: &mut Reader<'_>) -> Result<usize> {
    Ok(u16::from_le_bytes(r.take(2)?.try_into().unwrap()) as usize)
}

fn float(bytes: &[u8]) -> f32 {
    f32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn vector(bytes: &[u8]) -> [f64; 3] {
    std::array::from_fn(|k| f64::from(float(&bytes[k * 4..])))
}

fn degenerate(stream: &[u8], ids: [usize; 3]) -> bool {
    let [a, b, c] = ids.map(|i| vector(&stream[24 * i..]));
    (0..3).all(|k| {
        let l = (k + 1) % 3;
        (b[k] - a[k]) * (c[l] - a[l]) == (c[k] - a[k]) * (b[l] - a[l])
    })
}

fn validate(sections: &[Section], indices: &[u8], stream: &[u8], zero: &[usize]) -> Result<()> {
    let count = stream.len() / 24;
    let mut offset = 0;
    for s in sections.iter().filter(|s| s.faces != 0) {
        if s.first != offset
            || s.hi >= count
            || s.lo > s.hi
            || offset + 3 * s.faces > indices.len() / 2
        {
            return Err("section range");
        }
        let mut low = count;
        let mut high = 0;
        for _ in 0..s.faces {
            let ids = std::array::from_fn(|k| {
                let i = 2 * (offset + k);
                u16::from_le_bytes([indices[i], indices[i + 1]]) as usize
            });
            for id in ids {
                if id >= count {
                    return Err("vertex index");
                }
                low = low.min(id);
                high = high.max(id);
            }
            if ids.iter().any(|id| zero.binary_search(id).is_ok()) && !degenerate(stream, ids) {
                return Err("zero normal on face");
            }
            offset += 3;
        }
        if (low, high) != (s.lo, s.hi) {
            return Err("section extrema");
        }
    }
    if offset * 2 != indices.len() {
        return Err("section coverage");
    }
    Ok(())
}

pub fn decode(mesh: &Mesh<'_>) -> Result<Geometry> {
    let mut r = Reader::new(mesh.native);
    let bounds = r.take(25)?;
    if bounds[24] != 1 {
        return Err("bounds");
    }
    r.take(16)?;
    if r.compact()? != mesh.slots.len() as i32 {
        return Err("section count");
    }
    let mut sections = Vec::new();
    for _ in &mesh.slots {
        if r.word()? != 0 {
            return Err("section mode");
        }
        sections.push(Section {
            first: short(&mut r)?,
            lo: short(&mut r)?,
            hi: short(&mut r)?,
            aux: short(&mut r)?,
            faces: short(&mut r)?,
        });
    }
    if bounds != r.take(25)? {
        return Err("repeated bounds");
    }
    let count = r.compact()? as usize;
    if !(3..=65536).contains(&count) {
        return Err("vertex count");
    }
    let stream = r.take(count * 24)?;
    r.take(4)?;
    for _ in 0..2 {
        let n = r.compact()? as usize;
        if n != 0 && n != count {
            return Err("color count");
        }
        r.take(n * 4 + 4)?;
    }
    let channels = r.compact()? as usize;
    if !(1..=4).contains(&channels) {
        return Err("UV layout");
    }
    let mut uv = Vec::new();
    for i in 0..channels {
        if r.compact()? != count as i32 {
            return Err("UV count");
        }
        let data = r.take(count * 8)?;
        if r.word()? as usize != i || data.chunks_exact(4).any(|v| !float(v).is_finite()) {
            return Err("UV channel");
        }
        r.take(4)?;
        uv.push(data);
    }
    let indices = r.compact()? as usize;
    if !(3..=3_000_000).contains(&indices) || !indices.is_multiple_of(3) {
        return Err("index count");
    }
    let faces = r.take(2 * indices)?;
    r.take(4)?;
    let secondary = r.compact()? as usize;
    if secondary > 6_000_000 {
        return Err("secondary count");
    }
    r.take(2 * secondary + 4)?;
    if r.compact()? != 0 {
        return Err("stream end");
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut zero = Vec::new();
    let mut bin = vec![0; 24 * count];
    for (i, v) in stream.chunks_exact(24).enumerate() {
        let p = vector(v);
        let normal = vector(&v[12..]);
        let length = normal.iter().map(|n| n * n).sum::<f64>().sqrt();
        if !p.iter().all(|n| n.is_finite()) || !length.is_finite() {
            return Err("attributes");
        }
        if length == 0.0 {
            zero.push(i);
        } else if (length - 1.0).abs() >= 0.001 {
            return Err("normal");
        }
        // UE centimetres to glTF metres. Swapping Y/Z already reverses winding.
        for (k, j) in [0, 2, 1].into_iter().enumerate() {
            min[j] = min[j].min(p[j] as f32);
            max[j] = max[j].max(p[j] as f32);
            let pos = 12 * i + 4 * k;
            bin[pos..pos + 4].copy_from_slice(&((p[j] / 100.) as f32).to_le_bytes());
            let n = if length == 0. {
                u8::from(k == 1) as f32
            } else {
                (normal[j] / length) as f32
            };
            let pos = pos + 12 * count;
            bin[pos..pos + 4].copy_from_slice(&n.to_le_bytes());
        }
    }
    for (k, v) in min.iter().chain(&max).enumerate() {
        if *v != float(&bounds[k * 4..]) {
            return Err("vertex bounds");
        }
    }
    validate(&sections, faces, stream, &zero)?;
    bin.extend_from_slice(uv[0]);
    bin.extend_from_slice(faces);
    bin.resize(bin.len().next_multiple_of(4), 0);
    for channel in &uv[1..] {
        bin.extend_from_slice(channel);
    }
    let convert = |v: [f32; 3]| [0, 2, 1].map(|k| (f64::from(v[k]) / 100.) as f32);
    Ok(Geometry {
        count,
        indices,
        channels,
        sections,
        zero,
        opaque: r.remaining(),
        min: convert(min),
        max: convert(max),
        bin,
    })
}
