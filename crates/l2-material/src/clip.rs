//! Stable source references, separate from the layer indices of a cooked page.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Clip {
    pub version: u32,
    pub frames: Vec<String>,
    pub loop_start: Option<u32>,
    pub fps: Option<f32>,
    pub timing: Vec<Timing>,
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Timing {
    pub min_frame_rate: Option<f32>,
    pub max_frame_rate: Option<f32>,
    pub prime_count: Option<u8>,
}
pub const MAX_FRAMES: usize = 4096;
pub fn trace<E>(
    start: usize,
    mut next: impl FnMut(usize) -> Result<Option<usize>, E>,
    limit: E,
) -> Result<(Vec<usize>, Option<u32>), E> {
    let mut seen = HashMap::new();
    let mut order = vec![];
    let mut at = start;
    loop {
        if let Some(index) = seen.insert(at, order.len() as u32) {
            return Ok((order, Some(index)));
        }
        if order.len() >= MAX_FRAMES {
            return Err(limit);
        }
        order.push(at);
        match next(at)? {
            Some(n) => at = n,
            None => return Ok((order, None)),
        }
    }
}
impl Clip {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1
            || self.frames.is_empty()
            || self.frames.len() > MAX_FRAMES
            || self
                .loop_start
                .is_some_and(|i| i as usize >= self.frames.len())
            || self.fps.is_some_and(|v| !v.is_finite() || v <= 0.)
            || self.frames.iter().any(|id| {
                id.len() != 36
                    || !id.starts_with("tex-")
                    || !id[4..].bytes().all(|x| x.is_ascii_hexdigit())
            })
            || self.timing.len() != self.frames.len()
        {
            return Err("invalid texture animation");
        }
        Ok(())
    }
    pub fn layers(
        &self,
        page: &HashMap<String, u32>,
        count: u32,
    ) -> Result<Vec<u32>, &'static str> {
        self.validate()?;
        self.frames
            .iter()
            .map(|id| {
                page.get(id)
                    .copied()
                    .filter(|i| *i < count)
                    .ok_or("missing animation layer")
            })
            .collect()
    }
}
#[test]
fn entry_cycle_and_end() {
    assert_eq!(
        trace(4, |i| Ok(Some(if i == 6 { 5 } else { i + 1 })), ()).unwrap(),
        (vec![4, 5, 6], Some(1))
    );
    assert_eq!(
        trace(1, |i| Ok((i < 2).then_some(2)), ()).unwrap(),
        (vec![1, 2], None)
    );
    assert_eq!(trace(1, |_| Err("missing"), "limit"), Err("missing"));
    assert_eq!(trace(1, |i| Ok(Some(i + 1)), "limit"), Err("limit"));
}

pub const MAX_PAGE_BYTES: usize = 64 << 20;
pub const MAX_LAYERS: usize = 256;
impl Clip {
    pub fn rate(&self) -> Result<f32, &'static str> {
        self.validate()?;
        if let Some(rate) = self.fps {
            return Ok(rate);
        }
        let rate = self.timing[0]
            .min_frame_rate
            .filter(|x| x.is_finite() && *x > 0.);
        if rate.is_some()
            && self.timing.iter().all(|t| {
                t.min_frame_rate == rate
                    && t.max_frame_rate == rate
                    && t.prime_count.unwrap_or(0) == 0
            })
        {
            return rate.ok_or("Invalid FPS");
        }
        Err("Set animation FPS")
    }
    pub fn cook(
        &self,
        mut image: impl FnMut(&str) -> Result<(u32, u32, Vec<u8>), &'static str>,
    ) -> Result<Vec<u8>, &'static str> {
        let fps = self.rate()?;
        let mut layers = HashMap::new();
        let mut out = vec![0u8; 28 + self.frames.len() * 4];
        let mut extent = None;
        for id in &self.frames {
            if layers.contains_key(id) {
                continue;
            }
            if layers.len() >= MAX_LAYERS {
                return Err("Too many animation layers");
            }
            let (w, h, bytes) = image(id)?;
            if w == 0
                || h == 0
                || w > 4096
                || h > 4096
                || bytes.len() != w as usize * h as usize * 4
                || extent.replace((w, h)).is_some_and(|old| old != (w, h))
            {
                return Err("Incompatible animation frame");
            }
            if bytes.len() > MAX_PAGE_BYTES - out.len() {
                return Err("Animation page exceeds budget");
            }
            layers.insert(id.clone(), layers.len() as u32);
            out.extend(bytes);
        }
        let (w, h) = extent.ok_or("Empty clip")?;
        let n = layers.len() as u32;
        let header = [
            u32::from_le_bytes(*b"L2A1"),
            w,
            h,
            n,
            self.frames.len() as u32,
            self.loop_start.unwrap_or(u32::MAX),
            fps.to_bits(),
        ];
        for (dst, value) in out
            .chunks_exact_mut(4)
            .zip(header.into_iter().chain(self.layers(&layers, n)?))
        {
            dst.copy_from_slice(&value.to_le_bytes());
        }
        Ok(out)
    }
}

pub struct Page<'a> {
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub count: u32,
    pub fps: f32,
    pub loop_start: u32,
    pub sequence: &'a [u8],
    pub pixels: &'a [u8],
}
pub fn page(data: &[u8]) -> Option<Page<'_>> {
    if data.len() > MAX_PAGE_BYTES || data.len() < 28 || &data[..4] != b"L2A1" {
        return None;
    }
    let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    let (width, height, layers, count, loop_start, fps) = (
        word(4),
        word(8),
        word(12),
        word(16),
        word(20),
        f32::from_bits(word(24)),
    );
    if !(1..=4096).contains(&width)
        || !(1..=4096).contains(&height)
        || !(1..=MAX_LAYERS as u32).contains(&layers)
        || !(1..=MAX_FRAMES as u32).contains(&count)
        || !fps.is_finite()
        || fps <= 0.
        || loop_start != u32::MAX && loop_start >= count
    {
        return None;
    }
    let end = 28 + count as usize * 4;
    if end as u64 + width as u64 * height as u64 * layers as u64 * 4 != data.len() as u64
        || (28..end).step_by(4).any(|i| word(i) >= layers)
    {
        return None;
    }
    Some(Page {
        width,
        height,
        layers,
        count,
        loop_start,
        fps,
        sequence: &data[28..end],
        pixels: &data[end..],
    })
}
#[test]
fn page_roundtrip() {
    let clip = Clip {
        version: 1,
        frames: [1, 2, 1].map(|n| format!("tex-{n:032}")).to_vec(),
        fps: Some(12.),
        loop_start: Some(1),
        timing: (0..3).map(|_| Timing::default()).collect(),
    };
    let mut bytes = clip
        .cook(|id| Ok((1, 1, vec![id.as_bytes()[35]; 4])))
        .unwrap();
    let p = page(&bytes).unwrap();
    assert_eq!((p.layers, p.count, p.loop_start, p.fps), (2, 3, 1, 12.));
    assert_eq!(p.pixels, b"11112222");
    assert_eq!(p.sequence, [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    for i in 0..bytes.len() {
        assert!(page(&bytes[..i]).is_none())
    }
    bytes[28] = 2;
    assert!(page(&bytes).is_none());
    assert!(
        clip.cook(|id| if id.ends_with('1') {
            Ok((1, 1, vec![1; 4]))
        } else {
            Ok((1, 2, vec![2; 8]))
        })
        .is_err()
    );
}
