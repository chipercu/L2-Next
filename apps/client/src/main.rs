use bevy::{
    asset::{AssetLoader, AssetMetaCheck, LoadContext, io::Reader},
    prelude::*,
    reflect::TypePath,
};
use l2_scene::renderer;
mod collision;
use std::io;

#[derive(Asset, TypePath)]
struct Launch {
    rig: Option<renderer::Rig>,
    collider: Option<collision::Collider>,
    model: String,
    slots: String,
    animations: String,
    arrays: l2_scene::renderer::ArrayIndex,
    bc_pages: Vec<u32>,
}
#[derive(Default, TypePath)]
struct Loader;
impl AssetLoader for Loader {
    type Asset = Launch;
    type Settings = ();
    type Error = io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> io::Result<Launch> {
        let mut bytes = vec![];
        reader.read_to_end(&mut bytes).await?;
        let data: serde_json::Value = serde_json::from_slice(&bytes)?;
        let model = data["model"]
            .as_str()
            .ok_or_else(|| io::Error::other("Missing model"))?
            .to_string();
        let slots = data["slots"].to_string();
        if renderer::parse_slots(&slots).is_none() {
            return Err(io::Error::other("Invalid material bindings"));
        }
        let clips = data["textureAnimations"]
            .as_object()
            .ok_or_else(|| io::Error::other("Missing animation index"))?;
        Ok(Launch {
            rig: serde_json::from_value(data["motion"].clone())?,
            collider: collision::Collider::load(&data)?,
            model,
            slots,
            animations: serde_json::to_string(clips)?,
            bc_pages: serde_json::from_value(data["bcPages"].clone())?,
            arrays: serde_json::from_value(data["textureArrays"].clone())?,
        })
    }
    fn extensions(&self) -> &[&str] {
        &["l2scene"]
    }
}
#[derive(Resource)]
struct StartupScene(Handle<Launch>);
fn start(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(StartupScene(server.load("main.l2scene")));
}
#[derive(Resource)]
struct Loaded;
fn load(
    loaded: Option<Res<Loaded>>,
    scene: Option<Res<StartupScene>>,
    assets: Res<Assets<Launch>>,
    mut commands: Commands,
) {
    if loaded.is_none()
        && let Some(scene) = scene
        && let Some(data) = assets.get(&scene.0)
    {
        if let Some(c) = &data.collider {
            commands.insert_resource(c.clone());
        } else {
            commands.remove_resource::<collision::Collider>();
        }
        if !renderer::preview_packed(
            &data.model,
            &data.slots,
            &data.animations,
            data.arrays.clone(),
            data.bc_pages.clone(),
        ) {
            error!("Invalid scene");
        }
        commands.insert_resource(Loaded);
    }
}

#[derive(Resource, Default)]
struct Playback {
    page: Option<Handle<renderer::MotionAsset>>,
    time: f32,
    started: bool,
}
fn playback(
    scene: Option<Res<StartupScene>>,
    assets: Res<Assets<Launch>>,
    server: Res<AssetServer>,
    motions: Res<Assets<renderer::MotionAsset>>,
    mut state: ResMut<Playback>,
    time: Res<Time>,
) {
    if state.started && state.page.is_none() {
        return;
    }
    let Some(scene) = scene.and_then(|s| assets.get(&s.0)) else {
        return;
    };
    let Some(rig) = &scene.rig else { return };
    if state.page.is_none() {
        let Ok(name) = std::env::var("L2_CLIP") else {
            state.started = true;
            return;
        };
        let Some(i) = rig.clips.get(&name) else {
            error!("Unknown animation {name}");
            state.started = true;
            return;
        };
        state.page = Some(server.load(format!("library/{i}.l2motion")));
    }
    let Some(asset) = state.page.as_ref().and_then(|h| motions.get(h)) else {
        return;
    };
    if !state.started {
        if !rig.play(asset) {
            error!("Invalid rig");
            return;
        }
        state.started = true;
    }
    state.time = (state.time + time.delta_secs() * asset.0.rate) % asset.0.frames as f32;
    renderer::motion_frame(state.time);
}
fn trigger(keys: Res<ButtonInput<KeyCode>>, mut events: MessageWriter<renderer::TriggerMaterial>) {
    if keys.just_pressed(KeyCode::KeyT) {
        events.write(renderer::TriggerMaterial(usize::MAX));
    }
}
fn main() {
    let assets = AssetPlugin {
        meta_check: AssetMetaCheck::Never,
        ..default()
    };
    #[cfg(target_os = "windows")]
    let assets = AssetPlugin {
        file_path: std::env::var("L2_ASSETS").unwrap_or(assets.file_path),
        ..assets
    };
    App::new()
        .add_plugins((
            DefaultPlugins.set(assets),
            l2_scene::SceneView,
            renderer::install,
        ))
        .init_asset::<Launch>()
        .init_asset_loader::<Loader>()
        .add_systems(Startup, start)
        .init_asset::<renderer::MotionAsset>()
        .init_asset_loader::<renderer::MotionLoader>()
        .init_resource::<Playback>()
        .add_systems(
            Update,
            (load, playback.after(load), trigger, collision::pick),
        )
        .run();
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Visible Vulkan test, L2_ASSETS must reference the cooked FDarkElf array-test scene"]
fn packed_page_lifetime() {
    use bevy::render::render_resource::TextureFormat;
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(AssetPlugin {
                file_path: std::env::var("L2_ASSETS").unwrap(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(bevy::winit::WinitPlugin {
                run_on_any_thread: true,
                ..default()
            }),
        l2_scene::SceneView,
        renderer::install,
    ))
    .init_asset::<Launch>()
    .init_asset_loader::<Loader>()
    .add_systems(Startup, start)
    .add_systems(Update, load);
    app.add_systems(
        Update,
        |images: Res<Assets<Image>>,
         time: Res<Time<Real>>,
         mut frames: Local<u32>,
         mut exit: MessageWriter<AppExit>| {
            assert!(
                time.elapsed_secs() < 30.,
                "Page was not uploaded or released"
            );
            let page = images.iter().find(|(_, im)| {
                im.texture_descriptor.format == TextureFormat::Bc3RgbaUnorm
                    && im.texture_descriptor.size.depth_or_array_layers == 3
            });
            if *frames < 60 {
                if renderer::preview_status() == 2 && page.is_some_and(|(_, im)| im.data.is_none())
                {
                    *frames += 1;
                    if *frames == 60 {
                        assert!(renderer::preview_model("", "[]", "{}"));
                    }
                }
            } else if page.is_none() && renderer::preview_status() == 0 {
                exit.write(AppExit::Success);
            }
        },
    );
    assert!(app.run().is_success());
}
