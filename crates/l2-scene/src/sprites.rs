//! Bevy adapter for both standalone effects and animation cues.
use super::*;
#[path = "sprite_batch.rs"]
mod batch;
#[path = "pawn_light.rs"]
mod pawn_light;
use batch::{Batch, Instance};
#[path = "particle_material.rs"]
mod particle_material;
use particle_material::{Draw, ParticleMaterial};

#[path = "particle_surface.rs"]
mod particle_surface;
use l2_effects::{CoordinateSystem, Emitter, axes};
use particle_surface::{Paint, Section, Sequence, Tracks};
use std::sync::atomic::{AtomicBool, AtomicU32};

// Only the adapter needs to know about animation bindings.
#[derive(Deserialize)]
struct Launch {
    #[serde(default)]
    animation: Option<Sequence>,
    #[serde(default)]
    sections: Vec<Section>,
    #[serde(flatten)]
    emitter: Emitter,
    #[serde(default)]
    time: f32,
    // Absolute scene seconds or normalized clip time, just like time.
    #[serde(default)]
    stop: Option<f32>,
    #[serde(default)]
    expire: bool,
    #[serde(default)]
    joint: usize,
    #[serde(default)]
    event: i32,
    #[serde(skip)]
    location_source: Option<usize>,
    #[serde(skip)]
    velocity_source: Option<usize>,
    #[serde(skip)]
    trail_source: Option<usize>,
    #[serde(skip)]
    branch: Option<usize>,
    #[serde(skip)]
    branch_template: bool,
    #[serde(default)]
    attach: bool,
    #[serde(default)]
    offset: [f32; 3],
    #[serde(default)]
    actor: Option<bool>,
    #[serde(default)]
    slot: usize,
    #[serde(default)]
    chain: bool,
    #[serde(default)]
    weapon_charge: bool,
    #[serde(default)]
    bone_index: Option<usize>,
    #[serde(default)]
    fixed: bool,
    #[serde(default)]
    absolute: bool,
    #[serde(default)]
    rotation: [f32; 3],
    #[serde(default)]
    aim: Option<f32>,
    #[serde(default)]
    flight: Option<l2_effects::Flight>,
    #[serde(default = "unit_scale")]
    scale: f32,
}
// Soulshot and spiritshot stick emitters run along local +X. Align them
// with the mounted mesh in joint space, then let the animated joint move it.
fn charge_basis(tip: Option<Vec3>, rotation: Mat4) -> Mat4 {
    let Some(axis) = tip.and_then(Vec3::try_normalize) else {
        return rotation;
    };
    Mat4::from_quat(Quat::from_rotation_arc(Vec3::X, axis)) * rotation
}
#[test]
fn weapon_charges_follow_the_mounted_axis() {
    let axis = Vec3::new(-0.5, 0.3, 0.7);
    let local = charge_basis(Some(axis), Mat4::IDENTITY);
    let joint = Mat4::from_rotation_y(1.3);
    assert!(
        (joint * local)
            .transform_vector3(Vec3::X)
            .distance(joint.transform_vector3(axis.normalize()))
            < 1e-5
    );
    assert_eq!(charge_basis(Some(Vec3::ZERO), joint), joint);
}
fn unit_scale() -> f32 {
    1.
}

