//! One shared GPU joint palette for all sections of an inspection model.
use super::*;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use serde::Deserialize;

#[derive(Clone, Deserialize, PartialEq)]
struct Fabric {
    profile: Option<l2_motion::cloth::Profile>,
    #[serde(default)]
    parents: Vec<usize>,
    #[serde(default)]
    faces: Vec<[usize; 3]>,
    body: Vec<(usize, usize, f32)>,
    bone: usize,
    points: Vec<[f32; 3]>,
    anchors: Vec<usize>,
    links: Vec<(usize, usize, f32)>,
    #[serde(default)]
    neighbours: Vec<u8>,
}
impl Fabric {
    fn build(&self) -> Option<l2_motion::cloth::Cloth> {
        let mut sim = l2_motion::cloth::Cloth::new(
            self.points.clone(),
            &self.anchors,
            self.links.iter().copied(),
        )?;
        if self.parents.is_empty() {
            let profile = self.profile.as_ref()?;
            sim.set_directed(&self.links, &profile.responses, &self.neighbours)?;
            if !sim.configure(profile, &self.links, self.body.len())
                || !sim.set_surface(&self.faces)
            {
                return None;
            }
        } else if self.profile.is_some() {
            return None;
        }
        Some(sim)
    }
}
struct Edit {
    id: String,
    overlay: bool,
    restart: bool,
    positions: Vec<f32>,
}
static EDIT: Mutex<Option<Edit>> = Mutex::new(None);
static FREEZE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn cloth_pause(value: bool) {
    FREEZE.store(value, Ordering::Relaxed);
}
pub fn cloth_control(id: &str, overlay: bool, restart: bool) {
    let mut state = EDIT.lock().unwrap();
    if id.is_empty() {
        *state = None;
        return;
    }
    let restart = restart || state.as_ref().is_some_and(|s| s.id == id && s.restart);
    *state = Some(Edit {
        id: id.into(),
        overlay,
        restart,
        positions: vec![],
    });
}
pub fn cloth_points(id: &str) -> Vec<f32> {
    EDIT.lock()
        .unwrap()
        .as_ref()
        .filter(|e| e.id == id)
        .map(|e| e.positions.clone())
        .unwrap_or_default()
}
pub fn cloth_clip(id: &str) -> String {
    ACTIVE
        .lock()
        .unwrap()
        .as_ref()
        .filter(|c| c.id == id)
        .map(|c| c.sequence.clone())
        .unwrap_or_default()
}
/// Same binding used by the simulation. The inspector displays the original
/// sequence separately from any substituted UIX cue.
pub fn cloth_source(id: &str) -> String {
    let active = ACTIVE.lock().unwrap();
    let Some(c) = active.as_ref().filter(|c| c.id == id) else {
        return String::new();
    };
    c.fabric
        .iter()
        .zip(&c.uix_sources)
        .find(|(f, _)| f.parents.is_empty())
        .and_then(|(_, source)| source.as_ref())
        .and_then(|s| serde_json::to_string(s).ok())
        .unwrap_or_default()
}
struct Draping {
    drive: Option<l2_motion::cloth::Drive>,
    previous_world: Vec<Mat4>,

    body: Vec<l2_motion::cloth::Capsule>,
    sim: l2_motion::cloth::Cloth,
    targets: Vec<[f32; 3]>,
    nodes: Vec<Entity>,
    clock: l2_motion::cloth::ClothClock,
    rest_normals: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    last: Option<Mat4>,
    last_step: Option<(Vec3, Quat)>,
}
impl Draping {
    fn new(f: &Fabric, nodes: Vec<Entity>, tracks: usize) -> Self {
        let mut rest_normals = vec![
            [0.; 3];
            if f.parents.is_empty() {
                f.points.len()
            } else {
                0
            }
        ];
        if !f.faces.is_empty() {
            l2_motion::cloth::surface_normals(&f.points, &f.faces, &mut rest_normals);
        }
        Self {
            drive: None,
            previous_world: Vec::with_capacity(tracks),

            body: Vec::with_capacity(f.body.len()),
            sim: f.build().unwrap(),
            targets: f.points.clone(),
            nodes,
            clock: Default::default(),
            last_step: None,
            normals: rest_normals.clone(),
            rest_normals,
            last: None,
        }
    }

