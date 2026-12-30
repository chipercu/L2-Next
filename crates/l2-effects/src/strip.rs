//! Spatial paths in client centimetres. All types can be sampled at any time.
use super::*;
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EndPoint {
    offset: Ranges,
    weight: f32,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
pub struct StripParams {
    pub strip: String,
    pub sample_rate: f32,
    pub num_points: i32,
    pub ribbon_width: f32,
    pub point_origin_offset: f32,
    pub min_sample_dist: f32,
    pub min_sample_dot: f32,
    #[serde(rename = "bLengthBasedTextureU")]
    pub length_based_u: bool,
    #[serde(rename = "RibbonTextureUScale")]
    pub ribbon_u: f32,
    #[serde(rename = "RibbonTextureVScale")]
    pub ribbon_v: f32,
    pub line_segments_range: Range,
    pub time_before_visible_range: Range,
    pub time_between_segments_range: Range,
    pub determine_end_point_by: u8,
    pub ignore_floor: bool,
    pub use_branching: bool,
    pub branch_emitter_ref: Option<i32>,
    pub branch_probability: Option<Range>,
    #[serde(rename = "BranchHFPointsRange")]
    pub branch_points: Option<Range>,
    pub branch_spawn_amount_range: Option<Range>,
    pub linkup_lifetime: bool,
    pub beam_end_points: Vec<EndPoint>,
    pub beam_distance_range: Range,
    pub high_frequency_points: i32,
    pub low_frequency_points: i32,
    pub low_frequency_noise_range: Ranges,
    pub high_frequency_noise_range: Ranges,
    #[serde(rename = "BeamTextureUScale")]
    pub u: f32,
    #[serde(rename = "BeamTextureVScale")]
    pub v: f32,
    pub point_life_time: f32,
    pub max_points_per_trail: i32,
    pub distance_threshold: f32,
    pub trail_shade_type: u8,
    pub trail_location: u8,
    pub use_crossed_sheets: bool,
    pub attach_emitter_index_ref: Option<i32>,
    pub max_trail_twist_angle: i32,
    pub velocity_min_threshold: f32,
    pub velocity_max_threshold: f32,
    pub rotating_sheets: i32,
    pub noise_determines_end_point: bool,
    #[serde(rename = "DynamicHFNoiseRange")]
    pub dynamic_noise: Ranges,
    #[serde(rename = "DynamicHFNoisePointsRange")]
    pub dynamic_points: Range,
    pub dynamic_time_between_noise_range: Range,
    #[serde(rename = "bApllyLFNoiseSmootly")]
    pub smooth_low: bool,
    #[serde(rename = "bApllyBezierCurve")]
    pub bezier: bool,
    pub control_points: Vec<[f32; 8]>,
    pub rendering_density: i32,
    pub use_low_frequency_scale: bool,
    pub use_high_frequency_scale: bool,
    #[serde(rename = "LFScaleFactors")]
    pub low_scale: Vec<Key>,
    #[serde(rename = "HFScaleFactors")]
    pub high_scale: Vec<Key>,
    #[serde(rename = "LFScaleRepeats")]
    pub low_repeats: f32,
    #[serde(rename = "HFScaleRepeats")]
    pub high_repeats: f32,
}
impl StripParams {
    /// Walk backwards along the actual trajectory, never across a respawn.
    /// A zero interval in Engine.u has no explicit clock. Sample at 60 Hz for preview.
    pub fn spark(&self, seed: u32, age: f32, mut at: impl FnMut(f32) -> Option<Vec3>) -> Vec<Vec3> {
        let mut rng = Random::stream(seed, 92);
        let n = rng.sample(self.line_segments_range).round().clamp(1., 64.) as usize;
        let wait = rng.sample(self.time_before_visible_range).max(0.);
        if age < wait {
            return vec![];
        }
        let step = rng.sample(self.time_between_segments_range);
        let step = if step > 0. { step } else { 1. / 60. };
        let mut out = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let t = (i as f32 * step).min(age);
            if let Some(point) = at(t) {
                out.push(point)
            }
            if t >= age {
                break;
            }
        }
        out
    }
    /// Center and half span at each sample in client centimetres. Preserve
    /// the two edges as the blade rolls, including turns about a stationary grip.
    pub fn ribbon(
        &self,
        age: f32,
        mut at: impl FnMut(f32) -> Option<(Vec3, Vec3)>,
    ) -> Vec<(Vec3, Vec3, f32)> {
        let n = self.num_points.clamp(2, 128) as usize;
        let mut points = Vec::with_capacity(n);
        let mut length = 0.;
        let mut last: Option<(Vec3, Vec3)> = None;
        for i in 0..n {
            let t = (i as f32 * self.sample_rate.max(0.0001)).min(age);
            let Some((anchor, span)) = at(t) else { break };
            let center = anchor + span * (1. - 2. * self.point_origin_offset);
            if let Some((prev, side)) = last {
                let delta = center.distance(prev);
                if t < age
                    && delta < self.min_sample_dist
                    && side.normalize_or_zero().dot(span.normalize_or_zero()) >= self.min_sample_dot
                {
                    continue;
                }
                length += if self.length_based_u {
                    ((center + span).distance(prev + side) + (center - span).distance(prev - side))
                        * 0.5
                } else {
                    1.
                };
            }
            points.push((center, span, length));
            last = Some((center, span));
            if t >= age {
                break;
            }
        }
        if length > 0. {
            for p in &mut points {
                p.2 /= length;
            }
        }
        points
    }
    // Endpoint 3 (actor) uses the other participant, when available.
    pub fn beam(
        &self,
        seed: u32,
        initial: &Particle,
        other: Option<Vec3>,
        life: f32,
        age: f32,
    ) -> Vec<Vec3> {
        let mut rng = Random::stream(seed, 91);
        let mut ticket = rng.sample([
            0.,
            self.beam_end_points.iter().map(|v| v.weight.max(0.)).sum(),
        ]);
        let choice = self
            .beam_end_points
            .iter()
            .find(|v| {
                ticket -= v.weight.max(0.);
                ticket < 0.
            })
            .or_else(|| self.beam_end_points.first());
        let offset = choice.map_or(Vec3::ZERO, |e| axes(rng.vector(e.offset)));
        let distance = rng.sample(self.beam_distance_range);
        let direction = initial.velocity.normalize_or_zero();
        let begin = initial.offset;
        let end = match self.determine_end_point_by {
            0 => begin + initial.velocity * life,
            1 => begin + direction * distance,
            // Actor mode already has a resolved endpoint. Use the authored
            // displacement only when no target is bound.
            3 => other.unwrap_or(begin + offset),
            5 => offset,
            _ => begin + offset,
        };
        let n = self.low_frequency_points.clamp(2, 32) as usize;
        let count = ((n - 1) * (self.high_frequency_points.clamp(2, 32) as usize - 1)).clamp(1, 64);

        let mut low = [Vec3::ZERO; 32];
        for (i, v) in low[..n].iter_mut().enumerate().skip(1) {
            if i == n - 1 && !self.noise_determines_end_point {
                break;
            }
            let mut noise = rng.vector(self.low_frequency_noise_range);
            if self.use_low_frequency_scale {
                noise *= curve(&self.low_scale, i as f32 / (n - 1) as f32, self.low_repeats)
            }
            *v = axes(noise);
        }
        // Curve controls are relative to the beam, with oscillation in client axes.
        let mut controls = [Vec3::ZERO; 18];
        let keys = if self.bezier {
            self.control_points.len().min(16)
        } else {
            0
        };
        controls[0] = begin;
        for (i, &[t, x, y, z, a, b, c, hz]) in self.control_points.iter().take(keys).enumerate() {
            controls[i + 1] = begin.lerp(end, t)
                + axes(
                    Vec3::new(x, y, z)
                        + Vec3::new(a, b, c) * (age * hz * std::f32::consts::TAU).sin(),
                );
        }
        controls[keys + 1] = end;
        let count = if keys > 0 {
            (count * self.rendering_density.clamp(1, 8) as usize).min(128)
        } else {
            count
        };
        let dynamic = self.dynamic_noise != [[0.; 2]; 3];
        let mut clock = Random::stream(seed, 93);
        let interval = clock.sample(self.dynamic_time_between_noise_range);
        let tick = age
            / if interval > 0. {
                interval.max(0.001)
            } else {
                1. / 30.
            };
        // Generate two adjacent noise fields directly, including on backward seeks.
        let field = |frame: u32| {
            let mut noise = [Vec3::ZERO; 129];
            if dynamic {
                let mut r = Random::stream(seed ^ 0x56af13, frame);
                let len = count - usize::from(!self.noise_determines_end_point);
                let changes = if self.dynamic_points == [0.; 2] {
                    len
                } else {
                    (r.sample(self.dynamic_points).round().max(0.) as usize).min(len)
                };
                let mut slots: [usize; 128] = std::array::from_fn(|i| i + 1);
                for i in 0..changes {
                    let pick = (r.sample([i as f32, len as f32]) as usize).min(len - 1);
                    slots.swap(i, pick);
                    noise[slots[i]] = r.vector(self.dynamic_noise);
                }
            }
            noise
        };
        let a = field(tick as u32);
        let b = field((tick as u32).wrapping_add(1));
        let mut points = Vec::with_capacity(count + 1);
        points.push(begin);
        for j in 1..=count {
            if j == count && !self.noise_determines_end_point {
                points.push(end);
                break;
            }
            let t = j as f32 / count as f32;
            let u = t * (n - 1) as f32;
            let i = (u as usize).min(n - 2);
            let f = u - i as f32;
            let blend = if self.smooth_low {
                f * f * (3. - 2. * f)
            } else {
                f
            };
            let mut hi =
                rng.vector(self.high_frequency_noise_range) + a[j].lerp(b[j], tick.fract());
            if self.use_high_frequency_scale {
                hi *= curve(&self.high_scale, t, self.high_repeats)
            }
            let mut point = begin.lerp(end, t);
            if keys > 0 {
                let mut work = controls;
                for m in (1..=keys + 1).rev() {
                    for k in 0..m {
                        work[k] = work[k].lerp(work[k + 1], t)
                    }
                }
                point = work[0];
            }
            points.push(point + low[i].lerp(low[i + 1], blend) + axes(hi));
        }
        points
    }
    /// TraceOffset after conversion to scene axes. Stop at the first hit
    /// along the sampled path. Animation events have no implicit preview floor.
    pub fn trace_floor(&self, points: &mut Vec<Vec3>, height: f32) {
        if self.determine_end_point_by != 4 || self.ignore_floor {
            return;
        }
        for i in 1..points.len() {
            let (a, b) = (points[i - 1], points[i]);
            if a.y >= height && b.y <= height && a.y > b.y {
                let mut hit = a.lerp(b, (a.y - height) / (a.y - b.y));
                hit.y = height;
                points[i] = hit;
                points.truncate(i + 1);
                break;
            }
        }
    }
    /// Select interior HF points in a stable order, within the child capacity.
    pub fn branches(&self, seed: u32, points: usize, capacity: usize) -> Vec<usize> {
        let mut out = Vec::new();
        if !self.use_branching || points < 3 || capacity == 0 {
            return out;
        }
        let last = (points - 2).min(127);
        let [a, b] = self.branch_points.unwrap_or([1., last as f32]);
        let lo = (a.min(b).ceil() as usize).max(1);
        let hi = (a.max(b).floor() as usize).min(last);
        let mut rng = Random::stream(seed, 94);
        let chance = rng
            .sample(self.branch_probability.unwrap_or([1.; 2]))
            .clamp(0., 1.);
        for j in lo..=hi {
            if rng.sample([0., 1.]) >= chance {
                continue;
            }
            let amount = rng
                .sample(self.branch_spawn_amount_range.unwrap_or([1.; 2]))
                .round()
                .clamp(0., 128.) as usize;
            let len = (out.len() + amount).min(capacity.min(128));
            out.resize(len, j);
            if len >= capacity.min(128) {
                break;
            }
        }
        out
    }
    /// Point age survives distance filtering, delayed emission and flight cutoff.
    pub fn trail(
        &self,
        seed: u32,
        age: f32,
        mut at: impl FnMut(f32) -> Option<Vec3>,
    ) -> Vec<(Vec3, f32)> {
        let life = if self.point_life_time > 0. {
            self.point_life_time
        } else {
            age.max(0.001)
        };
        let duration = age.min(life);
        let n = self.max_points_per_trail.clamp(2, 65) as usize;
        let mut points: Vec<(Vec3, f32)> = Vec::with_capacity(n);
        for j in 0..n {
            let t = duration * (j as f32 / (n - 1) as f32);
            if let Some(point) = at(t) {
                if let Some(&(prev, back)) = points.last() {
                    let d = point.distance(prev);
                    if d < self.distance_threshold.max(0.)
                        || d < (t - back) * self.velocity_min_threshold
                        || d == 0.
                    {
                        continue;
                    }
                }
                points.push((point, t));
            }
        }
        let last = points.len().saturating_sub(1).max(1) as f32;
        for (i, (_, t)) in points.iter_mut().enumerate() {
            *t = match self.trail_shade_type {
                1 => Random::stream(seed, i as u32).sample([0., 1.]),
                2 => Random::stream(seed ^ i as u32, (age * 30.) as u32).sample([0., 1.]),
                3 => 1. - i as f32 / last,
                4 => 1. - *t / life,
                _ => 1.,
            };
        }
        points
    }
}
#[test]
fn endpoints_and_trails_seek_in_client_units() {
    let mut p = StripParams {
        determine_end_point_by: 2,
        beam_end_points: vec![EndPoint {
            offset: [[10.; 2], [20.; 2], [30.; 2]],
            weight: 1.,
        }],
        low_frequency_points: 3,
        high_frequency_points: 4,
        ..Default::default()
    };
    let start = Particle {
        age: 0.,
        offset: Vec3::X,
        velocity: Vec3::ZERO,
        size: Vec3::ONE,
        spin: Vec3::ZERO,
        rotation: 0.,
        opacity: 1.,
        tint: Vec3::ONE,
        uv: Affine2::IDENTITY,
        next_frame: Vec2::ZERO,
    };
    let line = p.beam(7, &start, None, 1., 0.);
    assert_eq!(line[0], Vec3::X);
    assert_eq!(*line.last().unwrap(), Vec3::new(11., 30., 20.));
    p.determine_end_point_by = 3;
    let target = Vec3::new(40., 25., -125.);
    assert_eq!(
        p.beam(7, &start, Some(target), 1., 0.).last(),
        Some(&target)
    );
    assert_eq!(p.beam(7, &start, None, 1., 0.).last(), line.last());
    p.determine_end_point_by = 2;
    p.max_points_per_trail = 17;
    p.point_life_time = 0.5;
    let trail = p.trail(7, 2., |t| Some(Vec3::X * t));
    assert_eq!(trail.len(), 17);
    assert_eq!(trail[16], (Vec3::X * 0.5, 1.));
    p.trail_shade_type = 4;
    let young = p.trail(7, 0.125, |t| Some(Vec3::X * t));
    assert_eq!(young[16].1, 0.75);
    let expired = p.trail(7, 2., |t| (t >= 0.25).then_some(Vec3::Y * t));
    assert_eq!(expired.first().unwrap().1, 0.5);
    assert_eq!(expired.last().unwrap().1, 0.);
    p.dynamic_noise = [[-3., 3.]; 3];
    let a = p.beam(7, &start, None, 1., 0.3);
    assert_ne!(a, p.beam(7, &start, None, 1., 0.5));
    assert_eq!(a, p.beam(7, &start, None, 1., 0.3));
    assert_eq!(a.first(), line.first());
    assert_eq!(a.last(), line.last());
    p.dynamic_noise = [[0.; 2]; 3];
    p.bezier = true;
    p.control_points = vec![[0.5, 0., 0., 10., 0., 0., 0., 0.]];
    let bent = p.beam(7, &start, None, 1., 0.);
    assert_eq!(bent[3], line[3] + Vec3::Y * 5.);
}

