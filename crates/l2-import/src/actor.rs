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

/// Tagged defaults in Salvation's LineageWarrior classes. Fail closed on
/// different UClass metadata instead of searching arbitrary script bytes.
pub fn warrior_defaults<'a, 'p>(
    data: &'a [u8],
    p: &'p Package,
    e: &Export,
    visit: impl FnMut(&str, Tag<'a, 'p>) -> Result<()>,
) -> Result<()> {
    if p.version != 0x0028_0084 || e.class != 0 {
        return Err("unsupported Salvation class");
    }
    let bytes = body(data, e)?;
    let suffix: &[u8] = match p.path("", e.base)?.as_str() {
        "LineagePawn" => &[78, 3, 2, 3, 4, 134, 5, 0],
        "Engine.PawnSheathingMgr" => &[97, 3, 2, 3, 4, 134, 46, 0],
        _ => return Err("unexpected warrior parent"),
    };
    let start = [87usize, 89]
        .into_iter()
        .find(|&n| bytes.get(n - 8..n) == Some(suffix))
        .ok_or("unknown warrior class header")?;
    let rest = tags(Reader::new(&bytes[start..]), p, true, visit)?;
    if !rest.is_empty() {
        return Err("trailing warrior defaults");
    }
    Ok(())
}
/// Read bounded tagged properties of plain UE2 object exports (not actors with a state frame).
pub fn properties<'a, 'p>(
    data: &'a [u8],
    p: &'p Package,
    e: &Export,
    visit: impl FnMut(&str, Tag<'a, 'p>) -> Result<()>,
) -> Result<&'a [u8]> {
    tags(Reader::new(body(data, e)?), p, true, visit)
}
