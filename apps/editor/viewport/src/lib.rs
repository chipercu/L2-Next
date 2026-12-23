mod library;
use bevy::prelude::*;
use l2_scene::{SampleObject, SampleScene};
pub use library::{preview_model, preview_status};
use std::sync::Mutex;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Preview {
    x: f32,
    angle: f32,
    amber: bool,
}

// The bridge and the Bevy scheduler may run on different threads.
// Keep only the last update from a drag between frames.
static PENDING: Mutex<Option<Preview>> = Mutex::new(None);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn set_preview(x: f32, angle: f32, amber: bool) -> bool {
    if !x.is_finite() || !angle.is_finite() {
        return false;
    }
    PENDING.lock().unwrap().replace(Preview {
        x: x.clamp(-2., 2.),
        angle: angle.rem_euclid(360.),
        amber,
    });
    true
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
            SampleScene,
            library::install,
        ))
        .insert_resource(ClearColor(Color::srgb_u8(17, 27, 43)))
        .add_systems(Update, apply_preview)
        .run();
}

fn apply_preview(
    mut objects: Query<(&mut Transform, &MeshMaterial3d<StandardMaterial>), With<SampleObject>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(state) = PENDING.lock().unwrap().take() else {
        return;
    };
    for (mut pose, handle) in &mut objects {
        pose.translation.x = state.x;
        pose.rotation = Quat::from_rotation_y(state.angle.to_radians());
        if let Some(mut mat) = materials.get_mut(&handle.0) {
            mat.base_color = if state.amber {
                Color::srgb_u8(253, 155, 60)
            } else {
                Color::srgb_u8(32, 188, 204)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_updates_only_the_sample_and_rejects_invalid_input() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_plugins(SampleScene)
            .add_systems(Update, apply_preview);
        set_preview(0.5, 30., false);
        assert!(set_preview(3., 420., true));
        assert!(!set_preview(f32::NAN, 0., false));
        assert!(!set_preview(0., f32::INFINITY, false));
        app.update();
        let world = app.world_mut();
        let (pose, material) = world
            .query_filtered::<(&Transform, &MeshMaterial3d<StandardMaterial>), With<SampleObject>>()
            .single(world)
            .unwrap();
        assert_eq!(pose.translation, Vec3::new(2., 0.7, 0.));
        assert_eq!(pose.rotation, Quat::from_rotation_y(60_f32.to_radians()));
        assert_eq!(
            world
                .resource::<Assets<StandardMaterial>>()
                .get(&material.0)
                .unwrap()
                .base_color,
            Color::srgb_u8(253, 155, 60)
        );
        set_preview(0., 0., false);
        app.update();
        let world = app.world_mut();
        let pose = world
            .query_filtered::<&Transform, With<SampleObject>>()
            .single(world)
            .unwrap();
        assert_eq!(pose.translation, Vec3::Y * 0.7);
        assert_eq!(pose.rotation, Quat::IDENTITY);
    }
}
