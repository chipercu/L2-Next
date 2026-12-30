//! Editor benchmark. Keep already-bound meshes and materials alive across model
//! changes. Each instance has its own hierarchy and GPU skinning palette.
use super::*;
#[path = "skill_actors.rs"]
pub mod skill;
use bevy::platform::time::Instant;

static FPS: Mutex<f32> = Mutex::new(0.);
pub fn fps() -> f32 {
    *FPS.lock().unwrap()
}
fn measure_fps(time: Res<Time<Real>>, mut window: Local<(f32, u32)>) {
    let dt = time.delta_secs();
    if dt > 1. || !preview_visible() {
        *window = (0., 0);
        *FPS.lock().unwrap() = 0.;
        return;
    }
    window.0 += dt;
    window.1 += 1;
    if window.0 >= 0.5 {
        *FPS.lock().unwrap() = window.1 as f32 / window.0;
        *window = (0., 0);
    }
}

struct Request {
    op: String,
    model: String,
    count: usize,
    mixed: bool,
    aspect: f32,
    clips: String,
}
static REQUEST: Mutex<Option<Request>> = Mutex::new(None);
static STATUS_JSON: Mutex<String> = Mutex::new(String::new());
static SAMPLES: Mutex<Vec<f32>> = Mutex::new(Vec::new());

pub fn request(op: &str, model: &str, count: u32, mixed: bool, aspect: f32, clips: &str) {
    STATUS_JSON.lock().unwrap().clear();
    *REQUEST.lock().unwrap() = Some(Request {
        op: op.into(),
        model: model.into(),
        count: count as usize,
        mixed,
        aspect,
        clips: clips.into(),
    });
}
pub fn status() -> String {
    STATUS_JSON.lock().unwrap().clone()
}
pub fn times() -> Vec<f32> {
    std::mem::take(&mut *SAMPLES.lock().unwrap())
}

enum Surface {
    Base(Handle<SceneMaterial>),
    Mask(Handle<MaskMaterial>),
    Reflect(Handle<Reflected>),
    Pan(Handle<PanMaterial>),
    Sequence(Handle<animation::Animated>),
}
impl Surface {
    fn read(w: &World, e: Entity) -> Option<Self> {
        macro_rules! get {
            ($ty:ty,$variant:ident) => {
                if let Some(m) = w.get::<MeshMaterial3d<$ty>>(e) {
                    return Some(Self::$variant(m.0.clone()));
                }
            };
        }
        get!(SceneMaterial, Base);
        get!(MaskMaterial, Mask);
        get!(Reflected, Reflect);
        get!(PanMaterial, Pan);
        get!(animation::Animated, Sequence);
        None
    }
    fn attach(&self, w: &mut World, e: Entity) {
        let mut part = w.entity_mut(e);
        match self {
            Self::Base(h) => part.insert(MeshMaterial3d(h.clone())),
            Self::Mask(h) => part.insert(MeshMaterial3d(h.clone())),
            Self::Reflect(h) => part.insert(MeshMaterial3d(h.clone())),
            Self::Pan(h) => part.insert(MeshMaterial3d(h.clone())),
            Self::Sequence(h) => part.insert(MeshMaterial3d(h.clone())),
        };
    }
}
struct Template {
    id: String,
    height: f32,
    clips: Vec<Clip>,
    axis: Vec3,
    sections: Vec<(Handle<Mesh>, Surface, Handle<SkinnedMeshInverseBindposes>)>,
    triangles: usize,
}
// Keep only the animation data. Weights and inverse bind handles are already on the skin.
fn captured_clip(c: &Clip) -> Clip {
    let mut copy = Clip {
        sequence: c.sequence.clone(),
        rate: c.rate,
        frames: c.frames,
        tracks: c.tracks.clone(),
        fabric: c.fabric.clone(),
        inverse: c.inverse.clone(),
        joints: vec![],
        weights: vec![],
        axis: c.axis,
        id: c.id.clone(),
        blend_ms: 0.,
        previous: vec![],
        elapsed: 0.,
        uix_sources: vec![],
    };
    bind_uix(&mut copy);
    copy
}
struct Actor {
    fabric: Vec<Draping>,
    world: Vec<Mat4>,
    clip: usize,
    index: usize,
    bones: Vec<Entity>,
    phase: f32,
}
#[derive(Resource, Default)]
struct Bench {
    models: Vec<Template>,
    actors: Vec<Actor>,
    group: Option<Entity>,
    hidden: Option<(Entity, Visibility)>,
    start: f64,
    frozen: bool,
    rigid: bool,
    pose_ms: f32,
    propagation: Option<Instant>,
}

