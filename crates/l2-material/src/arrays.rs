//! Mipmapped RGBA8 byte maps for the Combiner. Each scene owns its residency.
use std::collections::BTreeMap;
pub const PAGE_BYTES: usize = 64 << 20;
pub const SCENE_BYTES: usize = 256 << 20;
pub const LAYERS: u32 = 64;
pub type Index = BTreeMap<String, (u32, u32)>;
#[derive(Default)]
pub struct Layout {
    pub pages: Vec<[u32; 3]>,
    bytes: usize,
    base_bytes: usize,
}
pub fn length(w: u32, h: u32, n: u32) -> Option<usize> {
    if w == 0 || h == 0 || w > 4096 || h > 4096 || n == 0 || n > LAYERS {
        return None;
    }
    let base = w as usize * h as usize * 4;
    if base > PAGE_BYTES / n as usize {
        return None;
    }
    let total: usize = (0..levels(w, h))
        .map(|i| ((w >> i).max(1) * (h >> i).max(1) * 4) as usize)
        .sum();
    total.checked_mul(n as usize).filter(|x| *x <= 86 << 20)
}
impl Layout {
    pub fn push(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let bytes = length(w, h, 1)?;
        let base = (w * h * 4) as usize;
        if self.base_bytes + base > SCENE_BYTES || self.bytes + bytes > 342 << 20 {
            return None;
        }
        self.base_bytes += base;
        self.bytes += bytes;
        if let Some((i, p)) = self
            .pages
            .iter_mut()
            .enumerate()
            .rev()
            .find(|(_, p)| p[0] == w && p[1] == h && length(w, h, p[2] + 1).is_some())
        {
            p[2] += 1;
            return Some((i as u32, p[2] - 1));
        }
        self.pages.push([w, h, 1]);
        Some((self.pages.len() as u32 - 1, 0))
    }
}
pub fn eligible(b: &crate::Binding) -> bool {
    b.mode != "hidden"
        && !b.triggered
        && b.glow.is_none()
        && b.z_write != Some(false)
        && b.z_test != Some(false)
        && b.plans().count() == 1
        && b.plan.animated_mask()
        && !b.plan.mixed()
        && !b.plan.vertex()
        && !b.plan.environment()
}
pub fn candidates(bindings: &crate::Bindings) -> std::collections::BTreeSet<String> {
    let mut keys = std::collections::BTreeSet::new();
    let mut other = keys.clone();
    for b in bindings.iter().flatten() {
        let set = if eligible(b) { &mut keys } else { &mut other };
        for p in b.plans() {
            set.extend(p.ids.iter().cloned());
        }
    }
    keys.retain(|k| !other.contains(k));
    keys
}
pub fn levels(w: u32, h: u32) -> u32 {
    32 - w.max(h).leading_zeros()
}

// Combiner inputs are byte values. Filter each channel independently before tiling.
// Partition odd dimensions so that the bottom and right edges participate.
pub fn build_layer(src: &[u8], dst: &mut [u8], w: u32, h: u32) {
    let (mut w, mut h) = (w as usize, h as usize);
    let mut data = std::borrow::Cow::Borrowed(src);
    let mut at = 0;
    loop {
        let end = at + w * h * 4;
        tile_pixels(&data, &mut dst[at..end], w, h);
        if w == 1 && h == 1 {
            break;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                let mut sums = [0u32; 4];
                let mut count = 0;
                for j in y * h / nh..(y + 1) * h / nh {
                    for i in x * w / nw..(x + 1) * w / nw {
                        for c in 0..4 {
                            sums[c] += data[(j * w + i) * 4 + c] as u32
                        }
                        count += 1;
                    }
                }
                for c in 0..4 {
                    next[(y * nw + x) * 4 + c] = ((sums[c] + count / 2) / count) as u8
                }
            }
        }
        at = end;
        w = nw;
        h = nh;
        data = std::borrow::Cow::Owned(next);
    }
}

