//! Bounded actor state frame and tagged properties shared by terrain and lights.
use super::{Export, Package, Reader, Result};

pub(super) fn body<'a>(data: &'a [u8], e: &Export) -> Result<&'a [u8]> {
    data.get(e.offset as usize..)
        .and_then(|b| b.get(..e.size as usize))
        .ok_or("invalid actor export extent")
}

pub struct Tag<'a, 'p> {
    pub info: u8,
    pub offset: usize,
    pub index: Option<u8>,
    pub ty: u8,
    pub flag: bool,
    pub structure: Option<&'p str>,
    pub data: &'a [u8],
}

pub(super) fn frame<'a>(mut r: Reader<'a>) -> Result<Reader<'a>> {
    r.compact()?;
    r.compact()?;
    r.take(12)?;
    r.compact()?;
    Ok(r)
}

pub(super) fn fields<'a, 'p>(
    r: Reader<'a>,
    p: &'p Package,
    visit: impl FnMut(&str, Tag<'a, 'p>) -> Result<()>,
) -> Result<&'a [u8]> {
    tags(r, p, false, visit)
}

pub(super) fn tags<'a, 'p>(
    r: Reader<'a>,
    p: &'p Package,
    mesh: bool,
    visit: impl FnMut(&str, Tag<'a, 'p>) -> Result<()>,
) -> Result<&'a [u8]> {
    named_tags(r, &p.names, mesh, visit)
}

pub(super) fn named_tags<'a, 'p>(
    mut r: Reader<'a>,
    names: &'p [String],
    mesh: bool,
    mut visit: impl FnMut(&str, Tag<'a, 'p>) -> Result<()>,
) -> Result<&'a [u8]> {
    let start = r.remaining();
    for _ in 0..4096 {
        let offset = start - r.remaining();
        let name = names[r.id(names.len())?].as_str();
        if name == "None" {
            return Ok(r.data);
        }
        let tag = r.take(1)?[0];
        let ty = tag & 15;
        let structure = if ty == 10 {
            Some(names[r.id(names.len())?].as_str())
        } else {
            None
        };
        let code = (tag >> 4) & 7;
        let size = match code {
            0..=4 if mesh && ty == 3 => 0,
            n @ 0..=4 => [1, 2, 4, 12, 16][n as usize],
            5 => r.take(1)?[0] as usize,
            6 => u16::from_le_bytes(r.take(2)?.try_into().unwrap()) as usize,
            _ => r.word()? as usize,
        };
        let mut array_index = None;
        if ty != 3 && tag & 128 != 0 {
            let index = r.take(1)?[0];
            array_index = Some(index);
            if mesh && index >= 128 {
                return Err("extended mesh property index");
            }
        }
        if mesh && (size > 1024 * 1024 || (ty == 3 && (code > 5 || size != 0))) {
            return Err("invalid mesh property size");
        }
        let data = r.take(size)?;
        if mesh && start - r.remaining() > 4 * 1024 * 1024 {
            return Err("mesh property block limit");
        }
        visit(
            name,
            Tag {
                info: tag,
                offset,
                index: array_index,
                ty,
                flag: tag & 128 != 0,
                structure,
                data,
            },
        )?;
    }
    Err("actor property limit")
}
