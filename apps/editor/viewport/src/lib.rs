use l2_scene::renderer as library;
mod surface;
use std::sync::atomic::{AtomicBool, Ordering};
static TRIGGER: AtomicBool = AtomicBool::new(false);
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn trigger_material() {
    TRIGGER.store(true, Ordering::Release);
}
fn forward_trigger(mut writer: MessageWriter<library::TriggerMaterial>) {
    if TRIGGER.swap(false, Ordering::AcqRel) {
        writer.write(library::TriggerMaterial(usize::MAX));
    }
}
pub use surface::SurfacePreview;
mod thumbnails;
use bevy::prelude::*;
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn hide_geometry(hidden: bool) {
    library::hide_geometry(hidden)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn show_collision(mode: u8, vertices: &[f32]) {
    library::show_collision(mode, vertices)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn preview_character(
    id: &str,
    slots: &str,
    animations: &str,
    height: f32,
    radius: f32,
    half: f32,
) -> bool {
    library::preview_character(id, slots, animations, height, radius, half)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn preview_model(id: &str, slots: &str, animations: &str) -> bool {
    library::preview_model(id, slots, animations)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn preview_status() -> u8 {
    library::preview_status()
}
use std::sync::Mutex;
pub use thumbnails::{request_thumbnail, take_thumbnail};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
    // Only the wardrobe supplies a focus height, in normalized inspection space.
    focus: Option<f32>,
}
impl Orbit {
    fn pose(&self) -> Transform {
        let target = Vec3::Y * self.focus.unwrap_or_default();
        let direction = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.) * Vec3::Z;
        Transform::from_translation(target + direction * self.distance).looking_at(target, Vec3::Y)
    }
    fn bias(&self) -> f32 {
        // A half mip retains stitching detail without disabling distance filtering.
        if self.focus.is_some() { -0.5 } else { 0. }
    }
}
static CAMERA_SHAKE: Mutex<Vec2> = Mutex::new(Vec2::ZERO);
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn effect_camera(x: f32, y: f32) {
    let delta = Vec2::new(x, y);
    if delta.is_finite() {
        *CAMERA_SHAKE.lock().unwrap() = delta.clamp_length_max(0.06);
    }
}
static VIEW: Mutex<Option<Orbit>> = Mutex::new(None);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn orbit(yaw: f32, pitch: f32, distance: f32, focus: Option<f32>) {
    if yaw.is_finite()
        && pitch.is_finite()
        && distance.is_finite()
        && focus.is_none_or(f32::is_finite)
    {
        *VIEW.lock().unwrap() = Some(Orbit {
            yaw,
            pitch: pitch.clamp(-1.54, 1.54),
            distance: distance.clamp(1., 25.),
            focus: focus.map(|h| h.clamp(-1.2, 1.2)),
        });
    }
}

fn set_preview_active(camera: &mut Camera, visible: bool) {
    if camera.order == 0 {
        camera.is_active = visible;
    }
}

fn sync_preview_camera(mut cameras: Query<&mut Camera, With<Camera3d>>) {
    let visible = library::preview_visible();
    for mut camera in &mut cameras {
        if camera.order == 0 && camera.is_active != visible {
            set_preview_active(&mut camera, visible);
        }
    }
}

#[test]
fn hidden_scene_leaves_thumbnail_camera_active() {
    let mut scene = Camera::default();
    let mut thumbnail = Camera {
        order: -1,
        ..default()
    };
    for visible in [false, true, false] {
        set_preview_active(&mut scene, visible);
        set_preview_active(&mut thumbnail, visible);
        assert_eq!(scene.is_active, visible);
        assert!(thumbnail.is_active);
    }
}

fn studio_light(pose: &Transform) -> Quat {
    pose.rotation * Quat::from_rotation_y(-0.35) * Quat::from_rotation_x(-0.48)
}

fn follow_preview_camera(
    camera: Query<(&Camera, &Transform), With<Camera3d>>,
    mut lights: Query<&mut Transform, (With<DirectionalLight>, Without<Camera3d>)>,
) {
    let Some((_, pose)) = camera.iter().find(|(c, _)| c.order == 0) else {
        return;
    };
    let rotation = studio_light(pose);
    for mut light in &mut lights {
        if light.rotation != rotation {
            light.rotation = rotation;
        }
    }
}

#[test]
fn camera_light_keeps_its_angle() {
    for yaw in [0., 1.57, 3.14, 4.71] {
        let pose = Transform::from_rotation(Quat::from_rotation_y(yaw));
        assert!((studio_light(&pose) * Vec3::Z).dot(pose.rotation * Vec3::Z) > 0.8);
    }
}

fn update_view(
    mut commands: Commands,
    mut saved: Local<Option<Orbit>>,
    mut previous: Local<f32>,
    mut previous_shake: Local<Vec2>,
    roots: Query<(&library::InspectionRoot, &Visibility)>,
    mut cameras: Query<
        (
            Entity,
            &Camera,
            &mut Transform,
            Option<&bevy::render::camera::MipBias>,
        ),
        With<Camera3d>,
    >,
) {
    let next = VIEW.lock().unwrap().take();
    let requested = next.is_some();
    if requested {
        *saved = next;
    }
    let Some(view) = saved.as_ref() else { return };
    let height = roots
        .single()
        .ok()
        .filter(|(_, v)| **v != Visibility::Hidden && view.focus.is_some())
        .and_then(|(r, _)| r.1)
        .map(library::aerial_offset)
        .unwrap_or(0.);
    let shake = *CAMERA_SHAKE.lock().unwrap();
    if !requested && *previous == height && shake == *previous_shake {
        return;
    }
    *previous = height;
    *previous_shake = shake;
    for (entity, camera, mut pose, bias) in &mut cameras {
        if camera.order != 0 {
            continue;
        }
        *pose = view.pose();
        let displacement = pose.rotation * shake.extend(0.);
        pose.translation += displacement;
        let margin = height.min(1.);
        let back = pose.rotation * Vec3::Z;
        pose.translation += Vec3::Y * (height + 0.16 * margin) + back * (1.5 * margin);
        if bias.map_or(0., |b| b.0) != view.bias() {
            commands
                .entity(entity)
                .insert(bevy::render::camera::MipBias(view.bias()));
        }
    }
}

#[test]
fn wardrobe_orbit_tracks_focus_and_resets_filtering() {
    let mut view = Orbit {
        yaw: std::f32::consts::PI,
        pitch: 0.,
        distance: 3.5,
        focus: Some(0.9),
    };
    let camera = view.pose();
    assert!(
        camera
            .translation
            .abs_diff_eq(Vec3::new(0., 0.9, -3.5), 1e-5)
    );
    assert!(camera.forward().as_vec3().abs_diff_eq(Vec3::Z, 1e-5));
    assert_eq!(view.bias(), -0.5);
    view.focus = None;
    assert_eq!(view.bias(), 0.);
    assert_eq!(view.pose().translation.y, 0.);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn start_viewport() {
    App::new()
        .add_plugins((
            DefaultPlugins
                .set(AssetPlugin {
                    meta_check: bevy::asset::AssetMetaCheck::Never,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        canvas: Some("#viewport".into()),
                        fit_canvas_to_parent: true,
                        prevent_default_event_handling: false,
                        ..default()
                    }),
                    ..default()
                }),
            l2_scene::SceneView,
            thumbnails::install,
            library::install,
            library::inspection_metrics,
        ))
        .insert_resource(ClearColor(Color::srgb_u8(17, 27, 43)))
        .add_systems(
            Update,
            (
                update_view,
                forward_trigger,
                sync_preview_camera,
                follow_preview_camera.after(update_view),
            ),
        )
        .run();
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn request_preview_counts() {
    library::request_counts()
}

/// Parts, GLTF meshes, meshes, images, scene materials, CPU image KiB.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn preview_counts() -> Vec<u32> {
    library::inspection_counts().to_vec()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn load_motion(json: &str) -> bool {
    library::load_motion(json)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn motion_frame(frame: f32) {
    library::motion_frame(frame)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn joint_lines() -> Vec<f32> {
    library::joint_lines()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn cloth_control(id: &str, overlay: bool, restart: bool) {
    library::cloth_control(id, overlay, restart)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn cloth_points(id: &str) -> Vec<f32> {
    library::cloth_points(id)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn cloth_source(id: &str) -> String {
    library::cloth_source(id)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn cloth_clip(id: &str) -> String {
    library::cloth_clip(id)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn cloth_pause(value: bool) {
    library::cloth_pause(value)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn crowd_request(op: &str, model: &str, count: u32, mixed: bool, aspect: f32, clips: &str) {
    library::crowd::request(op, model, count, mixed, aspect, clips)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn crowd_status() -> String {
    library::crowd::status()
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn crowd_times() -> Vec<f32> {
    library::crowd::times()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn scene_fps() -> f32 {
    library::crowd::fps()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn skill_npc(key: &str, id: &str) {
    library::crowd::skill::prepare_npc(key, id)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn skill_npc_seconds(key: &str) -> f32 {
    library::crowd::skill::npc_seconds(key)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn skill_npc_ready() -> bool {
    library::crowd::skill::npc_ready()
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn skill_target(id: &str) {
    library::crowd::skill::prepare_target(id)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn skill_target_ready() -> bool {
    library::crowd::skill::target_ready()
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn skill_actors(
    id: &str,
    distance: f32,
    targets: usize,
    clips: &str,
    durations: &[f32],
    cues: &str,
) {
    library::crowd::skill::configure(id, distance, targets, clips, durations, cues)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn skill_actor_count() -> u32 {
    library::crowd::skill::count()
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn effect_scene(json: &str) -> bool {
    library::sprites::studio(json)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn effect_time(seconds: f32) {
    library::sprites::seek(seconds)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn close_effect_scene() {
    library::sprites::close()
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn preview_sprites(id: &str, sequence: &str, json: &str) -> bool {
    library::sprites::set(id, sequence, json)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn effect_benchmark(command: u8) -> Vec<f32> {
    library::sprites::benchmark(command)
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn sprite_count() -> u32 {
    library::sprites::count()
}
