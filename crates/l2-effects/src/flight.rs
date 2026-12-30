//! Seekable projectile motion. Time is measured from launch, independently of
//! particle lifetimes. Control offsets are in UE centimetres, anchors in metres.
use super::{Vec3, axes};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Flight {
    pub duration: f32,
    pub distance: f32,
    pub reverse: bool,
    pub controls: Vec<[f32; 3]>,
    pub hermite: bool,
    pub acceleration_share: f32,
}
impl Flight {
    pub fn valid(&self) -> bool {
        (0.0..=600.).contains(&self.duration)
            && self.duration > 0.
            && (0.0..=600.).contains(&self.distance)
            && (0.0..=1.).contains(&self.acceleration_share)
            && self.controls.len() <= 3
            && self
                .controls
                .iter()
                .flatten()
                .all(|x| x.is_finite() && x.abs() <= 1e6)
    }
    pub fn position(&self, from: Vec3, to: Vec3, elapsed: f32) -> Vec3 {
        let t = (elapsed / self.duration).clamp(0., 1.);
        if t <= 0. {
            return from;
        }
        if t >= 1. {
            return to;
        }
        let u = if self.hermite {
            t * t * (3. - 2. * t)
        } else {
            t * (1. - self.acceleration_share * (1. - t))
        };
        if self.controls.is_empty() {
            return from.lerp(to, u);
        }
        let mut points = [from; 5];
        let sign = if self.reverse { -1. } else { 1. };
        for (i, offset) in self.controls.iter().enumerate() {
            // Cubic handles are offsets in the facing frames at opposite ends.
            // In the preview the target faces the caster (half-turn about Y).
            // One or three interior points describe source-relative waypoints.
            let incoming = self.controls.len() == 2 && i == 1;
            let origin = if incoming { to } else { from };
            let direction = if incoming { -sign } else { sign };
            points[i + 1] = origin
                + axes(Vec3::from_array(*offset)) * Vec3::new(direction, 1., direction) * 0.01;
        }
        let end = self.controls.len() + 1;
        points[end] = to;
        for remaining in (1..=end).rev() {
            for j in 0..remaining {
                points[j] = points[j].lerp(points[j + 1], u);
            }
        }
        points[0]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrored_casts_do_not_share_the_cubic_midpoint() {
        let mut f = Flight {
            duration: 0.4,
            distance: 120.,
            reverse: false,
            controls: vec![[0., -7., 0.], [21., 7., 23.5]],
            hermite: false,
            acceleration_share: 0.,
        };
        let target = Vec3::X * 1.2;
        let a = f.position(Vec3::ZERO, target, 0.2);
        assert!((a.x - 0.52125).abs() < 1e-5);
        assert!((a.y - 0.088125).abs() < 1e-5);
        for c in &mut f.controls {
            c[1] = -c[1];
        }
        let b = f.position(Vec3::ZERO, target, 0.2);
        assert!((b.z - a.z - 0.105).abs() < 1e-5);
        assert_eq!(f.position(Vec3::ZERO, target, 0.4), target);
        f.reverse = true;
        let back = f.position(target, Vec3::ZERO, 0.2);
        assert!((back.x + b.x - target.x).abs() < 1e-5);
        assert_eq!(back.z, -b.z);
    }
    #[test]
    fn projectile_position_is_independent_of_frame_order() {
        let mut f = Flight {
            duration: 0.5,
            distance: 100.,
            reverse: false,
            controls: vec![],
            hermite: false,
            acceleration_share: 0.5,
        };
        assert!(f.valid());
        let sample = |t| f.position(Vec3::ZERO, Vec3::X, t);
        assert_eq!(sample(0.6), Vec3::X);
        assert_eq!(sample(0.25), Vec3::X * 0.375);
        assert_eq!(sample(-0.1), Vec3::ZERO);
        f.acceleration_share = 0.;
        f.controls.push([50., 10., 40.]);
        let mid = f.position(Vec3::ZERO, Vec3::X, 0.25);
        assert!((mid - Vec3::new(0.5, 0.2, 0.05)).length() < 1e-5);
        f.reverse = true;
        let back = f.position(Vec3::X, Vec3::ZERO, 0.25);
        assert!((back - Vec3::new(0.5, 0.2, -0.05)).length() < 1e-5);
        for n in 1..=3 {
            f.controls.resize(n, [0., 2., 1.]);
            assert_eq!(f.position(Vec3::ZERO, Vec3::X, 0.5), Vec3::X);
        }
        f.controls.push([0.; 3]);
        assert!(!f.valid());
        f.controls.clear();
        f.duration = 0.;
        assert!(!f.valid());
    }
}
