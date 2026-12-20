//! Read only the serialized properties and mip data needed by the local inspector.
use super::*;

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn skip_string(&mut self) -> Result<()> {
        let n = self.compact()?;
        let bytes = n.unsigned_abs() as usize * if n < 0 { 2 } else { 1 };
        if bytes > 65536 {
            return Err("service string limit");
        }
        self.take(bytes)?;
        Ok(())
    }
}

#[path = "asset_animation.rs"]
pub mod animation;

#[path = "asset_attributes.rs"]
pub mod attributes;
#[derive(Default)]
struct Properties {
    billboard: Option<bool>,
    faces: [i32; 6],
    animation: animation::Animation,
    tags: material_ir::Tags,
    alpha_ref: Option<u8>,
    output_blending: Option<u8>,
    shader_two_sided: Option<bool>,
    alpha_test: Option<bool>,
    two_sided: Option<bool>,
    profile_ok: bool,
    format: Option<u8>,
    palette: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
    fields: Vec<String>,
    links: Vec<(String, i32)>,
}
pub(super) fn billboard(data: &[u8], p: &Package) -> Result<bool> {
    Ok(properties(&mut Reader { data }, p, false)?.billboard == Some(true))
}

fn properties(r: &mut Reader<'_>, p: &Package, material: bool) -> Result<Properties> {
    let mut props = Properties {
        profile_ok: true,
        ..Default::default()
    };
    let start = r.data.len();
    for _ in 0..4096 {
        if start - r.data.len() > 4 * 1024 * 1024 {
            return Err("property limit");
        }
        let name = &p.names[r.id(p.names.len())?];
        if name == "None" {
            return Ok(props);
        }
        let info = r.byte()?;
        let ty = info & 15;
        let code = (info >> 4) & 7;
        let flag = info & 128 != 0;
        let structure = if ty == 10 {
            Some(p.names[r.id(p.names.len())?].as_str())
        } else {
            None
        };
        let scalar = !material && matches!(name.as_str(), "Format" | "USize" | "VSize");
        if material && name.len() > 256 {
            return Err("property name limit");
        }
        if !material && name.eq_ignore_ascii_case("bUseBillBoard")
            && (ty != 3 || props.billboard.replace(flag).is_some())
        {
            return Err("invalid or repeated bUseBillBoard");
        }
        if ty == 3 {
            if scalar || code > 5 || (code == 5 && r.byte()? != 0) {
                return Err("invalid boolean tag");
            }
            if material
                || matches!(
                    name.as_str(),
                    "bAlphaTexture" | "bMasked" | "bTwoSided" | "bAlphaTest"
                )
            {
                props.tags.boolean(name, flag)?;
            }
            if material {
                props.profile_ok &= match name.as_str() {
                    "AlphaTest" => props.alpha_test.replace(flag).is_none(),
                    "TreatAsTwoSided" => props.two_sided.replace(flag).is_none(),
                    "TwoSided" => props.shader_two_sided.replace(flag).is_none(),
                    _ => false,
                };
                props
                    .fields
                    .push(format!(r#"{{"name":{},"value":{flag}}}"#, quoted(name)));
            }
            continue;
        }
        let size = match code {
            0..=4 => [1, 2, 4, 12, 16][code as usize],
            5 => r.byte()? as usize,
            6 => u16::from_le_bytes(r.take(2)?.try_into().unwrap()) as usize,
            _ => r.word()? as usize,
        };
        if size > 1024 * 1024 {
            return Err("property size limit");
        }
        let index = if flag { r.byte()? } else { 0 };
        if flag && (scalar || index >= 128) {
            return Err("unsupported property index");
        }
        let data = r.take(size)?;
        if !material && name == "Faces" && ty == 5 {
            let mut value = Reader { data };
            let face = props.faces.get_mut(index as usize).ok_or("face index")?;
            let id = value.compact()?;
            if *face != 0 || !value.data.is_empty() {
                return Err("duplicate or invalid face");
            }
            *face = id;
        }
        if !material {
            props.animation.field(name, ty, data, flag)?;
        }
        if (material && (ty != 5 || flag))
            || scalar
            || matches!(
                name.as_str(),
                "AlphaRef" | "UClamp" | "VClamp" | "UClampMode" | "VClampMode"
            )
        {
            props.tags.field(name, ty, structure, data, flag)?;
        }
        if material && ty != 5 {
            props.profile_ok &= ty == 1
                && !flag
                && size == 1
                && match name.as_str() {
                    "AlphaRef" => props.alpha_ref.replace(data[0]).is_none(),
                    "OutputBlending" => props.output_blending.replace(data[0]).is_none(),
                    "FrameBufferBlending" => !props.tags.duplicate,
                    _ => false,
                };
        } else if material && flag {
            props.profile_ok = false;
        }
        if scalar {
            let duplicate = match (name.as_str(), ty, size) {
                ("Format", 1, 1) => props.format.replace(data[0]).is_some(),
                ("USize", 2, 4) => props
                    .width
                    .replace(u32::from_le_bytes(data.try_into().unwrap()))
                    .is_some(),
                ("VSize", 2, 4) => props
                    .height
                    .replace(u32::from_le_bytes(data.try_into().unwrap()))
                    .is_some(),
                _ => return Err("invalid texture scalar"),
            };
            if duplicate {
                return Err("duplicate texture scalar");
            }
        } else if !material && name == "Palette" {
            let mut value = Reader { data };
            if ty != 5
                || flag
                || props.palette.replace(value.compact()?).is_some()
                || !value.data.is_empty()
            {
                return Err("invalid palette reference");
            }
        } else if material && ty == 5 && !flag {
            let mut value = Reader { data };
            let id = value.compact()?;
            if !value.data.is_empty()
                || (id > 0 && id as usize > p.exports.len())
                || (id < 0 && id.unsigned_abs() as usize > p.imports.len())
            {
                return Err("invalid material reference");
            }
            props.links.push((name.clone(), id));
            props
                .fields
                .push(format!(r#"{{"name":{},"ref":{id}}}"#, quoted(name)));
        }
    }
    Err("property count limit")
}

pub(super) fn node(
    data: &[u8],
    p: &Package,
    material: bool,
) -> Result<(material_ir::Tags, Vec<(String, i32)>)> {
    let props = properties(&mut Reader { data }, p, material)?;
    Ok((props.tags, props.links))
}

#[derive(Clone, Copy)]
enum Format {
    Indexed(i32),
    G16,
    Bgra8,
    Dxt1,
    Dxt3,
    Dxt5,
}
impl Format {
    fn name(self) -> &'static str {
        match self {
            Self::Indexed(_) => "P8",
            Self::G16 => "G16",
            Self::Bgra8 => "BGRA8",
            Self::Dxt1 => "DXT1",
            Self::Dxt3 => "DXT3",
            Self::Dxt5 => "DXT5",
        }
    }
    fn size(self, w: usize, h: usize) -> usize {
        match self {
            Self::Indexed(_) => w * h,
            Self::G16 => w * h * 2,
            Self::Bgra8 => w * h * 4,
            Self::Dxt1 => w.div_ceil(4) * h.div_ceil(4) * 8,
            _ => w.div_ceil(4) * h.div_ceil(4) * 16,
        }
    }
}
struct Mip<'a> {
    w: usize,
    h: usize,
    data: &'a [u8],
}
fn mips<'a>(
    mut r: Reader<'a>,
    version: u32,
    end: usize,
    props: Properties,
    fmt: Format,
) -> Result<Vec<Mip<'a>>> {
    // Embedded BGRA and DXT1 exports in 123/33 have a distinct fixed prefix. Only
    // accept the measured shape and validate the complete chain below.
    let embedded = version == (33 << 16 | 123)
        && matches!(fmt, Format::Bgra8 | Format::Dxt1)
        && r.data
            .get(4..1088)
            .is_some_and(|padding| padding.iter().all(|b| *b == 0))
        && r.data.get(1088).is_some_and(|v| (1..=16).contains(v));
    // Named 123/33, /35 and /36 resources have a NUL-
    // terminated name, followed by a counted string and a service word.
    let named = match version >> 16 {
        33 | 35 => Some(1067),
        36 => Some(1058),
        _ => None,
    };
    if embedded {
        r.take(1088)?;
    } else if let Some(start) = named.filter(|&start| {
        version & 65535 == 123
            && matches!(fmt, Format::G16 | Format::Indexed(_))
            && r.data
                .get(9..start)
                .is_some_and(|s| s.iter().all(|&x| x == 0))
    }) {
        r.take(start)?;
        let n = r.compact()?;
        if !(2..=256).contains(&n) {
            return Err("invalid service name");
        }
        let name = r.take(n as usize)?;
        if name.last() != Some(&0)
            || name[..name.len() - 1].contains(&0)
            || r.take(15)?.iter().any(|&x| x != 0)
        {
            return Err("invalid texture name slot");
        }
        r.skip_string()?;
        r.word()?;
    } else if matches!(version, 0x0013_007b | 0x0017_007b) {
        // 123/19 and 123/23 carry one opaque word. 123/12 has no prefix.
        r.word()?;
    } else if version >> 16 != 0 && version != (12 << 16 | 123) {
        let skip = match (version & 65535, version >> 16) {
            (123 | 125, _) | (126..=128, 39) => 36,
            (131 | 132, _) | (129, 39) | (130, 40) => 92,
            _ => return Err("unknown texture layout"),
        };
        r.take(skip)?;
        let count = r.compact()?;
        if !(0..=64).contains(&count) {
            return Err("service block limit");
        }
        for _ in 0..count {
            r.skip_string()?;
            for _ in 0..r.byte()? {
                r.skip_string()?;
            }
        }
        r.skip_string()?;
        r.word()?;
    }
    let count = r.compact()?;
    if !(1..=16).contains(&count) {
        return Err("mip count limit");
    }
    let mut levels: Vec<Mip<'a>> = Vec::new();
    for _ in 0..count {
        let stop = r.word()? as usize;
        let size = r.compact()? as usize;
        let data = r.take(size)?;
        if end - r.data.len() != stop {
            return Err("invalid mip extent");
        }
        let w = r.word()? as usize;
        let h = r.word()? as usize;
        let bits = r.take(2)?;
        if embedded
            && (!w.is_power_of_two()
                || !h.is_power_of_two()
                || bits != [w.ilog2() as u8, h.ilog2() as u8])
        {
            return Err("invalid embedded mip dimensions");
        }
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || data.len() != fmt.size(w, h) {
            return Err("invalid mip dimensions or length");
        }
        if let Some(prev) = levels.last() {
            if (w, h) != ((prev.w / 2).max(1), (prev.h / 2).max(1)) {
                return Err("invalid mip chain");
            }
        } else if props.width.is_some_and(|n| n as usize != w)
            || props.height.is_some_and(|n| n as usize != h)
        {
            return Err("dimension mismatch");
        }
        levels.push(Mip { w, h, data });
    }
    // Embedded rectangular DXT1 chains stop when the shorter side reaches
    // one. The regular KTX2 writer generates the remaining levels.
    let incomplete = embedded
        && levels.last().is_none_or(|m| match fmt {
            Format::Dxt1 => m.w.min(m.h) != 1,
            _ => m.w != 1 || m.h != 1,
        });
    if !r.data.is_empty() || incomplete {
        return Err("unexpected texture tail");
    }
    Ok(levels)
}