    fn update(
        &mut self,
        index: usize,
        editor: bool,
        c: &Clip,
        world: &[Mat4],
        dt: f32,
        frame: f32,
        transforms: &mut Query<&mut Transform>,
    ) {
        let f = &c.fabric[index];
        let m = world[f.bone] * Mat4::from_cols_array_2d(&c.inverse[f.bone]);
        let is_sheet = f.parents.is_empty();
        let mut preview = if editor && is_sheet {
            Some(EDIT.lock().unwrap())
        } else {
            None
        };
        let mut edit = preview
            .as_deref_mut()
            .and_then(|e| e.as_mut())
            .filter(|e| e.id == c.id);
        if edit
            .as_mut()
            .is_some_and(|s| std::mem::take(&mut s.restart))
        {
            self.clock = Default::default();
            self.last = None;
            self.previous_world.clear();
            self.last_step = None;
            self.drive = None;
        }
        let dt = if editor && is_sheet && FREEZE.load(Ordering::Relaxed) {
            0.
        } else {
            dt
        };
        let prev = self.last.unwrap_or(m);
        if self.last.is_none() {
            for (target, p) in self.targets.iter_mut().zip(&f.points) {
                *target = m.transform_point3(Vec3::from_array(*p)).to_array()
            }
            self.sim.reset(&self.targets);
        }

        if self.previous_world.is_empty() {
            self.previous_world.extend_from_slice(world);
        }
        let name = if let Some(source) = &c.uix_sources[index] {
            &source.key
        } else {
            &c.sequence
        };
        let cue = f.profile.as_ref().map(|p| p.drive(name, frame));
        let pivot = if cue.is_some() && !f.anchors.is_empty() {
            f.anchors
                .iter()
                .map(|&i| Vec3::from_array(f.points[i]))
                .sum::<Vec3>()
                / f.anchors.len() as f32
        } else {
            Vec3::ZERO
        };
        let start = prev.transform_point3(pivot);
        let end = m.transform_point3(pivot);
        let (scale0, q0, _) = prev.to_scale_rotation_translation();
        let (scale1, q1, _) = m.to_scale_rotation_translation();
        let update_body = |body: &mut Vec<l2_motion::cloth::Capsule>,
                           joint: &dyn Fn(usize) -> [f32; 3]| {
            body.clear();
            for &(i, k, radius) in &f.body {
                body.push(l2_motion::cloth::Capsule {
                    a: joint(i),
                    b: joint(k),
                    radius,
                })
            }
        };
        for alpha in self.clock.advance(dt) {
            let joint = |i: usize| {
                self.previous_world[i]
                    .w_axis
                    .truncate()
                    .lerp(world[i].w_axis.truncate(), alpha)
                    .to_array()
            };
            update_body(&mut self.body, &joint);

            let center = start.lerp(end, alpha);
            let orient = q0.slerp(q1, alpha);
            let scale = scale0.lerp(scale1, alpha);
            for (target, &point) in self.targets.iter_mut().zip(&f.points) {
                let p = Vec3::from_array(point);
                *target = if cue.is_some() {
                    // Interpolate the rigid attachment, not each end of the
                    // shoulder seam independently through the torso.
                    center + orient * (scale * (p - pivot))
                } else {
                    prev.transform_point3(p).lerp(m.transform_point3(p), alpha)
                }
                .to_array();
            }
            if let Some(cue) = cue {
                let (old, old_q) = self
                    .last_step
                    .replace((center, orient))
                    .unwrap_or((start, q0));
                // Transport a part of the shoulder translation and yaw. Leave
                // pitch and roll free so the hem still hangs under gravity.
                let delta = orient * old_q.inverse();
                let twist = Vec2::new(delta.y, delta.w)
                    .try_normalize()
                    .unwrap_or(Vec2::Y);
                let yaw = Quat::from_xyzw(0., twist.x, 0., twist.y);
                let turn = Quat::IDENTITY.slerp(yaw, 0.65);
                let shift = old.lerp(center, 0.35);
                self.sim
                    .carry(|p| (shift + turn * (Vec3::from_array(p) - old)).to_array());
                self.drive = Some(cue);
                self.sim.step_driven(&self.targets, cue, &self.body);
            } else {
                self.sim.step_strands(&self.targets, &self.body);
            }
        }
        // Even frames shorter than one tick advance the input timeline.
        self.last = Some(m);
        self.previous_world.copy_from_slice(world);
        let cloth = f.parents.is_empty();
        if cloth {
            self.sim
                .interpolate(self.clock.fraction(), &mut self.targets);
            // Keep the seam welded to the animated shoulder on every display frame.
            for i in 0..f.points.len() {
                if !self.sim.pinned(i) {
                    continue;
                }
                self.targets[i] = m.transform_point3(Vec3::from_array(f.points[i])).to_array();
            }
            update_body(&mut self.body, &|i| world[i].w_axis.truncate().to_array());
            self.sim.constrain_display(
                &mut self.targets,
                &self.body,
                m.transform_vector3(Vec3::X).to_array(),
            );
            if let Some(e) = edit.filter(|e| e.overlay) {
                let v = &mut e.positions;
                v.clear();
                let axis = Vec3::from_array(c.axis);
                let map = |a| (axis * Vec3::from_array(a)).to_array();
                for &p in &self.targets {
                    v.extend(map(p));
                }
                v.extend(map(self.drive.unwrap_or_default().force));
                for capsule in &self.body {
                    v.extend(map(capsule.a));
                    v.extend(map(capsule.b));
                    v.push(capsule.radius);
                }
            }
            if !l2_motion::cloth::surface_normals(&self.targets, &f.faces, &mut self.normals) {
                return;
            }
        }
        let display = if cloth {
            &self.targets[..]
        } else {
            self.sim.points()
        };
        let rotation = m.to_scale_rotation_translation().1;
        for (i, (e, p)) in self.nodes.iter().zip(display).enumerate() {
            if let Ok(mut t) = transforms.get_mut(*e) {
                t.translation = Vec3::from_array(*p);
                if cloth {
                    // Skinning rotates the normal about the physical point. The
                    // matching inverse translation keeps the point itself fixed.
                    let rest = rotation * Vec3::from_array(self.rest_normals[i]);
                    t.rotation = match (
                        rest.try_normalize(),
                        Vec3::from_array(self.normals[i]).try_normalize(),
                    ) {
                        (Some(a), Some(b)) => Quat::from_rotation_arc(a, b) * rotation,
                        _ => rotation,
                    };
                } else if let Some(&parent) = f.parents.get(i) {
                    t.rotation = rotation;
                    if parent != 0 {
                        let rest = rotation
                            * (Vec3::from_array(f.points[i]) - Vec3::from_array(f.points[parent]));
                        let now = t.translation - Vec3::from_array(self.sim.points()[parent]);
                        if let (Some(a), Some(b)) = (rest.try_normalize(), now.try_normalize()) {
                            t.rotation = Quat::from_rotation_arc(a, b) * rotation;
                        }
                    }
                }
            }
        }
    }
}
#[path = "crowd.rs"]
pub mod crowd;
#[path = "sprites.rs"]
pub mod sprites;