pub fn encode([w, h, n]: [u32; 3], pixels: &[u8]) -> std::io::Result<Vec<u8>> {
    encode_page([w, h, n], pixels, false)
}
pub fn encode_page([w, h, n]: [u32; 3], pixels: &[u8], bc: bool) -> std::io::Result<Vec<u8>> {
    use std::io::Write;
    let size = if bc {
        crate::bc::size([w, h, n])
    } else {
        length(w, h, n)
    };
    if size != Some(pixels.len()) {
        return Err(std::io::Error::other("Invalid mip payload"));
    }
    let mut bytes = if bc { b"L2B3" } else { b"L2R2" }.to_vec();
    for v in [w, h, n] {
        bytes.extend_from_slice(&v.to_le_bytes())
    }
    let mut z = flate2::write::ZlibEncoder::new(bytes, flate2::Compression::fast());
    z.write_all(pixels)?;
    z.finish()
}
pub fn decode(data: &[u8]) -> Option<([u32; 3], Vec<u8>)> {
    decode_page(data, false)
}
pub fn decode_page(data: &[u8], bc: bool) -> Option<([u32; 3], Vec<u8>)> {
    if data.len() < 16 || &data[..4] != if bc { b"L2B3" } else { b"L2R2" } {
        return None;
    }
    let [w, h, n] =
        std::array::from_fn(|i| u32::from_le_bytes(data[4 + 4 * i..8 + 4 * i].try_into().unwrap()));
    let len = if bc {
        crate::bc::size([w, h, n])?
    } else {
        length(w, h, n)?
    };
    let mut pixels = vec![0; len + 1];
    let mut z = flate2::Decompress::new(true);
    let status = z
        .decompress(&data[16..], &mut pixels, flate2::FlushDecompress::Finish)
        .ok()?;
    if status != flate2::Status::StreamEnd
        || z.total_in() != (data.len() - 16) as u64
        || z.total_out() != len as u64
    {
        return None;
    }
    pixels.truncate(len);
    Some(([w, h, n], pixels))
}
#[test]
fn bounds() {
    let mut l = Layout::default();
    for i in 0..65 {
        assert_eq!(l.push(8, 8), Some((i / 64, i % 64)))
    }
    assert_eq!(l.push(16, 8), Some((2, 0)));
    assert_eq!(length(4096, 4096, 2), None);
    for _ in 0..3 {
        l.push(4096, 4096).unwrap();
    }
    assert!(l.push(4096, 4096).is_none());
    assert!(decode(b"L2R1").is_none());
}
// Group every Nth texel together on axes sampled by the 256-wide moving grid.
// This is a permutation, not a downsample. Fractional panning can reach any texel.
pub fn tile_pixels(src: &[u8], dst: &mut [u8], w: usize, h: usize) {
    let stride = |n: usize| {
        if n > 256 && n.is_power_of_two() {
            n / 256
        } else {
            1
        }
    };
    let (sx, sy) = (stride(w), stride(h));
    if (sx, sy) == (1, 1) {
        dst.copy_from_slice(src);
        return;
    }
    for y in 0..h {
        let row = (y / sy + (y % sy) * 256) * w;
        for x in 0..w {
            let from = (y * w + x) * 4;
            let to = (row + x / sx + (x % sx) * 256) * 4;
            dst[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
}

#[test]
fn tiled_maps_preserve_every_pixel() {
    for (w, h) in [(512, 1024), (256, 512), (768, 17), (20, 30)] {
        let src: Vec<u8> = (0..(w * h) as u32).flat_map(u32::to_le_bytes).collect();
        let mut out = src.clone();
        tile_pixels(&src, &mut out, w, h);
        for (i, chunk) in out.chunks_exact(4).enumerate() {
            let original = |p: usize, n: usize| {
                if n >= 256 && n.is_power_of_two() {
                    (p % 256) * (n / 256) + p / 256
                } else {
                    p
                }
            };
            let index = original(i / w, h) * w + original(i % w, w);
            assert_eq!(chunk, &src[index * 4..index * 4 + 4]);
        }
    }
}

#[test]
fn odd_chain_and_compression() {
    let src: Vec<u8> = (0..15).flat_map(|x| [x, 0, 255, 255]).collect();
    let mut layer = vec![0; length(5, 3, 1).unwrap()];
    build_layer(&src, &mut layer, 5, 3);
    assert_eq!(&layer[..60], src);
    assert_eq!(
        &layer[60..],
        &[6, 0, 255, 255, 8, 0, 255, 255, 7, 0, 255, 255]
    );
    let mut bytes = encode([5, 3, 1], &layer).unwrap();
    assert_eq!(decode(&bytes), Some(([5, 3, 1], layer)));
    assert!(decode(&bytes[..bytes.len() - 1]).is_none());
    bytes.push(0);
    assert!(decode(&bytes).is_none());
    bytes.pop();
    bytes[16] ^= 128;
    assert!(decode(&bytes).is_none());
}
#[test]
fn full_chain_budget() {
    let mut layout = Layout::default();
    for _ in 0..1024 {
        layout.push(256, 256).unwrap();
    }
    assert_eq!(layout.pages.len(), 16);
    assert!(layout.push(256, 256).is_none());
    assert_eq!(length(4096, 4096, 1), Some(89478484));
}
