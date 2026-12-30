//! Finite particle systems shared by standalone scenes and animation events.
//! Absolute time in seconds, client units in centimetres. No ECS, camera or skeleton.
use bevy_math::{Affine2, Quat, Vec2, Vec3};
use serde::Deserialize;
mod flight;
mod strip;
pub use flight::Flight;
pub use strip::StripParams;
/// Order from Engine.ParticleEmitter.EParticleCoordinateSystem.
/// Engine.u sets Relative on the parent class, even though its byte is 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(try_from = "u8")]
pub enum CoordinateSystem {
    Independent,
    #[default]
    Relative,
    Absolute,
    RelativeRotation,
    Spray,
    RelativePosition,
    ScreenAbsolute,
    ScreenRelative,
}
impl TryFrom<u8> for CoordinateSystem {
    type Error = &'static str;
    fn try_from(n: u8) -> Result<Self, Self::Error> {
        use CoordinateSystem::*;
        [
            Independent,
            Relative,
            Absolute,
            RelativeRotation,
            Spray,
            RelativePosition,
            ScreenAbsolute,
            ScreenRelative,
        ]
        .get(n as usize)
        .copied()
        .ok_or("Invalid particle coordinate system")
    }
}
type Range = [f32; 2];
type Ranges = [Range; 3];
type Key = [f32; 4];
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Params {
    #[serde(flatten)]
    pub path: StripParams,
    pub coordinate_system: CoordinateSystem,
    pub lifetime_range: Range,
    pub opacity: f32,
    pub start_size_range: Ranges,
    pub start_location_range: Ranges,
    pub start_location_offset: [f32; 3],
    pub start_location_shape: u8,
    pub start_location_polar_range: Ranges,
    pub start_velocity_range: Ranges,
    pub velocity_loss_range: Ranges,
    pub get_velocity_direction_from: u8,
    pub acceleration: [f32; 3],
    pub color_multiplier_range: Ranges,
    pub fade_out: bool,
    pub fade_in_factor: Option<[f32; 4]>,
    pub fade_out_factor: Option<[f32; 4]>,
    pub scene_lighting: bool,
    #[serde(rename = "bUseDynamicLights")]
    pub dynamic_lights: Option<bool>,
    pub emitter_light: Option<[f32; 3]>,
    pub scale_glow: Option<f32>,
    pub alpha_ref: Option<u8>,
    pub alpha_test: Option<bool>,
    pub use_particle_color: bool,
    pub fade_out_start_time: f32,
    pub fade_in: bool,
    pub fade_in_end_time: f32,
    pub uniform_size: bool,
    pub use_direction_as: u8,
    /// Pitch, yaw, roll in degrees per second, shared by the effect's layers.
    pub emitter_rotation_rate: [f32; 3],
    pub projection_normal: Option<[f32; 3]>,
    pub particles_per_second: f32,
    pub forced_life_time: bool,
    pub spin_particles: bool,
    pub spins_per_second_range: Ranges,
    pub start_spin_range: Ranges,
    pub size_scale: Vec<Key>,
    pub color_scale: Vec<Key>,
    pub size_scale_repeats: f32,
    pub color_scale_repeats: f32,
    #[serde(rename = "TextureUSubdivisions")]
    pub cols: i32,
    #[serde(rename = "TextureVSubdivisions")]
    pub rows: i32,
    pub use_random_subdivision: bool,
    pub blend_between_subdivisions: bool,
    pub soft_distance_cm: Option<f32>,
    pub random_subdivision_step: i32,
    pub subdivision_start: i32,
    pub subdivision_end: i32,
    pub initial_delay: f32,
    pub use_mesh_blend_mode: bool,
    pub render_two_sided: bool,
    pub use_section_materials: Option<bool>,
    pub emitter_ref: Option<i32>,
    pub add_location_from_other_emitter_ref: Option<i32>,
    pub add_velocity_from_other_emitter_ref: Option<i32>,
    pub respawn_dead_particles: bool,
    pub sphere_radius_range: Range,
    pub use_revolution: bool,
    pub revolutions_per_second_range: Ranges,
}
#[derive(Deserialize)]
pub struct Emitter {
    pub count: u32,
    pub rate: f32,
    pub texture: String,
    #[serde(default)]
    pub mesh: String,
    pub style: i32,
    pub params: Params,
}
struct Random(u32);
impl Random {
    // A linear seed followed by an LCG produces almost identical spin
    // increments across neighbouring slots. Scramble each stream once.
    fn stream(seed: u32, generation: u32) -> Self {
        let mut x = seed.wrapping_add(generation.wrapping_mul(0x9e3779b9));
        x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
        x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
        Self(x ^ (x >> 16))
    }
    fn sample(&mut self, [a, b]: Range) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        a + (b - a) * ((self.0 >> 8) as f32 / 16777216.)
    }
    fn vector(&mut self, v: Ranges) -> Vec3 {
        Vec3::from_array(v.map(|r| self.sample(r)))
    }
}
fn curve(keys: &[Key], age: f32, repeats: f32) -> Vec3 {
    let Some(first) = keys.first() else {
        return Vec3::ONE;
    };
    let v = |k: &Key| Vec3::new(k[1], k[2], k[3]);
    let t = (age * (1. + repeats.max(0.))).fract();
    let mut a = first;
    for b in keys.iter().skip(1) {
        if t <= b[0] {
            return v(a).lerp(v(b), ((t - a[0]) / (b[0] - a[0]).max(1e-6)).clamp(0., 1.));
        }
        a = b;
    }
    v(a)
}
pub struct Particle {
    /// Age within the current life, for per-instance vertex animation.
    pub age: f32,
    pub offset: Vec3,
    /// Sprite dimensions are centimetres. Mesh dimensions are scale factors
    /// in scene axis order, since the GLB already stores metres.
    pub size: Vec3,
    pub spin: Vec3,
    pub rotation: f32,
    pub tint: Vec3,
    pub opacity: f32,
    pub uv: Affine2,
    /// Whether the next frame wraps to a new column, and its interpolation weight.
    pub next_frame: Vec2,
    pub velocity: Vec3,
}
/// UE rotators in degrees, reflected into the Y-up mesh basis (X,Z,Y).
/// Pitch raises the forward vector. Positive yaw turns it towards client Y.
pub fn rotator([pitch, yaw, roll]: [f32; 3]) -> Quat {
    Quat::from_rotation_y(-yaw.to_radians())
        * Quat::from_rotation_z(pitch.to_radians())
        * Quat::from_rotation_x(roll.to_radians())
}
#[test]
fn rotator_matches_the_client_axes() {
    let check = |q: Quat, a: Vec3, b: Vec3| assert!((q * a).abs_diff_eq(b, 1e-5));
    check(rotator([0., 90., 0.]), Vec3::X, axes(Vec3::Y));
    check(rotator([90., 0., 0.]), Vec3::X, axes(Vec3::Z));
    check(rotator([0., 0., 90.]), Vec3::Z, Vec3::NEG_Y);
    check(rotator([90., 90., 0.]), Vec3::X, Vec3::Y);
}
pub fn axes(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, v.y)
}
// Absolute-time solution of dv/dt = acceleration - loss * v. Integrate
// position and its derivative together for streaks and linked emitters.
fn motion(v: f32, a: f32, loss: f32, t: f32) -> (f32, f32) {
    if loss <= 0. {
        return ((v + 0.5 * a * t) * t, v + a * t);
    }
    let x = loss * t;
    // Series for the acceleration integral avoids cancellation near birth.
    let (decay, dt, dt2) = if x < 0.01 {
        let half = 0.5 - x * (1. / 6. - x * (1. / 24. - x / 120.));
        let g = 1. - x * half;
        (1. - x * g, t * g, t * t * half)
    } else {
        let exp = (-x).exp();
        let dt = (1. - exp) / loss;
        (exp, dt, (t - dt) / loss)
    };
    (v * dt + a * dt2, v * decay + a * dt)
}
impl Params {
    /// Client atlas indices run down each column. Zero/zero denotes the full
    /// grid. A nonzero fixed or reversed range holds the clamped start cell.
    pub fn atlas_range(&self) -> std::ops::Range<i32> {
        let count = self.cols.clamp(1, 128) * self.rows.clamp(1, 128);
        let start = self.subdivision_start.clamp(0, count - 1);
        let end = if self.subdivision_start == 0 && self.subdivision_end == 0 {
            count
        } else {
            self.subdivision_end.clamp(start + 1, count)
        };
        start..end
    }