#[derive(Deserialize, Clone)]
struct Track {
    parent: usize,
    t: Vec<f32>,
    p: Vec<[f32; 3]>,
    q: Vec<[f32; 4]>,
}
#[derive(Deserialize)]
struct Clip {
    #[serde(default)]
    rate: f32,
    #[serde(default)]
    sequence: String,
    #[serde(default)]
    fabric: Vec<Fabric>,
    #[serde(skip)]
    uix_sources: Vec<Option<l2_motion::cloth::cues::UixSource>>,
    #[serde(default)]
    blend_ms: f32,
    #[serde(skip)]
    previous: Vec<Transform>,
    #[serde(skip)]
    elapsed: f32,
    id: String,
    frames: f32,
    tracks: Vec<Track>,
    inverse: Vec<[[f32; 4]; 4]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    axis: [f32; 3],
}
fn mix(a: Transform, b: Transform, x: f32) -> Transform {
    let t = x * x * (3. - 2. * x);
    Transform::from_translation(a.translation.lerp(b.translation, t))
        .with_rotation(a.rotation.slerp(b.rotation, t))
}
impl Clip {
    fn sample(&self, i: usize, frame: f32) -> Transform {
        let target = self.tracks[i].pose(frame, self.frames);
        match self.previous.get(i) {
            Some(&a) => mix(a, target, (self.elapsed / self.blend_ms).clamp(0., 1.)),
            None => target,
        }
    }
}
impl Track {
    fn pose(&self, frame: f32, end: f32) -> Transform {
        let j = self.t.partition_point(|&x| x <= frame);
        let i = j.saturating_sub(1);
        let k = j % self.t.len();
        let f = ((frame - self.t[i]) / (self.t.get(j).copied().unwrap_or(end) - self.t[i]))
            .clamp(0., 1.);
        let position = |n: usize| Vec3::from_array(self.p[n % self.p.len()]);
        let rotation = |n: usize| Quat::from_array(self.q[n]).normalize();
        Transform::from_translation(position(i).lerp(position(k), f))
            .with_rotation(rotation(i).slerp(rotation(k), f))
    }
}
static ACTIVE: Mutex<Option<Clip>> = Mutex::new(None);
static MODEL: Mutex<String> = Mutex::new(String::new());
static FRAME: Mutex<f32> = Mutex::new(0.);
static NEW_CLIP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CHANGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(super) fn select(id: &str) {
    *MODEL.lock().unwrap() = id.into();
}
pub fn load_motion(json: &str) -> bool {
    let clip = if json.is_empty() {
        None
    } else {
        let Ok(c) = serde_json::from_str::<Clip>(json) else {
            return false;
        };
        return install(Some(c));
    };
    install(clip)
}
fn valid_motion(c: &Clip) -> bool {
    let n = c.tracks.len();
    let extra = c.fabric.iter().map(|f| f.points.len()).sum::<usize>();
    if extra + n > 256
        || c.fabric.iter().any(|f| {
            (!f.parents.is_empty()
                && (f.parents.len() != f.points.len()
                    || f.parents.iter().enumerate().any(|(i, &p)| p > 0 && p >= i)))
                || f.parents.is_empty() == f.faces.is_empty()
                || f.faces.iter().flatten().any(|&i| i >= f.points.len())
                || f.bone >= n
                || f.body.len() > 32
                || f.body
                    .iter()
                    .any(|&(i, j, r)| i >= n || j >= n || !(0.0..1.).contains(&r))
                || f.build().is_none()
        })
    {
        return false;
    }
    if !(1..=256).contains(&n)
        || c.inverse.len() != n
        || c.frames <= 0.
        || c.joints.len() != c.weights.len()
        || c.joints.iter().flatten().any(|&j| j as usize >= n + extra)
        || c.tracks.iter().enumerate().any(|(i, t)| {
            t.parent >= i.max(1)
                || t.t.first() != Some(&0.)
                || t.t.len() != t.q.len()
                || (t.p.len() != 1 && t.p.len() != t.q.len())
                || t.t.windows(2).any(|x| x[1] <= x[0])
                || t.t.last().unwrap() >= &c.frames
                || t.q
                    .iter()
                    .any(|q| (Quat::from_array(*q).length_squared() - 1.).abs() > 0.01)
        })
    {
        return false;
    }
    true
}
fn bind_uix(c: &mut Clip) {
    c.uix_sources = c
        .fabric
        .iter()
        .map(|f| {
            if !f.parents.is_empty() {
                return None;
            }
            f.profile.as_ref()?.uix_fallback(&c.sequence)
        })
        .collect();
}
fn install(mut clip: Option<Clip>) -> bool {
    if clip.as_ref().is_some_and(|c| !valid_motion(c)) {
        return false;
    }
    // Bind once per installation, including when reusing the previous mesh.
    // Keeping these outside Fabric preserves equality across animation changes.
    if let Some(c) = &mut clip {
        bind_uix(c);
    }
    let mut active = ACTIVE.lock().unwrap();
    let mut reuse = false;
    if let (Some(prev), Some(next)) = (active.as_ref(), clip.as_mut())
        && prev.fabric == next.fabric
        && prev.id == next.id
        && prev.inverse == next.inverse
        && prev.joints == next.joints
        && prev.weights == next.weights
        && prev.axis == next.axis
        && prev
            .tracks
            .iter()
            .zip(&next.tracks)
            .all(|(a, b)| a.parent == b.parent)
    {
        reuse = true;
        if next.blend_ms > 0. && next.blend_ms <= 2000. {
            let frame = *FRAME.lock().unwrap() % prev.frames;
            next.previous = (0..prev.tracks.len())
                .map(|i| prev.sample(i, frame))
                .collect();
        }
    }
    *active = clip;
    NEW_CLIP.store(true, Ordering::Release);
    *FRAME.lock().unwrap() = 0.;
    if !reuse {
        CHANGE.store(true, Ordering::Release);
    }
    true
}
pub fn motion_frame(frame: f32) {
    if frame.is_finite() {
        *FRAME.lock().unwrap() = frame.max(0.);
    }
}
#[derive(Default)]
pub(super) struct State {
    world: Vec<Mat4>,
    fabric: Vec<Draping>,
    root: Option<Entity>,
    base: Option<Entity>,
    bones: Vec<Entity>,
    original: Vec<(Entity, Handle<Mesh>)>,
    last: Option<f32>,
}

