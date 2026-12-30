//! Adapted from l2-bevy l2-ue2 and l2-textures (MIT).
use super::*;
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub enum Format {
    Indexed(i32),
    G16,
    Bgra8,
    Dxt1,
    Dxt3,
    Dxt5,
}
impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Indexed(_) => "P8",
            Self::G16 => "G16",
            Self::Bgra8 => "BGRA8",
            Self::Dxt1 => "DXT1",
            Self::Dxt3 => "DXT3",
            Self::Dxt5 => "DXT5",
        }
    }
    pub fn size(self, w: usize, h: usize) -> usize {
        match self {
            Self::Indexed(_) => w * h,
            Self::G16 => w * h * 2,
            Self::Bgra8 => w * h * 4,
            Self::Dxt1 => w.div_ceil(4) * h.div_ceil(4) * 8,
            _ => w.div_ceil(4) * h.div_ceil(4) * 16,
        }
    }
}
pub struct Mip<'a> {
    pub w: usize,
    pub h: usize,
    pub data: &'a [u8],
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
    pub fn rgba(&self, fmt: Format, palette: Option<&[u8; 1024]>) -> Result<Vec<u8>> {
        if self.w.max(self.h) > 4096 {
            return Err("preview pixel limit");
        }
        self.archive_rgba(fmt, palette)
    }
    /// Full archive output permits larger levels than interactive previews.
    pub fn archive_rgba(&self, fmt: Format, palette: Option<&[u8; 1024]>) -> Result<Vec<u8>> {
        let Self { w, h, data } = *self;
        if w == 0 || h == 0 || w > 8192 || h > 8192 || data.len() != fmt.size(w, h) {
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
}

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
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Animation {
    pub next: Option<i32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub prime: Option<u8>,
}
#[derive(Default)]
struct Properties {
    animation: Animation,
    format: Option<u8>,
    width: Option<u32>,
    height: Option<u32>,
    palette: Option<i32>,
}
fn properties(r: &mut Reader<'_>, p: &Package) -> Result<Properties> {
    let mut props = Properties::default();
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
        if ty == 10 {
            r.id(p.names.len())?;
        }
        let scalar = matches!(
            name.as_str(),
            "Format"
                | "USize"
                | "VSize"
                | "AnimNext"
                | "MinFrameRate"
                | "MaxFrameRate"
                | "PrimeCount"
        );
        if ty == 3 {
            if scalar || code > 5 || (code == 5 && r.byte()? != 0) {
                return Err("invalid boolean tag");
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
        if scalar {
            let duplicate = match (name.as_str(), ty, size) {
                ("AnimNext", 5, _) => {
                    let mut value = Reader::new(data);
                    let id = value.compact()?;
                    if value.remaining() != 0 {
                        return Err("invalid AnimNext reference");
                    }
                    props.animation.next.replace(id).is_some()
                }
                ("MinFrameRate" | "MaxFrameRate", 4, 4) => {
                    let fps = f32::from_le_bytes(data.try_into().unwrap());
                    if !fps.is_finite() {
                        return Err("invalid animation rate");
                    }
                    let field = if name == "MinFrameRate" {
                        &mut props.animation.min
                    } else {
                        &mut props.animation.max
                    };
                    field.replace(fps).is_some()
                }
                ("PrimeCount", 1, 1) => props.animation.prime.replace(data[0]).is_some(),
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
        } else if name == "Palette" {
            let mut value = Reader { data };
            if ty != 5
                || flag
                || props.palette.replace(value.compact()?).is_some()
                || !value.data.is_empty()
            {
                return Err("invalid palette reference");
            }
        }
    }
    Err("property count limit")
}
fn mips<'a>(
    mut r: Reader<'a>,
    version: u32,
    end: usize,
    props: Properties,
    fmt: Format,
) -> Result<Vec<Mip<'a>>> {
    // Winter Giran 123/30. Only accept a unique complete chain including
    // every absolute end offset, byte count, dimension and the export tail.
    if version == 0x001e007b
        && matches!(
            fmt,
            Format::Dxt1 | Format::Dxt3 | Format::Dxt5 | Format::Bgra8
        )
    {
        let mut matches = [1083, 1219].into_iter().filter_map(|start| {
            mip_chain(Reader::new(r.data.get(start..)?), end, &props, fmt, false).ok()
        });
        let levels = matches.next().ok_or("invalid 123/30 mip chain")?;
        if matches.next().is_some() {
            return Err("ambiguous 123/30 mip chain");
        }
        return Ok(levels);
    }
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
    mip_chain(r, end, &props, fmt, embedded)
}
fn mip_chain<'a>(
    mut r: Reader<'a>,
    end: usize,
    props: &Properties,
    fmt: Format,
    embedded: bool,
) -> Result<Vec<Mip<'a>>> {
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

