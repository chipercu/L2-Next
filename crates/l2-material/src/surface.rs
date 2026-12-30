//! Evaluate material layers in dependency order with one UV matrix per input.
use crate::{Layer, Program, Step};
use serde::Deserialize;
#[derive(Deserialize, serde::Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Op {
    Vertex,
    Fire {
        heat: f32,
        render: f32,
        effect: [f32; 3],
        palette: Option<usize>,
    },
    Environment {
        #[serde(default)]
        camera: bool,
        faces: Vec<usize>,
    },
    Map {
        #[serde(default)]
        second: bool,
        #[serde(default)]
        ripple: f32,
        #[serde(default)]
        clamp: [bool; 2],
        index: usize,
        uv: Vec<crate::Transform>,
        #[serde(default)]
        pixels: Vec<usize>,
        #[serde(default)]
        gates: Vec<(usize, f32)>,
    },
    Color {
        a: [u8; 4],
        b: [u8; 4],
        period: f32,
        phase: f32,
        sine: bool,
    },
    Mix {
        a: usize,
        b: usize,
        mask: Option<usize>,
        rgb: u8,
        alpha: u8,
        gain: u8,
        invert: bool,
    },
    Sequence {
        #[serde(default)]
        action: u8,
        #[serde(skip)]
        clock: SequenceClock,
        steps: Vec<Step>,
        looping: bool,
    },
}
#[derive(Deserialize, serde::Serialize)]
pub struct Plan {
    pub ids: Vec<String>,
    ops: Vec<Op>,
}
pub struct Pixels<'a> {
    pub bytes: &'a [u8],
    pub width: usize,
    pub height: usize,
}
fn matrix(
    uv: &[crate::Transform],
    pixels: &[usize],
    gates: &[(usize, f32)],
    elapsed: f32,
    width: usize,
    height: usize,
    t: f32,
) -> Option<[[f32; 4]; 2]> {
    use crate::Transform as T;
    let mut transforms = uv.to_vec();
    let size = [width as f32, height as f32];
    for &k in pixels {
        match transforms.get_mut(k)? {
            T::Scale { offset, .. } | T::Spin { pivot: offset, .. } => {
                for j in 0..2 {
                    offset[j] /= size[j]
                }
            }
            T::Wave { axes } => {
                for j in 0..2 {
                    axes[j].pivot /= size[j]
                }
            }
            _ => (),
        }
    }
    Some(
        Layer {
            channel: None,
            texture: String::new(),
            input: String::new(),
            transforms,
        }
        .rows_at(|i| {
            gates.iter().find(|g| g.0 == i).map_or(t, |&(_, stop)| {
                if stop > 0. {
                    elapsed.min(stop)
                } else {
                    elapsed
                }
            })
        }),
    )
}
#[derive(Default)]
struct SequenceClock {
    origin: f32,
    paused: Option<f32>,
}
impl SequenceClock {
    fn at(&self, t: f32) -> f32 {
        self.paused.unwrap_or_else(|| (t - self.origin).max(0.))
    }
    fn trigger(&mut self, action: u8, t: f32) {
        match action {
            1 => {
                self.origin = t;
                if self.paused.is_some() {
                    self.paused = Some(0.);
                }
            }
            2 => {
                if let Some(position) = self.paused.take() {
                    self.origin = t - position
                } else {
                    self.paused = Some(self.at(t))
                }
            }
            3 => self.paused = Some(self.at(t)),
            _ => {}
        }
    }
}
impl Plan {
    pub fn trigger_sequences(&mut self, t: f32) {
        for op in &mut self.ops {
            if let Op::Sequence { clock, action, .. } = op {
                clock.trigger(*action, t);
            }
        }
    }

    /// One GPU matrix can drive maps with the same transform over their entire lifetime.
    pub fn common_uv(&self, other: &Self, size: [u32; 2], other_size: [u32; 2]) -> bool {
        match (self.ops.as_slice(), other.ops.as_slice()) {
            (
                [
                    Op::Map {
                        uv,
                        pixels,
                        gates,
                        ripple: 0.,
                        ..
                    },
                ],
                [
                    Op::Map {
                        uv: b,
                        pixels: bp,
                        gates: bg,
                        ripple: 0.,
                        ..
                    },
                ],
            ) => {
                uv == b && pixels == bp && gates == bg && (pixels.is_empty() || size == other_size)
            }
            _ => false,
        }
    }
    /// For equal-sized inputs, nearest sampling with identical addressing
    /// commutes with pointwise color operations. Keep the composition static
    /// and return the transform that must be applied to the finished texture.
    pub fn detach_composite_uv(&mut self, width: usize, height: usize) -> Option<Self> {
        if !self.valid() || !self.moving() || !matches!(self.ops.last(), Some(Op::Mix { .. })) {
            return None;
        }
        let mut first = None;
        for op in &self.ops {
            match op {
                Op::Map {
                    uv,
                    pixels,
                    gates,
                    clamp,
                    second,
                    ripple: 0.,
                    ..
                } => {
                    let signature = (uv, pixels, gates, clamp, second);
                    if first.is_some_and(|other| other != signature) {
                        return None;
                    }
                    first = Some(signature);
                }
                Op::Color { period: 0., .. } | Op::Mix { .. } => {}
                _ => return None,
            }
        }
        let (uv, pixels, gates, clamp, second) = first?;
        let motion = Self {
            ids: vec![self.ids.first()?.clone()],
            ops: vec![Op::Map {
                index: 0,
                uv: uv.clone(),
                pixels: pixels.clone(),
                gates: gates.clone(),
                clamp: *clamp,
                second: *second,
                ripple: 0.,
            }],
        };
        motion.affine_at(width, height, 0., 0.)?;
        for op in &mut self.ops {
            if let Op::Map {
                uv, pixels, gates, ..
            } = op
            {
                uv.clear();
                pixels.clear();
                gates.clear();
            }
        }
        Some(motion)
    }
    pub fn sampler(&self) -> Option<(usize, [bool; 2])> {
        if let [
            Op::Map {
                index,
                clamp,
                ripple: 0.,
                ..
            },
        ] = self.ops.as_slice()
        {
            Some((*index, *clamp))
        } else {
            None
        }
    }
    pub fn affine(&self, width: usize, height: usize, t: f32) -> Option<[[f32; 4]; 2]> {
        self.affine_at(width, height, t, t)
    }
    pub fn affine_at(
        &self,
        width: usize,
        height: usize,
        t: f32,
        elapsed: f32,
    ) -> Option<[[f32; 4]; 2]> {
        if let [
            Op::Map {
                uv,
                pixels,
                ripple,
                gates,
                ..
            },
        ] = self.ops.as_slice()
            && *ripple == 0.
            && width > 0
            && height > 0
        {
            return matrix(uv, pixels, gates, elapsed, width, height, t);
        }
        None
    }