#[test]
fn named_data_maps_require_the_exact_extent_and_slot() {
    for (license, prefix) in [(33, 1067), (35, 1067), (36, 1058)] {
        let mut body = vec![0; prefix];
        body.extend([2, b'H', 0]);
        body.extend([0; 15]);
        body.extend([0; 5]);
        body.push(1);
        let stop = body.len() + 7;
        body.extend((stop as u32).to_le_bytes());
        body.extend([2, 49, 129]);
        body.extend(1u32.to_le_bytes());
        body.extend(1u32.to_le_bytes());
        body.extend([0, 0]);
        let parse = |data: &[u8]| {
            let chain = mips(
                Reader { data },
                (license << 16) | 123,
                data.len(),
                Properties::default(),
                Format::G16,
            )?;
            Ok::<_, &'static str>(chain[0].data.to_vec())
        };
        assert_eq!(parse(&body).unwrap(), [49, 129]);
        body[prefix + 3] = 1;
        assert!(parse(&body).is_err());
        body[prefix + 3] = 0;
        body[stop - 7] ^= 1;
        assert!(parse(&body).is_err());
    }
}

#[test]
fn indexed_pixels_preserve_rgba_and_require_palette() {
    let m = Mip {
        w: 2,
        h: 1,
        data: &[255, 1],
    };
    let mut table = [0; 1024];
    table[1020..].copy_from_slice(&[10, 20, 30, 100]);
    assert_eq!(
        m.rgba(Format::Indexed(1), Some(&table)).unwrap(),
        [10, 20, 30, 100, 0, 0, 0, 0]
    );
    assert!(m.rgba(Format::Indexed(1), None).is_err());
    assert!(texture_format(&Properties::default()).is_err());
}
#[test]
fn additional_versions_require_exact_mip_extents() {
    for (v, license, skip) in [
        (123, 12, 0),
        (123, 19, 4),
        (123, 23, 4),
        (126, 39, 42),
        (127, 39, 42),
        (128, 39, 42),
        (129, 39, 98),
        (130, 40, 98),
    ] {
        let mut b = vec![0; skip];
        b.push(1);
        b.extend(((skip + 10) as u32).to_le_bytes());
        b.extend([4, 0, 1, 2, 255]);
        b.extend(1u32.to_le_bytes());
        b.extend(1u32.to_le_bytes());
        b.extend([0, 0]);
        let valid = |d: &[u8]| {
            mips(
                Reader { data: d },
                (license << 16) | v,
                d.len(),
                Properties::default(),
                Format::Bgra8,
            )
            .is_ok()
        };
        assert!(valid(&b));
        b[skip + 1] += 1;
        assert!(!valid(&b));
    }
}
#[test]
fn embedded_dxt1_allows_the_measured_rectangular_end_only() {
    let mut bytes = vec![0; 1088];
    bytes.push(1);
    bytes.extend(1102u32.to_le_bytes());
    bytes.push(8);
    bytes.extend([0; 8]);
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(4u32.to_le_bytes());
    bytes.extend([0, 2]);
    let valid = |d: &[u8]| {
        mips(
            Reader { data: d },
            (33 << 16) | 123,
            d.len(),
            Properties::default(),
            Format::Dxt1,
        )
        .is_ok()
    };
    assert!(valid(&bytes));
    bytes[1102] = 2;
    bytes[1110] = 1;
    assert!(!valid(&bytes));
}
#[test]
fn embedded_mips_require_the_full_extent_and_dimensions() {
    let mut bytes = vec![0u8; 1088];
    bytes.push(1);
    bytes.extend(1098u32.to_le_bytes());
    bytes.extend([4, 3, 2, 1, 255]);
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(1u32.to_le_bytes());
    bytes.extend([0u8; 2]);
    let parse = |data: &[u8]| {
        mips(
            Reader { data },
            (33 << 16) | 123,
            data.len(),
            Properties {
                width: Some(1),
                height: Some(1),
                ..Default::default()
            },
            Format::Bgra8,
        )
        .map(|m| m.len())
    };
    assert_eq!(parse(&bytes), Ok(1));
    assert!(parse(&bytes[..1107]).is_err());
    bytes[1107] = 1;
    assert!(parse(&bytes).is_err());
    bytes[1107] = 0;
    bytes[1089] ^= 1;
    assert!(parse(&bytes).is_err());
    bytes[1089] ^= 1;
    bytes[1050] = 1;
    assert!(parse(&bytes).is_err());
}

