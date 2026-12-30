//! Render-only refinement. Each UIX point keeps its own simulation joint.
use super::{invalid, io};
use std::collections::BTreeMap;

pub(super) const STEPS: usize = 3;

pub(super) struct Vertex {
    pub position: [f64; 3],
    pub normal: [f64; 3],
    pub uv: [f64; 2],
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

pub(super) struct Surface {
    pub vertices: Vec<Vertex>,
    pub sections: Vec<Vec<[usize; 1]>>,
}

pub(super) struct Patch<'a> {
    pub points: &'a [[f64; 3]],
    pub normals: &'a [[f32; 3]],
    pub wedges: &'a [(usize, [f32; 2])],
    pub first_joint: usize,
}

type Sample = [(usize, usize); 3];

impl Patch<'_> {
    fn vertex(&self, sample: Sample) -> io::Result<Vertex> {
        let mut v = Vertex {
            position: [0.; 3],
            normal: [0.; 3],
            uv: [0.; 2],
            joints: [0; 4],
            weights: [0.; 4],
        };
        let mut corners = [0; 3];
        for (slot, (wedge, units)) in sample.into_iter().enumerate() {
            if units == 0 {
                break;
            }
            let (i, uv) = self.wedges[wedge];
            corners[slot] = i;
            let w = units as f64 / STEPS as f64;
            v.joints[slot] = (self.first_joint + i) as u16;
            v.weights[slot] = w as f32;
            for k in 0..3 {
                v.position[k] += self.points[i][k] * w;
                v.normal[k] += f64::from(self.normals[i][k]) * w;
            }
            for (t, x) in v.uv.iter_mut().zip(uv) {
                *t += f64::from(x) * w;
            }
        }
        let length = v.normal.iter().map(|x| x * x).sum::<f64>().sqrt();
        if length < 1e-6 {
            return Err(invalid("Противоположные нормали ткани"));
        }
        v.normal = v.normal.map(|x| x / length);
        // Blend projections onto the three tangent planes. The offset vanishes
        // at UIX points. During playback each influence rotates around its
        // own point, so a flat patch can also bend between moving joints.
        let linear = v.position;
        for ((_, units), i) in sample.into_iter().zip(corners) {
            if units == 0 {
                break;
            }
            let n = self.normals[i].map(f64::from);
            let distance = (0..3)
                .map(|k| (linear[k] - self.points[i][k]) * n[k])
                .sum::<f64>();
            let offset = 0.5 * distance * units as f64 / STEPS as f64;
            for (p, d) in v.position.iter_mut().zip(n) {
                *p -= d * offset;
            }
        }
        Ok(v)
    }

    pub fn build(
        &self,
        faces: &[([usize; 3], usize)],
        slots: usize,
        base: usize,
    ) -> io::Result<Surface> {
        let mut surface = Surface {
            vertices: vec![],
            sections: vec![vec![]; slots],
        };
        let mut shared = BTreeMap::new();
        for &(tri, slot) in faces {
            let indices = surface
                .sections
                .get_mut(slot)
                .ok_or_else(|| invalid("Не хватает материала секции ткани"))?;
            let mut grid = [[0; STEPS + 1]; STEPS + 1];
            for (i, row) in grid.iter_mut().enumerate() {
                for (j, index) in row.iter_mut().take(STEPS + 1 - i).enumerate() {
                    // Weld by wedge, preserving UV seams. Compute both sides
                    // in point order so coincident edges also skin identically.
                    let mut sample = [(tri[0], STEPS - i - j), (tri[1], i), (tri[2], j)];
                    for s in &mut sample {
                        if s.1 == 0 {
                            s.0 = 0;
                        }
                    }
                    sample.sort_unstable_by_key(|&(w, n)| (n == 0, self.wedges[w].0, w));
                    *index = match shared.entry(sample) {
                        std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                        std::collections::btree_map::Entry::Vacant(e) => {
                            let next = base + surface.vertices.len();
                            if next >= 65535 {
                                return Err(invalid("Более 65535 вершин"));
                            }
                            surface.vertices.push(self.vertex(sample)?);
                            *e.insert(next)
                        }
                    };
                }
            }
            for i in 0..STEPS {
                for j in 0..STEPS - i {
                    let a = grid[i + 1][j];
                    let b = grid[i][j + 1];
                    indices.extend([[grid[i][j]], [a], [b]]);
                    if i + j + 1 < STEPS {
                        indices.extend([[a], [grid[i + 1][j + 1]], [b]]);
                    }
                }
            }
        }
        Ok(surface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curved_edge_welds_geometry_but_keeps_two_uv_sets() {
        let s = 0.5_f32.sqrt();
        let patch = Patch {
            points: &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., -1., 0.]],
            normals: &[[-s, 0., s], [s, 0., s], [0., 0., 1.], [0., 0., 1.]],
            wedges: &[
                (0, [0., 0.]),
                (1, [1., 0.]),
                (2, [0., 1.]),
                (1, [1., 1.]),
                (0, [0., 1.]),
                (3, [1., 0.]),
            ],
            first_joint: 120,
        };
        let faces = [([0, 1, 2], 0), ([3, 4, 5], 1)];
        let mesh = patch.build(&faces, 2, 0).unwrap();
        for section in &mesh.sections {
            assert_eq!(section.len(), 27);
            for t in section.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[t[i][0]].position);
                assert!((b[0] - a[0]) * (c[1] - a[1]) > (b[1] - a[1]) * (c[0] - a[0]));
            }
        }
        for v in &mesh.vertices {
            assert!((v.weights.iter().sum::<f32>() - 1.).abs() < 1e-6);
            if v.weights[0] == 1. {
                assert_eq!(v.position, patch.points[v.joints[0] as usize - 120]);
            }
        }
        let edge: Vec<_> = mesh
            .vertices
            .iter()
            .filter(|v| v.joints == [120, 121, 0, 0])
            .collect();
        assert_eq!(edge.len(), 4);
        for a in &edge {
            assert!(a.position[2].abs() > 0.01);
            assert!(edge.iter().any(|b| a.position == b.position
                && a.normal == b.normal
                && a.weights == b.weights
                && a.uv != b.uv));
        }
        assert!(patch.build(&faces, 2, 65530).is_err());
    }
}
