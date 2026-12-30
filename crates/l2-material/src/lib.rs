//! Validated material program shared by the importer and the Bevy renderer.
pub mod arrays;
pub mod bc;
pub mod clip;
pub mod surface;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Program {
    pub layers: Vec<Layer>,
    pub combine: Option<Combine>,
    pub opacity: Option<usize>,
    pub sequence: Vec<Step>,
    pub looping: bool,
    pub omitted: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    pub layer: usize,
    pub seconds: f32,
    pub fade: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u8>,
    pub texture: String,
    pub input: String,
    pub transforms: Vec<Transform>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Combine {
    pub rgb: u8,
    pub alpha: u8,
    pub gain: u8,
    pub invert: bool,
    pub mask: Option<usize>,
}
#[derive(PartialEq, Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Transform {
    Scale {
        scale: [f32; 2],
        offset: [f32; 2],
    },
    Pan {
        speed: [f32; 2],
    },
    Spin {
        pivot: [f32; 2],
        mode: u8,
        turn: f32,
        rate: f32,
        amplitude: f32,
        phase: f32,
    },
    Wave {
        axes: [Axis; 2],
    },
}
#[derive(PartialEq, Clone, Debug, Serialize, Deserialize)]
pub struct Axis {
    pub mode: u8,
    pub pivot: f32,
    pub rate: f32,
    pub amplitude: f32,
    pub phase: f32,
}
impl Transform {
    fn apply(&self, uv: [f32; 2], t: f32) -> [f32; 2] {
        match self {
            Self::Scale { scale, offset } => {
                std::array::from_fn(|i| (uv[i] - offset[i]) * scale[i])
            }
            // Pan speed describes image motion. Sample the source in the opposite direction.
            Self::Pan { speed } => std::array::from_fn(|i| uv[i] - speed[i] * t),
            Self::Spin {
                pivot,
                mode,
                turn,
                rate,
                amplitude,
                phase,
            } => {
                let angle = match mode {
                    1 => turn * t,
                    2 => turn + amplitude * (TAU * (rate * t + phase)).sin(),
                    _ => *turn,
                };
                let (s, c) = (angle * TAU).sin_cos();
                let [x, y] = [uv[0] - pivot[0], uv[1] - pivot[1]];
                [x * c - y * s + pivot[0], y * c + x * s + pivot[1]]
            }
            Self::Wave { axes } => std::array::from_fn(|i| {
                let a = &axes[i];
                let cycle = t * a.rate + a.phase;
                let d = a.amplitude * (TAU * cycle).sin();
                uv[i]
                    + match a.mode {
                        1 => (uv[i] - a.pivot) * d,
                        2 => (uv[i] - a.pivot) * d.abs(),
                        3 => {
                            a.amplitude
                                * (2.
                                    * ((cycle.floor() * 12.9898).sin() * 43758.547).rem_euclid(1.)
                                    - 1.)
                        }
                        _ => d,
                    }
            }),
        }
    }
}
impl Layer {
    /// Rows of a 2D affine matrix, evaluated once per frame.
    pub fn rows(&self, t: f32) -> [[f32; 4]; 2] {
        self.rows_at(|_| t)
    }
    fn rows_at(&self, time: impl Fn(usize) -> f32) -> [[f32; 4]; 2] {
        let run = |p| {
            self.transforms
                .iter()
                .enumerate()
                .fold(p, |uv, (i, op)| op.apply(uv, time(i)))
        };
        let o = run([0., 0.]);
        let u = run([1., 0.]);
        let v = run([0., 1.]);
        std::array::from_fn(|i| [u[i] - o[i], v[i] - o[i], o[i], 0.])
    }
}
impl Program {
    pub fn valid(&self) -> bool {
        let n = self.layers.len();
        (1..=8).contains(&n)
            && self.layers.iter().all(|l| {
                l.channel.is_none_or(|c| c <= 1)
                    && l.transforms.len() <= 8
                    && l.texture.len() == 36
                    && l.texture.starts_with("tex-")
                    && l.texture[4..].bytes().all(|x| x.is_ascii_hexdigit())
                    && l.transforms.iter().all(|op| match op {
                        Transform::Spin { mode, .. } => *mode <= 2,
                        Transform::Wave { axes } => axes.iter().all(|a| a.mode <= 3),
                        _ => true,
                    })
                    && l.rows(0.).into_iter().flatten().all(f32::is_finite)
            })
            && self.opacity.is_none_or(|i| i < n)
            && self.combine.as_ref().is_none_or(|c| {
                n >= 2
                    && c.rgb <= 7
                    && c.alpha <= 4
                    && matches!(c.gain, 1 | 2 | 4)
                    && c.mask.is_none_or(|i| i < n)
                    && (c.mask.is_some() || (c.rgb < 5 && c.alpha != 0))
            })
            && (self.sequence.is_empty()
                || (self.combine.is_none()
                    && (2..=8).contains(&self.sequence.len())
                    && self
                        .sequence
                        .iter()
                        .all(|s| s.layer < n && (0.0..=360.).contains(&s.seconds))
                    && self.duration() > 0.))
    }
    pub fn duration(&self) -> f32 {
        self.sequence.iter().map(|s| s.seconds).sum()
    }
    pub fn animated(&self) -> bool {
        !self.sequence.is_empty()
            || self.layers.iter().any(|l| {
                l.transforms.iter().any(|x| {
                    !matches!(x, Transform::Scale { .. } | Transform::Spin { mode: 0, .. })
                })
            })
    }
    pub fn frame(&self, mut t: f32) -> (usize, usize, f32) {
        let Some(last) = self.sequence.last() else {
            return (0, usize::from(self.combine.is_some()), 0.);
        };
        if self.looping {
            t = t.rem_euclid(self.duration())
        }
        let mut previous = if self.looping {
            last.layer
        } else {
            self.sequence[0].layer
        };
        for s in &self.sequence {
            if t < s.seconds {
                return if s.fade {
                    (previous, s.layer, t / s.seconds)
                } else {
                    (s.layer, s.layer, 0.)
                };
            }
            t -= s.seconds;
            previous = s.layer
        }
        (previous, previous, 0.)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_boundaries() {
        let mut p = Program {
            sequence: vec![
                Step {
                    layer: 0,
                    seconds: 1.,
                    fade: false,
                },
                Step {
                    layer: 1,
                    seconds: 2.,
                    fade: true,
                },
            ],
            ..Default::default()
        };
        assert_eq!(p.frame(2.), (0, 1, 0.5));
        assert_eq!(p.frame(3.), (1, 1, 0.));
        p.looping = true;
        assert_eq!(p.frame(3.), (0, 0, 0.));
    }
    #[test]
    fn chain_order() {
        let l = Layer {
            channel: None,
            texture: String::new(),
            input: String::new(),
            transforms: vec![
                Transform::Pan { speed: [1., 0.] },
                Transform::Scale {
                    scale: [2., 1.],
                    offset: [0.5, 0.],
                },
            ],
        };
        assert_eq!(l.rows(2.)[0], [2., 0., -5., 0.]);
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    #[serde(default)]
    pub wireframe: bool,
    pub z_write: Option<bool>,
    pub z_test: Option<bool>,
    #[serde(default)]
    pub triggered: bool,
    pub glow: Option<[f32; 3]>,

    #[serde(default)]
    pub channels: [bool; 5],
    pub plan: surface::Plan,
    pub normal: Option<surface::Plan>,
    pub specular: Option<surface::Plan>,
    pub emissive: Option<surface::Plan>,
    pub mask: Option<surface::Plan>,
    pub power: Option<f32>,
    pub strength: Option<f32>,
    pub mode: String,
    pub two_sided: bool,
    #[serde(default)]
    pub cloth: bool,
    pub alpha_ref: Option<u8>,
}
pub type Bindings = Vec<Option<Binding>>;

impl Binding {
    pub fn plans(&self) -> impl Iterator<Item = &surface::Plan> {
        std::iter::once(&self.plan).chain(
            [&self.normal, &self.specular, &self.mask, &self.emissive]
                .into_iter()
                .flatten(),
        )
    }
    pub fn valid(&self) -> bool {
        self.plans().all(surface::Plan::valid)
            && matches!(
                self.mode.as_str(),
                "opaque" | "mask" | "blend" | "hidden" | "add" | "multiply"
            )
    }
}
pub fn valid_slots(slots: &[Option<Binding>]) -> bool {
    slots.len() <= 1024 && slots.iter().flatten().all(Binding::valid)
}