    // The common white fade uses only coverage. For explicit client factors,
    // W controls coverage independently of the three color channels.
    fn fade(&self, age: f32, life: f32) -> (Vec3, f32) {
        let mut rgb = Vec3::ONE;
        let mut alpha = self.opacity;
        let mut apply = |factor: Option<[f32; 4]>, amount: f32| {
            let amount = amount.clamp(0., 1.);
            if let Some([x, y, z, w]) = factor.filter(|v| *v != [1.; 4]) {
                rgb *= (Vec3::ONE - Vec3::new(x, y, z) * amount).max(Vec3::ZERO);
                alpha *= (1. - w * amount).max(0.);
            } else {
                alpha *= 1. - amount
            }
        };
        if self.fade_in && self.fade_in_end_time > 0. && age < self.fade_in_end_time {
            apply(self.fade_in_factor, 1. - age / self.fade_in_end_time)
        }
        if self.fade_out && age > self.fade_out_start_time {
            apply(
                self.fade_out_factor,
                (age - self.fade_out_start_time) / (life - self.fade_out_start_time).max(1e-6),
            )
        }
        (rgb, alpha)
    }
}
impl Emitter {
    /// Use exactly the same sampled lifetime for a beam and its particle.
    pub fn slot_life(&self, seed: u32) -> f32 {
        Random::stream(seed, 0).sample(self.params.lifetime_range)
    }
    /// Time since birth, relative to the launch of this effect.
    pub fn age(&self, index: u32, elapsed: f32) -> f32 {
        elapsed - self.params.initial_delay - index as f32 / self.rate
    }
    /// A travelling source stops emitting on impact. One-shot particles already
    /// emitted finish at the endpoint. Looping projectile bodies stop on contact.
    pub fn flight_tail(&self) -> f32 {
        if self.params.path.strip == "trail" {
            self.params.path.point_life_time.max(0.)
        } else if self.params.respawn_dead_particles || !self.params.path.strip.is_empty() {
            0.
        } else {
            self.params.lifetime_range[0].max(self.params.lifetime_range[1])
        }
    }
    pub fn flight_particle(
        &self,
        seed: u32,
        slot: u32,
        elapsed: f32,
        duration: f32,
    ) -> Option<Particle> {
        if elapsed >= duration + self.flight_tail() || self.age(slot, duration) <= 0. {
            return None;
        }
        let p = self.particle(seed, self.age(slot, elapsed))?;
        // Suppress rebirths in the tail of a looping trail.
        (elapsed - p.age < duration).then_some(p)
    }
    pub fn particle(&self, seed: u32, age: f32) -> Option<Particle> {
        self.sample(seed, age, false, Vec3::ZERO)
    }
    /// A linked emitter supplies the pose of a slot at the child's birth.
    /// Outside a one-shot burst retain its nearest endpoint. Visibility
    /// (including zero opacity during fade-in) does not affect this pose.
    pub fn source_pose(&self, seed: u32, age: f32) -> Option<Particle> {
        self.inherited_pose(seed, age, Vec3::ZERO)
    }
    /// Resample the same life with the source velocity at birth. The input
    /// and result use scene axes in centimetres, integration uses client axes.
    pub fn inherited_pose(&self, seed: u32, age: f32, inherited: Vec3) -> Option<Particle> {
        self.sample(seed, age.max(0.), true, axes(inherited))
    }
    // Share the exact lifetime and fade tests with the layer budget pass.
    // No motion, curves, atlas or geometry work is needed to count a slot.
    fn lifetime(&self, seed: u32, age: f32, source: bool) -> Option<(Random, f32, f32, f32, Vec3)> {
        if age < 0. {
            return None;
        }
        let p = &self.params;
        let mut rng = Random::stream(seed, 0);
        let life = rng.sample(p.lifetime_range);
        if !age.is_finite() || !life.is_finite() || life <= 0. {
            return None;
        }
        // Keep a fixed lifetime per slot for cheap absolute seeks. Other random
        // samples change at each rebirth, including position, size and spin.
        let age = if source && !p.respawn_dead_particles {
            age.min(life)
        } else if age >= life {
            if !p.respawn_dead_particles {
                return None;
            }
            // InitialParticlesPerSecond fills the pool. An explicit sustained
            // rate limits how often a slot can be reused, preserving seekability.
            let cycle = if p.particles_per_second > 0. {
                life.max(self.count as f32 / p.particles_per_second)
            } else {
                life
            };
            let generation = (age / cycle).floor() as u32;
            if generation > 0 {
                rng = Random::stream(seed, generation);
            }
            let local = age % cycle;
            if !source && local >= life {
                return None;
            }
            local.min(life)
        } else {
            age
        };
        let (fade, opacity) = p.fade(age, life);
        if !source && opacity <= 0. {
            return None;
        }
        Some((rng, age, life, opacity, fade))
    }
    pub fn live_count(&self, seed_base: u32, elapsed: f32, flight: Option<f32>) -> u32 {
        self.active_slots(seed_base, elapsed, flight, None)
    }
    pub fn active_slots(
        &self,
        seed_base: u32,
        elapsed: f32,
        flight: Option<f32>,
        expiry: Option<f32>,
    ) -> u32 {
        if flight.is_some_and(|end| elapsed >= end + self.flight_tail()) {
            return 0;
        }
        let mut n = 0;
        for slot in 0..self.count {
            let age = self.age(slot, elapsed);
            if age < 0. || flight.is_some_and(|end| self.age(slot, end) <= 0.) {
                break;
            }
            if let Some((_, local, _, _, _)) =
                self.lifetime(seed_base.wrapping_add(slot), age, false)
                && flight.is_none_or(|end| elapsed - local < end)
                && expiry.is_none_or(|end| elapsed - local < end)
            {
                n += 1;
            }
        }
        n
    }
    fn sample(&self, seed: u32, age: f32, source: bool, inherited: Vec3) -> Option<Particle> {
        let p = &self.params;
        let (mut rng, age, life, opacity, fade) = self.lifetime(seed, age, source)?;
        let t = age / life;
        let mut pos = rng.vector(p.start_location_range);
        let mut direction = Vec3::ZERO;
        if p.start_location_shape == 1 {
            let z = rng.sample([-1., 1.]);
            let r = (1. - z * z).max(0.).sqrt();
            let (s, c) = rng.sample([0., std::f32::consts::TAU]).sin_cos();
            direction = Vec3::new(r * c, r * s, z);
            pos += direction * rng.sample(p.sphere_radius_range);
        } else if p.start_location_shape == 2 {
            let a = rng.vector(p.start_location_polar_range);
            // Polar X sweeps the ground plane, Y is measured from client +Z.
            // Convert the position and radial velocity to scene axes only once.
            let (sin_az, cos_az) = a.x.to_radians().sin_cos();
            let (sin_inc, cos_inc) = a.y.to_radians().sin_cos();
            direction = Vec3::new(cos_az * sin_inc, sin_az * sin_inc, cos_inc);
            pos += direction * a.z;
        }
        let mut velocity = rng.vector(p.start_velocity_range);
        if p.get_velocity_direction_from == 2 && direction != Vec3::ZERO {
            velocity *= direction
        }
        velocity += inherited;
        let drag = rng.vector(p.velocity_loss_range);
        pos += Vec3::from_array(p.start_location_offset);
        for i in 0..3 {
            let (distance, speed) = motion(velocity[i], p.acceleration[i], drag[i], age);
            pos[i] += distance;
            velocity[i] = speed;
        }
        let size = rng.vector(p.start_size_range);
        let size = if p.uniform_size {
            Vec3::splat(size.x)
        } else {
            size
        };
        let scale = curve(&p.size_scale, t, p.size_scale_repeats);
        let size = if self.mesh.is_empty() {
            size * scale.x
        } else {
            axes(size * scale)
        };
        let tint =
            rng.vector(p.color_multiplier_range) * curve(&p.color_scale, t, p.color_scale_repeats);
        let tint = if !self.mesh.is_empty()
            && p.use_mesh_blend_mode
            && p.use_section_materials != Some(false)
            && !p.use_particle_color
        {
            Vec3::ONE
        } else {
            tint
        };
        let tint = tint * fade * p.scale_glow.unwrap_or(1.);
        // Keep the sprite sampling order stable, including random atlas frames.
        let spin = if !self.mesh.is_empty() && p.spin_particles {
            (rng.vector(p.start_spin_range) + age * rng.vector(p.spins_per_second_range))
                * std::f32::consts::TAU
        } else {
            Vec3::ZERO
        };
        let rotation = if p.spin_particles && self.mesh.is_empty() {
            std::f32::consts::TAU
                * (rng.sample(p.start_spin_range[0])
                    + age * rng.sample(p.spins_per_second_range[0]))
        } else {
            0.
        };
        let cols = p.cols.clamp(1, 128);
        let rows = p.rows.clamp(1, 128);
        let range = p.atlas_range();
        let lo = range.start;
        let hi = range.end - 1;
        let progress = if p.use_random_subdivision {
            rng.sample([0., 1.])
        } else {
            t
        };
        // A user-defined stride only affects random samples.
        let step = if p.use_random_subdivision {
            p.random_subdivision_step.clamp(1, cols * rows)
        } else {
            1
        };
        let intervals = (hi - lo) / step;
        let frame = progress * (intervals + 1) as f32;
        let cell = lo + (frame as i32).min(intervals) * step;
        let next_frame = if p.blend_between_subdivisions && !p.use_random_subdivision && cell < hi {
            Vec2::new(f32::from((cell + 1) % rows == 0), frame.fract())
        } else {
            Vec2::ZERO
        };
        let scale = Vec2::new(1. / cols as f32, 1. / rows as f32);
        let uv = Affine2::from_scale_angle_translation(
            scale,
            0.,
            scale * Vec2::new((cell / rows) as f32, (cell % rows) as f32),
        );

        if p.use_revolution {
            // Orbit in client coordinates before changing handedness.
            let turns = rng.vector(p.revolutions_per_second_range) * std::f32::consts::TAU;
            let angle = turns * age;
            let z = Quat::from_rotation_z(angle.z);
            let zy = z * Quat::from_rotation_y(angle.y);
            let rotation = zy * Quat::from_rotation_x(angle.x);
            // Each Euler rate acts around the axis after the outer rotations.
            let omega = Vec3::Z * turns.z + z * (Vec3::Y * turns.y) + zy * (Vec3::X * turns.x);
            pos = rotation * pos;
            velocity = rotation * velocity + omega.cross(pos);
        }
        Some(Particle {
            age,
            offset: axes(pos),
            velocity: axes(velocity),
            size,
            rotation,
            spin,
            tint,
            opacity: opacity.clamp(0., 1.),
            uv,
            next_frame,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_keeps_position_and_speed_consistent() {
        assert_eq!(motion(2., 4., 0., 0.5), (1.5, 4.));
        assert_eq!(motion(7., 0., 5., 0.), (0., 7.));
        let (s, v) = motion(0., -100., 5., 10.);
        assert!((s + 196.).abs() < 0.001 && (v + 20.).abs() < 0.001);
        let (s, v) = motion(0., 10., 1., 0.0001);
        assert!((s - 5.0e-8).abs() < 1e-11 && (v - 0.001).abs() < 1e-7);
    }
    #[test]
    fn rotated_inherited_speed_matches_the_path_on_seek() {
        let mut e = burst();
        e.params.velocity_loss_range = [[1.; 2], [5.; 2], [0.; 2]];
        e.params.acceleration = [2., 4., -30.];
        e.params.use_revolution = true;
        e.params.revolutions_per_second_range = [[0.2; 2], [0.3; 2], [0.5; 2]];
        let at = |t| e.inherited_pose(1, t, Vec3::new(20., 15., 30.)).unwrap();
        let p = at(0.3);
        let derivative = (at(0.301).offset - at(0.299).offset) / 0.002;
        assert!(
            derivative.abs_diff_eq(p.velocity, 0.01),
            "{derivative:?} {:?}",
            p.velocity
        );
        assert_eq!(at(0.3).offset, p.offset);
    }
    #[test]
    fn budget_counts_only_visible_lives_including_flight_tails() {
        let mut e = burst();
        e.params.initial_delay = 0.2;
        e.params.lifetime_range = [0.25, 0.75];
        e.params.fade_in = true;
        e.params.fade_in_end_time = 0.05;
        e.count = 20;
        for repeat in [false, true] {
            e.params.respawn_dead_particles = repeat;
            for t in [0.0, 0.2, 0.21, 0.3, 0.8, 1.0, 1.4, 2.5] {
                let plain = (0..e.count)
                    .filter(|&j| e.particle(257 + j, e.age(j, t)).is_some())
                    .count();
                let flying = (0..e.count)
                    .filter(|&j| e.flight_particle(257 + j, j, t, 0.8).is_some())
                    .count();
                assert_eq!(e.live_count(257, t, None), plain as u32);
                assert_eq!(e.live_count(257, t, Some(0.8)), flying as u32);
            }
        }
    }
    #[test]
    fn polar_ground_bursts_and_vertical_fans_use_client_axes() {
        let mut e = burst();
        e.params.start_location_shape = 2;
        e.params.get_velocity_direction_from = 2;
        e.params.start_velocity_range = [[30.; 2]; 3];
        for (az, inc, expected) in [
            (0., 90., Vec3::X),
            (90., 90., Vec3::Z),
            (180., 90., Vec3::NEG_X),
            (90., 0., Vec3::Y),
            (90., 180., Vec3::NEG_Y),
            (90., -90., Vec3::NEG_Z),
        ] {
            e.params.start_location_polar_range = [[az; 2], [inc; 2], [700.; 2]];
            let p = e.particle(0, 0.2).unwrap();
            assert!(p.offset.abs_diff_eq(expected * 706., 0.001));
            assert!(p.velocity.abs_diff_eq(expected * 30., 0.0001));
        }
    }
    fn burst() -> Emitter {
        Emitter {
            count: 2,
            rate: 10.,
            texture: "tex-test".into(),
            mesh: String::new(),
            style: 3,
            params: Params {
                lifetime_range: [0.5; 2],
                opacity: 0.8,
                fade_out: true,
                fade_out_start_time: 0.25,
                uniform_size: true,
                start_size_range: [[3., 15.]; 3],
                cols: 4,
                rows: 4,
                subdivision_end: 15,
                ..Default::default()
            },
        }
    }
    #[test]
    fn channel_fade_and_mesh_tint_replay() {
        let mut e = burst();
        e.params.color_multiplier_range = [[0.5; 2]; 3];
        e.params.fade_out_factor = Some([1., 0., 0.5, 0.]);
        let sample = e.particle(3, 0.375).unwrap();
        assert_eq!(sample.opacity, 0.8);
        assert_eq!(sample.tint, Vec3::new(0.25, 0.5, 0.375));
        e.mesh = "model".into();
        e.params.use_mesh_blend_mode = true;
        e.params.scale_glow = Some(0.5);
        e.params.color_multiplier_range = [[0.1; 2]; 3];
        assert_eq!(e.particle(3, 0.375).unwrap().tint, sample.tint);
        e.params.use_particle_color = true;
        let c = e.particle(3, 0.375).unwrap().tint;
        assert!(c.abs_diff_eq(sample.tint * 0.1, 1e-6));
        e.params.fade_in = true;
        e.params.fade_in_end_time = 0.25;
        e.params.fade_in_factor = Some([0., 0., 0., 1.]);
        assert!(e.particle(3, 0.).is_none());
        assert_eq!(e.live_count(3, 0., None), 0);
        assert_eq!(e.particle(3, 0.125).unwrap().opacity, 0.4);
    }
    #[test]
    fn one_shot_survives_impact_without_late_births() {
        let mut e = burst();
        e.params.initial_delay = 0.28;
        e.params.lifetime_range = [1.2; 2];
        e.rate = 5.;
        let sample = |j, t| e.flight_particle(j, j, t, 0.4);
        assert!(sample(0, 0.27).is_none());
        assert!(sample(0, 0.41).is_some());
        assert!(sample(1, 0.55).is_none());
        assert!(sample(0, 1.49).is_none());
        assert!(sample(0, 0.35).is_some());
        e.params.respawn_dead_particles = true;
        assert!(e.flight_particle(0, 0, 0.41, 0.4).is_none());
        e.params.path.strip = "trail".into();
        e.params.path.point_life_time = 1.5;
        assert!(e.flight_particle(0, 0, 0.41, 0.4).is_some());
        assert!(e.flight_particle(0, 0, 1.5, 0.4).is_none());
    }
    #[test]
    fn independent_of_clip_framerate() {
        let mut e = burst();
        e.params.initial_delay = 0.25;
        assert!(e.age(1, 0.3) < 0.);
        let elapsed = (24. - 0.25 * 48.) / 24.;
        let standalone = e.age(1, 0.5);
        assert!((standalone - 0.15).abs() < 1e-6);
        assert_eq!(standalone, e.age(1, elapsed));
    }
    #[test]
    fn atlas_ranges_use_zero_based_cells_and_an_exclusive_end() {
        let mut e = burst();
        e.params.cols = 2;
        e.params.rows = 4;
        for (start, end, expected) in [
            (0, 0, 0..8),
            (0, 1, 0..1),
            (2, 4, 2..4),
            (3, 3, 3..4),
            (4, 3, 4..5),
            (8, 8, 7..8),
            (-1, 16, 0..8),
            (i32::MAX, i32::MIN, 7..8),
        ] {
            e.params.subdivision_start = start;
            e.params.subdivision_end = end;
            assert_eq!(e.params.atlas_range(), expected);
        }
    }
    #[test]
    fn fixed_and_random_subdivisions_stay_in_their_columns() {
        let mut e = burst();
        e.params.blend_between_subdivisions = true;
        for (cols, rows, start, end, expected) in [
            (4, 4, 0, 4, vec![(0, 0), (0, 1), (0, 2), (0, 3)]),
            (4, 4, 5, 6, vec![(1, 1)]),
            (2, 4, 2, 4, vec![(0, 2), (0, 3)]),
            (1, 2, 0, 1, vec![(0, 0)]),
            (2, 2, 2, 2, vec![(1, 0)]),
            (4, 2, 3, 6, vec![(1, 1), (2, 0), (2, 1)]),
        ] {
            e.params.cols = cols;
            e.params.rows = rows;
            e.params.subdivision_start = start;
            e.params.subdivision_end = end;
            e.params.use_random_subdivision = true;
            let mut seen = std::collections::BTreeSet::new();
            for seed in 0..128 {
                let p = e.particle(seed, 0.25).unwrap();
                let uv = p.uv.translation;
                seen.insert(((uv.x * cols as f32) as i32, (uv.y * rows as f32) as i32));
                assert_eq!(p.next_frame, Vec2::ZERO);
                assert_eq!(p.uv, e.particle(seed, 0.1).unwrap().uv);
            }
            assert_eq!(seen.into_iter().collect::<Vec<_>>(), expected);
        }
    }
    #[test]
    fn manual_random_stride_stays_inside_the_range() {
        let mut e = burst();
        e.params.subdivision_start = 1;
        e.params.subdivision_end = 6;
        e.params.random_subdivision_step = 2;
        e.params.use_random_subdivision = true;
        for seed in 0..128 {
            let uv = e.particle(seed, 0.25).unwrap().uv.translation;
            assert!([Vec2::new(0., 0.25), Vec2::new(0., 0.75), Vec2::splat(0.25)].contains(&uv));
        }
    }
    #[test]
    fn atlas_blend_advances_down_then_wraps_to_top_of_next_column() {
        let mut e = burst();
        e.params.cols = 2;
        e.params.rows = 4;
        e.params.subdivision_start = 2;
        e.params.subdivision_end = 6;
        e.params.blend_between_subdivisions = true;
        for (time, origin, blend) in [
            (0.0625, [0., 0.5], [0., 0.5]),
            (0.1875, [0., 0.75], [1., 0.5]),
            (0.3125, [0.5, 0.], [0., 0.5]),
            (0.4375, [0.5, 0.25], [0., 0.]),
        ] {
            let p = e.particle(0, time).unwrap();
            assert_eq!(p.uv.translation, Vec2::from_array(origin));
            assert_eq!(p.next_frame, Vec2::from_array(blend));
        }
    }
    #[test]
    fn bounded_seekable_burst() {
        let e = burst();
        assert!(e.particle(0, -0.01).is_none());
        assert!(e.particle(0, 0.5).is_none());
        let p = e.particle(1, 0.375).unwrap();
        assert_eq!(p.opacity, 0.4);
        assert_eq!(p.size, e.particle(1, 0.375).unwrap().size);
        assert_eq!(p.uv.transform_point2(Vec2::ZERO), Vec2::new(0.5, 0.75));
    }
    #[test]
    fn mesh_scale_and_spin_are_three_dimensional() {
        let mut e = burst();
        e.mesh = "mesh-1".into();
        e.params.uniform_size = false;
        e.params.spin_particles = true;
        e.params.start_size_range = [[0.03; 2], [0.25; 2], [0.5; 2]];
        e.params.size_scale = vec![[0., 2., 2., 3.]];
        e.params.spins_per_second_range = [[0.; 2], [0.; 2], [1.; 2]];
        let a = e.particle(1, 0.25).unwrap();
        assert_eq!(a.size, Vec3::new(0.06, 1.5, 0.5));
        assert_eq!(a.spin, Vec3::Z * std::f32::consts::FRAC_PI_2);
        assert_eq!(a.spin, e.particle(1, 0.25).unwrap().spin);
    }
    #[test]
    fn graceful_stop_keeps_only_generations_born_before_event() {
        let mut e = burst();
        e.params.respawn_dead_particles = true;
        assert_eq!(e.active_slots(0, 0.25, None, Some(0.05)), 1);
        assert_eq!(e.active_slots(0, 0.52, None, Some(0.05)), 0);
        assert_eq!(e.active_slots(0, 0.51, None, Some(0.51)), 2);
        assert_eq!(e.active_slots(0, 0.25, None, Some(0.05)), 1);
    }
    #[test]
    fn sustained_rate_limits_rebirths_and_budget_on_seek() {
        let mut e = burst();
        e.params.particles_per_second = 2.;
        e.params.respawn_dead_particles = true;
        assert_eq!(e.live_count(0, 0.76, None), 0);
        assert_eq!(e.live_count(0, 1.12, None), 2);
        assert!(e.particle(0, 0.76).is_none());
        assert!(e.particle(0, 1.2).is_some());
        assert!(e.particle(0, 0.76).is_none());
    }
    #[test]
    fn respawn_preserves_delay_and_replays_the_same_generation() {
        let mut e = burst();
        e.params.initial_delay = 0.25;
        e.params.respawn_dead_particles = true;
        assert!(e.particle(0, e.age(0, 0.1)).is_none());
        let sample = |s| e.particle(0, e.age(0, s)).unwrap();
        assert_eq!(sample(0.75).age, 0.);
        assert_eq!(sample(2.375).age, 0.125);
        assert_ne!(sample(0.375).size, sample(2.375).size);
        assert_eq!(sample(2.375).size, sample(2.375).size);
        e.params.lifetime_range = [0.; 2];
        assert!(e.particle(0, 0.3).is_none());
    }
    #[test]
    fn client_z_is_up_and_positive_orbit_turns_x_towards_client_y() {
        let mut e = burst();
        e.params.use_revolution = true;
        e.params.start_location_offset = [100., 0., 0.];
        e.params.start_velocity_range[2] = [80.; 2];
        e.params.revolutions_per_second_range[2] = [1.; 2];
        let p = e.particle(1, 0.25).unwrap();
        assert!(p.offset.abs_diff_eq(Vec3::new(0., 20., 100.), 0.001));
        assert!((p.velocity.y - 80.).abs() < 0.001);
    }
    #[test]
    fn neighbouring_mesh_instances_do_not_form_a_single_arc() {
        let mut e = burst();
        e.mesh = "mesh-1".into();
        e.params.spin_particles = true;
        e.params.start_spin_range[0] = [-1., 1.];
        e.params.respawn_dead_particles = true;
        for time in [0.2, 2.2] {
            let angles: Vec<_> = (0..16)
                .map(|i| e.particle(2570 + i, time).unwrap().spin.x)
                .collect();
            let steps: Vec<_> = angles
                .windows(2)
                .map(|w| Vec2::from_angle(w[1] - w[0]))
                .collect();
            assert!(steps.iter().any(|&step| step.dot(steps[0]) < 0.));
        }
    }
    #[test]
    fn key_interpolation() {
        assert_eq!(
            curve(&[[0., 0., 1., 2.], [1., 2., 3., 4.]], 0.25, 0.),
            Vec3::new(0.5, 1.5, 2.5)
        );
        assert_eq!(curve(&[], 0.3, 0.), Vec3::ONE);
    }
}
