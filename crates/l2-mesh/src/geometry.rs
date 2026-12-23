use l2_ue2::{Reader, mesh::Mesh};

type Result<T> = std::result::Result<T, &'static str>;

pub struct Section {
    pub first: usize,
    pub lo: usize,
    pub hi: usize,
    pub aux: usize,
    pub faces: usize,
    pub original: Option<[usize; 2]>,
}

pub struct Geometry {
    pub count: usize,
    pub indices: usize,
    pub channels: usize,
    pub sections: Vec<Section>,
    pub zero: Vec<usize>,
    pub opaque: usize,
    pub model_ref: i32,
    pub partial_uv: Vec<[usize; 2]>,
    pub generated: Vec<usize>,
    pub short_normals: Vec<usize>,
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

fn validate(sections: &mut [Section], indices: &[u8], count: usize) -> Result<()> {
    let mut offset = 0;
    for s in sections.iter_mut().filter(|s| s.faces != 0) {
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
            let ids: [usize; 3] = std::array::from_fn(|k| {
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
            offset += 3;
        }
        if (low, high) != (s.lo, s.hi) {
            // Known stale ranges exclude the highest referenced vertex.
            // Keep the original pair and trust only fully verified triangle spans.
            if s.lo > low || s.hi >= high || s.aux != s.faces {
                return Err("section extrema");
            }
            s.original = Some([s.lo, s.hi]);
            s.lo = low;
            s.hi = high;
        }
    }
    if offset * 2 != indices.len() {
        return Err("section coverage");
    }
    Ok(())
}

pub fn decode(mesh: &Mesh<'_>, base: usize) -> Result<Geometry> {
    inspect(mesh, base, None)
}
pub(crate) fn inspect(
    mesh: &Mesh<'_>,
    base: usize,
    mut audit: Option<&mut super::audit::Evidence>,
) -> Result<Geometry> {
    let mut invalid = Vec::new();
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
            original: None,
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
    let mut partial_uv = Vec::new();
    let mut prefix = None;
    for i in 0..channels {
        let n = r.compact()? as usize;
        if n == 0 || n > count || (i == 0 && n != count) {
            return Err("UV count");
        }
        let data = r.take(n * 8)?;
        if r.word()? as usize != i {
            return Err("UV channel");
        }
        if data.chunks_exact(4).any(|v| !float(v).is_finite()) {
            if audit.is_none() {
                return Err("non-finite UV");
            }
            invalid.push((i, data));
        }
        r.take(4)?;
        if n < count {
            if i == 1 {
                prefix = Some(data)
            }
            partial_uv.push([i, n]);
        } else if !partial_uv.is_empty() {
            return Err("non-contiguous UV channels");
        } else {
            uv.push(data);
        }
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
    let model_ref = r.compact()?;
    let mut short_normals = Vec::new();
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
        } else if length < 0.01 {
            short_normals.push(i);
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
    validate(&mut sections, faces, count)?;
    if let Some(out) = audit.take() {
        if !invalid.is_empty() {
            out.invalid = Some(super::audit::invalid(
                &invalid,
                channels,
                count,
                model_ref,
                stream,
                faces,
                &sections,
                &mesh.native[mesh.native.len() - r.remaining()..],
                base + mesh.native.len(),
            ));
            return Err("non-finite UV");
        }
        if !zero.is_empty() || !short_normals.is_empty() {
            out.normals = Some(super::audit::directions(
                stream,
                faces,
                &sections,
                &zero,
                &short_normals,
            ));
        }
    }
    let generated =
        super::normals::fill(&mut bin[12 * count..], stream, faces, &zero, &short_normals);
    bin.extend_from_slice(uv[0]);
    bin.extend_from_slice(faces);
    bin.resize(bin.len().next_multiple_of(4), 0);
    for channel in &uv[1..] {
        bin.extend_from_slice(channel);
    }
    let mut channels_out = uv.len();
    if let Some(prefix) = prefix {
        let offset = mesh.native.len() - r.remaining();
        if let Some(data) = crate::uv1::complete(
            &mesh.native[offset..],
            base + offset,
            stream,
            faces,
            &sections,
            channels,
            prefix,
        ) {
            bin.extend_from_slice(&data);
            channels_out += 1;
        }
    }
    let convert = |v: [f32; 3]| [0, 2, 1].map(|k| (f64::from(v[k]) / 100.) as f32);
    Ok(Geometry {
        count,
        indices,
        channels: channels_out,
        sections,
        zero,
        opaque: r.remaining(),
        model_ref,
        partial_uv,
        generated,
        short_normals,
        min: convert(min),
        max: convert(max),
        bin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use l2_ue2::mesh::Material;

    fn triangle() -> Vec<u8> {
        let mut b = Vec::new();
        for x in [0f32, 0., 0., 100., 200., 0.] {
            b.extend(x.to_le_bytes());
        }
        b.push(1);
        let bounds = b.clone();
        b.extend([0; 16]);
        b.push(1);
        b.extend([0; 4]);
        for v in [0u16, 0, 2, 0, 1] {
            b.extend(v.to_le_bytes());
        }
        b.extend(bounds);
        b.push(3);
        for (x, y) in [(0f32, 0f32), (100., 0.), (0., 200.)] {
            for f in [x, y, 0., 0., 0., 1.] {
                b.extend(f.to_le_bytes());
            }
        }
        b.extend([0; 14]);
        b.push(2);
        for channel in 0..2u32 {
            b.push(3);
            for uv in [0f32, 0., 1., 0., 0., 1.] {
                b.extend((uv + channel as f32).to_le_bytes());
            }
            b.extend(channel.to_le_bytes());
            b.extend([0; 4]);
        }
        b.push(3);
        b.extend([0, 0, 1, 0, 2, 0]);
        b.extend([0; 10]);
        b
    }

    fn read(native: &[u8]) -> Result<Geometry> {
        decode(
            &Mesh {
                path: "Test.Triangle".into(),
                slots: vec![Material {
                    reference: None,
                    path: None,
                }],
                size: native.len(),
                native,
            },
            0,
        )
    }

    #[test]
    fn preserves_winding_uv_alignment_and_opaque_tail() {
        let mut bytes = triangle();
        for end in 0..bytes.len() {
            assert!(read(&bytes[..end]).is_err());
        }
        bytes.extend([1, 2, 3]);
        let g = read(&bytes).unwrap();
        assert_eq!(g.max, [1., 0., 2.]);
        assert_eq!((g.channels, g.opaque, g.bin.len()), (2, 3, 128));
        assert_eq!(vector(&g.bin[36..]), [0., 1., 0.]);
        assert_eq!(&g.bin[96..104], &[0, 0, 1, 0, 2, 0, 0, 0]);
        assert_eq!(float(&g.bin[104..]), 1.);
    }

    #[test]
    fn stale_extrema_require_verified_indices_and_matching_counts() {
        let mut bytes = triangle();
        bytes[50] = 1;
        assert_eq!(read(&bytes).err(), Some("section extrema"));
        bytes[52] = 1;
        let g = read(&bytes).unwrap();
        assert_eq!(g.sections[0].original, Some([0, 1]));
        assert_eq!(g.sections[0].hi, 2);
        assert_eq!(g.bin, read(&triangle()).unwrap().bin);
        bytes[46] = 1;
        assert_eq!(read(&bytes).err(), Some("section range"));
    }

    #[test]
    fn only_incomplete_secondary_uv_can_be_omitted() {
        let mut bytes = triangle();
        bytes[202] = 2;
        bytes.drain(219..227);
        let g = read(&bytes).unwrap();
        assert_eq!(g.partial_uv, [[1, 2]]);
        assert_eq!(g.channels, 1);
        assert_eq!(g.bin, read(&triangle()).unwrap().bin[..104]);
        bytes[170..174].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(read(&bytes).err(), Some("non-finite UV"));
        bytes[169] = 2;
        assert_eq!(read(&bytes).err(), Some("UV count"));
    }

    #[test]
    fn zero_normals_use_faces_without_changing_indices() {
        let mut bytes = triangle();
        let vertex = 25 + 16 + 1 + 14 + 25 + 1;
        bytes[vertex + 12..vertex + 24].fill(0);
        let g = read(&bytes).unwrap();
        assert_eq!(g.generated, [0]);
        assert_eq!(vector(&g.bin[36..]), [0., -1., 0.]);
        let end = bytes.len();
        bytes[end - 14] = 0;
        assert!(read(&bytes).unwrap().generated.is_empty());
        bytes[end - 14] = 3;
        assert_eq!(read(&bytes).err(), Some("vertex index"));
    }
}
