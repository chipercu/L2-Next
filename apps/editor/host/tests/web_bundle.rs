//! Packaging regression check, independent of the Bevy dependency graph.
use std::io::{self, Read, Seek};

fn byte(input: &mut impl Read) -> io::Result<u8> {
    let mut value = [0];
    input.read_exact(&mut value)?;
    Ok(value[0])
}

fn var_u32(input: &mut impl Read) -> io::Result<u32> {
    let mut value = 0;
    for shift in (0..=28).step_by(7) {
        let b = byte(input)?;
        if shift == 28 && b > 15 {
            break;
        }
        value |= u32::from(b & 127) << shift;
        if b < 128 {
            return Ok(value);
        }
    }
    Err(io::ErrorKind::InvalidData.into())
}

// Inspect only section headers. Do not load a large WASM binary into memory.
fn check_sections(mut input: impl Read + Seek) -> io::Result<()> {
    let end = input.seek(io::SeekFrom::End(0))?;
    input.rewind()?;
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    assert_eq!(&header, b"\0asm\x01\0\0\0");
    let mut code = false;
    while input.stream_position()? < end {
        let id = byte(&mut input)?;
        let size = var_u32(&mut input)?;
        let next = input.stream_position()? + u64::from(size);
        assert!(next <= end, "truncated section");
        if id == 0 {
            let mut section = input.by_ref().take(size.into());
            let len = var_u32(&mut section)?;
            assert!(u64::from(len) <= section.limit());
            let mut prefix = [0; 9];
            let name = &mut prefix[..(len as usize).min(9)];
            section.read_exact(name)?;
            assert!(
                name != b"name" && name != b"producers" && !name.starts_with(b".debug_"),
                "unexpected metadata: {}",
                String::from_utf8_lossy(name)
            );
        }
        code |= id == 10 && size > 0;
        input.seek(io::SeekFrom::Start(next))?;
    }
    assert!(code, "no code section");
    Ok(())
}

#[test]
#[should_panic(expected = "unexpected metadata: name")]
fn rejects_name_section() {
    let _ = check_sections(io::Cursor::new(b"\0asm\x01\0\0\0\0\x05\x04name"));
}

#[test]
#[ignore = "requires the packaged editor from the README"]
fn packaged_editor() -> io::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/editor-web/editor_bg.wasm");
    let file = std::fs::File::open(path)?;
    println!("editor WASM: {} bytes", file.metadata()?.len());
    check_sections(io::BufReader::new(file))
}
