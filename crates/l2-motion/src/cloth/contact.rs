//! Extra constraints for simulated sheets. Coordinates are in the same frame as Cloth.
use super::{Capsule, V, add, delta, dot};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Surface {
    edges: Vec<[usize; 2]>,
    faces: Vec<[usize; 3]>,
    spans: Vec<([usize; 2], f32)>,
}
impl Surface {
    pub(super) fn build(rest: &[V], faces: &[[usize; 3]]) -> Option<Self> {
        let mut edges = BTreeSet::new();
        for &[a, b, c] in faces {
            for (i, j) in [(a, b), (b, c), (c, a)] {
                if i == j || i.max(j) >= rest.len() {
                    return None;
                }
                edges.insert([i.min(j), i.max(j)]);
            }
        }
        let mut lengths = edges
            .iter()
            .map(|&[a, b]| {
                let d = delta(rest[a], rest[b]);
                dot(d, d).sqrt()
            })
            .collect::<Vec<_>>();
        if lengths.is_empty() {
            return Some(Self::default());
        }
        let mid = lengths.len() / 2;
        let pitch = *lengths.select_nth_unstable_by(mid, f32::total_cmp).1;
        // UIX bind space uses X across the shoulders. Find cross-sheet
        // pairs by geometry, without assuming row order or UV indices.
        let left = rest.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let right = rest.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let mut spans = vec![];
        for (i, &p) in rest.iter().enumerate() {
            let width = left + right - 2. * p[0];
            if width < pitch || width <= 0. {
                continue;
            }
            let mirror = add(p, [1., 0., 0.], width);
            let closest = rest
                .iter()
                .enumerate()
                .map(|(j, &q)| {
                    let diff = delta(q, mirror);
                    (j, dot(diff, diff))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((j, d)) = closest
                && d < 0.5 * pitch * pitch
                && rest[j][0] > p[0]
            {
                spans.push(([i, j], rest[j][0] - p[0]));
            }
        }
        Some(Self {
            edges: edges.into_iter().collect(),
            faces: faces.to_vec(),
            spans,
        })
    }
    // Only intervene when the projected width is collapsing. Vertical and
    // depth motion remain free, including the swing of the whole hem.
    pub(super) fn untwist(
        &self,
        x: &mut [V],
        targets: &[V],
        mobility: impl Fn(usize) -> f32,
        shear: f32,
    ) {
        for &([i, j], _) in &self.spans {
            let across = delta(targets[j], targets[i]);
            let len2 = dot(across, across);
            let shortfall = 0.38 * len2 - dot(delta(x[j], x[i]), across);
            if shortfall <= 0. || len2 < 1e-12 {
                continue;
            }
            let (a, b) = (mobility(i), mobility(j));
            if a + b <= 0. {
                continue;
            }
            let scale = 0.34 * shear * shortfall / (len2 * (a + b));
            x[i] = add(x[i], across, -a * scale);
            x[j] = add(x[j], across, b * scale);
        }
    }
    // During a fast turn the shoulder pins already follow the new pose,
    // but the displayed free points interpolate two earlier physics ticks.
    // Project only the collapsing width along the current shoulder axis.
    pub(super) fn keep_width(&self, x: &mut [V], pins: &[bool], across: V) -> f32 {
        let scale2 = dot(across, across);
        if scale2 < 1e-12 {
            return 0.;
        }
        let mut worst = 0.0f32;
        for &([i, j], width) in &self.spans {
            let free = usize::from(!pins[i]) + usize::from(!pins[j]);
            if free == 0 {
                continue;
            }
            let gap = 0.12 * width * scale2 - dot(delta(x[j], x[i]), across);
            if gap <= 0. {
                continue;
            }
            let d = gap / (scale2 * free as f32);
            if !pins[i] {
                x[i] = add(x[i], across, -d);
            }
            if !pins[j] {
                x[j] = add(x[j], across, d);
            }
            worst = worst.max(d * d * scale2);
        }
        worst
    }
    // Resolve a material sample with its barycentric inverse mass.
    // Equal barycentric weights cancel for a midpoint or a centroid.
    pub(super) fn uix_contacts(
        &self,
        x: &mut [V],
        body: &[Capsule],
        pins: &[bool],
        caps: &[[bool; 2]],
    ) -> f32 {
        if body.is_empty() {
            return 0.;
        }
        let mut largest = 0.0f32;
        for &ids in &self.edges {
            largest = largest.max(Self::sample(ids, x, pins, body, caps));
        }
        for &ids in &self.faces {
            largest = largest.max(Self::sample(ids, x, pins, body, caps));
        }
        largest
    }
    pub(super) fn uix_point(mut p: V, body: &[Capsule], caps: &[[bool; 2]]) -> V {
        for (i, c) in body.iter().enumerate() {
            if c.radius > 0.
                && !(0..3).any(|k| {
                    p[k] < c.a[k].min(c.b[k]) - c.radius || p[k] > c.a[k].max(c.b[k]) + c.radius
                })
            {
                p = c.project(p, caps.get(i).copied().unwrap_or([true; 2]));
            }
        }
        p
    }
    fn sample<const N: usize>(
        ids: [usize; N],
        x: &mut [V],
        pins: &[bool],
        body: &[Capsule],
        caps: &[[bool; 2]],
    ) -> f32 {
        let weights = ids.map(|i| if pins[i] { 0. } else { 1. });
        let sum = weights.iter().sum::<f32>();
        if sum <= 0. {
            return 0.;
        }
        let center = |p: &[V]| {
            ids.iter()
                .fold([0.; 3], |v, &i| add(v, p[i], 1. / N as f32))
        };
        let before = center(x);
        let after = Self::uix_point(before, body, caps);
        if before == after {
            return 0.;
        }
        let d = delta(after, before);
        for (i, w) in ids.into_iter().zip(weights) {
            if w > 0. {
                x[i] = add(x[i], d, (N as f32 * w / sum).min(1.5));
            }
        }
        dot(d, d)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sphere(x: f32, r: f32) -> Capsule {
        Capsule {
            a: [x, 0., 0.],
            b: [x, 0., 0.],
            radius: r,
        }
    }
    #[test]
    fn contacts_cover_triangle_interior_without_moving_pins() {
        let rest = [[-1., -1., 0.05], [1., -1., 0.05], [0., 2., 0.05]];
        let mut x = rest;
        let s = Surface::build(&rest, &[[0, 1, 2]]).unwrap();
        let c = [sphere(0., 0.2)];
        for &p in &x {
            assert_eq!(Surface::uix_point(p, &c, &[[true; 2]]), p)
        }
        s.uix_contacts(&mut x, &c, &[true, false, false], &[[true; 2]]);
        assert_eq!(x[0], rest[0]);
        assert!((x[0][2] + x[1][2] + x[2][2]) / 3. >= 0.2);
        assert!(Surface::build(&rest, &[[0, 1, 3]]).is_none());
    }
    #[test]
    fn display_uses_current_shoulder_axis_and_preserves_pins() {
        let rest = [[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let s = Surface::build(&rest, &[[0, 1, 2]]).unwrap();
        let mut x = [[0., 1., 0.], [0.1, 1.5, -0.1], [0., 0., 0.]];
        let prev = x;
        assert!(s.keep_width(&mut x, &[true, false, false], [0., 0., 1.]) > 0.);
        assert_eq!(prev[0], x[0]);
        assert_eq!(prev[1][..2], x[1][..2]);
        assert!(x[1][2] > 0.23);
        let valid = x;
        s.keep_width(&mut x, &[true, false, false], [0., 0., 1.]);
        assert_eq!(valid, x);
    }
    #[test]
    fn folded_span_recovers_width_and_keeps_swing() {
        let rest = [[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let mut x = rest;
        x[1] = [-1.5, -0.2, 0.3];
        let s = Surface::build(&rest, &[[0, 1, 2]]).unwrap();
        let mobility = |i: usize| if i == 0 { 0. } else { 1. };
        let before = x;
        s.untwist(&mut x, &rest, mobility, 0.);
        assert_eq!(x, before);
        for _ in 0..8 {
            s.untwist(&mut x, &rest, mobility, 1.);
        }
        assert_eq!(x[0], rest[0]);
        assert!(x[1][0] > x[0][0]);
        assert_eq!(x[1][1..], before[1][1..]);
    }
}
