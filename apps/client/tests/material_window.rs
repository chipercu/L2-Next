//! Opt in with L2_GPU_TEST=1. Uses a real window and exits after measurement.
use bevy::prelude::*;
use l2_scene::renderer::Surfaces;

#[derive(Resource)]
struct Batch(Surfaces);
fn setup(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let bindings =
        (0..300)
            .map(|i| {
                Some(serde_json::from_value(serde_json::json!({
          "mode":"opaque","twoSided":true,
          "plan":{"ids":[],"ops":[{"op":"color","a":[32,80,255,255],"b":[255,180,32,255],
          "period":2.0,"phase":i as f32/300.0,"sine":false}]}
        })).unwrap())
            })
            .collect();
    let mut batch = Surfaces::load(&server, bindings);
    batch.update(&mut images, 0., Vec3::ZERO);
    let quad = meshes.add(Rectangle::new(0.96, 0.96));
    let mut palette = None;
    for i in 0..300 {
        let mut handle = quad.clone();
        let mut material = batch.material(i, &mut handle, &mut meshes);
        let texture = material.base_color_texture.as_ref().unwrap();
        assert_eq!(*palette.get_or_insert(texture.id()), texture.id());
        assert_eq!(images.get(texture).unwrap().width(), 300);
        let uv = material.uv_transform.transform_point2(Vec2::ONE);
        assert_eq!((uv.x * 300.).floor() as usize, i);
        material.unlit = true;
        commands.spawn((
            Mesh3d(handle),
            MeshMaterial3d(materials.add(material)),
            Transform::from_xyz((i % 20) as f32 - 9.5, (i / 20) as f32 - 7., 0.),
        ));
    }
    commands.insert_resource(Batch(batch));
    commands.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::Reinhard,
        Transform::from_xyz(0., 0., 20.),
    ));
}

fn measure(
    mut batch: ResMut<Batch>,
    mut images: ResMut<Assets<Image>>,
    time: Res<Time<Real>>,
    mut frames: Local<Vec<f32>>,
    mut exit: MessageWriter<AppExit>,
    visible: Query<&ViewVisibility, With<Mesh3d>>,
) {
    batch.0.update(&mut images, time.elapsed_secs(), Vec3::ZERO);
    frames.push(time.delta_secs() * 1000.);
    if frames.len() == 240 {
        let count = visible.iter().filter(|v| v.get()).count();
        assert_eq!(count, 300);
        let samples = &mut frames[120..];
        samples.sort_by(f32::total_cmp);
        println!(
            "visible={count} frame_ms median={} p95={}",
            samples[60], samples[113]
        );
        exit.write(AppExit::Success);
    }
}
fn main() -> AppExit {
    if std::env::var("L2_GPU_TEST").as_deref() != Ok("1") {
        println!("Skipped window benchmark. Set L2_GPU_TEST=1.");
        return AppExit::Success;
    }
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "L2 Next | 300 materials | GPU test".into(),
                resolution: (960, 720).into(),
                resizable: false,
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup)
        .add_systems(Update, measure)
        .run()
}
