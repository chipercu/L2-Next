//! Packed per-point animation. UV seams may map several render vertices to one point.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct VertexClip {
    pub name: String,
    pub start: usize,
    pub frames: usize,
    pub rate: f32,
    pub events: Vec<(f64, String, i32)>,
}

#[derive(Serialize, Deserialize)]
pub struct VertexAnimation {
    pub points: usize,
    pub wedges: Vec<usize>,
    pub positions: Vec<u32>,
    pub normals: Vec<u32>,
    pub clips: Vec<VertexClip>,
}

impl VertexAnimation {
    pub fn valid(&self) -> bool {
        (1..=65536).contains(&self.points)
            && (1..=65536).contains(&self.wedges.len())
            && self.wedges.iter().all(|&i| i < self.points)
            && self.positions.len() == self.normals.len()
            && self.positions.len().is_multiple_of(self.points)
            && (1..=4096).contains(&self.frames())
            && self.clips.iter().all(|c| {
                c.start < self.frames() && c.frames > 0 && c.rate.is_finite() && c.rate > 0.
            })
    }
    pub fn frames(&self) -> usize {
        self.positions.len() / self.points
    }
    pub fn frame(&self, seconds: f32) -> usize {
        let Some(c) = self.clips.first() else {
            return 0;
        };
        // Some clients report one frame past the stored stream (spirit_24).
        c.start + (seconds * c.rate) as usize % c.frames.min(self.frames() - c.start)
    }
    pub fn position(&self, index: usize) -> [f32; 3] {
        let v = self.positions[index] as i32;
        // Signed 11:11:10, centimetres, Z up.
        [v << 21 >> 21, v >> 22, v << 10 >> 21].map(|x| x as f32 / 100.)
    }
    pub fn normal(&self, index: usize) -> [f32; 3] {
        let v = self.normals[index];
        let n = [0, 20, 10].map(|shift| ((v >> shift) & 1023u32) as f32 - 512.);
        let len = n.iter().map(|x| x * x).sum::<f32>().sqrt();
        if len == 0. {
            [0., 1., 0.]
        } else {
            n.map(|x| x / len)
        }
    }
}

#[test]
fn packed_vertex_and_short_sequence() {
    let mut m = VertexAnimation {
        points: 1,
        wedges: vec![0, 0],
        positions: vec![0x800007ff, 0x200000],
        normals: vec![0; 2],
        clips: vec![VertexClip {
            name: "test".into(),
            start: 0,
            frames: 3,
            rate: 2.,
            events: vec![],
        }],
    };
    assert!(m.valid());
    assert_eq!(m.position(0), [-0.01, -5.12, 0.]);
    assert_eq!(m.position(1), [0., 0., -10.24]);
    assert_eq!([m.frame(0.), m.frame(0.5), m.frame(1.)], [0, 1, 0]);
    m.wedges[0] = 1;
    assert!(!m.valid());
    m.points = 0;
    assert!(!m.valid());
}