fn source_levels<'a>(
    mut r: Reader<'a>,
    p: &Package,
    end: usize,
) -> Result<(Format, Vec<Mip<'a>>, Animation)> {
    let props = properties(&mut r, p)?;
    let fmt = texture_format(&props)?;
    let animation = props.animation;
    let levels = mips(r, p.version, end, props, fmt)?;
    let top = &levels[0];
    if top.w.max(top.h) > 4096
        || top.w * top.h > 2048 * 2048
        || !top.w.is_power_of_two()
        || !top.h.is_power_of_two()
    {
        return Err("unsupported texture dimensions");
    }
    Ok((fmt, levels, animation))
}

pub struct Decoded {
    pub animation: Animation,
    pub width: usize,
    pub height: usize,
    pub levels: usize,
    pub format: &'static str,
    pub pixels: Vec<u8>,
}
pub fn decode(bytes: &[u8], stem: &str, id: i32) -> Result<Decoded> {
    let p = parse(bytes)?;
    decode_from(&p, bytes, stem, id)
}
pub fn decode_from(p: &Package, bytes: &[u8], stem: &str, id: i32) -> Result<Decoded> {
    decode_level(p, bytes, stem, id, 0)
}
pub fn decode_level(
    p: &Package,
    bytes: &[u8],
    stem: &str,
    id: i32,
    level: usize,
) -> Result<Decoded> {
    if id <= 0 {
        return Err("invalid export");
    }
    let e = p.exports.get(id as usize - 1).ok_or("unknown export")?;
    if p.path(stem, e.class)? != "Engine.Texture" {
        return Err("expected texture");
    }
    if e.offset < 0 || e.size <= 0 {
        return Err("invalid texture extent");
    }
    let end = e.offset as usize + e.size as usize;
    if end > bytes.len() {
        return Err("invalid texture extent");
    }
    let (fmt, levels, animation) =
        source_levels(Reader::new(&bytes[e.offset as usize..end]), &p, end)?;

    let table = palette(fmt, &p, stem, |start, n| {
        Ok(Cow::Borrowed(
            bytes.get(start..start + n).ok_or("invalid palette")?,
        ))
    })?;
    let top = levels.get(level).ok_or("Unknown mip level")?;
    let pixels = if matches!(fmt, Format::G16) {
        // UE2 stores little-endian samples. PNG requires network byte order.
        top.data
            .chunks_exact(2)
            .flat_map(|pair| [pair[1], pair[0]])
            .collect()
    } else {
        top.rgba(fmt, table.as_ref())?
    };
    Ok(Decoded {
        animation,
        width: top.w,
        height: top.h,
        levels: levels.len(),
        format: fmt.name(),
        pixels,
    })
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

// The reference importer treats an absent Format as indexed only with a

pub fn animation(table: &Package, bytes: &[u8], stem: &str, id: i32) -> Result<Animation> {
    let index = usize::try_from(id)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .ok_or("invalid texture export")?;
    let e = table.exports.get(index).ok_or("missing animation frame")?;
    if e.offset < 0 || e.size <= 0 || table.path(stem, e.class)? != "Engine.Texture" {
        return Err("invalid animation frame");
    }
    let range = e.offset as usize..e.offset as usize + e.size as usize;
    let data = bytes.get(range).ok_or("invalid frame extent")?;
    Ok(properties(&mut Reader::new(data), table)?.animation)
}
#[test]
fn anim_next_properties() {
    let p = Package {
        version: 123,
        flags: 0,
        names: [
            "None",
            "AnimNext",
            "MinFrameRate",
            "MaxFrameRate",
            "PrimeCount",
        ]
        .map(String::from)
        .to_vec(),
        imports: vec![],
        exports: vec![],
    };
    let parse = |b: &[u8]| properties(&mut Reader::new(b), &p).map(|v| v.animation);
    let mut data = vec![1, 5, 0x83, 2, 0x24];
    data.extend(12f32.to_le_bytes());
    data.extend([3, 0x24]);
    data.extend(18f32.to_le_bytes());
    data.extend([4, 1, 2, 0]);
    assert_eq!(
        parse(&data),
        Ok(Animation {
            next: Some(-3),
            min: Some(12.),
            max: Some(18.),
            prime: Some(2)
        })
    );
    for bad in [
        &[1, 5, 2, 1, 5, 3, 0][..],
        &[1, 0x15, 1, 2, 0],
        &[2, 0x24, 0, 0, 128, 127, 0],
        &[4, 0x81, 0, 1, 0],
    ] {
        assert!(parse(bad).is_err());
    }
}