#[derive(Default)]
struct Input {
    lights: Vec<pawn_light::Cue>,
    model: String,
    sequence: String,
    emitters: Vec<Launch>,
}
static NEXT: Mutex<Option<Input>> = Mutex::new(None);
static COUNT: AtomicU32 = AtomicU32::new(0);
pub fn count() -> u32 {
    COUNT.load(Ordering::Relaxed)
}
pub fn set(model: &str, sequence: &str, json: &str) -> bool {
    if is_open() {
        return false;
    }
    queue(model, sequence, json)
}
static STUDIO: AtomicBool = AtomicBool::new(false);
static CLOCK: Mutex<f32> = Mutex::new(0.);
pub fn is_open() -> bool {
    STUDIO.load(Ordering::Relaxed)
}
#[derive(Deserialize)]
struct StudioInput {
    emitters: Vec<Launch>,
    lights: Vec<pawn_light::Cue>,
}
pub fn studio(json: &str) -> bool {
    STUDIO.store(true, Ordering::Relaxed);
    queue("", "", json)
}
pub(super) fn clock() -> f32 {
    *CLOCK.lock().unwrap()
}
pub fn seek(seconds: f32) {
    if seconds.is_finite() {
        *CLOCK.lock().unwrap() = seconds.max(0.)
    }
}
pub fn close() {
    if STUDIO.swap(false, Ordering::Relaxed) {
        queue("", "", "");
        seek(0.);
        benchmark(2);
    }
}
// The studio clock is in seconds. Animation notifies use a fraction of the clip.
fn valid_launch_time(studio: bool, time: f32) -> bool {
    if studio {
        (0.0..=600.).contains(&time)
    } else {
        (0.0..1.0).contains(&time)
    }
}
#[test]
fn delayed_skill_time_is_not_a_normalized_notify() {
    assert!(valid_launch_time(true, 6.0));
    assert!(!valid_launch_time(false, 6.0));
    assert!(!valid_launch_time(false, 1.0));
    assert!(!valid_launch_time(true, -0.1));
    assert!(!valid_launch_time(true, f32::NAN));
}
fn queue(model: &str, sequence: &str, json: &str) -> bool {
    let mut next = NEXT.lock().unwrap();
    *next = Some(Input::default());
    COUNT.store(0, Ordering::Relaxed);
    if json.is_empty() {
        return true;
    }
    let (mut emitters, lights) = if model.is_empty() && sequence.is_empty() {
        let Ok(input) = serde_json::from_str::<StudioInput>(json) else {
            return false;
        };
        if input.lights.len() > 128 || input.lights.iter().any(|l| !l.valid()) {
            return false;
        }
        (input.emitters, input.lights)
    } else {
        let Ok(items) = serde_json::from_str::<Vec<Launch>>(json) else {
            return false;
        };
        (items, vec![])
    };
    if emitters.len() > 128
        || emitters.iter().any(|launch| {
            let e = &launch.emitter;
            let safe = |s: &str| {
                !s.is_empty()
                    && s.len() <= 160
                    && s.bytes()
                        .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'-' | b'_'))
            };
            launch.slot > 2
                || (!e.mesh.is_empty() && !safe(&e.mesh))
                || (((e.mesh.is_empty() && e.params.path.strip != "spark")
                    || !e.texture.is_empty())
                    && (!e.texture.starts_with("tex-") || !safe(&e.texture)))
                || launch
                    .flight
                    .as_ref()
                    .is_some_and(|v| !v.valid() || !model.is_empty() || !sequence.is_empty())
                || !launch
                    .rotation
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 720.)
                || (model.is_empty()
                    && sequence.is_empty()
                    // Layer scale times the participant's profile coefficient.
                    && !(0.000001..=500000.).contains(&launch.scale))
                || launch.sections.len() > 256
                || launch.animation.as_ref().is_some_and(|a| !a.valid())
                || launch.sections.iter().any(|s| !s.valid())
                || launch.sections.iter().any(|s| {
                    !s.texture.is_empty() && (!s.texture.starts_with("tex-") || !safe(&s.texture))
                })
                || e.params.emitter_light.is_some_and(|[r, d, p]| {
                    !(0.01..=10000.).contains(&r)
                        || !(0.001..=600.).contains(&d)
                        || !(0.0..=8.).contains(&p)
                })
                || e.count > 128
                || e.rate <= 0.
                || launch
                    .stop
                    .is_some_and(|t| !t.is_finite() || t < launch.time || t > 1200.)
                || !valid_launch_time(model.is_empty() && sequence.is_empty(), launch.time)
        })
    {
        return false;
    }
    resolve_links(&mut emitters);
    *next = Some(Input {
        lights,
        model: model.into(),
        sequence: sequence.into(),
        emitters,
    });
    true
}
impl Launch {
    fn ended(&self, frame: f32, frames: f32) -> bool {
        !self.expire && self.stop.is_some_and(|t| frame >= t * frames)
    }
}
fn resolve_links(layers: &mut [Launch]) {
    for i in 0..layers.len() {
        let layer = &layers[i];
        let resolve = |target: Option<i32>| {
            let target = target?;
            layers.iter().position(|src| {
                src.event == layer.event
                    && src.time == layer.time
                    && src.joint == layer.joint
                    && src.emitter.params.emitter_ref == Some(target)
                    && src.emitter.count > 0
            })
        };
        let p = &layer.emitter.params;
        let links = (
            resolve(p.add_location_from_other_emitter_ref),
            resolve(p.add_velocity_from_other_emitter_ref),
            resolve(p.path.attach_emitter_index_ref),
            resolve(p.path.branch_emitter_ref).filter(|&id| {
                let child = &layers[id].emitter.params.path;
                id != i
                    && p.path.use_branching
                    && p.path.strip == "beam"
                    && child.strip == "beam"
                    && !child.use_branching
            }),
        );
        (
            layers[i].location_source,
            layers[i].velocity_source,
            layers[i].trail_source,
            layers[i].branch,
        ) = links;
        layers[i].branch_template = false;
    }
    for i in 0..layers.len() {
        if let Some(child) = layers[i].branch {
            layers[child].branch_template = true
        }
    }
}
#[test]
fn branch_links_are_local_and_non_recursive() {
    let mut layers:Vec<Launch>=serde_json::from_str(r#"[
 {"event":2,"count":1,"rate":1,"style":3,"texture":"tex-1","params":{"Strip":"beam","EmitterRef":4}},
 {"event":1,"count":1,"rate":1,"style":3,"texture":"tex-1","params":{"Strip":"beam","EmitterRef":3,"UseBranching":true,"BranchEmitterRef":4}},
 {"event":1,"count":1,"rate":1,"style":3,"texture":"tex-1","params":{"Strip":"beam","EmitterRef":4}}
 ]"#).unwrap();
    resolve_links(&mut layers);
    assert_eq!(layers[1].branch, Some(2));
    assert!(!layers[0].branch_template && layers[2].branch_template);
    layers[2].emitter.params.path.use_branching = true;
    layers[2].emitter.params.path.branch_emitter_ref = Some(3);
    resolve_links(&mut layers);
    assert!(
        layers
            .iter()
            .all(|l| l.branch.is_none() && !l.branch_template)
    );
}
fn linked_pose(layers: &[Launch], l: &Launch, j: u32, birth: f32) -> (Vec3, Vec3) {
    let pose = |id: usize| {
        let src = &layers[id].emitter;
        let slot = j % src.count;
        src.source_pose(id as u32 * 257 + slot, src.age(slot, birth))
    };
    let position = l
        .location_source
        .and_then(pose)
        .map_or(Vec3::ZERO, |p| p.offset);
    let velocity = l
        .velocity_source
        .and_then(pose)
        .map_or(Vec3::ZERO, |p| p.velocity);
    (position, velocity)
}
#[test]
fn linked_location_ignores_filtered_order_and_other_events() {
    let mut layers:Vec<Launch>=serde_json::from_str(r#"[
        {"event":2,"count":1,"rate":1,"style":3,"texture":"tex-1","params":{"EmitterRef":9}},
        {"event":1,"count":1,"rate":1,"style":3,"texture":"tex-2","params":{"AddLocationFromOtherEmitterRef":9}},
        {"event":1,"count":1,"rate":1,"style":3,"texture":"tex-3","params":{"EmitterRef":9,"InitialDelay":0.8,"LifetimeRange":[1,1],"StartLocationOffset":[0,0,60]}}
    ]"#).unwrap();
    resolve_links(&mut layers);
    assert_eq!(layers[1].location_source, Some(2));
    for t in [0., 1., 4.] {
        assert_eq!(linked_pose(&layers, &layers[1], 0, t).0, Vec3::Y * 60.);
    }
}
#[test]
fn inherited_velocity_is_sampled_at_birth_and_damped_once() {
    let mut layers:Vec<Launch>=serde_json::from_str(r#"[
   {"event":1,"count":1,"rate":1,"style":3,"texture":"tex-1","params":{"EmitterRef":5,"LifetimeRange":[2,2],"StartVelocityRange":[[0,0],[0,0],[100,100]],"VelocityLossRange":[[0,0],[0,0],[2,2]]}},
   {"event":1,"count":1,"rate":1,"style":3,"texture":"tex-2","params":{"AddVelocityFromOtherEmitterRef":5,"LifetimeRange":[2,2],"VelocityLossRange":[[0,0],[0,0],[1,1]]}}
 ]"#).unwrap();
    resolve_links(&mut layers);
    let (origin, v) = linked_pose(&layers, &layers[1], 0, 0.5);
    assert_eq!(origin, Vec3::ZERO);
    assert!((v.y - 100. / std::f32::consts::E).abs() < 1e-4);
    let child = layers[1].emitter.inherited_pose(257, 1., v).unwrap();
    assert!((child.offset.y - 23.2544).abs() < 0.001);
    assert!((child.velocity.y - 13.5335).abs() < 0.001);
}
// Spin ranges are angular channels, not a position vector. X spins a
// ground ring about client Z. Reflect the rotation into the Y-up basis.
fn mesh_rotation(spin: Vec3) -> Quat {
    Quat::from_rotation_y(-spin.x) * Quat::from_rotation_z(-spin.y) * Quat::from_rotation_x(-spin.z)
}
#[test]
fn ground_ring_remains_level_after_quarter_turn() {
    let r = mesh_rotation(Vec3::X * std::f32::consts::FRAC_PI_2);
    assert!((r * Vec3::Y).abs_diff_eq(Vec3::Y, 1e-6));
    assert!((r * Vec3::X).abs_diff_eq(Vec3::Z, 1e-6));
}
pub(super) fn joint(clip: &Clip, bone: usize, frame: f32) -> Option<Mat4> {
    let mut i = bone;
    let mut pose = Mat4::IDENTITY;
    for _ in 0..clip.tracks.len() {
        let t = clip.tracks.get(i)?;
        pose = t.pose(frame, clip.frames).to_matrix() * pose;
        if i == 0 {
            return Some(pose);
        }
        i = t.parent;
    }
    None
}
#[derive(Default)]
struct View {
    rig: pawn_light::Rig,
    studio_root: Option<Entity>,
    input: Input,
    root: Option<Entity>,
    images: Vec<Vec<Paint>>,
    tracks: Tracks,
    models: Vec<Option<Handle<GltfMesh>>>,
    visible_parts: usize,
    batches: Vec<Batch>,
    groups: Vec<Option<Vec<usize>>>,
    pool: Vec<(Entity, Handle<ParticleMaterial>, AssetId<Mesh>)>,
    last: Option<(f32, Quat, u32)>,
}
/// Adjacent faces share both edge positions. Subdivision never allocates entities.
fn ribbon(
    out: &mut Vec<Instance>,
    points: &[Vec3],
    spans: &[(Vec3, Vec3, f32)],
    forward: Vec3,
    width: f32,
    color: Color,
    uv: bevy::math::Affine2,
    shades: &[f32],
    angle: f32,
    max_twist: f32,
    budget: &mut usize,
) -> bool {
    if points.len() < 2
        || (!spans.is_empty()
            && (spans.len() != points.len()
                || spans
                    .iter()
                    .any(|(_, s, u)| !s.is_finite() || !u.is_finite())))
        || !(0.0..=100.).contains(&width)
        || width == 0.
        || points.iter().any(|v| !v.is_finite())
    {
        return false;
    }
    let start = out.len();
    let mut prev = Vec3::ZERO;
    let mut last_side = Vec3::ZERO;
    let mut last_u = 0.;
    for (j, &center) in points.iter().enumerate() {
        let tangent = points[(j + 1).min(points.len() - 1)] - points[j.saturating_sub(1)];
        let mut side = tangent.cross(forward).normalize_or_zero() * width * 0.5;
        if side == Vec3::ZERO && tangent.length_squared() > 1e-12 {
            side = tangent.normalize().any_orthonormal_vector() * width * 0.5;
        }
        if angle != 0. && side != Vec3::ZERO {
            side = Quat::from_axis_angle(tangent.normalize(), angle) * side
        }
        if side.dot(last_side) < 0. {
            side = -side;
        }
        if side == Vec3::ZERO {
            side = last_side
        }
        if max_twist > 0. && side != Vec3::ZERO && last_side != Vec3::ZERO {
            let turn = last_side.angle_between(side);
            if turn > max_twist {
                side = last_side.slerp(side, max_twist / turn)
            }
        }
        let u = if let Some((_, half, u)) = spans.get(j) {
            side = *half;
            *u
        } else {
            j as f32 / (points.len() - 1) as f32
        };
        if j > 0
            && (prev.distance_squared(center) > 1e-12
                || (!spans.is_empty() && side.distance_squared(last_side) > 1e-12))
        {
            if *budget < 4 {
                break;
            }
            *budget -= 4;
            let mut tint = color;
            if let Some(&shade) = shades.get(j) {
                tint.set_alpha(color.alpha() * (shade + shades[j - 1]) * 0.5)
            }
            out.push(Instance {
                age: 0.,
                transform: Transform::from_translation((center + prev) * 0.5),
                corners: Some([
                    prev - last_side,
                    center - side,
                    center + side,
                    prev + last_side,
                ]),
                uv: uv
                    * bevy::math::Affine2::from_scale_angle_translation(
                        Vec2::new(u - last_u, 1.),
                        0.,
                        Vec2::new(last_u, 0.),
                    ),
                next_frame: Vec2::ZERO,
                color: tint,
            });
        }
        prev = center;
        last_side = side;
        last_u = u;
    }
    out.len() > start
}
#[test]
fn strip_edges_meet_and_obey_vertex_limit() {
    let mut out = vec![];
    let mut budget = 8;
    ribbon(
        &mut out,
        &[Vec3::ZERO, Vec3::X, Vec3::X + Vec3::Y, Vec3::Y],
        &[],
        Vec3::Z,
        0.2,
        Color::WHITE,
        bevy::math::Affine2::IDENTITY,
        &[1., 0.5, 0., 0.],
        0.,
        0.,
        &mut budget,
    );
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].color.alpha(), 0.75);
    assert_eq!(out[1].color.alpha(), 0.25);
    let mut cross = Vec::new();
    let mut extra = 4;
    ribbon(
        &mut cross,
        &[Vec3::ZERO, Vec3::X],
        &[],
        Vec3::Z,
        0.2,
        Color::WHITE,
        bevy::math::Affine2::IDENTITY,
        &[],
        std::f32::consts::FRAC_PI_2,
        0.,
        &mut extra,
    );
    assert!((cross[0].corners.unwrap()[0].z.abs() - 0.1).abs() < 1e-5);
    assert_eq!(out[0].corners.unwrap()[1], out[1].corners.unwrap()[0]);
    assert_eq!(out[0].corners.unwrap()[2], out[1].corners.unwrap()[3]);
}

