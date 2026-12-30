//! Per-launch clocks shared by all particles using a given material.
use super::*;
use bevy::math::Affine2;
use std::collections::HashMap;

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sequence {
    frames: Vec<String>,
    fps: Option<f32>,
    #[serde(default)]
    ends: Vec<f64>,
    loop_start: Option<usize>,
}
impl Sequence {
    pub(super) fn valid(&self) -> bool {
        !self.frames.is_empty()
            && self.frames.len() <= l2_material::clip::MAX_FRAMES
            && (self.ends.is_empty()
                || (self.ends.len() == self.frames.len()
                    && self.ends[0] > 0.
                    && self.ends.iter().all(|t| t.is_finite())
                    && self.ends.windows(2).all(|w| w[1] > w[0])))
            && self.fps.is_none_or(|v| v.is_finite() && v > 0.)
            && self.loop_start.is_none_or(|i| i < self.frames.len())
            && self.frames.iter().all(|s| {
                s.len() == 36
                    && s.starts_with("tex-")
                    && s[4..].bytes().all(|v| v.is_ascii_hexdigit())
            })
    }
    fn index(&self, seconds: f32) -> usize {
        if let Some(&duration) = self.ends.last() {
            let mut time = f64::from(seconds.max(0.));
            if time >= duration
                && let Some(start) = self.loop_start
            {
                let first = if start == 0 { 0. } else { self.ends[start - 1] };
                time = first + (time - first) % (duration - first);
            }
            return self
                .ends
                .partition_point(|&end| end <= time)
                .min(self.frames.len() - 1);
        }
        let index = (seconds.max(0.) * self.fps.unwrap_or(0.)) as usize;
        let len = self.frames.len();
        if index < len {
            return index;
        }
        self.loop_start
            .map_or(len - 1, |start| start + (index - start) % (len - start))
    }
}
#[derive(Deserialize, serde::Serialize)]
struct Environment {
    #[serde(default)]
    specular: bool,
    #[serde(default, rename = "meshUv")]
    mesh_uv: bool,
    mask: Option<String>,
    #[serde(default)]
    faces: Option<[String; 6]>,
    texture: String,
    camera: bool,
    add: bool,
    speed: [f32; 2],
}
type Sequences = std::collections::BTreeMap<usize, Sequence>;
#[derive(Deserialize)]
pub(super) struct Section {
    environment: Option<Environment>,
    #[serde(default)]
    sequences: Sequences,
    pub(super) texture: String,
    mode: Option<String>,
    blend: Option<String>,
    cutoff: Option<u8>,
    binding: Option<Binding>,
    animation: Option<Sequence>,
}
impl Section {
    pub(super) fn valid(&self) -> bool {
        self.sequences.len() <= 64
            && self
                .sequences
                .iter()
                .all(|(&index, seq)| index < 64 && seq.valid())
            && self.environment.as_ref().is_none_or(|env| {
                env.mask.as_ref().is_none_or(|id| {
                    id.len() == 36
                        && id.starts_with("tex-")
                        && id[4..].bytes().all(|b| b.is_ascii_hexdigit())
                }) && env.faces.as_ref().is_none_or(|a| {
                    a.iter().all(|id| {
                        id.len() == 36
                            && id.starts_with("tex-")
                            && id[4..].bytes().all(|b| b.is_ascii_hexdigit())
                    })
                }) && env.texture.len() == 36
                    && env.texture.starts_with("tex-")
                    && env.texture[4..].bytes().all(|b| b.is_ascii_hexdigit())
                    && env.speed.iter().all(|s| s.is_finite() && s.abs() <= 1e6)
            })
            && self.binding.as_ref().is_none_or(Binding::valid)
            && self.animation.as_ref().is_none_or(Sequence::valid)
    }
}
#[derive(PartialEq)]
pub(super) struct Paint {
    pub(super) texture: Option<Handle<Image>>,
    pub(super) style: Draw,
    pub(super) track: Option<usize>,
}
enum Source {
    Material(Box<Surfaces>),
    Frames(Sequence, HashMap<usize, Handle<Image>>),
}
struct AnimatedInput {
    index: usize,
    sequence: Sequence,
    handles: HashMap<usize, Handle<Image>>,
}
struct Track {
    sequences: Vec<AnimatedInput>,
    environment: Option<(Environment, Handle<Image>)>,
    reflection: Vec4,
    cube: Option<Handle<Image>>,
    start: f32,
    source: Source,
    output: Option<(Handle<Image>, Affine2)>,
}
#[derive(Default)]
pub(super) struct Tracks {
    list: Vec<Track>,
    cubes: HashMap<Vec<AssetId<Image>>, Handle<Image>>,
    keys: HashMap<(u32, Vec<u8>), usize>,
}
impl Tracks {
    fn add(
        &mut self,
        server: &AssetServer,
        start: f32,
        binding: Option<Binding>,
        clip: Option<Sequence>,
        environment: Option<Environment>,
        sequences: Sequences,
    ) -> Option<usize> {
        let clip = clip.filter(|c| c.fps.is_some() && c.frames.len() > 1);
        if binding.is_none() && clip.is_none() {
            return None;
        }
        let key = (
            start.to_bits(),
            serde_json::to_vec(&(&binding, &clip, &environment, &sequences)).ok()?,
        );
        if let Some(&i) = self.keys.get(&key) {
            return Some(i);
        }
        let source = if let Some(b) = binding {
            Source::Material(Box::new(Surfaces::particle(server, b)))
        } else {
            Source::Frames(clip?, HashMap::new())
        };
        let index = self.list.len();
        self.keys.insert(key, index);
        self.list.push(Track {
            reflection: Vec4::ZERO,
            cube: None,
            environment: environment.map(|env| {
                let image = server.load(format!("textures/{}.png", env.texture));
                (env, image)
            }),
            sequences: sequences
                .into_iter()
                .filter(|(_, s)| s.fps.is_some() && s.frames.len() > 1)
                .map(|(index, sequence)| AnimatedInput {
                    index,
                    sequence,
                    handles: HashMap::new(),
                })
                .collect(),
            start,
            source,
            output: None,
        });
        Some(index)
    }
    pub(super) fn sample(
        &mut self,
        server: &AssetServer,
        images: &mut Assets<Image>,
        frame: f32,
        frames: f32,
        rate: f32,
    ) -> bool {
        let mut loading = false;
        for track in &mut self.list {
            let seconds = (frame - track.start * frames) / rate;
            if seconds < 0. {
                continue;
            }
            match &mut track.source {
                Source::Material(s) => {
                    if let Some((env, _)) = &track.environment {
                        track.reflection = Vec4::new(
                            if env.mesh_uv {
                                4.
                            } else if env.specular {
                                3.
                            } else if env.add {
                                2.
                            } else {
                                1.
                            },
                            (if env.camera { 1. } else { 0. })
                                + if env.faces.is_some() { 2. } else { 0. },
                            (env.speed[0] * seconds).fract(),
                            (env.speed[1] * seconds).fract(),
                        );
                    }
                    for input in &mut track.sequences {
                        let i = input.sequence.index(seconds);
                        let image = input.handles.entry(i).or_insert_with(|| {
                            server.load(format!("textures/{}.png", input.sequence.frames[i]))
                        });
                        if images.get(&*image).is_some() {
                            s.particle_input(input.index, image);
                        } else if !matches!(server.load_state(image.id()), LoadState::Failed(_)) {
                            loading = true
                        }
                    }
                    match s.ready(server) {
                        Some(true) => {
                            if let Some((env, _)) = &track.environment
                                && let Some(faces) = &env.faces
                                && (track.cube.is_none() || !track.sequences.is_empty())
                            {
                                let inputs = faces
                                    .iter()
                                    .map(|id| s.particle_texture(id).cloned())
                                    .collect::<Option<Vec<_>>>();
                                // Animated inputs may replace faces. Limit retained atlas generations per preview.
                                if self.cubes.len() >= 16 {
                                    self.cubes.clear()
                                }
                                track.cube = inputs.and_then(|handles| {
                                    crate::renderer::reflection::source(
                                        images,
                                        &handles,
                                        &[0, 1, 2, 3, 4, 5],
                                        &mut self.cubes,
                                    )
                                });
                            }
                            track.output = s.particle_frame(images, seconds);
                        }
                        Some(false) => loading = true,
                        None => track.output = None,
                    }
                }
                Source::Frames(seq, handles) => {
                    let index = seq.index(seconds);
                    // Keep a single frame of lookahead so a normal playback
                    // step can use an already requested texture.
                    if let Some(next) = (index + 1 < seq.frames.len())
                        .then_some(index + 1)
                        .or(seq.loop_start)
                    {
                        handles.entry(next).or_insert_with(|| {
                            server.load(format!("textures/{}.png", seq.frames[next]))
                        });
                    }
                    let handle = handles.entry(index).or_insert_with(|| {
                        server.load(format!("textures/{}.png", seq.frames[index]))
                    });
                    if images.get(&*handle).is_some() {
                        track.output = Some((handle.clone(), Affine2::IDENTITY))
                    } else if !matches!(server.load_state(handle.id()), LoadState::Failed(_)) {
                        loading = true
                    }
                }
            }
        }
        loading
    }
    pub(super) fn reflection(
        &self,
        index: Option<usize>,
    ) -> (Option<Handle<Image>>, Vec4, Option<Handle<Image>>) {
        let empty = (None, Vec4::ZERO, None);
        let Some(track) = index.and_then(|i| self.list.get(i)) else {
            return empty;
        };
        let Some((env, image)) = &track.environment else {
            return empty;
        };
        let Source::Material(s) = &track.source else {
            return empty;
        };
        let map = if env.faces.is_some() {
            let Some(cube) = track.cube.as_ref() else {
                return empty;
            };
            cube
        } else {
            s.particle_texture(&env.texture).unwrap_or(image)
        };
        let mask = env
            .mask
            .as_ref()
            .and_then(|id| s.particle_texture(id))
            .cloned();
        if env.mask.is_some() && mask.is_none() {
            return empty;
        }
        (Some(map.clone()), track.reflection, mask)
    }
    pub(super) fn resolve(
        &self,
        index: Option<usize>,
        base: &Option<Handle<Image>>,
    ) -> (Option<Handle<Image>>, Affine2) {
        if let Some(i) = index
            && let Some((image, uv)) = &self.list[i].output
        {
            return (Some(image.clone()), *uv);
        }
        (base.clone(), Affine2::IDENTITY)
    }
}
impl Launch {
    pub(super) fn paints(&mut self, server: &AssetServer, tracks: &mut Tracks) -> Vec<Paint> {
        // A direct texture follows DrawStyle and particle tint even if the
        // imported mesh originally used its section materials.
        if self.sections.is_empty() {
            self.emitter.params.use_section_materials = Some(false);
        }
        let e = &self.emitter;
        let load = |id: &str| (!id.is_empty()).then(|| server.load(format!("textures/{id}.png")));
        if self.sections.is_empty()
            || e.mesh.is_empty()
            || e.params.use_section_materials == Some(false)
        {
            return vec![Paint {
                texture: load(&e.texture),
                style: Draw::resolve(e, None, None),
                track: tracks.add(
                    server,
                    self.time,
                    None,
                    self.animation.take(),
                    None,
                    Sequences::new(),
                ),
            }];
        }
        let mut paints: Vec<_> = self
            .sections
            .iter_mut()
            .map(|s| {
                let mode = if e.params.use_mesh_blend_mode {
                    s.blend
                        .as_deref()
                        .or_else(|| s.binding.as_ref().map(|b| b.mode.as_str()))
                        .or(s.mode.as_deref())
                } else {
                    None
                };
                let cutoff = s.binding.as_ref().and_then(|b| b.alpha_ref).or(s.cutoff);
                let style = Draw::resolve(e, mode, cutoff);
                Paint {
                    texture: load(&s.texture),
                    style,
                    track: tracks.add(
                        server,
                        self.time,
                        s.binding.take(),
                        s.animation.take(),
                        s.environment.take(),
                        std::mem::take(&mut s.sequences),
                    ),
                }
            })
            .collect();
        if paints.iter().all(|p| p == &paints[0]) {
            paints.truncate(1)
        }
        paints
    }
}
#[test]
fn absolute_sequence_keeps_intro_and_holds_last_frame() {
    let mut seq = Sequence {
        frames: (0..4).map(|i| format!("tex-{i:032x}")).collect(),
        loop_start: Some(1),
        fps: Some(2.),
        ends: vec![],
    };
    assert!(seq.valid());
    assert_eq!(
        [0., 0.5, 1.5, 2., 3., 0.].map(|s| seq.index(s)),
        [0, 1, 3, 1, 3, 0]
    );
    seq.ends = vec![0.25, 0.5, 1., 2.];
    assert!(seq.valid());
    assert_eq!(
        [0., 0.25, 1.5, 2., 2.25].map(|s| seq.index(s)),
        [0, 1, 3, 1, 2]
    );
    seq.loop_start = None;
    assert_eq!(seq.index(10.), 3);
    seq.frames[0] = "../bad".into();
    assert!(!seq.valid());
}
