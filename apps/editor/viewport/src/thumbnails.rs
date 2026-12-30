//! Serial off-screen previews. The editor camera and selection stay untouched.
use bevy::{
    asset::LoadState,
    camera::{RenderTarget, visibility::RenderLayers},
    gltf::{GltfAssetLabel, GltfMesh},
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use l2_scene::renderer::{Bindings, Surfaces, model_transform, parse_slots};
use std::sync::Mutex;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

enum Request {
    Idle,
    Load(String, Bindings),
    Rendering,
    Complete(Vec<u8>),
}
static REQUEST: Mutex<Request> = Mutex::new(Request::Idle);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn request_thumbnail(id: &str, slots: &str) -> bool {
    let Some(bindings) = parse_slots(slots) else {
        return false;
    };
    let mut slot = REQUEST.lock().unwrap();
    if !matches!(*slot, Request::Idle)
        || id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return false;
    }
    *slot = Request::Load(id.to_owned(), bindings);
    true
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn take_thumbnail() -> Option<Vec<u8>> {
    let mut slot = REQUEST.lock().unwrap();
    if !matches!(*slot, Request::Complete(_)) {
        return None;
    }
    match std::mem::replace(&mut *slot, Request::Idle) {
        Request::Complete(data) => Some(data),
        _ => unreachable!(),
    }
}

#[derive(Resource, Default)]
struct Studio {
    surfaces: Surfaces,
    mesh: Option<Handle<GltfMesh>>,
    target: Option<Handle<Image>>,
    frames: u32,
    pending: Option<Entity>,
    elapsed: f32,
    entities: Vec<Entity>,
}

pub fn install(app: &mut App) {
    app.init_resource::<Studio>().add_systems(Update, render);
}

fn render(
    mut commands: Commands,
    mut studio: ResMut<Studio>,
    server: Res<AssetServer>,
    models: Res<Assets<GltfMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut reflected: ResMut<Assets<l2_scene::renderer::Reflected>>,
    mut images: ResMut<Assets<Image>>,
    time: Res<Time<Real>>,
) {
    let mut slot = REQUEST.lock().unwrap();
    if !matches!(*slot, Request::Rendering) {
        if studio.mesh.is_some() || studio.target.is_some() {
            for id in studio.entities.drain(..) {
                commands.entity(id).despawn();
            }
            *studio = Studio::default();
        }
        if let Request::Load(id, bindings) = &mut *slot {
            studio.surfaces = Surfaces::load(&server, std::mem::take(bindings));
            studio.mesh =
                Some(server.load(GltfAssetLabel::Mesh(0).from_asset(format!("library/{id}.glb"))));
            *slot = Request::Rendering;
        }
        return;
    }
    studio.elapsed += time.delta_secs();
    if studio.elapsed > 20.0 {
        *slot = Request::Complete(vec![]);
        return;
    }
    if studio.pending.is_some() {
        return;
    }
    if let Some(target) = studio.target.clone() {
        studio.frames += 1;
        if studio.frames >= 4 {
            studio.pending = Some(
                commands
                    .spawn(Screenshot::image(target))
                    .observe(captured)
                    .id(),
            );
        }
        return;
    }
    let Some(handle) = &studio.mesh else { return };
    if matches!(server.load_state(handle.id()), LoadState::Failed(_)) {
        *slot = Request::Complete(vec![]);
        return;
    }
    let Some(model) = models.get(handle) else {
        return;
    };
    match studio.surfaces.ready(&server) {
        Some(false) => return,
        None => {
            *slot = Request::Complete(vec![]);
            return;
        }
        _ => (),
    }
    let Some(pose) = model_transform(model, &meshes) else {
        return;
    };
    let target = images.add(Image::new_target_texture(
        192,
        192,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let layer = RenderLayers::layer(1);
    let mut reflections = studio.surfaces.reflections(&mut images);
    studio.surfaces.prepare(model, pose, &mut meshes);
    studio
        .surfaces
        .update(&mut images, 0., l2_scene::camera_pose().translation);
    for (index, part) in model.primitives.iter().enumerate() {
        let mut mesh = part.mesh.clone();
        let base = studio.surfaces.material(index, &mut mesh, &mut meshes);
        let mut entity = commands.spawn((Mesh3d(mesh), pose, layer.clone()));
        if let Some(extension) = reflections.get_mut(index).and_then(Option::take) {
            entity.insert(MeshMaterial3d(
                reflected.add(l2_scene::renderer::Reflected { base, extension }),
            ));
        } else {
            entity.insert(MeshMaterial3d(materials.add(base)));
        }
        studio.entities.push(entity.id());
    }
    setup_camera(&mut commands, &mut studio, target, layer);
}

fn setup_camera(
    commands: &mut Commands,
    studio: &mut Studio,
    target: Handle<Image>,
    layer: RenderLayers,
) {
    studio.entities.push(
        commands
            .spawn((
                DirectionalLight::default(),
                Transform::from_xyz(3., 5., 2.).looking_at(Vec3::ZERO, Vec3::Y),
                layer.clone(),
            ))
            .id(),
    );
    studio.entities.push(
        commands
            .spawn((
                Camera3d::default(),
                Camera {
                    order: -1,
                    ..default()
                },
                bevy::core_pipeline::tonemapping::Tonemapping::Reinhard,
                RenderTarget::Image(target.clone().into()),
                l2_scene::camera_pose(),
                layer,
            ))
            .id(),
    );
    studio.target = Some(target);
}

fn captured(event: On<ScreenshotCaptured>, mut studio: ResMut<Studio>) {
    if studio.pending != Some(event.entity) {
        return;
    }
    studio.pending = None;
    let mut slot = REQUEST.lock().unwrap();
    if !matches!(*slot, Request::Rendering) {
        return;
    }
    let pixels = event.image.data.as_deref().unwrap_or_default();
    // Shader compilation can leave the first frames entirely clear.
    if pixels.chunks_exact(4).any(|p| p != &pixels[..4]) {
        *slot = Request::Complete(pixels.to_vec());
    } else if studio.frames >= 120 {
        *slot = Request::Complete(vec![]);
    }
}
