//! Typed UE2 property values. Native payloads after the terminator are not properties.
use super::{Export, Package, Reader, Result, actor};

#[derive(Debug, PartialEq)]
pub enum Field {
    Byte(u8),
    Int(i32),
    Float(f32),
    Bool(bool),
    Object(i32),
    Color([u8; 4]),
    Rotator([i32; 3]),
    Unknown,
}

pub fn properties(
    data: &[u8],
    p: &Package,
    e: &Export,
    mut visit: impl FnMut(&str, Option<u8>, Field) -> Result<()>,
) -> Result<()> {
    if e.flags & 0x02000000 != 0 {
        return Err("Unsupported material state frame");
    }
    let body = actor::body(data, e)?;
    actor::tags(Reader::new(body), p, true, |name, tag| {
        let v = match (tag.ty, tag.data.len()) {
            (1, 1) => Field::Byte(tag.data[0]),
            (2, 4) => Field::Int(i32::from_le_bytes(tag.data.try_into().unwrap())),
            (3, 0) => Field::Bool(tag.flag),
            (4, 4) => {
                let v = f32::from_le_bytes(tag.data.try_into().unwrap());
                if !v.is_finite() {
                    return Err("Nonfinite material parameter");
                }
                Field::Float(v)
            }
            (5, _) => {
                let mut r = Reader::new(tag.data);
                let id = r.compact()?;
                if r.remaining() != 0 {
                    return Err("Invalid material reference");
                }
                Field::Object(id)
            }
            (10, 4) if tag.structure == Some("Color") => Field::Color(tag.data.try_into().unwrap()),
            (10, 12) if tag.structure == Some("Rotator") => {
                Field::Rotator(std::array::from_fn(|i| {
                    i32::from_le_bytes(tag.data[i * 4..i * 4 + 4].try_into().unwrap())
                }))
            }
            _ => Field::Unknown,
        };
        visit(name, tag.index, v)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Object;
    fn read(data: &[u8]) -> Result<Vec<Field>> {
        let p = Package {
            version: 0,
            flags: 0,
            names: vec![
                "None".into(),
                "Diffuse".into(),
                "TwoSided".into(),
                "PanRate".into(),
            ],
            imports: vec![],
            exports: vec![],
        };
        let e = Export {
            object: Object { name: 0, outer: 0 },
            class: 0,
            base: 0,
            offset: 0,
            size: data.len() as i32,
            flags: 0,
        };
        let mut fields = vec![];
        properties(data, &p, &e, |_, _, value| {
            fields.push(value);
            Ok(())
        })?;
        Ok(fields)
    }
    #[test]
    fn reads_external_object_flag_and_float() {
        let fields = read(&[1, 5, 0x82, 2, 0x83, 3, 0x24, 0, 0, 128, 63, 0, 99]).unwrap();
        assert_eq!(
            fields,
            vec![Field::Object(-2), Field::Bool(true), Field::Float(1.)]
        );
    }
    #[test]
    fn rejects_invalid_fields() {
        for data in [
            &[1, 5, 1][..],
            &[1, 0x15, 1, 1, 0],
            &[3, 0x24, 0, 0, 128, 127, 0],
            &[3, 0x24, 1],
        ] {
            assert!(read(data).is_err())
        }
    }
}

/// A local palette has a property terminator followed by exactly 256 colors.
pub fn palette<'a>(data: &'a [u8], p: &Package, stem: &str, id: i32) -> Result<&'a [u8]> {
    let e = id
        .checked_sub(1)
        .and_then(|i| p.exports.get(i as usize))
        .ok_or("Missing local palette")?;
    if p.path(stem, e.class)? != "Engine.Palette" || e.flags & 0x02000000 != 0 {
        return Err("Invalid palette class");
    }
    let tail = actor::tags(Reader::new(actor::body(data, e)?), p, true, |_, _| Ok(()))?;
    palette_bytes(tail)
}
fn palette_bytes(tail: &[u8]) -> Result<&[u8]> {
    let mut r = Reader::new(tail);
    if r.compact()? != 256 || r.remaining() != 1024 {
        return Err("Invalid palette length");
    }
    r.take(1024)
}
#[test]
fn exact_palette_size() {
    let mut v = vec![0x40, 4];
    v.extend([7; 1024]);
    assert_eq!(palette_bytes(&v).unwrap(), &[7; 1024]);
    assert!(palette_bytes(&v[1..]).is_err());
    v.push(0);
    assert!(palette_bytes(&v).is_err());
}