fn root(w: &mut World) -> Result<Entity, &'static str> {
    if !preview_visible() {
        return Err("loading");
    }
    w.query_filtered::<Entity, With<InspectionRoot>>()
        .single(w)
        .map_err(|_| "loading")
}
fn extra_clips(clip: &Clip, extras: &str) -> Result<Vec<Clip>, &'static str> {
    let mut clips = Vec::new();
    if !extras.is_empty() {
        let extra: Vec<Clip> = serde_json::from_str(extras).map_err(|_| "clip")?;
        if extra.len() > 7 {
            return Err("clip");
        }
        for mut c in extra {
            if !valid_motion(&c)
                || c.id != clip.id
                || c.rate <= 0.
                || !c.fabric.is_empty()
                || !c.joints.is_empty()
                || !c.weights.is_empty()
                || c.axis != clip.axis
                || c.inverse != clip.inverse
                || c.tracks
                    .iter()
                    .zip(&clip.tracks)
                    .any(|(a, b)| a.parent != b.parent)
            {
                return Err("clip");
            }
            c.fabric = clip.fabric.clone();
            bind_uix(&mut c);
            clips.push(c);
        }
    }
    Ok(clips)
}
fn capture(w: &mut World, id: &str, extras: &str) -> Result<Template, &'static str> {
    let root = root(w)?;
    let active = ACTIVE.lock().unwrap();
    let clip = active
        .as_ref()
        .filter(|c| c.id == id && c.id == *MODEL.lock().unwrap())
        .ok_or("clip")?;
    let joints = clip.tracks.len() + clip.fabric.iter().map(|f| f.points.len()).sum::<usize>();
    if !(clip.rate > 0. && clip.frames > 0.) {
        return Err("clip");
    }
    let mut sections = vec![];
    let mut triangles = 0;
    let mut parts =
        w.query_filtered::<(Entity, &Mesh3d, &ChildOf, Option<&SkinnedMesh>), With<Part>>();
    for (e, mesh, parent, skin) in parts.iter(w) {
        if parent.parent() != root {
            continue;
        }
        let skin = skin.filter(|s| s.joints.len() == joints).ok_or("loading")?;
        let m = w.resource::<Assets<Mesh>>().get(&mesh.0).ok_or("loading")?;
        triangles += m.indices().map_or_else(|| m.count_vertices(), |i| i.len()) / 3;
        sections.push((
            mesh.0.clone(),
            Surface::read(w, e).ok_or("material")?,
            skin.inverse_bindposes.clone(),
        ));
    }
    if sections.is_empty() {
        return Err("loading");
    }
    let mut clips = vec![captured_clip(clip)];
    clips.extend(extra_clips(clip, extras)?);
    let height = w
        .get::<InspectionRoot>(root)
        .and_then(|r| r.1)
        .ok_or("dimensions")?
        .half
        * 2.;
    Ok(Template {
        id: id.into(),
        height,
        clips,
        axis: Vec3::from_array(clip.axis),
        sections,
        triangles,
    })
}

