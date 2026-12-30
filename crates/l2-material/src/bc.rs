//! BC3, layer-major mip chains. Encode only during cooking.
use crate::arrays;
type Pixel = [u8; 4];
fn pack(c: Pixel) -> u16 {
    let v = |i: usize, n: u16| (c[i] as u16 * n + 127) / 255;
    v(0, 31) << 11 | v(1, 63) << 5 | v(2, 31)
}
fn rgb(v: u16) -> Pixel {
    let (r, g, b) = ((v >> 11) as u8, ((v >> 5) & 63) as u8, (v & 31) as u8);
    [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2, 255]
}
fn distance(a: Pixel, b: Pixel) -> u32 {
    (0..3)
        .map(|i| (a[i] as i32 - b[i] as i32).unsigned_abs().pow(2))
        .sum()
}
fn block(p: &[Pixel; 16], out: &mut Vec<u8>, err: &mut [u64; 2]) {
    let far = |c| *p.iter().max_by_key(|&&q| distance(q, c)).unwrap();
    let a = far(p[0]);
    let b = far(a);
    let (hi, lo) = (pack(a).max(pack(b)), pack(a).min(pack(b)));
    let (x, y) = (rgb(hi), rgb(lo));
    let third = |a: Pixel, b: Pixel| {
        std::array::from_fn(|i| ((2 * a[i] as u16 + b[i] as u16 + 1) / 3) as u8)
    };
    let palette = [x, y, third(x, y), third(y, x)];
    let max = p.iter().map(|c| c[3]).max().unwrap();
    let min = p.iter().map(|c| c[3]).min().unwrap();
    let mut alpha = [max, min, 0, 0, 0, 0, 0, 0];
    for i in 1..7 {
        alpha[i + 1] = (((7 - i) * max as usize + i * min as usize + 3) / 7) as u8;
    }
    let mut ai = 0u64;
    let mut ci = 0u32;
    for (i, &c) in p.iter().enumerate() {
        let (e, j) = palette
            .iter()
            .enumerate()
            .map(|(k, &v)| (distance(c, v), k))
            .min()
            .unwrap();
        let (f, k) = alpha
            .iter()
            .enumerate()
            .map(|(k, &v)| (c[3].abs_diff(v), k))
            .min()
            .unwrap();
        err[0] += e as u64;
        err[1] += (f as u64).pow(2);
        ci |= (j as u32) << (2 * i);
        ai |= (k as u64) << (3 * i);
    }
    out.extend([max, min]);
    out.extend_from_slice(&ai.to_le_bytes()[..6]);
    out.extend(hi.to_le_bytes());
    out.extend(lo.to_le_bytes());
    out.extend(ci.to_le_bytes());
}
pub fn size([w, h, n]: [u32; 3]) -> Option<usize> {
    arrays::length(w, h, n)?;
    if w % 4 != 0 || h % 4 != 0 {
        return None;
    }
    Some(
        (0..arrays::levels(w, h))
            .map(|i| ((w >> i).max(1).div_ceil(4) * (h >> i).max(1).div_ceil(4) * 16 * n) as usize)
            .sum(),
    )
}
pub fn cook(shape: [u32; 3], data: &[u8]) -> Option<Vec<u8>> {
    let [w, h, n] = shape;
    if data.len() != arrays::length(w, h, n)? {
        return None;
    }
    let mut dst = Vec::with_capacity(size(shape)?);
    let mut offset = 0;
    for _ in 0..n {
        let mut err = [0u64; 2];
        let start = dst.len();
        for level in 0..arrays::levels(w, h) {
            let (width, height) = ((w >> level).max(1) as usize, (h >> level).max(1) as usize);
            for y in (0..height).step_by(4) {
                for x in (0..width).step_by(4) {
                    let pixels = std::array::from_fn(|i| {
                        let at = offset
                            + 4 * ((y + i / 4).min(height - 1) * width
                                + (x + i % 4).min(width - 1));
                        data[at..at + 4].try_into().unwrap()
                    });
                    block(&pixels, &mut dst, &mut err);
                }
            }
            offset += width * height * 4;
        }
        // Each 16-byte block represents 16 samples, including edge padding.
        let count = (dst.len() - start) as u64;
        if err[0] > count * 3 * 6 * 6 || err[1] > count * 2 * 2 {
            return None;
        }
    }
    Some(dst)
}
#[test]
fn blocks_and_quality() {
    let mut data = vec![0; arrays::length(4, 4, 2).unwrap()];
    for p in data.chunks_exact_mut(4) {
        p.copy_from_slice(&[255, 0, 0, 255]);
    }
    let bc = cook([4, 4, 2], &data).unwrap();
    assert_eq!(bc.len(), 96);
    assert_eq!(
        &bc[..16],
        &[255, 255, 0, 0, 0, 0, 0, 0, 0, 248, 0, 248, 0, 0, 0, 0]
    );
    data[..8].copy_from_slice(&[0, 255, 0, 255, 0, 0, 255, 255]);
    assert!(cook([4, 4, 2], &data).is_none());
    assert_eq!(size([7, 4, 1]), None);
}
