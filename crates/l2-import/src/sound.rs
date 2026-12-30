use super::Package;
#[cfg(test)]
use super::parse;

pub fn wave<'a>(table: &Package, bytes: &'a [u8], id: i32) -> Result<&'a [u8], &'static str> {
    let e = table
        .exports
        .get((id as usize).checked_sub(1).ok_or("Invalid sound")?)
        .ok_or("Invalid sound")?;
    if table.path("", e.class)? != "Engine.Sound" {
        return Err("Not a sound");
    }
    let body = bytes
        .get(e.offset as usize..)
        .and_then(|v| v.get(..e.size as usize))
        .ok_or("Invalid sound bounds")?;
    for (pos, tag) in body.windows(4).take(256).enumerate() {
        if tag != b"RIFF" {
            continue;
        }
        let b = &body[pos..];
        if b.len() >= 44
            && &b[8..12] == b"WAVE"
            && u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize + 8 == b.len()
        {
            return Ok(b);
        }
    }
    Err("Unsupported sound payload")
}

pub fn ogg(b: &[u8]) -> bool {
    let mut rest = b;
    let mut end = false;
    while !rest.is_empty() {
        if rest.len() < 27 || !rest.starts_with(b"OggS\0") {
            return false;
        }
        let header = 27 + rest[26] as usize;
        let Some(table) = rest.get(27..header) else {
            return false;
        };
        let len = header + table.iter().map(|&n| n as usize).sum::<usize>();
        end = rest[5] & 4 != 0;
        let Some(next) = rest.get(len..) else {
            return false;
        };
        rest = next;
    }
    end
}

#[test]
fn malformed_audio_is_rejected() {
    assert!(!ogg(b"OggS"));
    let mut page = [0u8; 28];
    page[..4].copy_from_slice(b"OggS");
    page[26] = 1;
    page[27] = 255;
    assert!(!ogg(&page));
    let table = Package {
        version: 0,
        flags: 0,
        names: vec![],
        imports: vec![],
        exports: vec![],
    };
    assert!(wave(&table, &[], 0).is_err());
}
#[test]
#[ignore = "requires local sound packages"]
fn salvation_sound() {
    let root = std::path::PathBuf::from(std::env::var_os("L2_AUDIO_ROOT").unwrap());
    let mut counts = [0usize; 5];
    for dir in ["Music", "Sounds", "Voice"] {
        for file in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = file.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            if path.extension().unwrap_or_default() == "ogg" {
                counts[if ogg(&bytes) { 3 } else { 4 }] += 1;
                continue;
            }
            if path.extension().unwrap_or_default() != "uax" {
                continue;
            }
            let table = parse(&bytes).unwrap();
            counts[0] += 1;
            for (i, e) in table.exports.iter().enumerate() {
                if table.path("pkg", e.class).unwrap() == "Engine.Sound" {
                    counts[if wave(&table, &bytes, i as i32 + 1).is_ok() {
                        1
                    } else {
                        2
                    }] += 1;
                }
            }
        }
    }
    println!("UAX WAV rejected OGG rejected {counts:?}");
    assert!(counts[1] > 0 && counts[3] > 0);
}