    pub fn valid(&self) -> bool {
        self.ids.len() <= 64
            && self.ids.iter().all(|id| {
                id.len() == 36
                    && id.starts_with("tex-")
                    && id[4..].bytes().all(|b| b.is_ascii_hexdigit())
            })
            && (1..=96).contains(&self.ops.len())
            && self.ops.iter().enumerate().all(|(i, x)| match x {
                Op::Environment { faces, .. } => {
                    matches!(faces.len(), 1 | 6) && faces.iter().all(|i| *i < self.ids.len())
                }
                Op::Fire { palette, .. } => palette.is_none_or(|i| i < self.ids.len()),
                Op::Map {
                    index, uv, gates, ..
                } => {
                    *index < self.ids.len()
                        && uv.len() <= 32
                        && gates.len() <= uv.len()
                        && gates
                            .iter()
                            .all(|(i, s)| *i < uv.len() && s.is_finite() && *s >= 0.)
                }
                Op::Vertex => true,
                Op::Color { period, .. } => *period >= 0.,
                Op::Mix {
                    a,
                    b,
                    mask,
                    rgb,
                    alpha,
                    gain,
                    ..
                } => {
                    *a < i
                        && *b < i
                        && mask.is_none_or(|m| m < i)
                        && *rgb <= 7
                        && *alpha <= 5
                        && matches!(gain, 1 | 2 | 4)
                }
                Op::Sequence { steps, action, .. } => {
                    *action <= 3
                        && !steps.is_empty()
                        && steps.len() <= 8
                        && steps.iter().all(|s| s.layer < i && s.seconds >= 0.)
                        && steps.iter().any(|s| s.seconds > 0.)
                }
            })
    }
    pub fn moving(&self) -> bool {
        self.ops.iter().any(|op| match op {
            Op::Map { uv, ripple, .. } => {
                *ripple != 0.
                    || uv.iter().any(|x| {
                        !matches!(
                            x,
                            crate::Transform::Scale { .. } | crate::Transform::Spin { mode: 0, .. }
                        )
                    })
            }
            Op::Fire { .. } | Op::Sequence { .. } => true,
            Op::Color { period, .. } => *period > 0.,
            _ => false,
        })
    }
    pub fn direct(&self) -> bool {
        matches!(self.ops.as_slice(),[Op::Map{uv,ripple,..}] if *ripple==0.&&uv.is_empty())
    }
    pub fn render(&self, images: &[Pixels], w: usize, h: usize, t: f32) -> Option<Vec<u8>> {
        self.render_at(images, w, h, t, t)
    }
    /// Only these operations are independent of geometry and sample coordinates.
    pub fn uniform_color(&self) -> bool {
        self.ops
            .iter()
            .all(|op| matches!(op, Op::Color { .. } | Op::Mix { .. } | Op::Sequence { .. }))
    }
    pub fn fire(&self) -> bool {
        self.ops.iter().any(|o| matches!(o, Op::Fire { .. }))
    }
    /// Only a standalone lookup can be removed from the CPU expression.
    pub fn reflection(&self) -> Option<(&[usize], bool)> {
        match self.ops.as_slice() {
            [Op::Environment { faces, camera }] if matches!(faces.len(), 1 | 6) => {
                Some((faces, *camera))
            }
            _ => None,
        }
    }
    pub fn environment(&self) -> bool {
        self.ops.iter().any(|o| matches!(o, Op::Environment { .. }))
    }
    pub fn vertex(&self) -> bool {
        self.ops.iter().any(|op| matches!(op, Op::Vertex))
    }
    pub fn mixed(&self) -> bool {
        self.ops
            .iter()
            .any(|o| matches!(o, Op::Map { second: true, .. }))
            && self
                .ops
                .iter()
                .any(|o| matches!(o, Op::Map { second: false, .. }))
    }
    pub fn project(
        &self,
        images: &[Pixels],
        w: usize,
        h: usize,
        t: f32,
        point: impl Fn(usize, usize) -> Option<SamplePoint>,
    ) -> Option<Vec<u8>> {
        self.project_at(images, w, h, t, t, point)
    }
    // Axis-aligned maps need width + height address calculations per layer.
    // Build offsets once, including independent dimensions and clamp modes.
    /// Constant image motion in UV units per second. The shader subtracts it
    /// from sample coordinates, just like Transform::Pan in the evaluator.
    pub fn continuous_pan(&self) -> Option<[f32; 2]> {
        let [
            Op::Map {
                uv,
                second: false,
                ripple: 0.,
                gates,
                pixels,
                ..
            },
        ] = self.ops.as_slice()
        else {
            return None;
        };
        let [crate::Transform::Pan { speed }] = uv.as_slice() else {
            return None;
        };
        (gates.is_empty()
            && pixels.is_empty()
            && speed.iter().all(|s| s.is_finite())
            && *speed != [0.; 2])
            .then_some(*speed)
    }
    /// Compile source UVs to (scale, bias, velocity, clamp) for each axis.
    /// Compose in source order. A later scale affects all earlier velocities.
    pub fn linear_uv(&self, op: usize, size: [u32; 2]) -> Option<[[f32; 4]; 2]> {
        let Op::Map {
            uv,
            clamp,
            pixels,
            gates,
            ripple: 0.,
            ..
        } = self.ops.get(op)?
        else {
            return None;
        };
        if !gates.is_empty() || size.contains(&0) {
            return None;
        }
        let mut rows = clamp.map(|c| [1., 0., 0., c as u8 as f32]);
        for (i, transform) in uv.iter().enumerate() {
            for (axis, row) in rows.iter_mut().enumerate() {
                match transform {
                    crate::Transform::Pan { speed } => row[2] -= speed[axis],
                    crate::Transform::Scale { scale, offset } => {
                        let unit = if pixels.contains(&i) {
                            size[axis] as f32
                        } else {
                            1.
                        };
                        row[1] -= offset[axis] / unit;
                        for x in &mut row[..3] {
                            *x *= scale[axis];
                        }
                    }
                    _ => return None,
                }
            }
        }
        rows.iter().flatten().all(|f| f.is_finite()).then_some(rows)
    }
    pub fn linear_mix(&self) -> bool {
        !self.mixed()
            && self.mix_layout().is_some()
            && (0..self.ops.len() - 1).all(|i| self.linear_uv(i, [1, 1]).is_some())
    }
    pub fn animated_mask(&self) -> bool {
        self.linear_mix() && self.moving()
    }
    /// Texture slots and RGB, alpha, gain, flags (invert and absent mask).
    pub fn mix_layout(&self) -> Option<([usize; 3], [u32; 4])> {
        let (
            Op::Mix {
                a: 0,
                b: 1,
                mask,
                rgb,
                alpha,
                gain,
                invert,
            },
            maps,
        ) = self.ops.split_last()?
        else {
            return None;
        };
        let index = |i| match maps.get(i)? {
            Op::Map {
                index, ripple: 0., ..
            } => Some(*index),
            _ => None,
        };
        let third = match (maps.len(), mask) {
            (3, Some(2)) => index(2)?,
            (2, None) => index(0)?,
            _ => return None,
        };
        Some((
            [index(0)?, index(1)?, third],
            [
                *rgb as u32,
                *alpha as u32,
                *gain as u32,
                *invert as u32 + 2 * mask.is_none() as u32,
            ],
        ))
    }
    pub fn mask_indices(&self) -> Option<[usize; 3]> {
        let (indices, settings) = self.mix_layout()?;
        (settings == [5, 3, 1, 0]).then_some(indices)
    }
    fn mask_coords(
        &self,
        i: usize,
        images: &[Pixels],
        w: usize,
        h: usize,
        row_matrix: [[f32; 4]; 2],
    ) -> Option<(usize, Vec<usize>, Vec<usize>)> {
        let Op::Map { index, clamp, .. } = self.ops[i] else {
            return None;
        };
        let img = images.get(index)?;
        if row_matrix[0][1] != 0. || row_matrix[1][0] != 0. || img.width == 0 || img.height == 0 {
            return None;
        }
        let offsets = |axis: usize, n: usize, size: usize| {
            let row = row_matrix[axis];
            (0..n)
                .map(|p| {
                    let v = row[axis] * ((p as f32 + 0.5) / n as f32) + row[2];
                    let v = if clamp[axis] {
                        v.clamp(0., 1.)
                    } else {
                        v.rem_euclid(1.)
                    };
                    ((v * size as f32) as usize).min(size - 1)
                })
                .collect::<Vec<_>>()
        };

        Some((index, offsets(0, w, img.width), offsets(1, h, img.height)))
    }
    fn masked(
        &self,
        images: &[Pixels],
        w: usize,
        h: usize,
        rows: &[[[f32; 4]; 2]],
    ) -> Option<Vec<u8>> {
        let layer = |i: usize| {
            let (index, mut x, mut y) = self.mask_coords(i, images, w, h, rows[i])?;
            let img = &images[index];
            for v in &mut x {
                *v *= 4;
            }
            for v in &mut y {
                *v *= 4 * img.width;
            }
            Some((img.bytes, x, y))
        };
        // A color combiner followed by a separate opacity map does not
        // need a complete per-pixel walk of the graph. Compute address
        // tables once per axis, retaining the evaluator's byte arithmetic.
        if let [
            Op::Map { ripple: 0., .. },
            Op::Map { ripple: 0., .. },
            Op::Mix {
                a: 0,
                b: 1,
                mask: None,
                rgb: 3,
                gain: 1,
                ..
            },
            Op::Map { ripple: 0., .. },
            Op::Mix {
                a: 2,
                b: 3,
                mask: None,
                rgb: 0,
                alpha: 4,
                gain: 1,
                ..
            },
        ] = self.ops.as_slice()
        {
            let (a, ax, ay) = layer(0)?;
            let (b, bx, by) = layer(1)?;
            let (alpha, mx, my) = layer(3)?;
            let mut out = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let i = ay[y] + ax[x];
                    let j = by[y] + bx[x];
                    out.extend_from_slice(&[
                        a[i].saturating_add(b[j]),
                        a[i + 1].saturating_add(b[j + 1]),
                        a[i + 2].saturating_add(b[j + 2]),
                        alpha[my[y] + mx[x] + 3],
                    ]);
                }
            }
            return Some(out);
        }
        self.mask_indices()?;
        let (a, ax, ay) = layer(0)?;
        let (b, bx, by) = layer(1)?;
        let (mask, mx, my) = layer(2)?;
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let i = ay[y] + ax[x];
                let j = by[y] + bx[x];
                let weight = mask[my[y] + mx[x] + 3];
                for k in 0..3 {
                    out.push(blend(a[i + k], b[j + k], weight));
                }
                out.push(a[i + 3]);
            }
        }
        Some(out)
    }
    pub fn render_at(
        &self,
        images: &[Pixels],
        w: usize,
        h: usize,
        t: f32,
        elapsed: f32,
    ) -> Option<Vec<u8>> {
        self.evaluate(images, w, h, t, elapsed, None, 0..h)
    }
    pub fn project_at(
        &self,
        images: &[Pixels],
        w: usize,
        h: usize,
        t: f32,
        elapsed: f32,
        point: impl Fn(usize, usize) -> Option<SamplePoint>,
    ) -> Option<Vec<u8>> {
        self.project_rows(images, w, h, t, elapsed, 0..h, point)
    }
    /// Output a range of rows in the original atlas coordinate system.
    pub fn project_rows(
        &self,
        images: &[Pixels],
        w: usize,
        h: usize,
        t: f32,
        elapsed: f32,
        rows: std::ops::Range<usize>,
        point: impl Fn(usize, usize) -> Option<SamplePoint>,
    ) -> Option<Vec<u8>> {
        self.evaluate(images, w, h, t, elapsed, Some(&point), rows)
    }
    fn evaluate(
        &self,
        images: &[Pixels],
        w: usize,
        h: usize,
        t: f32,
        elapsed: f32,
        projection: Option<&dyn Fn(usize, usize) -> Option<SamplePoint>>,
        scan: std::ops::Range<usize>,
    ) -> Option<Vec<u8>> {
        if scan.is_empty()
            || scan.end > h
            || !elapsed.is_finite()
            || !self.valid()
            || !t.is_finite()
            || !(1..=4096).contains(&w)
            || !(1..=4096).contains(&h)
            || w * h > 4194304
            || images.len() != self.ids.len()
            || images.iter().any(|m| {
                m.width == 0
                    || m.height == 0
                    || m.width.checked_mul(m.height).and_then(|v| v.checked_mul(4))
                        != Some(m.bytes.len())
            })
        {
            return None;
        }
        let mut colors = [[0u8; 4]; 96];
        let mut rows = [[[0f32; 4]; 2]; 96];
        let mut frames = [(0, 0, 0.); 96];
        for (i, op) in self.ops.iter().enumerate() {
            match op {
                Op::Map {
                    index,
                    uv,
                    pixels,
                    gates,
                    ..
                } => {
                    rows[i] = matrix(
                        uv,
                        pixels,
                        gates,
                        elapsed,
                        images[*index].width,
                        images[*index].height,
                        t,
                    )?;
                }
                Op::Sequence {
                    steps,
                    looping,
                    clock,
                    ..
                } => {
                    frames[i] = Program {
                        sequence: steps.clone(),
                        looping: *looping,
                        ..Default::default()
                    }
                    .frame(clock.at(t))
                }
                Op::Color {
                    a,
                    b,
                    period,
                    phase,
                    sine,
                } => {
                    let f = if *period > 0. {
                        (t / period + phase).rem_euclid(1.)
                    } else {
                        0.
                    };
                    let v = if *sine {
                        (1. - (f * std::f32::consts::TAU).cos()) * 0.5
                    } else {
                        1. - (2. * f - 1.).abs()
                    };
                    colors[i] = lerp(*a, *b, v)
                }
                _ => (),
            }
        }
        if projection.is_none()
            && let Some(bytes) = self.masked(images, w, h, &rows)
        {
            return Some(bytes);
        }
        let mut out = Vec::with_capacity(w * scan.len() * 4);
        for y in scan {
            for x in 0..w {
                let u = (x as f32 + 0.5) / w as f32;
                let v = (y as f32 + 0.5) / h as f32;
                let sample = projection.and_then(|point| point(x, y));
                for (i, op) in self.ops.iter().enumerate() {
                    colors[i] = match *op {
                        Op::Fire {
                            heat,
                            render,
                            effect,
                            palette,
                        } => {
                            let [x, y] = sample.map_or([u, v], |s| s.uv[0]);
                            flame(x, y, t, heat, render, effect, palette.map(|i| &images[i]))
                        }
                        Op::Environment { ref faces, camera } => {
                            let tau = std::f32::consts::TAU;
                            let [x, y, z] = sample
                                .map(|s| {
                                    if camera {
                                        s.camera_direction
                                    } else {
                                        s.direction
                                    }
                                })
                                .unwrap_or_else(|| {
                                    let a = (u - 0.5) * tau;
                                    let b = (0.5 - v) * tau * 0.5;
                                    [a.sin() * b.cos(), b.sin(), a.cos() * b.cos()]
                                });
                            let (face, s, t) = if faces.len() == 6 {
                                cube_uv(x, y, z)
                            } else {
                                let m = &images[faces[0]];
                                if m.width == 2 * m.height {
                                    (
                                        0,
                                        (0.5 + x.atan2(z) / tau).rem_euclid(1.),
                                        0.5 - y.clamp(-1., 1.).asin() * 2. / tau,
                                    )
                                } else {
                                    let k = (8. * (1. + z)).max(0.000001).sqrt();
                                    (0, 0.5 + x / k, 0.5 - y / k)
                                }
                            };
                            let p = &images[faces[face]];
                            let j = 4
                                * ((s * p.width as f32).clamp(0., (p.width - 1) as f32) as usize
                                    + p.width
                                        * ((t * p.height as f32).clamp(0., (p.height - 1) as f32)
                                            as usize));
                            p.bytes[j..j + 4].try_into().ok()?
                        }
                        Op::Map {
                            index,
                            second,
                            ripple,
                            clamp,
                            ..
                        } => {
                            let [u, v] = sample.map_or([u, v], |s| s.uv[second as usize]);
                            let m = &images[index];
                            if ripple != 0. {
                                let [x, y] = wave(u, v, t, ripple);
                                let projected = rows[i].map(|r| r[0] * x + r[1] * y + r[2]);
                                bilinear(m, projected)
                            } else {
                                let coord = |axis: usize, size: usize| {
                                    let r = rows[i][axis];
                                    let pos = r[0] * u + r[1] * v + r[2];
                                    let address = if clamp[axis] {
                                        pos.clamp(0., 1.)
                                    } else {
                                        pos.rem_euclid(1.)
                                    };
                                    ((address * size as f32) as usize).min(size - 1)
                                };
                                let j = 4 * (coord(0, m.width) + m.width * coord(1, m.height));
                                m.bytes[j..j + 4].try_into().ok()?
                            }
                        }
                        Op::Vertex => sample.map_or([255; 4], |p| p.color),
                        Op::Color { .. } => continue,
                        Op::Sequence { .. } => {
                            let (a, b, f) = frames[i];
                            lerp(colors[a], colors[b], f)
                        }
                        Op::Mix {
                            a,
                            b,
                            mask,
                            rgb,
                            alpha,
                            gain,
                            invert,
                        } => {
                            let (a, b, m) =
                                (colors[a], colors[b], mask.map_or([255; 4], |n| colors[n]));
                            let weight = if invert { 255 - m[3] } else { m[3] };
                            let mut result = [0; 4];
                            for k in 0..3 {
                                let (x, y) = (a[k] as i32, b[k] as i32);
                                let c = match rgb {
                                    0 => x,
                                    1 => y,
                                    2 => (x * y + 127) / 255,
                                    3 => x + y,
                                    4 => x - y,
                                    5 => blend(x as u8, y as u8, weight) as i32,
                                    6 => x + y * weight as i32 / 255,
                                    _ => m[k] as i32,
                                };
                                result[k] = (c * gain as i32).clamp(0, 255) as u8;
                            }
                            result[3] = match alpha {
                                0 => weight,
                                1 => (a[3] as u16 * b[3] as u16 / 255) as u8,
                                2 => a[3].saturating_add(b[3]),
                                3 => a[3],
                                4 => b[3],
                                _ => 255,
                            };
                            result
                        }
                    }
                }
                out.extend_from_slice(&colors[self.ops.len() - 1]);
            }
        }
        Some(out)
    }
}
fn blend(x: u8, y: u8, weight: u8) -> u8 {
    let w = weight as u32;
    ((x as u32 * (255 - w) + y as u32 * w + 127) / 255) as u8
}
fn lerp(a: [u8; 4], b: [u8; 4], v: f32) -> [u8; 4] {
    std::array::from_fn(|i| (a[i] as f32 * (1. - v) + b[i] as f32 * v).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_address_modes_and_uv_compatibility() {
        let make = |clamp, speed| Plan {
            ids: vec![format!("tex-{:032x}", 1)],
            ops: vec![Op::Map {
                index: 0,
                clamp,
                second: false,
                ripple: 0.,
                uv: vec![crate::Transform::Pan { speed: [speed, 0.] }],
                pixels: vec![],
                gates: vec![],
            }],
        };
        let image = Pixels {
            width: 2,
            height: 2,
            bytes: &[1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255],
        };
        for (clamp, expected) in [
            ([false, false], 2),
            ([true, false], 1),
            ([false, true], 4),
            ([true, true], 3),
        ] {
            let p = make(clamp, 1.);
            let v = p
                .project(std::slice::from_ref(&image), 1, 1, 0., |_, _| {
                    Some(SamplePoint {
                        color: [255; 4],
                        uv: [[-0.25, 1.25]; 2],
                        direction: [0.; 3],
                        camera_direction: [0.; 3],
                    })
                })
                .unwrap();
            assert_eq!(v[0], expected);
            assert!(p.common_uv(&make([false; 2], 1.), [2, 2], [4, 4]));
            assert!(!p.common_uv(&make(clamp, 2.), [2, 2], [2, 2]));
        }
    }
    #[test]
    fn gpu_pan_uses_animation_time_only_for_single_map() {
        let mut plan = Plan {
            ids: vec![format!("tex-{:032x}", 1)],
            ops: vec![Op::Map {
                index: 0,
                second: false,
                uv: vec![crate::Transform::Pan { speed: [0.125, 0.] }],
                pixels: vec![],
                gates: vec![],
                ripple: 0.,
                clamp: [false; 2],
            }],
        };
        assert_eq!(plan.continuous_pan(), Some([0.125, 0.]));
        let a = plan.affine(64, 32, 0.).unwrap();
        let b = plan.affine(64, 32, 2.).unwrap();
        assert_ne!(a, b);
        assert_eq!(a[1], b[1]);
        plan.ops.push(color([255; 4]));
        assert!(plan.continuous_pan().is_none());
        assert!(plan.affine(64, 32, 1.).is_none());
    }
    #[test]
    #[ignore = "manual CPU timing for the inspection scene"]
    fn pan_update_cost() {
        use std::{hint::black_box, time::Instant};
        let plan = Plan {
            ids: vec![format!("tex-{:032x}", 1)],
            ops: vec![Op::Map {
                index: 0,
                second: false,
                uv: vec![crate::Transform::Pan { speed: [0.125, 0.] }],
                pixels: vec![],
                gates: vec![],
                ripple: 0.,
                clamp: [false; 2],
            }],
        };
        let pixels = [Pixels {
            bytes: &vec![64; 256 * 256 * 4],
            width: 256,
            height: 256,
        }];
        let start = Instant::now();
        for i in 0..20 {
            black_box(plan.render(&pixels, 256, 256, i as f32 / 20.).unwrap());
        }
        let cpu = start.elapsed() / 20;
        let start = Instant::now();
        for i in 0..100000 {
            black_box(plan.affine(256, 256, black_box(i as f32) / 20.).unwrap());
        }
        println!(
            "256x256 pan CPU raster {cpu:?}, matrix {:?} per update",
            start.elapsed() / 100000
        );
    }
    fn color(c: [u8; 4]) -> Op {
        Op::Color {
            a: c,
            b: c,
            period: 0.,
            phase: 0.,
            sine: false,
        }
    }
    #[test]
    fn moving_sum_with_opacity_matches_reference_pixel_for_pixel() {
        let map = |index, speed| Op::Map {
            index,
            second: false,
            ripple: 0.,
            clamp: [false, true],
            uv: vec![crate::Transform::Pan {
                speed: [speed, -0.33],
            }],
            pixels: vec![],
            gates: vec![],
        };
        let mix = |a, b, rgb, alpha| Op::Mix {
            a,
            b,
            rgb,
            alpha,
            mask: None,
            gain: 1,
            invert: false,
        };
        let p = Plan {
            ids: (0..2).map(|n| format!("tex-{n:032x}")).collect(),
            ops: vec![
                map(0, 0.),
                map(1, 1.),
                mix(0, 1, 3, 3),
                map(0, 0.),
                mix(2, 3, 0, 4),
            ],
        };
        let images = [
            Pixels {
                width: 2,
                height: 1,
                bytes: &[200, 12, 100, 11, 10, 42, 240, 92],
            },
            Pixels {
                width: 1,
                height: 2,
                bytes: &[255, 0, 255, 0, 4, 32, 50, 222],
            },
        ];
        for t in [0., 0.13, 0.44, 2.25] {
            let fast = p.render(&images, 9, 5, t).unwrap();
            let reference = p.project(&images, 9, 5, t, |_, _| None).unwrap();
            assert_eq!(fast, reference);
        }
    }
    #[test]
    fn masks_and_opacity_use_independent_inputs() {
        let mut plan = Plan {
            ids: vec![],
            ops: vec![
                color([255, 0, 0, 22]),
                color([0, 0, 255, 185]),
                color([1, 1, 1, 128]),
                Op::Mix {
                    a: 0,
                    b: 1,
                    mask: Some(2),
                    gain: 1,
                    invert: false,
                    rgb: 5,
                    alpha: 4,
                },
            ],
        };
        assert_eq!(plan.render(&[], 1, 1, 0.).unwrap(), [127, 0, 128, 185]);
        plan.ops.push(Op::Mix {
            a: 3,
            b: 0,
            mask: None,
            gain: 1,
            invert: false,
            rgb: 0,
            alpha: 4,
        });
        assert_eq!(plan.render(&[], 1, 1, 0.).unwrap(), [127, 0, 128, 22]);
    }
    #[test]
    fn pan_moves_image_right_and_up_in_preview_and_gpu_coordinates() {
        // FDarkElf.Boots.FDarkelf_m004_t3110_b, layer pp11.
        let plan = Plan {
            ids: vec![format!("tex-{:032x}", 1)],
            ops: vec![Op::Map {
                index: 0,
                second: false,
                ripple: 0.,
                clamp: [false; 2],
                pixels: vec![],
                gates: vec![],
                uv: vec![crate::Transform::Pan {
                    speed: [0.18477592, -0.076536685],
                }],
            }],
        };
        let [u, v] = plan.affine(16, 16, 1.).unwrap();
        assert!(u[2] < 0. && v[2] > 0.);
        let mut bytes = vec![0; 16 * 16 * 4];
        bytes[4 * (8 * 16 + 8)] = 255;
        let src = [Pixels {
            width: 16,
            height: 16,
            bytes: &bytes,
        }];
        let frame = plan.render(&src, 16, 16, 1.).unwrap();
        assert_eq!(frame[4 * (7 * 16 + 11)], 255);
        assert_eq!(frame[4 * (9 * 16 + 5)], 0);
    }
    #[test]
    fn independent_uv_paths_wrap_and_reject_bad_buffers() {
        let plan = Plan {
            ids: vec![format!("tex-{}", "1".repeat(32))],
            ops: vec![Op::Map {
                second: false,
                ripple: 0.,
                clamp: [false; 2],
                index: 0,
                uv: vec![crate::Transform::Pan { speed: [-0.5, 0.] }],
                pixels: vec![],
                gates: vec![],
            }],
        };
        let src = [Pixels {
            width: 2,
            height: 1,
            bytes: &[16, 8, 4, 0, 1, 2, 3, 255],
        }];
        assert_eq!(
            plan.render(&src, 2, 1, 1.).unwrap(),
            [1, 2, 3, 255, 16, 8, 4, 0]
        );
        assert_eq!(plan.render(&src, 2, 1, 2.).unwrap(), src[0].bytes);
        assert!(plan.render(&[], 2, 1, 1.).is_none());
        assert!(plan.render(&src, usize::MAX, 1, 1.).is_none());
    }
    #[test]
    fn large_preview_is_bounded() {
        let plan = Plan {
            ids: vec![],
            ops: vec![color([10; 4])],
        };
        assert_eq!(plan.render(&[], 2048, 1, 0.).unwrap().len(), 8192);
        assert!(plan.render(&[], 4096, 1025, 0.).is_none());
    }
    #[test]
    fn invalid_forward_reference_is_rejected() {
        let plan = Plan {
            ids: vec![],
            ops: vec![Op::Sequence {
                action: 0,
                clock: Default::default(),
                steps: vec![Step {
                    layer: 0,
                    seconds: 1.,
                    fade: false,
                }],
                looping: true,
            }],
        };
        assert!(plan.render(&[], 1, 1, 0.).is_none());
    }
}

// UE2 shininess to perceptual roughness is an editor approximation.
// StandardMaterial applies a factor of 0.5 to a bound specular mask.
pub fn specular_params(power: f32, strength: f32, active: bool, mask: bool) -> (f32, f32) {
    if !active {
        return (0.9, 0.5);
    }
    let exponent = if power > 0. { power.min(8192.) } else { 32. };
    let weight = if strength > 0. { strength.min(2.) } else { 1. };
    (
        (2. / (exponent + 2.)).sqrt().sqrt(),
        weight * if mask { 1. } else { 0.5 },
    )
}

#[test]
fn specular_weight_and_gloss() {
    assert_eq!(specular_params(0., 0., false, false), (0.9, 0.5));
    let (regular, weight) = specular_params(0., 0., true, false);
    let (tight, masked) = specular_params(128., 0., true, true);
    assert!(tight > 0. && tight < regular);
    assert_eq!(masked, 2. * weight);
    assert_eq!(specular_params(64., 1.5, true, false).1, 0.75);
}
fn cube_uv(x: f32, y: f32, z: f32) -> (usize, f32, f32) {
    let (a, b, c) = (x.abs(), y.abs(), z.abs());
    let (face, u, v, major) = if a >= b && a >= c {
        if x > 0. {
            (0, -z, -y, a)
        } else {
            (1, z, -y, a)
        }
    } else if b >= c {
        if y > 0. { (2, x, z, b) } else { (3, x, -z, b) }
    } else if z > 0. {
        (4, x, -y, c)
    } else {
        (5, -x, -y, c)
    };
    let project = |t: f32| (0.5 + 0.5 * t / major).clamp(0., 1. - f32::EPSILON);
    (face, project(u), project(v))
}

#[test]
fn cube_centers_and_edges() {
    for (i, [x, y, z]) in [
        [1., 0., 0.],
        [-1., 0., 0.],
        [0., 1., 0.],
        [0., -1., 0.],
        [0., 0., 1.],
        [0., 0., -1.],
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(cube_uv(x, y, z), (i, 0.5, 0.5));
    }
    assert!(cube_uv(1., -1., 0.).2 < 1.);
}

// Periodic height gradient. Integer spatial frequencies keep tile edges continuous.
fn wave(u: f32, v: f32, t: f32, amp: f32) -> [f32; 2] {
    let tau = std::f32::consts::TAU;
    let phase = t.rem_euclid(8.) / 8.;
    let a = (tau * (3. * u + 4. * v - 3. * phase)).sin();
    let b = (tau * (5. * u - 2. * v + 4. * phase)).sin();
    let c = (tau * (u + 7. * v - 5. * phase)).sin();
    let k = amp.clamp(-32., 32.) / 128.;
    [
        u + k * (0.3 * a + 0.5 * b + 0.1 * c),
        v + k * (0.4 * a - 0.2 * b + 0.35 * c),
    ]
}
fn bilinear(m: &Pixels, [u, v]: [f32; 2]) -> [u8; 4] {
    let axis = |x: f32, n: usize| {
        let p = x.rem_euclid(1.) * n as f32 - 0.5;
        let a = (p.floor() as isize).rem_euclid(n as isize) as usize;
        (a, (a + 1) % n, p - p.floor())
    };
    let (x, r, fx) = axis(u, m.width);
    let (y, b, fy) = axis(v, m.height);
    let row = |j: usize| {
        let at = |i: usize| {
            let k = 4 * (j * m.width + i);
            m.bytes[k..k + 4].try_into().unwrap()
        };
        lerp(at(x), at(r), fx)
    };
    lerp(row(y), row(b), fy)
}
#[test]
fn wet_tiles_and_interpolates() {
    let p = Pixels {
        width: 2,
        height: 1,
        bytes: &[0, 0, 0, 255, 200, 80, 0, 255],
    };
    assert_eq!(bilinear(&p, [0., 0.5]), [100, 40, 0, 255]);
    assert_eq!(bilinear(&p, [-0.25, 0.5]), [200, 80, 0, 255]);
    let a = wave(0., 0.2, 1., 1.);
    let b = wave(1., 0.2, 9., 1.);
    assert!((b[0] - a[0] - 1.).abs() < 1e-5 && (b[1] - a[1]).abs() < 1e-5);
    assert_eq!(wave(0.1, 0.2, 1., 0.), [0.1, 0.2]);
}
fn flame(
    u: f32,
    v: f32,
    t: f32,
    heat: f32,
    render: f32,
    effect: [f32; 3],
    palette: Option<&Pixels>,
) -> [u8; 4] {
    let phase = t.rem_euclid(4.) / 4.;
    let offset = effect[2] / 255.;
    let frequency = (effect[1] / 255.).clamp(0., 1.);
    let heat = (heat / 255.).clamp(0., 1.);
    let area = (effect[0] / 255.).clamp(0., 1.);
    let tau = std::f32::consts::TAU;
    let time = tau * (phase + offset);
    let x = u * tau;
    let y = v * tau;
    let rise = y + time * (1. + (frequency * 4.).round());
    let turbulence = (x * 3. + (rise + x).sin()).sin()
        + (x * 5. - rise * 2. + time).sin() * 0.5
        + (x * 9. + rise * 3.).cos() * 0.25;
    let field = (0.5 + 0.3 * turbulence + 0.18 * (y + time).sin()) * heat + area - 0.25;
    let level = field.clamp(0., 1.) * render.clamp(0., 255.);

    let i = level.round() as usize;
    if let Some(p) = palette {
        let last = p.width * p.height - 1;
        let pos = (level / 255.) * last as f32;
        let at = |j: usize| p.bytes[4 * j..4 * j + 4].try_into().unwrap();
        let lo = (pos as usize).min(last);
        return lerp(at(lo), at((lo + 1).min(last)), pos.fract());
    }
    [
        (i * 2).min(255) as u8,
        (i * 2).saturating_sub(160).min(255) as u8,
        (i * 3).saturating_sub(510) as u8,
        i as u8,
    ]
}
#[derive(Clone, Copy)]
pub struct SamplePoint {
    pub color: [u8; 4],
    pub uv: [[f32; 2]; 2],
    pub direction: [f32; 3],
    pub camera_direction: [f32; 3],
}

#[test]
fn mixed_uv_samples_two_points_and_preserves_alpha() {
    let plan = Plan {
        ids: vec![format!("tex-{:032x}", 1)],
        ops: vec![
            Op::Map {
                index: 0,
                second: false,
                uv: vec![],
                pixels: vec![],
                gates: vec![],
                ripple: 0.,
                clamp: [false; 2],
            },
            Op::Map {
                index: 0,
                second: true,
                uv: vec![],
                pixels: vec![],
                gates: vec![],
                ripple: 0.,
                clamp: [false; 2],
            },
            Op::Mix {
                a: 0,
                b: 1,
                mask: None,
                rgb: 0,
                alpha: 4,
                gain: 1,
                invert: false,
            },
        ],
    };
    let image = Pixels {
        width: 2,
        height: 1,
        bytes: &[10, 20, 30, 0, 255, 255, 255, 99],
    };
    assert!(plan.mixed());
    assert_eq!(
        plan.project(&[image], 1, 1, 0., |_, _| Some(SamplePoint {
            color: [255; 4],
            uv: [[0., 0.], [0.75, 0.]],
            camera_direction: [0., 0., 1.],
            direction: [0., 0., 1.]
        }))
        .unwrap(),
        [10, 20, 30, 99]
    );
}
#[test]
fn fire_moves_and_repeats() {
    let plan = Plan {
        ids: vec![],
        ops: vec![Op::Fire {
            heat: 255.,
            render: 255.,
            effect: [64., 42., 0.],
            palette: None,
        }],
    };
    let frame = |t| plan.render(&[], 32, 32, t).unwrap();
    assert!(plan.moving());
    assert_ne!(frame(0.), frame(1.));
    assert_eq!(frame(0.), frame(0.));
}

#[test]
fn triggered_uv_has_independent_clock() {
    let plan = Plan {
        ids: vec![format!("tex-{:032x}", 1)],
        ops: vec![Op::Map {
            index: 0,
            second: false,
            ripple: 0.,
            clamp: [false; 2],
            pixels: vec![],
            uv: vec![
                crate::Transform::Pan { speed: [1., 0.] },
                crate::Transform::Pan { speed: [0., 1.] },
            ],
            gates: vec![(1, 2.)],
        }],
    };
    assert!(plan.valid());
    let [u, v] = plan.affine_at(32, 32, 5., 0.).unwrap();
    assert_eq!((u[2], v[2]), (-5., 0.));
    assert_eq!(plan.affine_at(32, 32, 6., 4.).unwrap()[1][2], -2.);
}

#[test]
fn vertex_layer_uses_interpolated_mesh_color_and_white_without_mesh() {
    let p = Plan {
        ids: vec![],
        ops: vec![Op::Vertex],
    };
    assert_eq!(p.render(&[], 1, 1, 0.).unwrap(), [255; 4]);
    assert_eq!(
        p.project(&[], 1, 1, 0., |_, _| Some(SamplePoint {
            uv: [[0.; 2]; 2],
            direction: [0.; 3],
            camera_direction: [0.; 3],
            color: [18, 55, 99, 121]
        }))
        .unwrap(),
        [18, 55, 99, 121]
    );
}

#[test]
fn reflection_space_selects_camera_or_world_face() {
    let data = [[11u8; 4], [22; 4], [33; 4], [44; 4], [55; 4], [66; 4]];
    let images = data.each_ref().map(|bytes| Pixels {
        width: 1,
        height: 1,
        bytes,
    });
    for (camera, expected) in [(false, 11), (true, 55)] {
        let plan = Plan {
            ids: (0..6).map(|i| format!("tex-{i:032x}")).collect(),
            ops: vec![Op::Environment {
                camera,
                faces: (0..6).collect(),
            }],
        };
        assert_eq!(
            plan.reflection(),
            Some((&[0usize, 1, 2, 3, 4, 5][..], camera))
        );
        let pixel = plan
            .project(&images, 1, 1, 0., |_, _| {
                Some(SamplePoint {
                    color: [255; 4],
                    uv: [[0.; 2]; 2],
                    direction: [1., 0., 0.],
                    camera_direction: [0., 0., 1.],
                })
            })
            .unwrap();
        assert_eq!(pixel[0], expected);
        let point = |x: usize, y: usize| {
            Some(SamplePoint {
                color: [255; 4],
                uv: [[0.; 2]; 2],
                direction: if y > x { [1., 0., 0.] } else { [-1., 0., 0.] },
                camera_direction: if y == 2 { [0., 1., 0.] } else { [0., 0., 1.] },
            })
        };
        let full = plan.project_at(&images, 4, 5, 0., 0., point).unwrap();
        let slices = [0..2, 2..4, 4..5]
            .map(|r| plan.project_rows(&images, 4, 5, 0., 0., r, point).unwrap())
            .concat();
        assert_eq!(full, slices);
        assert!(
            plan.project_rows(&images, 4, 5, 0., 0., 4..6, point)
                .is_none()
        );
    }
}

#[test]
fn independent_sequence_actions() {
    let mut clock = SequenceClock::default();
    clock.trigger(0, 1.);
    assert_eq!(clock.at(2.), 2.);
    clock.trigger(1, 2.);
    assert_eq!(clock.at(3.), 1.);
    clock.trigger(2, 3.);
    assert_eq!(clock.at(6.), 1.);
    clock.trigger(2, 6.);
    assert_eq!(clock.at(7.), 2.);
    clock.trigger(3, 7.);
    clock.trigger(3, 9.);
    assert_eq!(clock.at(10.), 2.);
}

#[cfg(test)]
fn check_masked_frame(size: usize) {
    let mut ops = vec![];
    let mut ids = vec![];
    let mut buffers = vec![];
    for (i, (width, height)) in [(size, size), (size / 2, size / 4), (size, size / 2)]
        .into_iter()
        .enumerate()
    {
        ids.push(format!("tex-{i:032x}"));
        ops.push(Op::Map {
            index: i,
            uv: if i == 1 {
                vec![crate::Transform::Pan {
                    speed: [-0.21, 0.17],
                }]
            } else {
                vec![]
            },
            clamp: [false, i == 1],
            second: false,
            pixels: vec![],
            gates: vec![],
            ripple: 0.,
        });
        buffers.push((
            width,
            height,
            (0..width * height * 4)
                .map(|j| ((j * 61 + 39 * i) % 251) as u8)
                .collect::<Vec<_>>(),
        ));
    }
    ops.push(Op::Mix {
        a: 0,
        b: 1,
        mask: Some(2),
        rgb: 5,
        alpha: 3,
        gain: 1,
        invert: false,
    });
    let plan = Plan { ids, ops };
    let images = buffers
        .iter()
        .map(|(w, h, b)| Pixels {
            bytes: b,
            width: *w,
            height: *h,
        })
        .collect::<Vec<_>>();
    for t in [0., 0.6, 4.2] {
        let start = std::time::Instant::now();
        let reference = plan.project(&images, size, size, t, |_, _| None).unwrap();
        let old = start.elapsed();
        let start = std::time::Instant::now();
        let actual = plan.render(&images, size, size, t).unwrap();
        println!(
            "masked {size} t={t}: reference {old:?}, optimized {:?}",
            start.elapsed()
        );
        assert!(actual == reference);
        let uv = [0, 1, 2].map(|i| {
            plan.linear_uv(i, [images[i].width as u32, images[i].height as u32])
                .unwrap()
        });
        for y in 0..size {
            for x in 0..size {
                let sample = |layer: usize, channel: usize| {
                    let image = &images[layer];
                    let coord = |p: usize, n: usize, row: [f32; 4]| {
                        let value = ((p as f32 + 0.5) / size as f32) * row[0] + row[1] + row[2] * t;
                        let v = if row[3] > 0. {
                            value.clamp(0., 1.)
                        } else {
                            value.rem_euclid(1.)
                        };
                        ((v * n as f32) as usize).min(n - 1)
                    };
                    let u = coord(x, image.width, uv[layer][0]);
                    let v = coord(y, image.height, uv[layer][1]);
                    image.bytes[(v * image.width + u) * 4 + channel]
                };
                for c in 0..3 {
                    assert_eq!(
                        blend(sample(0, c), sample(1, c), sample(2, 3)),
                        reference[(y * size + x) * 4 + c]
                    );
                }
            }
        }
    }
}
#[test]
fn independent_masked_paths() {
    check_masked_frame(37);
}
#[test]
#[ignore = "CPU comparison"]
fn masked_timing() {
    check_masked_frame(512);
}

#[test]
fn gpu_mix_layout_preserves_operations_and_optional_mask() {
    for has_mask in [false, true] {
        for rgb in 0..8 {
            for alpha in 0..6 {
                let mut ops = Vec::new();
                for i in 0..if has_mask { 3 } else { 2 } {
                    ops.push(Op::Map {
                        index: i,
                        uv: vec![crate::Transform::Pan {
                            speed: [i as f32, 0.],
                        }],
                        pixels: vec![],
                        gates: vec![],
                        second: false,
                        ripple: 0.,
                        clamp: [false; 2],
                    });
                }
                ops.push(Op::Mix {
                    a: 0,
                    b: 1,
                    mask: has_mask.then_some(2),
                    rgb,
                    alpha,
                    gain: 4,
                    invert: true,
                });
                let plan = Plan {
                    ids: (0..3).map(|i| format!("tex-{i:032x}")).collect(),
                    ops,
                };
                assert!(plan.valid() && plan.animated_mask());
                let (indices, settings) = plan.mix_layout().unwrap();
                assert_eq!(indices, [0, 1, if has_mask { 2 } else { 0 }]);
                assert_eq!(
                    settings,
                    [rgb as u32, alpha as u32, 4, if has_mask { 1 } else { 3 }]
                );
                assert!(plan.mask_indices().is_none());
                for i in 0..if has_mask { 3 } else { 2 } {
                    let rows = plan.linear_uv(i, [2, 1]).unwrap();
                    assert_eq!(rows[0][0], 1.);
                    assert_eq!(rows[1], [1., 0., 0., 0.]);
                    assert_eq!(rows[0][2], -(i as f32));
                }
            }
        }
    }
}

#[test]
fn linear_uv_preserves_order_pixels_address_and_time() {
    use crate::Transform::{Pan, Scale};
    let mut plan = Plan {
        ids: vec![format!("tex-{:032x}", 1)],
        ops: vec![Op::Map {
            index: 0,
            second: false,
            uv: vec![
                Pan {
                    speed: [0.125, -0.25],
                },
                Scale {
                    scale: [2., -0.5],
                    offset: [16., 8.],
                },
                Pan {
                    speed: [0.5, 0.125],
                },
            ],
            pixels: vec![1],
            gates: vec![],
            ripple: 0.,
            clamp: [false, true],
        }],
    };
    let rows = plan.linear_uv(0, [128, 32]).unwrap();
    assert_eq!(rows, [[2., -0.25, -0.75, 0.], [-0.5, 0.125, -0.25, 1.]]);
    for t in [0., 0.25, 17.] {
        let reference = plan.affine(128, 32, t).unwrap();
        for i in 0..2 {
            assert_eq!(rows[i][1] + t * rows[i][2], reference[i][2]);
            assert_eq!(rows[i][0], reference[i][i]);
        }
    }
    if let Op::Map { gates, .. } = &mut plan.ops[0] {
        gates.push((0, 1.));
    }
    assert!(plan.linear_uv(0, [128, 32]).is_none());
}
