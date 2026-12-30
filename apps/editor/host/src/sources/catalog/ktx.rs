//! RGBA8 registry profile from l2-bevy l2-textures (MIT, 7d650779).
use std::io::{self, Error};
pub fn read_rgba(bytes: &[u8], width: usize, height: usize) -> io::Result<Vec<Vec<u8>>> {
    let invalid = || Error::other("Invalid Content RGBA KTX2");
    if width == 0
        || height == 0
        || (!width.is_power_of_two() || !height.is_power_of_two())
        || width.max(height) > 4096
        || width * height > 2048 * 2048
        || bytes.len() < 148
        || bytes.len() > 24 * 1024 * 1024
        || !bytes.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n")
    {
        return Err(invalid());
    }
    let u = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    let count = u(40);
    let max = width.max(height).ilog2() as usize + 1;
    if count != max {
        return Err(invalid());
    }
    let stride = 4;
    let descriptor = 92;
    let format = 43;
    let d = 80 + 24 * count;
    if [
        u(12),
        u(16),
        u(20),
        u(24),
        u(28),
        u(32),
        u(36),
        u(40),
        u(44),
        u(48),
        u(52),
    ] != [format, 1, width, height, 0, 0, 1, count, 2, d, descriptor]
        || bytes[56..80].iter().any(|v| *v != 0)
        || d + descriptor > bytes.len()
        || u(d) != descriptor
        || u(d + 8) != (descriptor - 4) * 65536 + 2
        || bytes[d + 12] != 1
        || bytes[d + 14] != 2
        || bytes[d + 20] != stride as u8
    {
        return Err(invalid());
    }
    let mut offset = d + descriptor;
    let mut levels = Vec::new();
    for i in (0..count).rev() {
        let p = 80 + 24 * i;
        let size = (width >> i).max(1) * (height >> i).max(1) * stride;
        let n = u(p + 8);
        if u(p) != offset
            || u(p + 16) != size
            || u(p + 4) | u(p + 12) | u(p + 20) != 0
            || n == 0
            || n > bytes.len() - offset
        {
            return Err(invalid());
        }

        let pixels = zstd::bulk::decompress(&bytes[offset..offset + n], size)?;
        if pixels.len() != size {
            return Err(invalid());
        }
        levels.push(pixels);
        offset += n;
    }
    if offset != bytes.len() {
        return Err(invalid());
    }
    levels.reverse();
    Ok(levels)
}
