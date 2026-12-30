//! UE2 table and reference validation adapted from L2-Bevy l2-ue2 (MIT, 7d650779).
type Result<T> = std::result::Result<T, &'static str>;
const LIMIT: usize = 512 * 1024 * 1024;
#[path = "sound.rs"]
pub mod sound;
const HEADER: usize = 36;

pub struct Reader<'a> {
    data: &'a [u8],
}
impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }
    pub fn remaining(&self) -> usize {
        self.data.len()
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (value, rest) = self
            .data
            .split_at_checked(n)
            .ok_or("truncated package table")?;
        self.data = rest;
        Ok(value)
    }
    pub fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn peek_byte(&self) -> Option<u8> {
        self.data.first().copied()
    }
    pub fn compact(&mut self) -> Result<i32> {
        let first = self.take(1)?[0];
        let mut magnitude = i64::from(first & 63);
        if first & 64 != 0 {
            for i in 0..4 {
                let b = self.take(1)?[0];
                if i == 3 && b & 224 != 0 {
                    return Err("invalid compact index");
                }
                magnitude |= i64::from(b & 127) << (6 + 7 * i);
                if b & 128 == 0 {
                    break;
                }
            }
        }
        i32::try_from(if first & 128 != 0 {
            -magnitude
        } else {
            magnitude
        })
        .map_err(|_| "compact index overflow")
    }
    fn name(&mut self) -> Result<String> {
        let len = self.compact()?;
        let unit = if len < 0 { 2 } else { 1 };
        let n = len.unsigned_abs() as usize;
        if n == 0 || n > 65536 / unit {
            return Err("invalid name length");
        }
        let raw = self.take(n * unit)?;
        let (bytes, term) = raw.split_at(raw.len() - unit);
        if term.iter().any(|b| *b != 0) {
            return Err("unterminated name");
        }
        self.word()?;
        if unit == 1 {
            Ok(bytes.iter().map(|&b| char::from(b)).collect())
        } else {
            char::decode_utf16(
                bytes
                    .chunks_exact(2)
                    .map(|p| u16::from_le_bytes([p[0], p[1]])),
            )
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| "invalid UTF-16 name")
        }
    }
    fn id(&mut self, count: usize) -> Result<usize> {
        let n = self.compact()? as usize;
        if n >= count {
            return Err("invalid name index");
        }
        Ok(n)
    }
}

#[derive(Clone, Copy)]
struct Table {
    count: usize,
    start: usize,
}
pub struct Object {
    pub name: usize,
    pub outer: i32,
}
pub struct Import {
    pub object: Object,
    pub package: usize,
    pub class: usize,
}
pub struct Export {
    pub object: Object,
    pub class: i32,
    pub base: i32,
    pub flags: u32,
    pub size: i32,
    pub offset: i32,
}
pub struct Package {
    pub version: u32,
    pub flags: u32,
    pub names: Vec<String>,
    pub imports: Vec<Import>,
    pub exports: Vec<Export>,
}
use std::borrow::Cow;

// Buffered tools and the ranged reader share all table/extent validation.
/// Quick rejection before allocating a whole package without supplemental metadata.
pub fn check_prefix(size: usize, signature: [u8; 4]) -> Result<()> {
    if !(HEADER..=LIMIT).contains(&size) {
        return Err("package size limit");
    }
    if u32::from_le_bytes(signature) != 0x9e2a83c1 {
        return Err("invalid package magic");
    }
    Ok(())
}

pub fn parse(bytes: &[u8]) -> Result<Package> {
    parse_with(bytes.len(), |start, n| {
        Ok(Cow::Borrowed(&bytes[start..start + n]))
    })
}