pub(super) fn animate(
    mut commands: Commands,
    roots: Query<Entity, With<InspectionRoot>>,
    parts: Query<(Entity, &Mesh3d, &ChildOf), With<Part>>,
    mut transforms: Query<&mut Transform>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut state: Local<State>,
    time: Res<Time>,
) {
    let Ok(root) = roots.single() else { return };
    let mut guard = ACTIVE.lock().unwrap();
    let changed = CHANGE.swap(false, Ordering::AcqRel);
    if NEW_CLIP.swap(false, Ordering::AcqRel) {
        state.last = None;
    }
    if state.root != Some(root) || changed {
        let same = state.root == Some(root);
        if same && let Some(base) = state.base {
            commands.entity(base).despawn();
        }
        let old = std::mem::take(&mut state.original);
        *state = State {
            root: Some(root),
            ..default()
        };
        if same {
            for (e, h) in &old {
                commands
                    .entity(*e)
                    .remove::<(SkinnedMesh, bevy::camera::visibility::NoFrustumCulling)>()
                    .insert(Mesh3d(h.clone()));
            }
        }
        let Some(c) = guard.as_ref().filter(|c| c.id == *MODEL.lock().unwrap()) else {
            return;
        };
        let mut items = vec![];
        for (e, mesh, parent) in &parts {
            if parent.parent() != root {
                continue;
            }
            let h = old
                .iter()
                .find(|(id, _)| *id == e)
                .map(|p| &p.1)
                .unwrap_or(&mesh.0);
            let Some(mut copy) = meshes.get(h).cloned() else {
                return;
            };
            if !bind_vertices(&mut copy, &c.joints, &c.weights) {
                bevy::log::warn!("Incompatible motion vertices for {}", c.id);
                return;
            }
            items.push((e, h.clone(), meshes.add(copy)));
        }
        let base = commands
            .spawn((
                Transform::from_scale(Vec3::from_array(c.axis)),
                ChildOf(root),
            ))
            .id();
        state.base = Some(base);
        for (i, t) in c.tracks.iter().enumerate() {
            let parent = if i == 0 { base } else { state.bones[t.parent] };
            state
                .bones
                .push(commands.spawn((c.sample(i, 0.), ChildOf(parent))).id());
        }
        let mut palette = state.bones.clone();
        let mut inverse = c
            .inverse
            .iter()
            .map(Mat4::from_cols_array_2d)
            .collect::<Vec<_>>();
        for f in &c.fabric {
            let mut nodes = vec![];
            for p in &f.points {
                let v = Vec3::from_array(*p);
                let e = commands
                    .spawn((Transform::from_translation(v), ChildOf(base)))
                    .id();
                nodes.push(e);
                palette.push(e);
                inverse.push(Mat4::from_translation(-v));
            }
            state.fabric.push(Draping::new(f, nodes, c.tracks.len()));
        }
        let skin = SkinnedMesh {
            joints: palette,
            inverse_bindposes: binds.add(SkinnedMeshInverseBindposes::from(inverse)),
        };
        for (e, h, copy) in items {
            state.original.push((e, h));
            // The single inspected actor may leave its bind-pose AABB on an
            // aerial clip. Never cull the skin against that static box.
            commands.entity(e).insert((
                Mesh3d(copy),
                skin.clone(),
                bevy::camera::visibility::NoFrustumCulling,
            ));
        }
        return;
    }
    let Some(c) = guard.as_mut() else { return };
    if state.bones.len() != c.tracks.len() || c.id != *MODEL.lock().unwrap() {
        return;
    }
    if !c.previous.is_empty() {
        c.elapsed += time.delta_secs() * 1000.;
        if c.elapsed >= c.blend_ms {
            c.previous.clear()
        }
        state.last = None;
    }
    let frame = *FRAME.lock().unwrap() % c.frames;
    if !state.fabric.is_empty() {
        let State { world, fabric, .. } = &mut *state;
        world.clear();
        for (i, t) in c.tracks.iter().enumerate() {
            let local = c.sample(i, frame).to_matrix();
            world.push(if i == 0 {
                local
            } else {
                world[t.parent] * local
            });
        }
        for (index, f) in fabric.iter_mut().take(c.fabric.len()).enumerate() {
            f.update(
                index,
                true,
                c,
                world,
                time.delta_secs(),
                frame,
                &mut transforms,
            )
        }
    }
    if state.last == Some(frame) {
        return;
    }
    for (i, &e) in state.bones.iter().enumerate() {
        if let Ok(mut tr) = transforms.get_mut(e) {
            *tr = c.sample(i, frame);
        }
    }
    state.last = Some(frame);
}