// Floor in client metres. Fit its bounding box to the same oblique camera
// in every pass. Positive Z goes away from the viewer.
const PITCH: f32 = 0.58;
struct Layout {
    cols: usize,
    rows: usize,
    step: f32,
    scale: f32,
    height: f32,
}
impl Layout {
    fn new(n: usize, aspect: f32, height: f32) -> Self {
        let cols = ((n as f32 * aspect * PITCH.sin()).sqrt().ceil() as usize).clamp(1, n);
        let rows = n.div_ceil(cols);
        let step = height * 1.65;
        let depth = (rows as f32 - 0.25) * step * 0.5;
        let half_y = depth * PITCH.sin() + height * 0.63 * PITCH.cos();
        let half_x = cols as f32 * step * 0.5;
        let near = depth * PITCH.cos() + height * 0.63 * PITCH.sin();
        let scale = 4. / (near + half_y.max(half_x / aspect) / 0.38);
        Self {
            cols,
            rows,
            step,
            scale,
            height,
        }
    }
    fn group(&self) -> Transform {
        Transform::from_xyz(0., -self.height * self.scale * 0.5, 0.)
            .with_scale(Vec3::splat(self.scale))
    }
    fn pose(&self, i: usize, n: usize) -> Transform {
        let row = i / self.cols;
        let width = self.cols.min(n - row * self.cols);
        let x = (width as f32 - 1.) * 0.5 - (i % self.cols) as f32;
        let z = (self.rows as f32 - 1.) * 0.5 - row as f32;
        Transform::from_xyz(x * self.step, 0., z * self.step)
    }
    fn grid(&self, w: &mut World, group: Entity) {
        let step = self.step / 4.;
        let mesh =
            collision_view::floor_mesh(Vec3::ZERO, step, (self.cols.max(self.rows) * 2 + 3) as i32);
        let mesh = w.resource_mut::<Assets<Mesh>>().add(mesh);
        let mat = w
            .resource_mut::<Assets<StandardMaterial>>()
            .add(collision_view::floor_material());
        w.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat),
            Transform::IDENTITY,
            ChildOf(group),
        ));
    }
}
impl Template {
    fn spawn(
        &self,
        w: &mut World,
        group: Entity,
        pose: Transform,
        flat: Option<&Handle<StandardMaterial>>,
    ) -> (Entity, Vec<Entity>, Vec<Draping>) {
        let root = w.spawn((pose, Visibility::Inherited, ChildOf(group))).id();
        let base = w
            .spawn((Transform::from_scale(self.axis), ChildOf(root)))
            .id();
        let mut bones = Vec::with_capacity(self.clips[0].tracks.len());
        for (i, t) in self.clips[0].tracks.iter().enumerate() {
            let parent = if i == 0 { base } else { bones[t.parent] };
            bones.push(w.spawn((Transform::IDENTITY, ChildOf(parent))).id());
        }
        let mut palette = bones.clone();
        let mut cloth = vec![];
        for f in &self.clips[0].fabric {
            let mut nodes = vec![];
            for p in &f.points {
                let e = w
                    .spawn((
                        Transform::from_translation(Vec3::from_array(*p)),
                        ChildOf(base),
                    ))
                    .id();
                nodes.push(e);
                palette.push(e);
            }
            cloth.push(Draping::new(f, nodes, bones.len()));
        }
        for (mesh, surface, bind) in &self.sections {
            let e = w
                .spawn((
                    Mesh3d(mesh.clone()),
                    Transform::IDENTITY,
                    ChildOf(root),
                    SkinnedMesh {
                        joints: palette.clone(),
                        inverse_bindposes: bind.clone(),
                    },
                ))
                .id();
            if let Some(mat) = flat {
                w.entity_mut(e).insert(MeshMaterial3d(mat.clone()));
            } else {
                surface.attach(w, e);
            }
        }
        (root, bones, cloth)
    }
}
impl Bench {
    fn stop(&mut self, w: &mut World) {
        if let Some(e) = self.group.take() {
            w.despawn(e);
        }
        self.actors.clear();
        if let Some((e, v)) = self.hidden.take()
            && let Some(mut vis) = w.get_mut::<Visibility>(e)
        {
            *vis = v;
        }
        SAMPLES.lock().unwrap().clear();
    }
    fn apply(&mut self, w: &mut World, r: Request) -> Result<(), &'static str> {
        self.stop(w);
        match r.op.as_str() {
            "clear" => self.models.clear(),
            "stop" => (),
            "add" => {
                if self.models.iter().any(|m| m.id == r.model) {
                    return Err("duplicate");
                }
                if self.models.len() >= 32 {
                    return Err("limit");
                }
                self.models.push(capture(w, &r.model, &r.clips)?);
            }
            "run" | "rigid" | "freeze" | "hidden" | "flat" => {
                if !(1..=256).contains(&r.count)
                    || !(0.1..=10.).contains(&r.aspect)
                    || self.models.is_empty()
                    || r.mixed && self.models.len() < 2
                {
                    return Err("config");
                }
                let source = root(w)?;
                let mut vis = w.get_mut::<Visibility>(source).ok_or("loading")?;
                self.hidden = Some((source, *vis));
                *vis = Visibility::Hidden;
                let height = self.models.iter().map(|m| m.height).fold(0., f32::max);
                let layout = Layout::new(r.count, r.aspect, height);
                let group = w.spawn((layout.group(), Visibility::Inherited)).id();
                layout.grid(w, group);
                let visibility = if r.op == "hidden" {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                };
                let people = w
                    .spawn((Transform::IDENTITY, visibility, ChildOf(group)))
                    .id();
                let flat = (r.op == "flat").then(|| {
                    w.resource_mut::<Assets<StandardMaterial>>()
                        .add(StandardMaterial {
                            unlit: true,
                            ..default()
                        })
                });
                self.frozen = r.op == "freeze";
                self.rigid = r.op == "rigid";
                self.group = Some(group);
                for i in 0..r.count {
                    let index = if r.mixed { i % self.models.len() } else { 0 };
                    let m = &self.models[index];
                    let pose = layout.pose(i, r.count);
                    let (_, bones, fabric) = m.spawn(w, people, pose, flat.as_ref());
                    // Vary the action on subsequent repetitions even with an even roster.
                    let cycle = if r.mixed { i / self.models.len() } else { 0 };
                    self.actors.push(Actor {
                        fabric,
                        world: Vec::new(),
                        clip: (i + cycle) % m.clips.len(),
                        index,
                        bones,
                        phase: (i as f32 * 0.618034).fract(),
                    });
                }
                self.start = w.resource::<Time<Real>>().elapsed_secs_f64();
            }
            _ => return Err("config"),
        }
        Ok(())
    }
}