fn rgb565(x: u16) -> [u8; 4] {
    let scale = |n: u16, d: u16| ((n * 255 + d / 2) / d) as u8;
    [
        scale(x >> 11, 31),
        scale((x >> 5) & 63, 63),
        scale(x & 31, 31),
        255,
    ]
}
fn mix(a: u8, b: u8, k: u16, d: u16) -> u8 {
    ((u16::from(a) * (d - k) + u16::from(b) * k) / d) as u8
}
fn decode_block(block: &[u8], fmt: Format) -> [[u8; 4]; 16] {
    let colors = &block[block.len() - 8..];
    let a = u16::from_le_bytes([colors[0], colors[1]]);
    let b = u16::from_le_bytes([colors[2], colors[3]]);
    let indices = u32::from_le_bytes(colors[4..].try_into().unwrap());
    let (first, second) = (rgb565(a), rgb565(b));
    let blend = |k, d| std::array::from_fn(|i| mix(first[i], second[i], k, d));
    let palette = if matches!(fmt, Format::Dxt1) && a <= b {
        [first, second, blend(1, 2), [0; 4]]
    } else {
        [first, second, blend(1, 3), blend(2, 3)]
    };
    let alpha = u64::from_le_bytes(block[..8].try_into().unwrap());
    std::array::from_fn(|j| {
        let mut pixel = palette[((indices >> (2 * j)) & 3) as usize];
        pixel[3] = match fmt {
            Format::Dxt3 => ((alpha >> (4 * j)) & 15) as u8 * 17,
            Format::Dxt5 => {
                let (lo, hi) = (block[0], block[1]);
                match (alpha >> (16 + 3 * j)) & 7 {
                    0 => lo,
                    1 => hi,
                    6 if lo <= hi => 0,
                    7 if lo <= hi => 255,
                    i => mix(lo, hi, i as u16 - 1, if lo > hi { 7 } else { 5 }),
                }
            }
            _ => pixel[3],
        };
        pixel
    })
}
impl Mip<'_> {
    fn rgba(&self, fmt: Format, palette: Option<&[u8; 1024]>) -> Result<Vec<u8>> {
        let Self { w, h, data } = *self;
        if w * h > 4096 * 4096 {
            return Err("preview pixel limit");
        }
        if matches!(fmt, Format::Indexed(_)) {
            let table = palette.ok_or("missing palette")?;
            let mut out = Vec::with_capacity(w * h * 4);
            for &index in data {
                let base = index as usize * 4;
                out.extend_from_slice(&table[base..base + 4]);
            }
            return Ok(out);
        }
        if matches!(fmt, Format::G16) {
            // Inspector only. The import stream keeps both bytes.
            return Ok(data
                .chunks_exact(2)
                .flat_map(|v| [v[1], v[1], v[1], 255])
                .collect());
        }
        if matches!(fmt, Format::Bgra8) {
            let mut pixels = data.to_vec();
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            return Ok(pixels);
        }
        let mut pixels = vec![0; w * h * 4];
        let cols = w.div_ceil(4);
        for (i, b) in data.chunks_exact(fmt.size(4, 4)).enumerate() {
            for (j, pixel) in decode_block(b, fmt).iter().enumerate() {
                let x = i % cols * 4 + j % 4;
                let y = i / cols * 4 + j / 4;
                if x < w && y < h {
                    let off = (y * w + x) * 4;
                    pixels[off..off + 4].copy_from_slice(pixel);
                }
            }
        }
        Ok(pixels)
    }
}