#[test]
fn spark_and_blade_use_bounded_history_on_seek() {
    let p = StripParams {
        num_points: 80,
        sample_rate: 0.002,
        point_origin_offset: 0.5,
        length_based_u: true,
        line_segments_range: [5.; 2],
        time_before_visible_range: [0.02; 2],
        time_between_segments_range: [0.01; 2],
        ..Default::default()
    };
    let sweep = |t: f32| p.ribbon(t, |back| Some((Vec3::X * (t - back), Vec3::Y)));
    let a = sweep(0.5);
    assert_eq!(a.len(), 80);
    assert_eq!(a[0].2, 0.);
    assert_eq!(a[79].2, 1.);
    assert!(sweep(0.003).len() < 4);
    assert_eq!(a, sweep(0.5));
    assert!(p.spark(0, 0.01, |_| Some(Vec3::ZERO)).is_empty());
    assert_eq!(p.spark(0, 0.1, |back| Some(Vec3::X * back)).len(), 6);
    assert_eq!(
        p.spark(0, 0.025, |back| Some(Vec3::X * back)).last(),
        Some(&(Vec3::X * 0.025))
    );
}

#[test]
fn trace_clips_first_crossing_and_preserves_ordinary_offsets() {
    let mut p = StripParams::default();
    let path = vec![Vec3::Y, Vec3::new(4., -1., 0.), Vec3::X];
    let mut line = path.clone();
    p.trace_floor(&mut line, 0.);
    assert_eq!(line, path);
    p.determine_end_point_by = 4;
    p.trace_floor(&mut line, 0.);
    assert_eq!(line, vec![Vec3::Y, Vec3::X * 2.]);
    let mut up = vec![-Vec3::Y, Vec3::Y];
    p.trace_floor(&mut up, 0.);
    assert_eq!(up[1], Vec3::Y);
    p.ignore_floor = true;
    let mut uncut = path.clone();
    p.trace_floor(&mut uncut, 0.);
    assert_eq!(uncut, path);
}
#[test]
fn branches_are_repeatable_and_capped_after_trace() {
    let mut p = StripParams {
        use_branching: true,
        branch_points: Some([100., 2.]),
        branch_spawn_amount_range: Some([2.; 2]),
        ..Default::default()
    };
    assert_eq!(p.branches(1, 5, 12), vec![2, 2, 3, 3]);
    assert_eq!(p.branches(1, 5, 3), vec![2, 2, 3]);
    assert!(p.branches(1, 3, 3).is_empty());
    p.branch_probability = Some([0.; 2]);
    assert!(p.branches(1, 5, 10).is_empty());
    p.branch_probability = Some([0.2, 0.8]);
    assert_eq!(p.branches(5, 64, 30), p.branches(5, 64, 30));
}