#[derive(Clone, Copy)]
struct Placement {
    center: Vec3,
    basis: Mat4,
}
impl Placement {
    // Rotate the emitter frame about its own origin. Use the launch clock even
    // when the coordinate mode samples the pose at an earlier particle birth.
    fn rotating(mut self, degrees: [f32; 3], seconds: f32) -> Self {
        if degrees != [0.; 3] && seconds > 0. {
            let angles = degrees.map(|d| (d * seconds) % 360.);
            self.basis *= Mat4::from_quat(l2_effects::rotator(angles));
        }
        self
    }
    fn point(self, offset: Vec3) -> Vec3 {
        self.center + self.basis.transform_vector3(offset)
    }
    // Evaluate a historical bone only if this mode uses it. The launch frame
    // is shared across all particles; birth changes on every respawn.
    fn particle(
        self,
        system: CoordinateSystem,
        launch: Self,
        birth: impl FnOnce() -> Self,
        screen: Self,
    ) -> Self {
        use CoordinateSystem::*;
        match system {
            Relative => self,
            Independent => Self {
                center: birth().center,
                basis: launch.basis,
            },
            Absolute => Self {
                center: birth().center,
                basis: Mat4::IDENTITY,
            },
            RelativeRotation => Self {
                center: birth().center,
                basis: self.basis,
            },
            Spray => birth(),
            RelativePosition => Self {
                center: self.center,
                basis: birth().basis,
            },
            ScreenAbsolute => screen,
            ScreenRelative => Self {
                center: self.center,
                basis: screen.basis,
            },
        }
    }
}
#[test]
fn rotating_owner_preserves_pivot_and_spray_birth_pose() {
    let origin = Vec3::new(1., 2., 3.);
    let base = Placement {
        center: origin,
        basis: Mat4::IDENTITY,
    };
    let sample = |t| base.rotating([0., 180., 0.], t);
    let offset = Vec3::Z * 0.15;
    let now = sample(1.);
    let point = |mode| now.particle(mode, base, || sample(0.5), base).point(offset);
    assert!(point(CoordinateSystem::Relative).abs_diff_eq(origin - offset, 1e-5));
    assert!(point(CoordinateSystem::Spray).abs_diff_eq(origin - Vec3::X * 0.15, 1e-5));
    assert!(point(CoordinateSystem::Independent).abs_diff_eq(origin + offset, 1e-5));
    assert!(sample(2.).point(offset).abs_diff_eq(origin + offset, 1e-5));
    assert_eq!(sample(0.5).point(offset), point(CoordinateSystem::Spray));
}
#[test]
fn placement_selects_position_and_orientation_separately() {
    let at = |x: f32, a: f32| Placement {
        center: Vec3::X * x,
        basis: Mat4::from_rotation_y(a),
    };
    let launch = at(1., 0.);
    let birth = at(2., std::f32::consts::FRAC_PI_2);
    let now = at(4., std::f32::consts::PI);
    let screen = at(8., -std::f32::consts::FRAC_PI_2);
    let expect = [
        (2., Vec3::X),
        (4., Vec3::NEG_X),
        (2., Vec3::X),
        (2., Vec3::NEG_X),
        (2., Vec3::NEG_Z),
        (4., Vec3::NEG_Z),
        (8., Vec3::Z),
        (4., Vec3::Z),
    ];
    for (i, (x, dir)) in expect.into_iter().enumerate() {
        let m = now.particle(
            CoordinateSystem::try_from(i as u8).unwrap(),
            launch,
            || birth,
            screen,
        );
        assert_eq!(m.center.x, x);
        assert!(m.point(Vec3::X).abs_diff_eq(m.center + dir, 1e-5));
    }
    let params = |v: &str| serde_json::from_str::<l2_effects::Params>(v);
    assert_eq!(
        params("{}").unwrap().coordinate_system,
        CoordinateSystem::Relative
    );
    assert_eq!(
        params(r#"{"CoordinateSystem":0}"#)
            .unwrap()
            .coordinate_system,
        CoordinateSystem::Independent
    );
    assert!(params(r#"{"CoordinateSystem":8}"#).is_err());
}
// PTDU values follow Engine.SpriteEmitter.EParticleDirectionUsage.
// The local XY quad has +Z as its front. ProjectionNormal is in emitter space.
fn sprite_rotation(
    mode: u8,
    face: Quat,
    velocity: Vec3,
    normal: Vec3,
    spin: f32,
    basis: Mat4,
) -> Quat {
    let flat = |normal: Vec3, up: Vec3| {
        let Some(z) = normal.try_normalize() else {
            return face;
        };
        let Some(x) = up.cross(z).try_normalize() else {
            return face;
        };
        Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))
    };
    let aligned = |normal: Vec3| {
        let z = normal.try_normalize().unwrap_or(Vec3::Y);
        // Preserve the emitter X axis on horizontal decals, including invertible
        // transforms that reflect one client axis.
        let x = basis.x_axis.truncate();
        let up = z
            .cross(x)
            .try_normalize()
            .unwrap_or_else(|| z.any_orthonormal_vector());
        flat(z, up)
    };
    let rotate = |q: Quat| q * Quat::from_rotation_z(spin);
    match mode {
        1 | 2 => {
            let v = face.inverse() * velocity;
            let correction = if v.truncate().length_squared() > 1e-10 {
                if mode == 1 {
                    (-v.x).atan2(v.y)
                } else {
                    v.y.atan2(v.x)
                }
            } else {
                0.
            };
            face * Quat::from_rotation_z(spin + correction)
        }
        3 => {
            let Some(z) = velocity.try_normalize() else {
                return rotate(face);
            };
            let up = if z.y.abs() > 0.999 {
                Vec3::NEG_Z
            } else {
                Vec3::Y
            };
            rotate(flat(z, up))
        }
        4 => aligned(normal) * Quat::from_rotation_z(-spin),
        5 | 6 => {
            let z = normal.try_normalize().unwrap_or(Vec3::Y);
            let Some(right) = velocity.cross(z).try_normalize() else {
                return rotate(aligned(z));
            };
            let up = if mode == 5 { z.cross(right) } else { -right };
            rotate(flat(z, up))
        }
        _ => rotate(face),
    }
}
#[test]
fn directional_planes_follow_velocity_normal_and_spin() {
    let rot = |mode, dir, n| sprite_rotation(mode, Quat::IDENTITY, dir, n, 0., Mat4::IDENTITY);
    let close = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 1e-5), "{a:?} {b:?}");
    close(rot(3, Vec3::X, Vec3::Y) * Vec3::Z, Vec3::X);
    close(rot(4, Vec3::ZERO, Vec3::Y) * Vec3::Y, Vec3::NEG_Z);
    close(rot(4, Vec3::ZERO, Vec3::NEG_X) * Vec3::Z, Vec3::NEG_X);
    close(rot(5, Vec3::new(2., 7., 0.), Vec3::Y) * Vec3::Y, Vec3::X);
    close(rot(5, Vec3::X, Vec3::Y) * Vec3::Z, Vec3::Y);
    close(rot(6, Vec3::X, Vec3::Y) * Vec3::X, Vec3::X);
    for mode in 0..=6 {
        assert!(rot(mode, Vec3::ZERO, Vec3::ZERO).is_normalized());
    }
}
const PARTICLE_LIMIT: u32 = 512;
#[derive(Component)]
struct StudioDepth;
const PREVIEW_FLOOR: f32 = -0.35;
// Max-min allocation. Keep small layers intact before sharing the rest
// between the large bursts. Preserve draw order and the original seed indices.
fn share_budget(demand: &mut [u32]) {
    if demand.iter().sum::<u32>() <= PARTICLE_LIMIT {
        return;
    }
    let mut indices = [0usize; 128];
    let order = &mut indices[..demand.len()];
    for (i, item) in order.iter_mut().enumerate() {
        *item = i;
    }
    order.sort_unstable_by_key(|&i| (demand[i], i));
    let mut left = PARTICLE_LIMIT;
    for (n, &i) in order.iter().enumerate() {
        let share = left / (order.len() - n) as u32;
        demand[i] = demand[i].min(share);
        left -= demand[i];
    }
}
#[test]
fn a_late_mesh_is_not_lost_behind_full_sprite_layers() {
    let mut counts = [128, 128, 128, 128, 0, 100, 2, 10];
    share_budget(&mut counts);
    assert_eq!(counts, [100, 100, 100, 100, 0, 100, 2, 10]);
    let mut all = [128; 128];
    share_budget(&mut all);
    assert_eq!(all, [4; 128]);
    let mut small = [0, 25, 64, 3];
    share_budget(&mut small);
    assert_eq!(small, [0, 25, 64, 3]);
}
fn update(
    mut commands: Commands,
    mut view: Local<View>,
    actors: Res<crowd::skill::Cast>,
    server: Res<AssetServer>,
    models: Res<Assets<GltfMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut textures: ResMut<Assets<Image>>,
    mut floor: ResMut<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<ParticleMaterial>>,
    roots: Query<(Entity, &Transform, &Visibility), With<InspectionRoot>>,
    cameras: Query<
        (
            Entity,
            &Camera,
            &Transform,
            Has<bevy::core_pipeline::prepass::DepthPrepass>,
            Has<StudioDepth>,
        ),
        With<Camera3d>,
    >,
) {
    let studio = is_open();
    let root = if studio {
        let id = *view.studio_root.get_or_insert_with(|| {
            let id = commands
                .spawn((Transform::IDENTITY, Visibility::Inherited))
                .id();
            commands.spawn((
                Mesh3d(meshes.add(collision_view::floor_mesh(
                    Vec3::new(0., PREVIEW_FLOOR, 0.),
                    0.1,
                    24,
                ))),
                MeshMaterial3d(floor.add(collision_view::floor_material())),
                ChildOf(id),
            ));
            id
        });
        Some((id, &Transform::IDENTITY, &Visibility::Inherited))
    } else {
        if let Some(id) = view.studio_root.take() {
            commands.entity(id).try_despawn();
        }
        roots.single().ok()
    };
    let next = NEXT.lock().unwrap().take();
    let state = &mut *view;
    if next.is_some() || state.root != root.map(|r| r.0) {
        if state.studio_root.is_some() || state.root == root.map(|r| r.0) {
            for (e, _, _) in &state.pool {
                commands.entity(*e).try_despawn();
            }
        }
        for batch in state.batches.drain(..) {
            batch.remove(&mut commands);
        }
        state.rig.clear(&mut commands);
        state.groups.clear();
        state.pool.clear();
        state.visible_parts = 0;
        state.last = None;
        state.root = root.map(|r| r.0);
        COUNT.store(0, Ordering::Relaxed);
    }
    if let Some(mut input) = next {
        state.tracks = Tracks::default();
        state.images = input
            .emitters
            .iter_mut()
            .map(|l| l.paints(&server, &mut state.tracks))
            .collect();
        state.models = input
            .emitters
            .iter()
            .map(|e| {
                (!e.emitter.mesh.is_empty()).then(|| {
                    server.load(
                        GltfAssetLabel::Mesh(0)
                            .from_asset(format!("library/{}.glb", e.emitter.mesh)),
                    )
                })
            })
            .collect();
        state.input = input;
    }
    // Only own prepasses enabled by the studio, leave other views untouched.
    let soften = studio
        && state
            .images
            .iter()
            .flatten()
            .any(|paint| paint.style.soft_mm > 0);
    for (id, camera, _, depth, owned) in &cameras {
        use bevy::core_pipeline::prepass::DepthPrepass;
        let needed = soften && camera.order == 0 && camera.is_active;
        if needed && !depth {
            commands.entity(id).insert((DepthPrepass, StudioDepth));
        } else if owned && !needed {
            commands.entity(id).remove::<(DepthPrepass, StudioDepth)>();
        }
    }
    let Some((root, parent, visibility)) = root else {
        return;
    };
    if state.groups.is_empty() {
        for (i, launch) in state.input.emitters.iter().enumerate() {
            let group = if launch.emitter.mesh.is_empty() {
                let paint = &state.images[i][0];
                (paint.texture.is_some() || launch.emitter.params.path.strip == "spark").then(
                    || {
                        vec![Batch::find(
                            &mut state.batches,
                            paint.texture.clone(),
                            paint.style,
                            paint.track,
                        )]
                    },
                )
            } else {
                None
            };
            state.groups.push(group);
        }
    }
    if state.input.emitters.is_empty() && state.input.lights.is_empty() {
        return;
    }
    let active = ACTIVE.lock().unwrap();
    let clip = active.as_ref().filter(|c| {
        !studio
            && c.id == state.input.model
            && c.sequence == state.input.sequence
            && *visibility != Visibility::Hidden
            && preview_visible()
            && c.id == *MODEL.lock().unwrap()
            && c.rate > 0.
    });
    let mut used = 0;
    let mut parts = 0;
    let mut sections = 0;
    // Bound CPU expansion independently of the visible particle cap. Bigger
    // models retain their shared GLB buffers through the regular draw path.
    let mut remaining_vertices = 32768usize;
    let mut forward = Vec3::NEG_Z;
    if (studio || clip.is_some())
        && let Some((_, _, cam, _, _)) = cameras
            .iter()
            .find(|(_, camera, _, _, _)| camera.order == 0 && camera.is_active)
    {
        let (frame, frames, rate, axis) = match clip {
            Some(c) => (
                *FRAME.lock().unwrap() % c.frames,
                c.frames,
                c.rate,
                Vec3::from_array(c.axis),
            ),
            None => (*CLOCK.lock().unwrap(), 1., 1., Vec3::ONE),
        };
        let face = parent.rotation.inverse() * cam.rotation;
        if state.last == Some((frame, face, crowd::skill::count())) {
            return;
        }
        state.last = Some((frame, face, crowd::skill::count()));
        let light_budget = if studio && !state.input.lights.is_empty() {
            state
                .rig
                .update(&mut commands, root, &actors, &state.input.lights, frame)
        } else {
            8
        };
        let mut flashes = Vec::new();
        forward = face * Vec3::NEG_Z;
        if state
            .tracks
            .sample(&server, &mut textures, frame, frames, rate)
        {
            state.last = None;
        }

        let layers = &state.input.emitters;
        let mut branch_used = [0u32; 128];
        let mut limits = [128u32; 128];
        if layers.iter().map(|l| l.emitter.count).sum::<u32>() > PARTICLE_LIMIT {
            for (i, l) in layers.iter().enumerate() {
                let elapsed = (frame - l.time * frames) / rate;
                limits[i] = if elapsed < 0.
                    || l.ended(frame, frames)
                    || state.models[i]
                        .as_ref()
                        .is_some_and(|id| models.get(id).is_none_or(|m| m.primitives.is_empty()))
                {
                    0
                } else {
                    if l.branch_template {
                        l.emitter.count
                    } else {
                        l.emitter.active_slots(
                            i as u32 * 257,
                            elapsed,
                            l.flight.as_ref().map(|f| f.duration),
                            l.stop.map(|end| (end - l.time) * frames / rate),
                        )
                    }
                };
            }
            share_budget(&mut limits[..layers.len()]);
        }
        'emit: for (i, launch) in layers.iter().enumerate() {
            if launch.branch_template || launch.ended(frame, frames) {
                continue;
            }
            let e = &launch.emitter;
            let model = if let Some(id) = &state.models[i] {
                let Some(asset) = models.get(id) else {
                    // A paused scene must update once asynchronous GLB loading completes.
                    if !matches!(server.load_state(id.id()), LoadState::Failed(_)) {
                        state.last = None;
                    }
                    continue;
                };
                if asset.primitives.is_empty() {
                    continue;
                }
                if state.groups[i].is_none() {
                    let paints = &state.images[i];
                    // Some(empty) records that this mesh requires the GLB draw path.
                    let groups = if paints.len() > 1 && paints.len() != asset.primitives.len() {
                        None
                    } else {
                        paints
                            .iter()
                            .enumerate()
                            .map(|(idx, paint)| {
                                Batch::model(
                                    &mut state.batches,
                                    id.id(),
                                    asset,
                                    &meshes,
                                    paint.texture.clone(),
                                    paint.style,
                                    paint.track,
                                    (paints.len() > 1).then_some(idx),
                                    e.params.render_two_sided,
                                )
                            })
                            .collect::<Option<Vec<_>>>()
                    };
                    state.groups[i] = Some(groups.unwrap_or_default());
                }
                Some(asset)
            } else {
                None
            };
            let start = launch.time * frames;
            if frame < start {
                continue;
            }
            let actor = launch.actor.filter(|_| studio);
            // slot is zero based. Actor zero is the caster. For a chain,
            // the source of each subsequent beam is the previous target.
            let participant = |target: bool| {
                if target {
                    launch.slot + 1
                } else if launch.chain {
                    launch.slot
                } else {
                    0
                }
            };
            let binding = |at: f32| {
                actor
                    .and_then(|target| {
                        actors.attachment(
                            participant(target),
                            launch.bone_index,
                            if launch.fixed { start } else { at },
                        )
                    })
                    .unwrap_or(Mat4::IDENTITY)
            };
            let initial = binding(start);
            let offset = axes(Vec3::from_array(launch.offset)) * 0.01;
            let rotation = Mat4::from_quat(l2_effects::rotator(launch.rotation));
            let track_rotation = actor.is_some()
                && launch.bone_index.is_some()
                && !launch.fixed
                && !launch.absolute
                && launch.flight.is_none();
            let local = if track_rotation && launch.weapon_charge {
                let tip = actor
                    .and_then(|target| actors.rigid_tip(participant(target), launch.bone_index?));
                charge_basis(tip, rotation)
            } else if track_rotation {
                initial.inverse() * rotation
            } else {
                rotation
            };
            let clip_start = if let Some(c) = clip {
                let Some(m) = joint(c, launch.joint, start) else {
                    continue;
                };
                m
            } else {
                Mat4::IDENTITY
            };
            // Snapshot both ends once per layer. Reconstructing past trail positions
            // then requires no skeleton evaluation, even after a backward seek.
            let endpoints = if let Some(f) = &launch.flight {
                let tail = e.flight_tail();
                if frame >= start + f.duration + tail {
                    continue;
                }
                let on_stage = actor.is_some();
                let point = |target: bool| Vec3::X * if target { f.distance * 0.01 } else { 0. };
                let from = if on_stage {
                    initial.w_axis.truncate()
                } else {
                    point(f.reverse)
                };
                let to = actor
                    .and_then(|_| actors.anchor(participant(!f.reverse), None, start + f.duration))
                    .unwrap_or_else(|| point(!f.reverse));
                Some((f, from + offset, to))
            } else {
                None
            };
            let attachment = |at: f32| {
                let pose = if let Some(c) = clip {
                    let bone = if launch.attach && at != start {
                        joint(c, launch.joint, at).unwrap_or(clip_start)
                    } else {
                        clip_start
                    };
                    Placement {
                        center: bone.transform_point3(offset),
                        basis: bone * rotation,
                    }
                } else if let Some((f, from, to)) = endpoints {
                    Placement {
                        center: f.position(from, to, at - start),
                        basis: rotation,
                    }
                } else {
                    let m = if at == start || launch.fixed || launch.bone_index.is_none() {
                        initial
                    } else {
                        binding(at)
                    };
                    Placement {
                        center: m.w_axis.truncate() + offset,
                        basis: if track_rotation { m * local } else { rotation },
                    }
                };
                pose.rotating(e.params.emitter_rotation_rate, (at - start) / rate)
            };
            let launch_pose = attachment(start);
            let now = attachment(frame);
            pawn_light::Flash::gather(
                &mut flashes,
                light_budget,
                launch,
                (frame - start) / rate,
                now.center * axis,
            );
            let system = e.params.coordinate_system;
            let screen = if matches!(
                system,
                CoordinateSystem::ScreenAbsolute | CoordinateSystem::ScreenRelative
            ) {
                // Camera plane in preview space. A screen-space approximation:
                // preserve depth at the stage origin instead of writing HUD pixels.
                let eye = parent
                    .to_matrix()
                    .inverse()
                    .transform_point3(cam.translation);
                let basis = Mat4::from_quat(face) * rotation;
                Placement {
                    center: eye - forward * eye.dot(forward) + face * offset,
                    basis,
                }
            } else {
                now
            };
            let mut layer_start = used;
            for j in 0..e.count {
                if used - layer_start >= limits[i] {
                    break;
                }
                let age = e.age(j, (frame - start) / rate);
                if age < 0. {
                    break;
                }
                let seed = i as u32 * 257 + j;
                let particle = match &launch.flight {
                    Some(f) => e.flight_particle(seed, j, frame - start, f.duration),
                    None => e.particle(seed, age),
                };
                let Some(p) = particle else {
                    continue;
                };
                // With bExpireParticles a destroy tag ends emission only.
                if launch
                    .stop
                    .is_some_and(|end| frame - p.age * rate >= end * frames)
                {
                    continue;
                }
                let (source, inherited) = linked_pose(
                    &state.input.emitters,
                    launch,
                    j,
                    (frame - start) / rate - p.age,
                );
                // Inheritance is an initial condition. It participates in the
                // child's drag, orientation and orbit for this generation.
                let p = if inherited != Vec3::ZERO {
                    let Some(sample) = e.inherited_pose(seed, age, inherited) else {
                        continue;
                    };
                    sample
                } else {
                    p
                };
                let birth = (frame - p.age * rate).max(start);
                let sample = |at: f32| {
                    if at == start {
                        launch_pose
                    } else if at == frame {
                        now
                    } else {
                        attachment(at)
                    }
                };
                let placement = now.particle(system, launch_pose, || sample(birth), screen);
                let Placement { center: loc, basis } = placement;
                let strip = &e.params.path;
                if model.is_none() && !strip.strip.is_empty() {
                    let Some(g) = state.groups[i].as_ref().and_then(|v| v.first()).copied() else {
                        continue;
                    };
                    if remaining_vertices < 4 {
                        continue;
                    }
                    let seed = i as u32 * 257 + j;
                    let to_world =
                        |v: Vec3| basis.transform_vector3(v * launch.scale * 0.01) * axis;
                    let head = loc * axis + to_world(source);
                    let mut uv = p.uv;
                    let mut spans = Vec::new();
                    let mut shades = Vec::new();
                    let mut width = p.size.x.abs() * launch.scale.abs() * 0.01;
                    let mut path = if strip.strip == "beam" {
                        let Some(initial) = e.inherited_pose(seed, age - p.age, inherited) else {
                            continue;
                        };
                        let other = actor
                            .and_then(|is_target| {
                                actors.anchor(participant(!is_target), None, frame)
                            })
                            .or_else(|| {
                                launch
                                    .aim
                                    .filter(|v| studio && v.is_finite())
                                    .map(|v| Vec3::X * v.clamp(-600., 600.) * 0.01)
                            })
                            .map(|v| {
                                basis.inverse().transform_vector3(v - head) / (launch.scale * 0.01)
                            });
                        let factor = |v: f32| if v == 0. { 1. } else { v };
                        uv *= bevy::math::Affine2::from_scale(Vec2::new(
                            factor(strip.u),
                            factor(strip.v),
                        ));
                        let life = e.slot_life(seed);
                        strip
                            .beam(seed, &initial, other, life, p.age)
                            .into_iter()
                            .map(|v| head + to_world(v))
                            .collect::<Vec<_>>()
                    } else if strip.strip == "ribbon" {
                        uv *= bevy::math::Affine2::from_scale(Vec2::new(
                            strip.ribbon_u,
                            strip.ribbon_v,
                        ));
                        width = strip.ribbon_width * launch.scale.abs() * 0.01;
                        let tip = actor.and_then(|target| {
                            actors.rigid_tip(participant(target), launch.bone_index?)
                        });
                        spans = strip.ribbon(p.age, |back| {
                            let at = (frame - back * rate).max(birth);
                            let pose = sample(at);
                            let joint = if actor.is_some() && launch.bone_index.is_some() {
                                binding(at)
                            } else {
                                pose.basis
                            };
                            let anchor =
                                pose.point((source + p.offset) * launch.scale * 0.01) * axis * 100.;
                            if let Some(tip) = tip {
                                // A default 20 cm ribbon fits the mounted mesh. The width
                                // control scales the sweep around its measured midpoint.
                                let edge = joint.transform_vector3(tip) * axis * 100.;
                                Some((anchor + 0.5 * edge, edge * (width / 0.4)))
                            } else {
                                Some((
                                    anchor,
                                    joint.transform_vector3(Vec3::X).normalize_or_zero()
                                        * (50. * width)
                                        * axis,
                                ))
                            }
                        });
                        for (point, half, _) in &mut spans {
                            *point *= 0.01;
                            *half *= 0.01;
                        }
                        spans.iter().map(|s| s.0).collect()
                    } else if matches!(strip.strip.as_str(), "trail" | "spark") {
                        let history = |back: f32| {
                            if endpoints
                                .is_some_and(|(f, _, _)| frame - back * rate > start + f.duration)
                            {
                                return None;
                            }
                            let offset = if strip.strip == "trail" && strip.trail_location == 1 {
                                Vec3::ZERO
                            } else {
                                e.inherited_pose(seed, (age - back).max(age - p.age), inherited)?
                                    .offset
                            };
                            let origin = if let Some(id) = launch.trail_source {
                                let src = &state.input.emitters[id].emitter;
                                let slot = j % src.count;
                                let at = src.age(slot, (frame - start) / rate - back);
                                src.source_pose(id as u32 * 257 + slot, at)?.offset
                            } else {
                                source
                            };
                            // Trail points are individual historical emissions, even
                            // when their owner particle was born once at launch.
                            let past = sample((frame - back * rate).max(birth));
                            let m = past.particle(system, launch_pose, || past, screen);
                            Some(m.point((origin + offset) * launch.scale * 0.01) * axis * 100.)
                        };
                        let points = if strip.strip == "spark" {
                            width = 0.002 * launch.scale.abs();
                            strip.spark(seed, p.age, history)
                        } else {
                            strip
                                .trail(seed, p.age, history)
                                .into_iter()
                                .map(|(pos, alpha)| {
                                    shades.push(alpha);
                                    pos
                                })
                                .collect()
                        };
                        points.into_iter().map(|v| v * 0.01).collect()
                    } else {
                        continue;
                    };
                    if studio && strip.strip == "beam" {
                        strip.trace_floor(&mut path, PREVIEW_FLOOR)
                    }
                    let sheets = match strip.strip.as_str() {
                        "beam" => strip.rotating_sheets.clamp(1, 8),
                        "trail" if strip.use_crossed_sheets => 2,
                        _ => 1,
                    };
                    let twist = if strip.strip == "trail" {
                        strip.max_trail_twist_angle.max(0) as f32 * (std::f32::consts::TAU / 65536.)
                    } else {
                        0.
                    };
                    let mut drew = false;
                    for sheet in 0..sheets {
                        if remaining_vertices < 4 {
                            break;
                        }
                        drew |= ribbon(
                            &mut state.batches[g].instances,
                            &path,
                            &spans,
                            forward,
                            width,
                            Color::srgba(p.tint.x, p.tint.y, p.tint.z, p.opacity),
                            uv,
                            &shades,
                            std::f32::consts::PI * sheet as f32 / sheets as f32,
                            twist,
                            &mut remaining_vertices,
                        );
                    }
                    if drew {
                        used += 1;
                    }
                    if !drew || remaining_vertices < 4 {
                        continue;
                    }
                    let Some(id) = launch.branch else { continue };
                    let Some(group) = state.groups[id]
                        .as_ref()
                        .and_then(|groups| groups.first())
                        .copied()
                    else {
                        continue;
                    };
                    let child = &layers[id].emitter;
                    let spec = &child.params.path;
                    let free = limits[id].min(child.count).saturating_sub(branch_used[id]);
                    let elapsed = p.age - child.params.initial_delay;
                    if elapsed < 0. || free == 0 {
                        continue;
                    }
                    let parent_life = e.slot_life(seed);
                    for (ordinal, point) in strip
                        .branches(seed, path.len(), free as usize)
                        .into_iter()
                        .enumerate()
                    {
                        if remaining_vertices < 4 {
                            break;
                        }
                        let key =
                            (id as u32 * 257 + ordinal as u32) ^ seed.wrapping_mul(0x9e3779b9);
                        let life = child.slot_life(key);
                        let age = if strip.linkup_lifetime {
                            elapsed * life / (parent_life - child.params.initial_delay).max(0.0001)
                        } else {
                            elapsed
                        };
                        let Some(fork) = child.particle(key, age) else {
                            continue;
                        };
                        let Some(mut initial) = child.source_pose(key, age - fork.age) else {
                            continue;
                        };
                        // Branches start at the selected world-space node, including
                        // parent noise and any floor hit. Don't apply the origin twice.
                        initial.offset = Vec3::ZERO;
                        let origin = path[point];
                        let target = actor
                            .and_then(|v| actors.anchor(participant(!v), None, frame))
                            .or_else(|| launch.aim.filter(|_| studio).map(|x| Vec3::X * x * 0.01))
                            .map(|v| {
                                basis.inverse().transform_vector3(v - origin)
                                    / (launch.scale * 0.01)
                            });
                        let mut line = spec.beam(key, &initial, target, life, fork.age);
                        for pt in &mut line {
                            *pt = origin + to_world(*pt)
                        }
                        if studio {
                            spec.trace_floor(&mut line, PREVIEW_FLOOR)
                        }
                        let scale = |x| if x == 0. { 1. } else { x };
                        let uv = fork.uv
                            * bevy::math::Affine2::from_scale(Vec2::new(
                                scale(spec.u),
                                scale(spec.v),
                            ));
                        let planes = spec.rotating_sheets.clamp(1, 8);
                        let mut visible = false;
                        for sheet in 0..planes {
                            if remaining_vertices < 4 {
                                break;
                            }
                            visible |= ribbon(
                                &mut state.batches[group].instances,
                                &line,
                                &[],
                                forward,
                                fork.size.x.abs() * launch.scale.abs() * 0.01,
                                Color::srgba(fork.tint.x, fork.tint.y, fork.tint.z, fork.opacity),
                                uv,
                                &[],
                                std::f32::consts::PI * sheet as f32 / planes as f32,
                                0.,
                                &mut remaining_vertices,
                            );
                        }
                        if visible {
                            branch_used[id] += 1;
                            used += 1;
                            // Charge the child budget, not the parent's quota.
                            layer_start += 1;
                        }
                    }
                    continue;
                }
                let pos = (loc
                    + basis.transform_vector3((source + p.offset) * launch.scale * 0.01))
                    * axis;
                let (rotation, dims) = if model.is_some() {
                    // UE X/Y/Z becomes X/Z/Y in the imported GLB. Reflect the
                    // rotation axes as well. Geometry never faces the camera.
                    let local = mesh_rotation(p.spin);
                    let (_, joint_rotation, _) = basis.to_scale_rotation_translation();
                    (joint_rotation * local, p.size * launch.scale)
                } else {
                    let direction = axis * basis.transform_vector3(p.velocity);
                    let normal = axis
                        * basis.transform_vector3(axes(Vec3::from_array(
                            e.params.projection_normal.unwrap_or([0., 0., 1.]),
                        )));
                    (
                        sprite_rotation(
                            e.params.use_direction_as,
                            face,
                            direction,
                            normal,
                            p.rotation,
                            basis,
                        ),
                        (p.size.truncate().abs() * launch.scale.abs() * 0.01).extend(1.),
                    )
                };
                if !pos.is_finite()
                    || !dims.is_finite()
                    || dims.abs().min_element() <= 0.
                    || dims.abs().max_element() > 100.
                    || !rotation.is_finite()
                {
                    continue;
                }
                let transform = Transform::from_translation(pos)
                    .with_rotation(rotation)
                    .with_scale(dims);
                let color = Color::srgba(p.tint.x, p.tint.y, p.tint.z, p.opacity);
                if let Some(model) = model {
                    sections += model.primitives.len();
                    if sections > 2048 {
                        break 'emit;
                    }
                }
                if let Some(groups) = &state.groups[i]
                    && !groups.is_empty()
                {
                    let vertices = if model.is_some() {
                        groups.iter().map(|&g| state.batches[g].vertices()).sum()
                    } else {
                        0
                    };
                    if vertices <= remaining_vertices {
                        remaining_vertices -= vertices;
                        for &group in groups {
                            state.batches[group].instances.push(Instance {
                                corners: None,
                                age: p.age,
                                transform,
                                uv: p.uv,
                                next_frame: p.next_frame,
                                color,
                            });
                        }
                        used += 1;
                        continue;
                    }
                }
                let Some(model) = model else { continue };
                let paints = &state.images[i];
                for part in 0..model.primitives.len() {
                    let paint = &paints[if paints.len() == model.primitives.len() {
                        part
                    } else {
                        0
                    }];
                    let (texture, uv) = state.tracks.resolve(paint.track, &paint.texture);
                    let mut mat =
                        paint
                            .style
                            .material(texture, color, uv * p.uv, e.params.render_two_sided);
                    if mat.extension.frames.z < 0. {
                        let cell = mat.extension.frames.truncate().truncate();
                        let delta = uv.transform_vector2(Vec2::new(
                            cell.x * p.next_frame.x,
                            cell.y - p.next_frame.x,
                        ));
                        mat.extension.frames =
                            Vec4::new(delta.x, delta.y, p.next_frame.y, mat.extension.frames.w);
                    }
                    (
                        mat.extension.environment,
                        mat.extension.reflection,
                        mat.extension.specular_mask,
                    ) = state.tracks.reflection(paint.track);
                    let geometry = model.primitives[part].mesh.clone();
                    if let Some((entity, handle, old_geometry)) = state.pool.get_mut(parts) {
                        if let Some(old) = materials.get(handle.id())
                            && (old.base.base_color != mat.base.base_color
                                || old.base.base_color_texture != mat.base.base_color_texture
                                || old.base.uv_transform != mat.base.uv_transform
                                || old.extension != mat.extension
                                || old.base.unlit != mat.base.unlit
                                || old.base.cull_mode != mat.base.cull_mode
                                || old.base.alpha_mode != mat.base.alpha_mode)
                        {
                            *materials.get_mut(handle.id()).unwrap() = mat.clone();
                        }
                        let mut object = commands.entity(*entity);
                        object.insert(transform);
                        if *old_geometry != geometry.id() {
                            *old_geometry = geometry.id();
                            object.insert(Mesh3d(geometry));
                        }
                        if parts >= state.visible_parts {
                            object.insert(Visibility::Inherited);
                        }
                    } else {
                        let mesh_id = geometry.id();
                        let handle = materials.add(mat.clone());
                        let entity = commands
                            .spawn((
                                Mesh3d(geometry),
                                MeshMaterial3d(handle.clone()),
                                transform,
                                ChildOf(root),
                            ))
                            .id();
                        state.pool.push((entity, handle, mesh_id));
                    }
                    parts += 1;
                }
                used += 1;
            }
        }
        state.rig.emit(&mut commands, root, &flashes);
    } else {
        state.last = None;
        state.rig.clear(&mut commands);
    }
    for batch in &mut state.batches {
        batch.flush(
            &state.tracks,
            root,
            forward,
            &mut commands,
            &mut meshes,
            &mut materials,
        );
    }
    COUNT.store(used as u32, Ordering::Relaxed);
    let previous = std::mem::replace(&mut state.visible_parts, parts);
    for (entity, _, _) in state.pool.iter().take(previous).skip(parts) {
        commands.entity(*entity).insert(Visibility::Hidden);
    }
}
/// Ten seconds of Bevy frame intervals, including stalls. The first interval
/// straddles the button press and is skipped. There is no sampling on idle.
#[derive(Default)]
struct Capture {
    started: bool,
    duration: f32,
    ms: Vec<f32>,
    peak: u32,
}
impl Capture {
    fn push(&mut self, dt: f32, particles: u32) {
        if !self.started {
            self.started = true;
            return;
        }
        if self.duration >= 10. || dt <= 0. || !dt.is_finite() {
            return;
        }
        self.duration += dt;
        self.peak = self.peak.max(particles);
        self.ms.push(dt * 1000.);
        if self.duration >= 10. {
            self.ms.sort_unstable_by(f32::total_cmp);
        }
    }
    fn values(&self) -> Vec<f32> {
        if self.duration < 10. || self.ms.is_empty() {
            return vec![self.duration.min(9.999)];
        }
        let n = self.ms.len();
        vec![
            self.duration,
            n as f32 / self.duration,
            self.ms[(95 * n).div_ceil(100) - 1],
            self.ms[n - 1],
            self.peak as f32,
        ]
    }
}
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
pub fn benchmark(command: u8) -> Vec<f32> {
    let mut capture = CAPTURE.lock().unwrap();
    match command {
        1 => *capture = Some(Capture::default()),
        2 => *capture = None,
        _ => {}
    }
    capture.as_ref().map(Capture::values).unwrap_or_default()
}
fn sample_frame(time: Res<Time<Real>>) {
    if is_open()
        && let Some(capture) = CAPTURE.lock().unwrap().as_mut()
    {
        capture.push(time.delta_secs(), count());
    }
}
#[test]
fn capture_includes_stalls_and_stops_after_ten_seconds() {
    let mut c = Capture::default();
    c.push(2., 500);
    for _ in 0..97 {
        c.push(0.1, 8);
    }
    c.push(0.5, 50);
    c.push(3., 500);
    let values = c.values();
    assert_eq!(values.len(), 5);
    assert!((values[1] - 98. / 10.2).abs() < 0.001);
    assert_eq!(&values[2..], &[100., 500., 50.]);
}
pub(crate) fn install(app: &mut App) {
    app.add_plugins(MaterialPlugin::<ParticleMaterial>::default());
    app.add_systems(
        Update,
        (update.after(super::animate), sample_frame.after(update)),
    );
}

#[test]
fn standalone_launch_needs_no_animation_data() {
    let plain = r#"{"count":1,"rate":5,"texture":"tex-test","style":3,"params":{}}"#;
    let launch: Launch = serde_json::from_str(plain).unwrap();
    assert_eq!(launch.time, 0.);
    assert_eq!(launch.scale, 1.);
    assert!(!launch.attach);
    let bound = plain.replace("{\"count\"", "{\"joint\":8,\"time\":0.25,\"count\"");
    let cue: Launch = serde_json::from_str(&bound).unwrap();
    assert_eq!(cue.joint, 8);
    assert_eq!(cue.time, 0.25);
    assert_eq!(launch.emitter.rate, cue.emitter.rate);
}
