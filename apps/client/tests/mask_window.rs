//! L2_MASK_TEST=cpu or gpu. Fixed-step animation on six visible cubes.
use bevy::{
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        view::screenshot::{Screenshot, save_to_disk},
    },
};
use l2_scene::renderer::{MaskMaterial, Surfaces, install_masks};
#[derive(Resource)]
struct Bench {
    batch: Surfaces,
    frames: Vec<f32>,
    updates: Vec<f32>,
    gpu: bool,
    ready: bool,
}
fn setup(
    clock: Res<Time>,
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cpu: ResMut<Assets<StandardMaterial>>,
    mut gpu: ResMut<Assets<MaskMaterial>>,
) {
    let accelerated = std::env::var("L2_MASK_TEST").unwrap() == "gpu";
    let ids: Vec<_> = (0..3).map(|i| format!("tex-{i:032x}")).collect();
    let textures: Vec<_> = (0..3)
        .map(|i| {
            let bytes = (0..128 * 128)
                .flat_map(|p| {
                    let x = (p % 128 * 2) as u8;
                    let y = (p / 128 * 2) as u8;
                    match i {
                        0 => [x, 32, y, 255],
                        1 => [16, y, x, 255],
                        _ => [0, 0, 0, x ^ y],
                    }
                })
                .collect();
            images.add(Image::new(
                Extent3d {
                    width: 128,
                    height: 128,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                bytes,
                TextureFormat::Rgba8UnormSrgb,
                default(),
            ))
        })
        .collect();
    let suite = std::env::var("L2_MASK_CASE").unwrap_or_default();
    let bindings = (0..6)
        .map(|i| {
            let mut data = serde_json::json!({
               "mode":"opaque","twoSided":false,"plan":{"ids":ids,"ops":[
               {"op":"map","index":0,"uv":[]},
               {"op":"map","index":1,"uv":[{"type":"pan","speed":[0.1+i as f32*0.04,-0.2]}]},
               {"op":"map","index":2,"uv":[]},
               {"op":"mix","a":0,"b":1,"mask":2,"rgb":5,"alpha":3,"gain":1,"invert":false}]}
            });
            if suite == "modes" || suite == "plain" {
                let ops = data["plan"]["ops"].as_array_mut().unwrap();
                let mix = &mut ops[3];
                mix["rgb"] = serde_json::json!(if suite == "plain" {
                    [0, 1, 2, 3, 4, 6][i]
                } else {
                    [2, 3, 4, 5, 6, 7][i]
                });
                mix["alpha"] = serde_json::json!(i);
                mix["invert"] = serde_json::json!(i % 2 == 1);
                mix["gain"] = serde_json::json!([1, 2, 4][i % 3]);
                if suite == "plain" {
                    mix["mask"] = serde_json::Value::Null;
                    ops.remove(2);
                }
            }
            Some(serde_json::from_value(data).unwrap())
        })
        .collect();
    let mut batch = Surfaces::with_images(bindings, |id| {
        textures[ids.iter().position(|s| s == id).unwrap()].clone()
    });
    if accelerated {
        batch.enable_masks();
    }
    batch.update(&mut images, 0., Vec3::ZERO);
    let cube = meshes.add(Cuboid::from_size(Vec3::splat(1.4)));
    let mut pages = l2_scene::renderer::MixPages::default();
    for i in 0..6 {
        let mut mesh = cube.clone();
        let base = batch.material(i, &mut mesh, &mut meshes);
        let transform =
            Transform::from_xyz((i % 3) as f32 * 2.2 - 2.2, (i / 3) as f32 * 2.2 - 1.1, 0.)
                .with_rotation(Quat::from_rotation_x(0.32) * Quat::from_rotation_y(0.48));
        let mut e = commands.spawn((Mesh3d(mesh), transform));
        if accelerated {
            e.insert(
                pages
                    .bind(&batch, i, &clock, &mut gpu, &base, false)
                    .unwrap(),
            );
        } else {
            assert!(base.base_color_texture.is_some());
            e.insert(MeshMaterial3d(cpu.add(base)));
        }
    }
    commands.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::Reinhard,
        Transform::from_xyz(0., 0., 7.),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(2., 4., 6.).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(Bench {
        batch,
        gpu: accelerated,
        ready: false,
        updates: vec![],
        frames: vec![],
    });
}
fn measure(
    mut commands: Commands,
    mut state: ResMut<Bench>,
    mut images: ResMut<Assets<Image>>,
    time: Res<Time<Real>>,
    visible: Query<&ViewVisibility, With<Mesh3d>>,
    mut exit: MessageWriter<AppExit>,
) {
    if !state.ready {
        assert!(time.elapsed_secs() < 45., "No visible geometry");
        if time.elapsed_secs() > 1.
            && (time.elapsed_secs() * 2.) as usize
                != ((time.elapsed_secs() - time.delta_secs()) * 2.) as usize
        {
            commands.spawn(Screenshot::primary_window()).observe(
                |event: On<bevy::render::view::screenshot::ScreenshotCaptured>,
                 mut bench: ResMut<Bench>| {
                    let pixels = event.image.data.as_ref().unwrap();
                    if pixels
                        .chunks_exact(4)
                        .filter(|p| *p != &pixels[..4])
                        .count()
                        > 50000
                    {
                        bench.ready = true;
                    }
                },
            );
        }
        return;
    }
    let n = state.frames.len();
    let mode = if state.gpu { "gpu" } else { "cpu" };
    if n == 60 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/tmp")
                    .join(format!("mask-{mode}.png")),
            ));
    }
    let start = std::time::Instant::now();
    if !(50..80).contains(&n) {
        state.batch.update(&mut images, n as f32 / 20., Vec3::ZERO);
    }
    state.updates.push(start.elapsed().as_secs_f32() * 1000.);
    state.frames.push(time.delta_secs() * 1000.);
    if n == 219 {
        assert_eq!(visible.iter().filter(|v| v.get()).count(), 6);
        fn report(mode: &str, label: &str, values: &mut [f32]) {
            let data = &mut values[100..];
            let mean = data.iter().sum::<f32>() / 120.;
            data.sort_by(f32::total_cmp);
            println!(
                "BENCH {mode} {label} mean={mean} median={} p95={}",
                data[60], data[113]
            );
        }
        report(mode, "frame_ms", &mut state.frames);
        report(mode, "update_ms", &mut state.updates);
        exit.write(AppExit::Success);
    }
}

fn main() -> AppExit {
    if !matches!(std::env::var("L2_MASK_TEST").as_deref(), Ok("cpu" | "gpu")) {
        return AppExit::Success;
    }
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "L2 Next | Mask test".into(),
                resolution: (960, 720).into(),
                resizable: false,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(install_masks)
        .add_systems(Startup, setup)
        .add_systems(Update, measure)
        .run()
}