pub fn joint_lines() -> Vec<f32> {
    let guard = ACTIVE.lock().unwrap();
    let Some(c) = guard.as_ref().filter(|c| c.id == *MODEL.lock().unwrap()) else {
        return vec![];
    };
    let frame = *FRAME.lock().unwrap() % c.frames;
    let base = Mat4::from_scale(Vec3::from_array(c.axis));
    let mut world = Vec::<Mat4>::with_capacity(c.tracks.len());
    let mut lines = Vec::with_capacity(c.tracks.len() * 6);
    for (i, t) in c.tracks.iter().enumerate() {
        let parent = if i == 0 { base } else { world[t.parent] };
        let m = parent * c.sample(i, frame).to_matrix();
        world.push(m);
        lines.extend(m.w_axis.truncate().to_array());
        lines.extend(world[t.parent].w_axis.truncate().to_array());
    }
    lines
}

#[derive(Asset, TypePath)]
pub struct MotionAsset(pub l2_motion::Sequence);
#[derive(Default, TypePath)]
pub struct MotionLoader;
impl bevy::asset::AssetLoader for MotionLoader {
    type Asset = MotionAsset;
    type Settings = ();
    type Error = std::io::Error;
    fn extensions(&self) -> &[&str] {
        &["l2motion"]
    }
    async fn load(
        &self,
        reader: &mut dyn bevy::asset::io::Reader,
        _: &(),
        _: &mut bevy::asset::LoadContext<'_>,
    ) -> std::io::Result<MotionAsset> {
        let mut data = vec![];
        reader.read_to_end(&mut data).await?;
        Ok(MotionAsset(l2_motion::Sequence::decode(&data)?))
    }
}
#[derive(Deserialize)]
pub struct Rig {
    id: String,
    axis: [f32; 3],
    inverse: Vec<[[f32; 4]; 4]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    pub clips: std::collections::BTreeMap<String, usize>,
}
impl Rig {
    pub fn play(&self, asset: &MotionAsset) -> bool {
        let c = &asset.0;
        install(Some(Clip {
            rate: c.rate,
            sequence: String::new(),
            uix_sources: vec![],
            fabric: vec![],
            blend_ms: 150.,
            previous: vec![],
            elapsed: 0.,
            id: self.id.clone(),
            axis: self.axis,
            inverse: self.inverse.clone(),
            joints: self.joints.clone(),
            weights: self.weights.clone(),
            frames: c.frames as f32,
            tracks: c
                .tracks
                .iter()
                .map(|t| Track {
                    parent: t.parent,
                    t: t.t.clone(),
                    p: t.p.clone(),
                    q: t.q.clone(),
                })
                .collect(),
        }))
    }
}

