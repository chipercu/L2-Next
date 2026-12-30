//! Skill preview shares character meshes and materials with the wardrobe.
//! It owns its actor hierarchy and never touches the benchmark roster.
use super::*;
use std::sync::atomic::AtomicU32;

// A named non-NPC EffectPawnClassID=0 reuses the caster's bound skin.
// Clip zero is idle. Pose samples are absolute so a seek needs no warmup.
#[derive(serde::Deserialize)]
struct PawnCue {
    #[serde(default)]
    npc: Option<String>,
    #[serde(default)]
    mirror: bool,
    #[serde(default)]
    slot: usize,
    clip: usize,
    start: f32,
    end: f32,
    first: f32,
    last: f32,
    offset: [f32; 3],
    rotation: [f32; 3],
    scale: f32,
    target: bool,
}
impl PawnCue {
    fn valid(&self) -> bool {
        (if self.mirror {
            self.npc.is_none() && self.clip == 0
        } else if self.npc.is_some() {
            self.clip == 0
        } else {
            (1..=7).contains(&self.clip)
        }) && self.slot < 3
            && (0.0..=600.).contains(&self.start)
            && self.end > self.start
            && self.end <= 600.
            && (0.0..1.).contains(&self.first)
            && self.last > self.first
            && self.last <= 1.
            && self.offset.iter().all(|v| v.abs() <= 10000.)
            && self.rotation.iter().all(|v| v.abs() <= 360.)
            && (0.001..=25000.).contains(&self.scale)
    }
    fn frame(&self, now: f32, frames: f32) -> Option<f32> {
        if !(self.start..self.end).contains(&now) {
            return None;
        }
        let t = (now - self.start) / (self.end - self.start);
        Some((self.first + t * (self.last - self.first)) * (frames - 1.).max(0.))
    }
    fn pose(&self, distance: f32, count: usize) -> Transform {
        let target = self.target && count > 1;
        let mut root = placement(distance, if target { 1 + self.slot } else { 0 }, count);
        let mut offset = l2_effects::axes(Vec3::from_array(self.offset)) * 0.01;
        if target {
            offset = Quat::from_rotation_y(std::f32::consts::PI) * offset
        }
        root.translation += offset;
        root.rotation = l2_effects::rotator(self.rotation) * root.rotation;
        root.scale = Vec3::splat(self.scale);
        root
    }
}
struct RequestActors {
    pawns: Vec<PawnCue>,
    model: String,
    distance: f32,
    targets: usize,
    clips: String,
    durations: Vec<f32>,
}
static PENDING: Mutex<Option<RequestActors>> = Mutex::new(None);
// Capture the target before the shared inspection surface switches to the caster.
// NPCs are bound sequentially on the same inspection surface. A reset
// must survive a new request arriving before the next Bevy update.
#[derive(Default)]
struct NpcQueue {
    reset: bool,
    request: Option<(String, String)>,
    ready: bool,
    recent: Vec<(String, f32)>,
}
impl NpcQueue {
    // The UI looks up every hit before binding misses. The most recent 24
    // include the entire current cast, even if the cache started full.
    fn touch(&mut self, key: &str) -> f32 {
        let Some(i) = self.recent.iter().position(|(k, _)| k == key) else {
            return 0.;
        };
        let hit = self.recent.remove(i);
        let seconds = hit.1;
        self.recent.push(hit);
        seconds
    }
    fn remember(&mut self, key: String, seconds: f32) -> Option<String> {
        self.recent.retain(|(k, _)| k != &key);
        self.recent.push((key, seconds));
        (self.recent.len() > 24).then(|| self.recent.remove(0).0)
    }
}
pub fn npc_seconds(key: &str) -> f32 {
    NPC.lock().unwrap().touch(key)
}
#[test]
fn npc_cache_keeps_hits_and_evicts_the_oldest() {
    let mut q = NpcQueue::default();
    for i in 0..24 {
        assert!(q.remember(i.to_string(), 2.).is_none());
    }
    assert_eq!(q.touch("0"), 2.);
    assert_eq!(q.remember("next".into(), 3.).as_deref(), Some("1"));
    assert_eq!(q.touch("1"), 0.);
    assert_eq!(q.remember("0".into(), 4.), None);
    assert_eq!(q.touch("0"), 4.);
    assert_eq!(q.recent.len(), 24);
}
static NPC: Mutex<NpcQueue> = Mutex::new(NpcQueue {
    reset: false,
    request: None,
    ready: false,
    recent: Vec::new(),
});
pub fn prepare_npc(key: &str, id: &str) {
    let mut q = NPC.lock().unwrap();
    q.ready = false;
    if key.is_empty() {
        q.reset = true;
        q.recent.clear();
    }
    q.request = (!key.is_empty() && !id.is_empty()).then(|| (key.into(), id.into()));
}
pub fn npc_ready() -> bool {
    NPC.lock().unwrap().ready
}
static TARGET: Mutex<Option<String>> = Mutex::new(None);
static TARGET_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn prepare_target(id: &str) {
    TARGET_READY.store(false, Ordering::Relaxed);
    *TARGET.lock().unwrap() = Some(id.to_owned());
}
pub fn target_ready() -> bool {
    TARGET_READY.load(Ordering::Relaxed)
}
pub fn configure(
    model: &str,
    distance: f32,
    targets: usize,
    clips: &str,
    durations: &[f32],
    cues: &str,
) {
    *PENDING.lock().unwrap() = Some(RequestActors {
        model: model.into(),
        pawns: serde_json::from_str::<Vec<PawnCue>>(cues)
            .unwrap_or_default()
            .into_iter()
            .filter(PawnCue::valid)
            .take(24)
            .collect(),
        distance: distance.clamp(0., 100.),
        targets: targets.clamp(1, 3),
        clips: clips.into(),
        durations: durations
            .iter()
            .copied()
            .take(3)
            .filter(|d| d.is_finite() && *d > 0.)
            .collect(),
    });
}
static STATUS: AtomicU32 = AtomicU32::new(0);
pub fn count() -> u32 {
    STATUS.load(Ordering::Relaxed)
}
#[derive(Resource, Default)]
pub(in super::super) struct Cast {
    request: Option<RequestActors>,
    source: Option<(Entity, Visibility)>,
    group: Option<Entity>,
    model: Option<Template>,
    target: Option<Template>,
    loading_target: Option<String>,
    actors: Vec<Actor>,
    roots: Vec<Entity>,
    npcs: std::collections::BTreeMap<String, Template>,
    pawns: Vec<(usize, Entity, Actor)>,
    pawn_keys: Vec<Option<String>>,
    visible: usize,
    tips: Vec<Vec<Vec3>>,
    last: Option<f32>,
}
// The imported bind pose faces -Z (from Bip01 foot to toe).
fn origin(distance: f32, target: bool) -> Transform {
    let dir = if target { -1. } else { 1. };
    Transform::from_xyz(-0.5 * distance * dir, -0.35, 0.)
        .with_rotation(Quat::from_rotation_y(-dir * std::f32::consts::FRAC_PI_2))
}
// The same transform drives rendering, animated anchors and lighting.
fn placement(distance: f32, index: usize, count: usize) -> Transform {
    let mut pose = origin(distance, index != 0);
    if index != 0 {
        pose.translation.z = (index as f32 - count as f32 * 0.5) * 1.25;
    }
    pose
}
// Slot 0 stays bound to the idle pose. Slots 1.. hold the selected motions.
// A manual clip has no durations and repeats. Automatic clips return to idle.
fn phase(time: f32, durations: &[f32]) -> (usize, f32, Option<(usize, f32)>) {
    let mut t = time.max(0.);
    let mut previous = None;
    for (i, &duration) in durations.iter().enumerate() {
        let clip = i + 1;
        if t < duration {
            return (
                clip,
                t / duration,
                previous.map(|prev| (prev, (t / (duration * 0.35).min(0.06)).min(1.))),
            );
        }
        previous = Some(clip);
        t -= duration;
    }
    (0, t, previous.map(|prev| (prev, (t / 0.08).min(1.))))
}
struct Sample<'a> {
    clip: &'a Clip,
    frame: f32,
    previous: Option<(&'a Clip, f32)>,
}
impl<'a> Sample<'a> {
    fn at(model: &'a Template, actor: &Actor, time: f32, durations: &[f32]) -> Self {
        if actor.clip == 0 || durations.is_empty() || model.clips.len() < durations.len() + 1 {
            let clip = &model.clips[actor.clip];
            return Self {
                clip,
                frame: time * clip.rate % clip.frames,
                previous: None,
            };
        }
        let (index, t, previous) = phase(time, durations);
        let clip = &model.clips[index];
        let frame = if index == 0 {
            t * clip.rate % clip.frames
        } else {
            (t * clip.frames).min((clip.frames - 1.).max(0.))
        };
        Self {
            clip,
            frame,
            previous: previous
                .filter(|(_, alpha)| *alpha < 1.)
                .map(|(idx, alpha)| (&model.clips[idx], alpha)),
        }
    }
    fn pose(&self, i: usize) -> Transform {
        let pose = self.clip.sample(i, self.frame);
        if let Some((clip, alpha)) = self.previous {
            mix(clip.sample(i, (clip.frames - 1.).max(0.)), pose, alpha)
        } else {
            pose
        }
    }
    fn joint(&self, mut bone: usize) -> Option<Mat4> {
        let mut p = Mat4::IDENTITY;
        for _ in 0..self.clip.tracks.len() {
            let t = self.clip.tracks.get(bone)?;
            p = self.pose(bone).to_matrix() * p;
            if bone == 0 {
                return Some(p);
            }
            bone = t.parent;
        }
        None
    }
}
#[test]
fn seek_across_three_cast_phases_and_return_to_idle() {
    let phases = [1., 0.25, 0.5];
    assert_eq!(phase(1.0, &phases), (2, 0., Some((1, 0.))));
    assert_eq!(phase(1.5, &phases).0, 3);
    assert_eq!(phase(1.75, &phases).0, 0);
    assert_eq!(phase(0.5, &phases), (1, 0.5, None));
}