fn parse_with<'a>(
    size: usize,
    mut read: impl FnMut(usize, usize) -> Result<Cow<'a, [u8]>>,
) -> Result<Package> {
    if !(HEADER..=LIMIT).contains(&size) {
        return Err("package size limit");
    }
    let package_size = size;
    let raw = read(0, HEADER)?;
    let mut header = Reader { data: &raw };
    check_prefix(size, header.word()?.to_le_bytes())?;
    let version = header.word()?;
    if !(100..=150).contains(&(version & 65535)) {
        return Err("unsupported package version");
    }
    let flags = header.word()?;
    let mut tables = [Table { count: 0, start: 0 }; 3];
    for (t, error) in tables.iter_mut().zip([
        "invalid names table",
        "invalid exports table",
        "invalid imports table",
    ]) {
        t.count = header.word()? as usize;
        t.start = header.word()? as usize;
        if t.count > 1_000_000 || t.count != 0 && !(HEADER..size).contains(&t.start) {
            return Err(error);
        }
    }
    let mut table = |idx: usize| -> Result<Cow<'a, [u8]>> {
        let t = tables[idx];
        if t.count == 0 {
            return Ok(Cow::Borrowed(&[]));
        }
        let mut end = size;
        for (i, other) in tables.iter().enumerate() {
            if i == idx || other.count == 0 {
                continue;
            }
            if other.start == t.start {
                return Err("overlapping table starts");
            }
            if other.start > t.start {
                end = end.min(other.start);
            }
        }
        read(t.start, end - t.start)
    };
    let mut names = Vec::new();
    let block = table(0)?;
    let mut r = Reader { data: &block };
    for _ in 0..tables[0].count {
        names.push(r.name()?);
    }
    let mut imports = Vec::new();
    let block = table(2)?;
    let mut r = Reader { data: &block };
    for _ in 0..tables[2].count {
        let package = r.id(names.len())?;
        let class = r.id(names.len())?;
        let object = Object {
            outer: r.word()? as i32,
            name: r.id(names.len())?,
        };
        imports.push(Import {
            object,
            package,
            class,
        });
    }
    let mut exports = Vec::new();
    let block = table(1)?;
    let mut r = Reader { data: &block };
    for _ in 0..tables[1].count {
        let class = r.compact()?;
        let base = r.compact()?;
        let object = Object {
            outer: r.word()? as i32,
            name: r.id(names.len())?,
        };
        let flags = r.word()?;
        let size = r.compact()?;
        let offset = if size > 0 { r.compact()? } else { 0 };
        if size < 0
            || size > 0
                && (offset < HEADER as i32 || (offset as usize) + (size as usize) > package_size)
        {
            return Err("invalid export extent");
        }
        exports.push(Export {
            object,
            class,
            base,
            flags,
            size,
            offset,
        });
    }
    Ok(Package {
        version,
        flags,
        names,
        imports,
        exports,
    })
}
impl Package {
    pub fn path(&self, package: &str, mut id: i32) -> Result<String> {
        let mut seen = [0; 64];
        let mut nodes = [0; 64];
        let mut n = 0;
        let mut length = 0;
        loop {
            if n >= seen.len() || seen[..n].contains(&id) {
                return Err("outer cycle/depth");
            }
            let obj = if id > 0 {
                self.exports.get(id as usize - 1).map(|e| &e.object)
            } else if id < 0 {
                self.imports
                    .get(id.unsigned_abs() as usize - 1)
                    .map(|i| &i.object)
            } else {
                None
            }
            .ok_or("invalid object reference")?;
            seen[n] = id;
            nodes[n] = obj.name;
            n += 1;
            length += self.names.get(obj.name).ok_or("invalid name index")?.len() + 1;
            if length > 65536 {
                return Err("object path limit");
            }
            if obj.outer == 0 {
                break;
            }
            id = obj.outer;
        }
        let mut out = if id > 0 {
            package.to_owned()
        } else {
            String::new()
        };
        for &idx in nodes[..n].iter().rev() {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(&self.names[idx]);
        }
        Ok(out)
    }
}
#[path = "actor.rs"]
pub mod actor;
#[path = "mesh.rs"]
pub mod mesh;
#[path = "skeletal.rs"]
pub mod skeletal;
use std::fmt::Write;
pub fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0'..='\u{1f}' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[path = "material.rs"]
pub mod material;
#[path = "texture.rs"]
pub mod texture;
