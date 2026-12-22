//! Pinned BSP lightmap layouts. No time-of-day or mask polarity assumptions.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const SIZE: u32 = 512;

fn require(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or("inconsistent lightmap data")
}

fn mask(r: &mut Reader<'_>, width: u32, height: u32) -> Result<()> {
    let size = r.id(1 + (SIZE * SIZE / 8) as usize)?;
    r.take(size)?;
    let (w, h, stride) = (r.word()?, r.word()?, r.word()?);
    let (x, y, x1, y1) = (r.word()?, r.word()?, r.word()?, r.word()?);
    require(
        x <= x1
            && y <= y1
            && x1 < width
            && y1 < height
            && w == x1 + 1 - x
            && h == y1 + 1 - y
            && stride == w.div_ceil(8)
            && size == (stride * h) as usize,
    )
}

fn indices(r: &mut Reader<'_>, count: usize) -> Result<()> {
    require(r.compact()? == count as i32)?;
    for expected in 0..count {
        require(r.word()? == expected as u32)?;
    }
    Ok(())
}

fn mip(r: &mut Reader<'_>, end: usize, size: u32) -> Result<usize> {
    let stop = r.word()? as usize;
    let bytes = (size * size / 2) as usize;
    require(r.compact()? == bytes as i32)?;
    r.take(bytes)?;
    require(stop == end - r.data.len())?;
    stop.checked_sub(bytes).ok_or("invalid mip extent")
}

pub fn inspect_package(bytes: &[u8], region: &str) -> Result<String> {
    // Only these two original Level models have independently verified section ends.
    let (license, model, length, start, charts, surfaces) = match region {
        "17_22" => (37, "Model400", 2663180, 1120687, 764, 1067),
        "17_23" => (23, "Model5", 1351518, 21599, 1, 39),
        _ => return Err("unsupported BSP region"),
    };
    let p = parse(bytes)?;
    require(p.version == (123 | license << 16))?;
    let e = p
        .exports
        .iter()
        .find(|e| p.names[e.object.name] == model && e.size == length)
        .ok_or("missing level model")?;
    require(p.path(region, e.class)? == "Engine.Model")?;
    let end = e.offset as usize + e.size as usize;
    let mut r = Reader {
        data: bytes
            .get(e.offset as usize + start..end)
            .ok_or("invalid model extent")?,
    };
    let class = |id: i32| -> Result<String> {
        let obj = p
            .exports
            .get((id as usize).wrapping_sub(1))
            .ok_or("invalid lightmap reference")?;
        p.path(region, obj.class)
    };
    let mut keys = BTreeSet::new();
    let mut occupied = vec![false; (SIZE * SIZE) as usize];
    let mut output = String::from("{\"charts\":[");
    require(r.compact()? == charts as i32)?;
    let mut level = 0;
    for index in 0..charts {
        require(r.compact()? == 0)?;
        let surface = r.id(surfaces)?;
        let zone = r.id(64)?;
        require(keys.insert((surface, zone)))?;
        let mut rect = [0u32; 4];
        for value in &mut rect {
            *value = r.id(SIZE as usize + 1)? as u32;
            require(*value % 4 == 0)?;
        }
        let [x, y, w, h] = rect;
        require(w > 0 && h > 0 && x + w <= SIZE && y + h <= SIZE)?;
        for row in y..y + h {
            for col in x..x + w {
                require(!std::mem::replace(
                    &mut occupied[(row * SIZE + col) as usize],
                    true,
                ))?;
            }
        }
        let mut transform = [0f64; 25];
        for v in &mut transform {
            *v = f32::from_bits(r.word()?) as f64;
            require(v.is_finite())?;
        }
        require(transform[15] == 1.)?;
        let mut sun = 0;
        let mut lamps = BTreeMap::<i32, usize>::new();
        for _ in 0..r.id(4097)? {
            let source = r.compact()?;
            match class(source)?.as_str() {
                "Engine.NMovableSunLight" => sun += 1,
                "Engine.Light" => *lamps.entry(source).or_default() += 1,
                _ => return Err("invalid lightmap source"),
            }
            mask(&mut r, w, h)?;
        }
        let owner = r.compact()?;
        if index == 0 {
            level = owner;
            require(class(level)? == "Engine.Level")?;
        }
        require(owner == level)?;
        r.word()?;
        if index != 0 {
            output.push(',')
        }
        let counts: Vec<_> = lamps
            .into_iter()
            .map(|(id, count)| [id, count as i32])
            .collect();
        write!(output,"{{\"surface\":{surface},\"zone\":{zone},\"rect\":{rect:?},\"matrix\":{:?},\"sun\":{sun},\"lamps\":{counts:?}}}",&transform[..16]).unwrap();
    }
    require(r.compact()? == 1 && r.compact()? == 8)?;
    output.push_str("],\"variants\":[");
    for slot in 0..8 {
        require(r.compact()? == level)?;
        // Model5 records the index only for its first variant.
        indices(&mut r, if charts == 1 && slot != 0 { 0 } else { charts })?;
        r.take(12)?;
        let full = mip(&mut r, end, SIZE)?;
        let half = mip(&mut r, end, SIZE / 2)?;
        require(r.take(1)? == [3] && r.word()? == SIZE && r.word()? == SIZE)?;
        r.word()?;
        if slot != 0 {
            output.push(',')
        }
        write!(output, "[{full},{half}]").unwrap();
    }
    indices(&mut r, charts)?;
    require(r.data.is_empty())?;
    output.push_str("]}");
    Ok(output)
}

pub fn inspect(region: &str) -> io::Result<()> {
    let data = read_input()?;
    let report = inspect_package(&data, region).map_err(io::Error::other)?;
    io::stdout().lock().write_all(report.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_bounds_and_row_padding_are_exact() {
        let mut bytes = vec![4, 0, 0, 0, 0];
        for v in [9u32, 2, 2, 1, 1, 9, 2] {
            bytes.extend(v.to_le_bytes());
        }
        let check = |data: &[u8], w| mask(&mut Reader { data }, w, 3);
        assert!(check(&bytes, 10).is_ok());
        assert!(check(&bytes, 9).is_err());
        assert!(check(&bytes[..bytes.len() - 1], 10).is_err());
        bytes[13] = 1;
        assert!(check(&bytes, 10).is_err());
    }
    #[test]
    fn atlas_checks_absolute_end_and_index_order() {
        let mut data = [0u8; 13];
        data[0] = 113;
        data[4] = 8;
        assert_eq!(mip(&mut Reader { data: &data }, 113, 4), Ok(105));
        assert!(mip(&mut Reader { data: &data }, 114, 4).is_err());
        data[0] = 2;
        data[4] = 0;
        data[5] = 1;
        assert!(indices(&mut Reader { data: &data }, 2).is_ok());
        data[5] = 0;
        assert!(indices(&mut Reader { data: &data }, 2).is_err());
    }
}