fn participant<'a>(
    caster: &'a Template,
    target: Option<&'a Template>,
    second: bool,
) -> &'a Template {
    if second {
        target.unwrap_or(caster)
    } else {
        caster
    }
}
// Rigid weapon vertices are mounted at weight 1. Convert the furthest
// vertex into joint space once per model instead of scanning on each seek.
fn rigid_tips(w: &World, model: &Template) -> Vec<Vec3> {
    use bevy::mesh::VertexAttributeValues;
    let inverse = &model.clips[0].inverse;
    let mut tips = vec![Vec3::ZERO; inverse.len()];
    for (handle, _, _) in &model.sections {
        let Some(mesh) = w.resource::<Assets<Mesh>>().get(handle) else {
            continue;
        };
        let (
            Some(VertexAttributeValues::Float32x3(pos)),
            Some(VertexAttributeValues::Uint16x4(joints)),
            Some(VertexAttributeValues::Float32x4(weights)),
        ) = (
            mesh.attribute(Mesh::ATTRIBUTE_POSITION),
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX),
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT),
        )
        else {
            continue;
        };
        for ((v, j), weight) in pos.iter().zip(joints).zip(weights) {
            let i = j[0] as usize;
            if weight[0] != 1. || i >= tips.len() {
                continue;
            }
            let point = Mat4::from_cols_array_2d(&inverse[i])
                .transform_point3(Vec3::from_array(*v))
                * model.axis;
            if point.is_finite() && point.length_squared() > tips[i].length_squared() {
                tips[i] = point
            }
        }
    }
    tips
}
impl Cast {
    pub(in super::super) fn rigid_tip(&self, actor: usize, index: usize) -> Option<Vec3> {
        let tip = *self
            .tips
            .get(if self.visible == 1 { 0 } else { actor })?
            .get(index)?;
        (tip.length_squared() > 1e-6).then_some(tip)
    }
    fn clear(&mut self, w: &mut World) {
        if let Some(group) = self.group.take() {
            let _ = w.despawn(group);
        }
        if let Some((e, vis)) = self.source.take()
            && let Some(mut v) = w.get_mut::<Visibility>(e)
        {
            *v = vis;
        }
        self.model = None;
        self.actors.clear();
        self.pawns.clear();
        self.pawn_keys.clear();
        self.roots.clear();
        self.visible = 0;
        self.tips.clear();
        self.last = None;
        STATUS.store(0, Ordering::Relaxed);
    }
    fn sync(&mut self, w: &mut World) {
        {
            let mut q = NPC.lock().unwrap();
            if std::mem::take(&mut q.reset) || !sprites::is_open() {
                self.npcs.clear();
                q.recent.clear();
                if !sprites::is_open() {
                    q.request = None;
                    q.ready = false;
                }
            }
            if let Some((key, id)) = &q.request
                && matches!(crate::renderer::preview_status(), 2 | 4 | 5)
                && let Ok(model) = capture(w, id, "")
                && key
                    .split_once(':')
                    .is_some_and(|(_, seq)| model.clips[0].sequence.eq_ignore_ascii_case(seq))
            {
                let key = key.clone();
                let clip = &model.clips[0];
                if let Some(drop_key) = q.remember(key.clone(), clip.frames / clip.rate) {
                    self.npcs.remove(&drop_key);
                }
                self.npcs.insert(key, model);
                q.ready = true;
                q.request = None;
            }
        }
        let next = PENDING.lock().unwrap().take();
        if let Some(id) = TARGET.lock().unwrap().take() {
            self.target = None;
            self.clear(w);
            self.request = None;
            self.loading_target = (!id.is_empty()).then_some(id);
        }
        if !sprites::is_open() {
            self.target = None;
            self.loading_target = None;
            TARGET_READY.store(false, Ordering::Relaxed);
        }
        if !sprites::is_open() && self.request.is_none() && next.is_none() {
            return;
        }
        let changed = next.is_some();
        let mut replace_clips = false;
        if !sprites::is_open() || changed {
            let next = next.filter(|v| sprites::is_open() && !v.model.is_empty());
            if let (Some(old), Some(new)) = (&self.request, &next)
                && old.model == new.model
            {
                replace_clips = old.clips != new.clips;
            } else {
                self.clear(w);
            }
            self.request = next;
        }
        if let Some(id) = self.loading_target.as_ref()
            && matches!(crate::renderer::preview_status(), 2 | 4 | 5)
            && let Ok(model) = capture(w, id, "")
        {
            self.target = Some(model);
            self.loading_target = None;
            TARGET_READY.store(true, Ordering::Relaxed);
        }
        let Some(r) = self.request.as_ref() else {
            return;
        };
        let Ok(source) = root(w) else {
            if self.source.is_some() {
                self.clear(w);
            }
            return;
        };
        if let Some((previous, _)) = self.source {
            if previous != source {
                self.clear(w);
                return;
            }
            if !changed {
                return;
            }
            if replace_clips {
                let model = self.model.as_mut().unwrap();
                let Ok(extra) = extra_clips(&model.clips[0], &r.clips) else {
                    self.clear(w);
                    self.request = None;
                    return;
                };
                model.clips.truncate(1);
                model.clips.extend(extra);
            }
        } else {
            let Ok(template) = capture(w, &r.model, &r.clips) else {
                return;
            };
            let Some(mut v) = w.get_mut::<Visibility>(source) else {
                return;
            };
            self.source = Some((source, *v));
            *v = Visibility::Hidden;
            self.group = Some(w.spawn((Transform::IDENTITY, Visibility::Inherited)).id());
            self.model = Some(template);
        }
        self.place(w);
    }
    // Keep the target's skeleton and skin ready across self-casts. Only the visible
    // participants are sampled and exposed to attachments and lighting.
    fn place(&mut self, w: &mut World) {
        let distance = self.request.as_ref().unwrap().distance;
        let template = self.model.as_ref().unwrap();
        let count = if distance > 0. {
            1 + self.request.as_ref().unwrap().targets
        } else {
            1
        };
        for i in self.actors.len()..count {
            let model = participant(template, self.target.as_ref(), i != 0);
            self.tips.push(if i != 0 && self.target.is_none() {
                self.tips[0].clone()
            } else {
                rigid_tips(w, model)
            });
            let (root, bones, fabric) =
                model.spawn(w, self.group.unwrap(), placement(distance, i, count), None);
            self.roots.push(root);
            self.actors.push(Actor {
                bones,
                fabric,
                world: vec![],
                index: 0,
                clip: 0,
                phase: 0.,
            });
        }
        self.actors[0].clip = usize::from(template.clips.len() > 1);
        for (i, &root) in self.roots.iter().enumerate() {
            w.entity_mut(root).insert((
                placement(distance, i, count),
                if i < count {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ));
        }
        let cues = &self.request.as_ref().unwrap().pawns;
        if !self.pawn_keys.iter().eq(cues.iter().map(|cue| &cue.npc)) {
            for (_, root, _) in self.pawns.drain(..) {
                let _ = w.despawn(root);
            }
            self.pawn_keys = cues.iter().map(|c| c.npc.clone()).collect();
            for (i, cue) in cues.iter().enumerate() {
                let template = match &cue.npc {
                    Some(key) => {
                        let Some(npc) = self.npcs.get(key) else {
                            continue;
                        };
                        npc
                    }
                    None => template,
                };
                let (root, bones, fabric) =
                    template.spawn(w, self.group.unwrap(), Transform::IDENTITY, None);
                self.pawns.push((
                    i,
                    root,
                    Actor {
                        bones,
                        fabric,
                        world: vec![],
                        index: 0,
                        clip: 0,
                        phase: 0.,
                    },
                ));
            }
        }
        for &(i, ref root, _) in &self.pawns {
            let mut entity = w.entity_mut(*root);
            entity.insert(Visibility::Hidden);
            if let Some(cue) = cues.get(i) {
                entity.insert(cue.pose(distance, count));
            }
        }
        self.last = None;
        self.visible = count;
        STATUS.store(count as u32, Ordering::Relaxed);
    }
    pub(in super::super) fn anchor(
        &self,
        actor: usize,
        joint: Option<usize>,
        time: f32,
    ) -> Option<Vec3> {
        self.attachment(actor, joint, time)
            .map(|m| m.w_axis.truncate())
    }
    pub(in super::super) fn attachment(
        &self,
        actor: usize,
        joint: Option<usize>,
        time: f32,
    ) -> Option<Mat4> {
        let index = if self.visible == 1 { 0 } else { actor };
        if index >= self.visible {
            return None;
        }
        let second = index != 0;
        let model = participant(self.model.as_ref()?, self.target.as_ref(), second);
        let a = &self.actors[index];
        let pose = placement(self.request.as_ref()?.distance, index, self.visible);
        let sample = Sample::at(model, a, time, &self.request.as_ref()?.durations);
        let local = if let Some(bone) = joint.and_then(|j| sample.joint(j)) {
            // Reflect both axes of the local basis, not its handedness.
            let flip = Mat4::from_scale(model.axis.signum());
            let (_, q, _) = bone.to_scale_rotation_translation();
            let mut m = flip * Mat4::from_quat(q) * flip;
            m.w_axis = (model.axis * bone.w_axis.truncate()).extend(1.);
            m
        } else {
            Mat4::from_translation(Vec3::Y * (model.height * 0.5))
        };
        Some(pose.to_matrix() * local)
    }
}
fn control(w: &mut World) {
    w.resource_scope(|w, mut s: Mut<Cast>| s.sync(w))
}
pub(in super::super) fn play(
    mut s: ResMut<Cast>,
    mut poses: Query<&mut Transform>,
    mut visibility: Query<&mut Visibility>,
) {
    let now = sprites::clock();
    let Cast {
        actors,
        pawns,
        npcs,
        visible,
        request,
        model,
        target,
        last,
        ..
    } = &mut *s;
    let Some(model) = model else { return };
    if *last == Some(now) {
        return;
    }
    let dt = last.map_or(0., |t| (now - t).clamp(0., 0.1));
    *last = Some(now);
    let Some(req) = request.as_ref() else { return };
    for (index, a) in actors.iter_mut().take(*visible).enumerate() {
        let model = participant(model, target.as_ref(), index != 0);
        let sample = Sample::at(model, a, now, &req.durations);
        apply_sample(a, sample, dt, &mut poses);
    }
    for (i, root, actor) in pawns.iter_mut() {
        let cue = &req.pawns[*i];
        let Ok(mut visible) = visibility.get_mut(*root) else {
            continue;
        };
        // An unnamed copy samples the same absolute phase as the caster.
        // Its delay gates visibility, not the start of a second cast.
        if cue.mirror {
            let show = (cue.start..cue.end).contains(&now);
            let state = if show {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *visible != state {
                *visible = state;
            }
            if show {
                apply_sample(
                    actor,
                    Sample::at(model, &actors[0], now, &req.durations),
                    dt,
                    &mut poses,
                );
            }
            continue;
        }
        let source = match &cue.npc {
            Some(key) => npcs.get(key),
            None => Some(&*model),
        };
        let frame = source
            .and_then(|m| m.clips.get(cue.clip))
            .and_then(|clip| cue.frame(now, clip.frames).map(|frame| (clip, frame)));
        let state = if frame.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visible != state {
            *visible = state;
        }
        if let Some((clip, frame)) = frame {
            apply_sample(
                actor,
                Sample {
                    clip,
                    frame,
                    previous: None,
                },
                dt,
                &mut poses,
            );
        }
    }
}
fn apply_sample(a: &mut Actor, sample: Sample<'_>, dt: f32, poses: &mut Query<&mut Transform>) {
    let c = sample.clip;
    let f = sample.frame;
    a.world.clear();
    for (i, (track, &bone)) in c.tracks.iter().zip(&a.bones).enumerate() {
        let pose = sample.pose(i);
        if !a.fabric.is_empty() {
            let local = pose.to_matrix();
            let world = if i == 0 {
                local
            } else {
                a.world[track.parent] * local
            };
            a.world.push(world);
        }
        if let Ok(mut t) = poses.get_mut(bone) {
            *t = pose;
        }
    }
    for (i, cloth) in a.fabric.iter_mut().enumerate() {
        cloth.update(i, false, c, &a.world, dt, f, poses);
    }
}
pub(super) fn install(app: &mut App) {
    app.init_resource::<Cast>()
        .add_systems(PreUpdate, control)
        .add_systems(Update, play);
}
#[test]
fn actors_face_each_other_at_the_same_height() {
    let a = origin(1.2, false);
    let b = origin(1.2, true);
    assert!((a.translation.distance(b.translation) - 1.2).abs() < 1e-5);
    assert_eq!(a.translation.y, b.translation.y);
    assert!((a.rotation * Vec3::NEG_Z).dot(b.translation - a.translation) > 0.);
    assert!((b.rotation * Vec3::NEG_Z).dot(a.translation - b.translation) > 0.);
}

#[test]
fn skill_changes_keep_both_skeletons_and_hide_the_idle_target_for_self_casts() {
    let mut w = World::new();
    let clip = |x: f32| -> Clip {
        serde_json::from_value(serde_json::json!({
            "id":"caster", "rate":30., "frames":30., "axis":[1.,1.,1.],
            "inverse":[Mat4::IDENTITY.to_cols_array_2d()], "weights":[], "joints":[],
            "tracks":[{"parent":0,"p":[[x,0.,0.]],"t":[0.],"q":[[0.,0.,0.,1.]]}]
        }))
        .unwrap()
    };
    let mut s = Cast {
        group: Some(w.spawn_empty().id()),
        model: Some(Template {
            id: "caster".into(),
            height: 1.,
            axis: Vec3::ONE,
            sections: vec![],
            triangles: 0,
            clips: vec![clip(0.), clip(1.)],
        }),
        request: Some(RequestActors {
            pawns: vec![],
            model: "caster".into(),
            distance: 1.,
            targets: 1,
            clips: String::new(),
            durations: vec![1.],
        }),
        ..default()
    };
    s.place(&mut w);
    let roots = s.roots.clone();
    let joints = [s.actors[0].bones[0], s.actors[1].bones[0]];
    let x = |s: &Cast, i: usize, t| {
        Sample::at(s.model.as_ref().unwrap(), &s.actors[i], t, &[1.])
            .pose(0)
            .translation
            .x
    };
    assert_eq!((x(&s, 0, 0.), x(&s, 1, 0.), x(&s, 0, 1.2)), (1., 0., 0.));
    s.request.as_mut().unwrap().distance = 0.;
    s.place(&mut w);
    assert_eq!(s.visible, 1);
    assert_eq!(w.get::<Visibility>(roots[1]), Some(&Visibility::Hidden));
    s.request.as_mut().unwrap().distance = 2.;
    s.model.as_mut().unwrap().clips[1] = clip(2.);
    s.place(&mut w);
    assert_eq!((s.visible, x(&s, 0, 0.), x(&s, 1, 0.)), (2, 2., 0.));
    assert_eq!(s.roots, roots);
    assert_eq!(joints, [s.actors[0].bones[0], s.actors[1].bones[0]]);
    assert_eq!(w.get::<Visibility>(roots[1]), Some(&Visibility::Inherited));
    assert_eq!(w.get::<Transform>(roots[1]).unwrap().translation.x, 1.);
    s.request.as_mut().unwrap().targets = 3;
    s.place(&mut w);
    assert_eq!(s.visible, 4);
    for i in 1..4 {
        let pos = w.get::<Transform>(s.roots[i]).unwrap().translation;
        let bound = s.anchor(i, None, 0.).unwrap();
        assert_eq!((pos.x, pos.z), (bound.x, bound.z));
        assert_eq!(pos.z, (i as f32 - 2.) * 1.25);
    }
    s.request.as_mut().unwrap().targets = 1;
    s.place(&mut w);
    assert!(s.anchor(2, None, 0.).is_none());
    assert_eq!(w.get::<Visibility>(s.roots[3]), Some(&Visibility::Hidden));
    s.clear(&mut w);
    assert!(joints.iter().all(|&j| w.get_entity(j).is_err()));
}

#[test]
fn pawn_window_and_placement_are_seekable() {
    let mut cue = PawnCue {
        npc: None,
        mirror: false,
        slot: 0,
        clip: 2,
        start: 0.5,
        end: 1.5,
        first: 0.2,
        last: 0.8,
        offset: [-15., 15., 0.],
        rotation: [0.; 3],
        scale: 1.,
        target: false,
    };
    assert!(cue.valid());
    assert_eq!(cue.frame(0.49, 11.), None);
    assert_eq!(cue.frame(1.5, 11.), None);
    assert_eq!(cue.frame(1., 11.), Some(5.));
    assert_eq!(cue.frame(0.5, 11.), Some(2.));
    assert!(
        cue.pose(1., 2)
            .translation
            .distance(Vec3::new(-0.65, -0.35, 0.15))
            < 1e-5
    );
    cue.mirror = true;
    assert!(!cue.valid());
    cue.clip = 0;
    assert!(cue.valid());
    cue.npc = Some("42:action".into());
    assert!(!cue.valid());
    cue.mirror = false;
    cue.clip = 2;
    assert!(!cue.valid());
    cue.clip = 0;
    cue.target = true;
    cue.slot = 2;
    assert!(cue.valid());
    assert!((cue.pose(1., 4).translation.z - 1.10).abs() < 1e-5);
    cue.first = 0.9;
    assert!(!cue.valid());
}