// The reference importer treats an absent Format as indexed only with a
// validated Engine.Palette. Do not infer a format from dimensions or byte length.
fn palette<'a>(
    fmt: Format,
    p: &Package,
    stem: &str,
    mut read: impl FnMut(usize, usize) -> Result<Cow<'a, [u8]>>,
) -> Result<Option<[u8; 1024]>> {
    let Format::Indexed(id) = fmt else {
        return Ok(None);
    };
    if id <= 0 {
        return Err("external palette requires batch source");
    }
    let e = p.exports.get(id as usize - 1).ok_or("unknown palette")?;
    if p.path(stem, e.class)? != "Engine.Palette" || e.size != 1027 {
        return Err("unsupported palette");
    }
    let data = read(e.offset as usize, e.size as usize)?;
    let mut r = Reader { data: &data };
    if p.names[r.id(p.names.len())?] != "None" || r.compact()? != 256 {
        return Err("palette layout");
    }
    Ok(Some(r.data.try_into().map_err(|_| "palette length")?))
}
fn texture_format(props: &Properties) -> Result<Format> {
    Ok(match props.format {
        None | Some(0) if props.palette.is_some_and(|id| id != 0) => {
            Format::Indexed(props.palette.unwrap())
        }
        Some(3) => Format::Dxt1,
        Some(5) => Format::Bgra8,
        Some(7) => Format::Dxt3,
        Some(8) => Format::Dxt5,
        Some(10) if props.palette.is_none() => Format::G16,
        _ => return Err("unsupported texture format"),
    })
}