#[test]
fn pose_blend_endpoints() {
    let a = Transform::IDENTITY;
    let b = Transform::from_xyz(2., 0., 0.).with_rotation(Quat::from_rotation_z(1.));
    assert_eq!(mix(a, b, 0.).translation, a.translation);
    assert_eq!(mix(a, b, 1.).translation, b.translation);
    assert_eq!(mix(a, b, 0.5).translation.x, 1.);
    assert!(
        mix(a, b, 0.5)
            .rotation
            .angle_between(Quat::from_rotation_z(0.5))
            < 0.001
    );
}

#[test]
fn transition_preserves_endpoints_and_interrupted_pose() {
    let a = Transform::IDENTITY;
    let b = Transform::from_xyz(4., 0., 0.).with_rotation(Quat::from_rotation_y(1.));
    assert_eq!(mix(a, b, 0.).translation, a.translation);
    assert_eq!(mix(a, b, 1.).translation, b.translation);
    let mid = mix(a, b, 0.5);
    assert_eq!(mid.translation.x, 2.);
    assert!(
        mid.rotation
            .abs_diff_eq(Quat::from_rotation_y(0.5), 0.00001)
    );
    assert_eq!(mix(mid, a, 0.).translation, mid.translation);
}

fn bind_vertices(mesh: &mut Mesh, joints: &[[u16; 4]], weights: &[[f32; 4]]) -> bool {
    if joints.len() != weights.len() {
        return false;
    }
    let count = mesh.count_vertices();
    let (indices, values) = match mesh.remove_attribute(crate::atlas::SOURCE_VERTEX) {
        Some(VertexAttributeValues::Uint32(source))
            if source.len() == count && source.iter().all(|&i| (i as usize) < joints.len()) =>
        {
            (
                source.iter().map(|&i| joints[i as usize]).collect(),
                source.iter().map(|&i| weights[i as usize]).collect(),
            )
        }
        None if count == joints.len() => (joints.to_vec(), weights.to_vec()),
        _ => return false,
    };
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_JOINT_INDEX,
        VertexAttributeValues::Uint16x4(indices),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_JOINT_WEIGHT,
        VertexAttributeValues::Float32x4(values),
    );
    true
}
#[test]
fn atlas_corners_keep_skin_even_when_vertex_count_matches() {
    let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.; 3]; 3]);
    mesh.insert_attribute(crate::atlas::SOURCE_VERTEX, vec![2u32, 0, 2]);
    assert!(bind_vertices(
        &mut mesh,
        &[[0; 4], [1; 4], [2; 4]],
        &[[0.; 4], [0.5; 4], [1.; 4]]
    ));
    assert!(
        matches!(mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX),Some(VertexAttributeValues::Uint16x4(v)) if v==&vec![[2;4],[0;4],[2;4]])
    );
    assert!(
        matches!(mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT),Some(VertexAttributeValues::Float32x4(v)) if v==&vec![[1.;4],[0.;4],[1.;4]])
    );
}

/// Vertical offset in inspection units. Keep ground clips and the benchmark
/// on their usual camera, even when the previous preview was airborne.
pub fn aerial_offset(frame: CharacterFrame) -> f32 {
    let active = ACTIVE.lock().unwrap();
    let Some(c) = active
        .as_ref()
        .filter(|c| c.sequence.starts_with("air_") && c.id == *MODEL.lock().unwrap())
    else {
        return 0.;
    };
    let key = *FRAME.lock().unwrap() % c.frames;
    let y = c.sample(0, key).translation.y * c.axis[1];
    ((y - frame.half).max(0.) * 2.4 / frame.height).min(100.)
}
