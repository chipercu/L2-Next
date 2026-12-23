//! Browser preview of one validated static GLB. No placement is changed.
use bevy::{
    asset::LoadState,
    gltf::{GltfAssetLabel, GltfMesh},
    mesh::VertexAttributeValues,
    prelude::*,
};
use l2_scene::SampleObject;
use std::sync::{
    Mutex,
    atomic::{AtomicU8, Ordering},
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

const IDLE: u8 = 0;
const LOADING: u8 = 1;
const READY: u8 = 2;
const FAILED: u8 = 3;

static NEXT: Mutex<Option<String>> = Mutex::new(None);
static STATUS: AtomicU8 = AtomicU8::new(IDLE);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn preview_model(id: &str) -> bool {
    if id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return false;
    }
    NEXT.lock().unwrap().replace(id.to_owned());
    STATUS.store(
        if id.is_empty() { IDLE } else { LOADING },
        Ordering::Relaxed,
    );
    true
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn preview_status() -> u8 {
    STATUS.load(Ordering::Relaxed)
}

#[derive(Component)]
struct Part;

#[derive(Resource, Default)]
struct Job(Option<Handle<GltfMesh>>);

pub fn install(app: &mut App) {
    app.init_resource::<Job>()
        .add_systems(Update, (select, display).chain());
}

fn select(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut job: ResMut<Job>,
    parts: Query<Entity, With<Part>>,
    mut cube: Query<&mut Visibility, With<SampleObject>>,
) {
    let Some(id) = NEXT.lock().unwrap().take() else {
        return;
    };
    for part in &parts {
        commands.entity(part).despawn();
    }
    for mut visible in &mut cube {
        *visible = if id.is_empty() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    job.0 = (!id.is_empty())
        .then(|| server.load(GltfAssetLabel::Mesh(0).from_asset(format!("library/{id}.glb"))));
}

fn fit(min: Vec3, max: Vec3) -> Option<Transform> {
    let size = (max - min).max_element();
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    let scale = 2.4 / size;
    let center = min + (max - min) * 0.5;
    let translation = -Vec3::new(center.x, min.y, center.z) * scale + Vec3::Y * 0.005;
    (scale.is_finite() && translation.is_finite())
        .then(|| Transform::from_translation(translation).with_scale(Vec3::splat(scale)))
}

fn display(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut job: ResMut<Job>,
    models: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(handle) = &job.0 else { return };
    if matches!(server.load_state(handle.id()), LoadState::Failed(_)) {
        STATUS.store(FAILED, Ordering::Relaxed);
        job.0 = None;
        return;
    }
    let Some(model) = models.get(handle) else {
        return;
    };
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for part in &model.primitives {
        let Some(mesh) = meshes.get(&part.mesh) else {
            return;
        };
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            STATUS.store(FAILED, Ordering::Relaxed);
            job.0 = None;
            return;
        };
        for &p in positions {
            min = min.min(Vec3::from_array(p));
            max = max.max(Vec3::from_array(p));
        }
    }
    if let Some(transform) = fit(min, max) {
        let clay = materials.add(StandardMaterial {
            base_color: Color::srgb_u8(176, 202, 221),
            perceptual_roughness: 0.8,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        for part in &model.primitives {
            commands.spawn((
                Part,
                Mesh3d(part.mesh.clone()),
                MeshMaterial3d(clay.clone()),
                transform,
            ));
        }
        STATUS.store(READY, Ordering::Relaxed);
    } else {
        STATUS.store(FAILED, Ordering::Relaxed);
    }
    job.0 = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_transform_preserves_proportions_and_centers_off_axis_bounds() {
        let pose = fit(Vec3::new(4., -5., -3.), Vec3::new(6., -3., 1.)).unwrap();
        assert_eq!(pose.scale, Vec3::splat(0.6));
        assert!(
            pose.transform_point(Vec3::new(5., -5., -1.))
                .abs_diff_eq(Vec3::Y * 0.005, 0.0001)
        );
        assert!(fit(Vec3::ZERO, Vec3::ZERO).is_none());
        assert!(!preview_model("../models/other"));
    }
}