fn control(w: &mut World) {
    let Some(r) = REQUEST.lock().unwrap().take() else {
        return;
    };
    w.resource_scope(|w,mut bench:Mut<Bench>|{
  let error=bench.apply(w,r).err();
  let models:Vec<_>=bench.models.iter().map(|m|serde_json::json!({
    "id":m.id,"bones":m.clips[0].tracks.len(),"cloth":m.clips[0].fabric.len(),"sections":m.sections.len(),"triangles":m.triangles,"clips":m.clips.iter().map(|c|&c.sequence).collect::<Vec<_>>()
  })).collect();
  *STATUS_JSON.lock().unwrap()=serde_json::json!({"error":error,"models":models,"count":bench.actors.len()}).to_string();
 });
}
fn animate(mut bench: ResMut<Bench>, time: Res<Time<Real>>, mut poses: Query<&mut Transform>) {
    let elapsed = (time.elapsed_secs_f64() - bench.start) as f32;
    let start = Instant::now();
    if !bench.frozen || elapsed == 0. {
        let Bench {
            models,
            actors,
            rigid,
            ..
        } = &mut *bench;
        for a in actors {
            let m = &models[a.index].clips[a.clip];
            let f = (elapsed * m.rate + a.phase * m.frames) % m.frames;
            let drape = !a.fabric.is_empty() && (!*rigid || elapsed == 0.);
            a.world.clear();
            for (i, (track, &joint)) in m.tracks.iter().zip(&a.bones).enumerate() {
                let pose = track.pose(f, m.frames);
                if drape {
                    let local = pose.to_matrix();
                    let global = if i == 0 {
                        local
                    } else {
                        a.world[track.parent] * local
                    };
                    a.world.push(global);
                }
                if let Ok(mut current) = poses.get_mut(joint) {
                    *current = pose;
                }
            }
            if drape {
                for (index, cloth) in a.fabric.iter_mut().enumerate() {
                    cloth.update(
                        index,
                        false,
                        m,
                        &a.world,
                        time.delta_secs().min(0.25),
                        f,
                        &mut poses,
                    );
                }
            }
        }
    }
    bench.pose_ms = start.elapsed().as_secs_f32() * 1000.;
}
fn before_transforms(mut bench: ResMut<Bench>) {
    bench.propagation = Some(Instant::now());
}
fn sample(bench: Res<Bench>, time: Res<Time<Real>>) {
    let Some(start) = bench.propagation else {
        return;
    };
    let propagation = start.elapsed().as_secs_f32() * 1000.;
    let mut times = SAMPLES.lock().unwrap();
    if times.len() < 4096 * 3 {
        times.extend([time.delta_secs() * 1000., bench.pose_ms, propagation]);
    }
}
fn running(b: Res<Bench>) -> bool {
    b.group.is_some()
}
pub(crate) fn install(app: &mut App) {
    skill::install(app);
    app.init_resource::<Bench>()
        .add_systems(
            PreUpdate,
            control.run_if(|| REQUEST.lock().unwrap().is_some()),
        )
        .add_systems(Update, animate.run_if(running))
        .add_systems(
            PostUpdate,
            (
                before_transforms.before(TransformSystems::Propagate),
                sample.after(TransformSystems::Propagate),
            )
                .run_if(running),
        )
        .add_systems(Last, measure_fps);
}

#[test]
fn floor_fits_camera() {
    for n in [1, 8, 22, 32, 64, 128, 256] {
        for aspect in [0.7, 1., 1.67, 2.] {
            let grid = Layout::new(n, aspect, 0.56);
            let group = grid.group();
            for i in 0..n {
                let pos = grid.pose(i, n).translation;
                assert_eq!(pos.y, 0.);
                for y in [0., grid.height] {
                    let v = group.transform_point(pos + Vec3::Y * y);
                    let span = (4. + v.z * PITCH.cos() - v.y * PITCH.sin()) * 0.4142;
                    assert!(v.x.abs() < span * aspect);
                    assert!((v.y * PITCH.cos() + v.z * PITCH.sin()).abs() < span);
                }
            }
        }
    }
}