// Only the explicitly serialized, single-texture foliage profile is supported.
// Inspector and registry can still read other materials without compiling them.
fn foliage(props: &Properties) -> Result<(i32, u8)> {
    if !props.profile_ok
        || props.shader_two_sided.is_some()
        || props.output_blending.is_some()
        || props.alpha_test != Some(true)
        || props.two_sided != Some(true)
        || props.links.len() != 2
    {
        return Err("unsupported shader settings");
    }
    let reference = |key: &str| {
        props
            .links
            .iter()
            .find(|(name, _)| name == key)
            .map(|v| v.1)
    };
    let diffuse = reference("Diffuse").ok_or("missing Diffuse")?;
    if diffuse == 0 || reference("Opacity") != Some(diffuse) {
        return Err("separate opacity unsupported");
    }
    Ok((diffuse, props.alpha_ref.ok_or("missing AlphaRef")?))
}

// Explicit editor approximations. Preserve the authored tags without assuming
// the numeric OutputBlending enum or an implicit alpha-test threshold.
fn final_blend(props: &Properties) -> Result<(i32, String)> {
    let [(name, texture)] = props.links.as_slice() else {
        return Err("unsupported final blend");
    };
    if name != "Material"
        || *texture == 0
        || !props.profile_ok
        || props.tags.duplicate
        || props.alpha_test.is_some()
        || props.alpha_ref.is_some()
        || props.two_sided.is_some()
        || props.output_blending.is_some()
    {
        return Err("unsupported final blend");
    }
    let (ordinal, mode) = match props.tags.frame {
        Some(0) => (0, "opaque"),
        Some(2) => (2, "alpha"),
        Some(8) => (8, "add"),
        _ => return Err("unsupported final blend"),
    };
    let sided = match props.shader_two_sided {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    };
    Ok((
        *texture,
        format!(r#""type":"finalBlend","frame":{ordinal},"mode":"{mode}","twoSided":{sided}"#),
    ))
}

#[test]
fn final_blend_does_not_assume_missing_state() {
    let mut p = Properties {
        profile_ok: true,
        links: vec![("Material".into(), 7)],
        ..Default::default()
    };
    assert!(final_blend(&p).is_err());
    p.tags.frame = Some(2);
    assert!(final_blend(&p).unwrap().1.contains("alpha"));
    p.tags.frame = Some(4);
    assert!(final_blend(&p).is_err());
}

fn shader_descriptor(props: &Properties) -> Result<(i32, String)> {
    if props.tags.frame.is_some() {
        return Err("unexpected frame state");
    }
    if props.alpha_test.is_some() || props.alpha_ref.is_some() || props.two_sided.is_some() {
        let (input, cutoff) = foliage(props)?;
        return Ok((
            input,
            format!(r#""type":"mask","alphaRef":{cutoff},"doubleSided":true"#),
        ));
    }
    let input = props
        .links
        .iter()
        .find(|(name, _)| name == "Diffuse")
        .ok_or("missing Diffuse")?
        .1;
    if !props.profile_ok
        || input == 0
        || props.links.iter().any(|(_, id)| *id != input)
        || !matches!(props.output_blending, None | Some(1))
    {
        return Err("unsupported shader settings");
    }
    let mut fields: Vec<_> = props.links.iter().map(|(n, _)| n.as_str()).collect();
    fields.sort_unstable();
    let kind = match fields.as_slice() {
        ["Diffuse"] => "diffusePreview",
        ["Diffuse", "Opacity"] => "opacityPreview",
        ["Diffuse", "SelfIllumination", "SelfIlluminationMask"] => "litDiffusePreview",
        _ => return Err("unsupported shader inputs"),
    };
    let blend = if props.output_blending.is_some() {
        "1"
    } else {
        "null"
    };
    let two = match props.shader_two_sided {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    };
    Ok((
        input,
        format!(r#""type":"{kind}","outputBlending":{blend},"twoSided":{two}"#),
    ))
}

#[test]
fn preview_profiles_require_one_shared_texture_and_known_tags() {
    let mut p = Properties {
        profile_ok: true,
        links: vec![("Diffuse".into(), 5)],
        output_blending: Some(1),
        shader_two_sided: Some(true),
        ..Default::default()
    };
    assert!(shader_descriptor(&p).unwrap().1.contains("diffusePreview"));
    p.links.push(("Opacity".into(), 5));
    assert!(shader_descriptor(&p).unwrap().1.contains("opacityPreview"));
    p.links[1].1 = 7;
    assert!(shader_descriptor(&p).is_err());
    p.links[1] = ("SelfIllumination".into(), 5);
    assert!(shader_descriptor(&p).is_err());
    p.links.push(("SelfIlluminationMask".into(), 5));
    assert!(
        shader_descriptor(&p)
            .unwrap()
            .1
            .contains("litDiffusePreview")
    );
    p.output_blending = Some(3);
    assert!(shader_descriptor(&p).is_err());
    p.output_blending = None;
    p.alpha_test = Some(true);
    assert!(shader_descriptor(&p).is_err());
}
#[path = "asset_batch.rs"]
pub mod batch;
#[path = "material_preview.rs"]
pub mod swatch;

// Preserve the verified colour layer of a richer shader. The descriptor names
// the approximation explicitly. Extra specular inputs remain in the source IR.
fn layer_descriptor(props: &Properties) -> Result<(i32, String)> {
    let mut slots = std::collections::BTreeMap::new();
    for (field, id) in &props.links {
        if *id == 0
            || !matches!(
                field.as_str(),
                "Diffuse"
                    | "Opacity"
                    | "Specular"
                    | "SpecularityMask"
                    | "SelfIllumination"
                    | "SelfIlluminationMask"
            )
            || slots.insert(field.as_str(), *id).is_some()
        {
            return Err("unsupported layer inputs");
        }
    }
    let input = *slots.get("Diffuse").ok_or("missing Diffuse")?;
    let opacity = slots.get("Opacity").copied();
    if !props.profile_ok
        || props.tags.duplicate
        || props.tags.frame.is_some()
        || opacity.is_some_and(|id| id != input)
        || props.alpha_ref.is_some()
    {
        return Err("unsupported layer settings");
    }
    let mode = match (props.output_blending, props.alpha_test, props.two_sided) {
        (None, Some(true), Some(true)) if opacity.is_some() && slots.len() == 2 => "cutout",
        (Some(1), None, None) => "cutout",
        (Some(3 | 5), None, None) if slots.len() == 1 => "glow",
        (None, None, None) if slots.contains_key("Specular") => {
            if opacity.is_some() {
                "blend"
            } else {
                "opaque"
            }
        }
        _ => return Err("unknown layer mode"),
    };
    Ok((input, format!(r#""type":"layerPreview","mode":"{mode}""#)))
}

#[test]
fn layer_never_uses_an_unrelated_opacity_or_unknown_state() {
    let mut p = Properties {
        profile_ok: true,
        alpha_test: Some(true),
        two_sided: Some(true),
        links: vec![("Diffuse".into(), 4), ("Opacity".into(), 4)],
        ..Default::default()
    };
    assert!(layer_descriptor(&p).unwrap().1.contains("cutout"));
    p.links[1].1 = 3;
    assert!(layer_descriptor(&p).is_err());
    p.links[1].1 = 4;
    p.output_blending = Some(4);
    assert!(layer_descriptor(&p).is_err());
    p.output_blending = None;
    p.links.push(("Diffuse".into(), 4));
    assert!(layer_descriptor(&p).is_err());
}

struct SurfaceRecord {
    header: String,
    input: Option<i32>,
    pixels: Vec<u8>,
}

#[path = "asset_plan.rs"]
pub mod plan;

fn source_levels<'a>(mut r: Reader<'a>, p: &Package, end: usize) -> Result<(Format, Vec<Mip<'a>>)> {
    let props = properties(&mut r, p, false)?;
    let fmt = texture_format(&props)?;
    let levels = mips(r, p.version, end, props, fmt)?;
    let top = &levels[0];
    if top.w.max(top.h) > 4096
        || top.w * top.h > 2048 * 2048
        || !top.w.is_power_of_two()
        || !top.h.is_power_of_two()
    {
        return Err("unsupported texture dimensions");
    }
    Ok((fmt, levels))
}

fn extract(bytes: &[u8], p: &Package, stem: &str, id: i32) -> Result<SurfaceRecord> {
    let e = p
        .exports
        .get(id.checked_sub(1).ok_or("invalid surface ref")? as usize)
        .ok_or("unknown surface")?;
    extract_object(
        &bytes[e.offset as usize..e.offset as usize + e.size as usize],
        p,
        stem,
        id,
        |fmt| {
            palette(fmt, p, stem, |start, n| {
                Ok(Cow::Borrowed(&bytes[start..start + n]))
            })
        },
    )
}
fn extract_object(
    bytes: &[u8],
    p: &Package,
    stem: &str,
    id: i32,
    table_for: impl FnOnce(Format) -> Result<Option<[u8; 1024]>>,
) -> Result<SurfaceRecord> {
    if id <= 0 {
        return Err("invalid surface ref");
    }
    let e = p.exports.get(id as usize - 1).ok_or("unknown surface")?;
    let class = p.path(stem, e.class)?;
    let path = quoted(&p.path(stem, id)?);
    let end = e.offset as usize + e.size as usize;
    if bytes.len() != e.size as usize {
        return Err("object size mismatch");
    }
    let mut r = Reader { data: bytes };
    match class.as_str() {
        "Engine.Shader" | "Engine.FinalBlend" => {
            let props = properties(&mut r, p, true)?;
            let (texture, descriptor) = if class == "Engine.FinalBlend" {
                final_blend(&props)?
            } else {
                shader_descriptor(&props).or_else(|_| layer_descriptor(&props))?
            };
            Ok(SurfaceRecord {
                header: format!(
                    r#"{{"ref":{id},"path":{path},{descriptor},"textureRef":{texture},"bytes":0}}"#
                ),
                input: Some(texture),
                pixels: vec![],
            })
        }
        "Engine.Texture" => {
            let (fmt, levels) = source_levels(r, p, end)?;
            let table = table_for(fmt)?;
            let top = &levels[0];
            let stride = if matches!(fmt, Format::G16) { 2 } else { 4 };
            let size = levels.iter().map(|m| m.w * m.h * stride).sum::<usize>();
            let mut pixels = Vec::with_capacity(size);
            for mip in &levels {
                if matches!(fmt, Format::G16) {
                    pixels.extend_from_slice(mip.data);
                } else {
                    pixels.extend_from_slice(&mip.rgba(fmt, table.as_ref())?);
                }
            }
            Ok(SurfaceRecord {
                header: format!(
                    r#"{{"ref":{id},"path":{path},"type":"texture","format":"{}","width":{},"height":{},"levels":{},"bytes":{size}}}"#,
                    fmt.name(),
                    top.w,
                    top.h,
                    levels.len()
                ),
                input: None,
                pixels,
            })
        }
        _ => Err("unsupported surface class"),
    }
}

fn surfaces(bytes: &[u8], stem: &str, ids: &[String], mut out: impl Write) -> Result<()> {
    if ids.is_empty() || ids.len() > 128 {
        return Err("surface count limit");
    }
    let p = parse(bytes)?;
    let mut budget = 64usize * 1024 * 1024;
    for text in ids {
        let id = text.parse().map_err(|_| "invalid surface ref")?;
        let record = extract(bytes, &p, stem, id)?;
        budget = budget
            .checked_sub(record.pixels.len())
            .ok_or("surface memory limit")?;
        writeln!(out, "{}", record.header).map_err(|_| "surface write failed")?;
        out.write_all(&record.pixels)
            .map_err(|_| "mip write failed")?;
    }
    Ok(())
}

pub fn export_surfaces(stem: &str, ids: &[String]) -> io::Result<()> {
    surfaces(&read_input()?, stem, ids, io::stdout().lock()).map_err(io::Error::other)
}

#[test]
fn mask_requires_explicit_two_sided_test_and_shared_input() {
    let mut p = Properties {
        profile_ok: true,
        alpha_test: Some(true),
        two_sided: Some(true),
        alpha_ref: Some(10),
        links: vec![("Opacity".into(), 33), ("Diffuse".into(), 33)],
        ..Default::default()
    };
    assert_eq!(foliage(&p).unwrap(), (33, 10));
    p.links[0].1 = 34;
    assert!(foliage(&p).is_err());
    p.links[0].1 = 33;
    p.alpha_test = None;
    assert!(foliage(&p).is_err());
    p.alpha_test = Some(true);
    p.alpha_ref = None;
    assert!(foliage(&p).is_err());
}

fn preview(bytes: &[u8], stem: &str, id: usize, level: usize) -> Result<(String, Vec<u8>)> {
    let p = parse(bytes)?;
    let e = id
        .checked_sub(1)
        .and_then(|i| p.exports.get(i))
        .ok_or("invalid export")?;
    let class = p.path(stem, e.class)?;
    let material = match class.as_str() {
        "Engine.Texture" => false,
        _ if material_ir::is_material(&class) => true,
        _ => return Err("unsupported class"),
    };
    let end = e.offset as usize + e.size as usize;
    let mut r = Reader {
        data: &bytes[e.offset as usize..end],
    };
    let props = properties(&mut r, &p, material)?;
    let path = quoted(&p.path(stem, id as i32)?);
    if material {
        if level != 0 {
            return Err("material has no mip");
        }
        let fields = props.fields.join(",");
        return Ok((
            format!(r#"{{"path":{path},"fields":[{fields}]}}"#),
            Vec::new(),
        ));
    }
    let fmt = texture_format(&props)?;
    let table = palette(fmt, &p, stem, |start, n| {
        Ok(Cow::Borrowed(&bytes[start..start + n]))
    })?;
    let levels = mips(r, p.version, end, props, fmt)?;
    let mip = levels.get(level).ok_or("invalid mip level")?;
    let header = format!(
        r#"{{"path":{path},"format":"{}","width":{},"height":{},"levels":{},"level":{level}}}"#,
        fmt.name(),
        mip.w,
        mip.h,
        levels.len()
    );
    Ok((header, mip.rgba(fmt, table.as_ref())?))
}

// A single JSON line, followed by tightly packed RGBA8 pixels only for textures.
pub fn inspect(stem: &str, id: &str, level: &str) -> io::Result<()> {
    let number = |s: &str| s.parse::<usize>().map_err(io::Error::other);
    let bytes = read_input()?;
    let (header, pixels) =
        preview(&bytes, stem, number(id)?, number(level)?).map_err(io::Error::other)?;
    let mut out = io::stdout().lock();
    writeln!(out, "{header}")?;
    out.write_all(&pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alpha_and_color_modes() {
        let mut block = [0u8; 16];
        block[12] = 0b1110_0100;
        block[10..12].copy_from_slice(&0xf800u16.to_le_bytes());
        let pixels = decode_block(&block[8..], Format::Dxt1);
        assert_eq!(pixels[2], [127, 0, 0, 255]);
        assert_eq!(pixels[3], [0; 4]);
        block[1] = 0x53;
        assert_eq!(decode_block(&block, Format::Dxt3)[3], [170, 0, 0, 85]);
        block[2] = 6 | (7 << 3);
        let pixels = decode_block(&block, Format::Dxt5);
        assert_eq!((pixels[0][3], pixels[1][3]), (0, 255));
        block[0] = 255;
        block[1] = 0;
        assert_eq!(decode_block(&block, Format::Dxt5)[1][3], 36);
    }
    #[test]
    fn bounded_mip_chain() {
        let mut buf = vec![
            1, 10, 0, 0, 0, 4, 3, 2, 1, 255, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0,
        ];
        fn parse(data: &[u8]) -> Result<Vec<Mip<'_>>> {
            mips(
                Reader { data },
                123,
                20,
                Properties::default(),
                Format::Bgra8,
            )
        }
        assert_eq!(
            parse(&buf).unwrap()[0].rgba(Format::Bgra8, None).unwrap(),
            [1, 2, 3, 255]
        );
        for n in 0..buf.len() {
            assert!(parse(&buf[..n]).is_err());
        }
        buf[1] = 11;
        assert!(parse(&buf).is_err());
        buf[1] = 10;
        buf[10] = 2;
        assert!(parse(&buf).is_err());
    }
    #[test]
    fn reject_duplicate_format_and_invalid_links() {
        let p = Package {
            version: 123,
            flags: 0,
            names: vec!["None".into(), "Format".into(), "Diffuse".into()],
            imports: vec![],
            exports: vec![],
        };
        assert!(
            properties(
                &mut Reader {
                    data: &[1, 1, 5, 1, 1, 3, 0]
                },
                &p,
                false
            )
            .is_err()
        );
        assert!(
            properties(
                &mut Reader {
                    data: &[2, 5, 1, 0]
                },
                &p,
                true
            )
            .is_err()
        );
        assert!(
            properties(
                &mut Reader {
                    data: &[2, 5, 0, 0]
                },
                &p,
                true
            )
            .is_ok()
        );
    }
}
