//! Automated scaling matrix. Opt in on Windows with L2_SCALE_TEST=1.
//! The web test is a standalone WASM target, separate from the game.
use bevy::{
    core_pipeline::core_3d::{Opaque3d, Transparent3d},
    platform::time::Instant,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_phase::{PhaseItem, ViewBinnedRenderPhases, ViewSortedRenderPhases},
        render_resource::{Extent3d, TextureDimension, TextureFormat},
    },
};
use l2_scene::renderer::{
    MaskMaterial, PanMaterial, Surfaces, install_masks, install_pan, pan_material,
};
use std::sync::atomic::{AtomicUsize, Ordering};
const COUNTS: [usize; 6] = [10, 50, 100, 300, 500, 1000];
const SIZES: [usize; 4] = [256, 512, 1024, 2048];
const MODES: [&str; 6] = ["reuse", "tint", "unique", "pan", "mask", "blend"];
const LIMIT: usize = 256 * 1024 * 1024;
const WARM: usize = 24;
const N: usize = 60;

static BATCHES: AtomicUsize = AtomicUsize::new(0);
// Main camera mesh batches, excluding lighting and post-processing passes.
fn batches(
    solid: Res<ViewBinnedRenderPhases<Opaque3d>>,
    alpha: Res<ViewSortedRenderPhases<Transparent3d>>,
) {
    let mut n = 0;
    for phase in solid.0.values() {
        n += phase.batchable_meshes.len() + phase.multidrawable_meshes.len();
        n += phase
            .unbatchable_meshes
            .values()
            .map(|v| v.entities.len())
            .sum::<usize>();
    }
    for phase in alpha.0.values() {
        let mut skip = 0;
        for item in phase.items.values() {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let len = item.batch_range().len();
            if len > 0 {
                n += 1;
                skip = len - 1;
            }
        }
    }
    BATCHES.store(n, Ordering::Relaxed);
}
#[derive(Resource, Default)]
struct State {
    next: usize,
    frame: usize,
    mode: usize,
    count: usize,
    side: usize,
    times: Vec<f32>,
    work: Vec<f32>,
    batch: Option<Surfaces>,
}
#[derive(Component)]
struct Tile;
fn report(s: String) {
    #[cfg(not(target_arch = "wasm32"))]
    println!("SCALE {s}");
    #[cfg(target_arch = "wasm32")]
    info!("SCALE {s}");
}
fn start(mut c: Commands) {
    c.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::Reinhard,
        Transform::from_xyz(0., 0., 10.),
    ));
}
fn texture(side: usize, key: usize, images: &mut Assets<Image>) -> Handle<Image> {
    let mut data = vec![0u8; side * side * 4];
    for (i, p) in data.chunks_exact_mut(4).enumerate() {
        let x = (i % side * 256 / side) as u8;
        let y = (i / side * 256 / side) as u8;
        p.copy_from_slice(&[
            x.wrapping_add(key as u8),
            y.wrapping_add((key >> 8) as u8),
            x ^ y ^ key as u8,
            x ^ y,
        ]);
    }
    images.add(Image::new(
        Extent3d {
            width: side as u32,
            height: side as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        default(),
    ))
}
// WASM waits for an explicit range so a reload never repeats earlier cases.
#[cfg(target_arch = "wasm32")]
static RANGE: AtomicUsize = AtomicUsize::new(0);
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn scale_range(start: u32, end: u32) {
    if start < end && end <= 144 {
        RANGE.store(((start as usize) << 8) | end as usize, Ordering::Relaxed);
    }
}
fn advance(
    mut state: ResMut<State>,
    mut c: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut masks: ResMut<Assets<MaskMaterial>>,
    mut pans: ResMut<Assets<PanMaterial>>,
    clock: Res<Time>,
    mut windows: Query<&mut Window>,
    mut exit: MessageWriter<AppExit>,
) {
    if state.count > 0 {
        return;
    }
    if state.frame > 0 {
        state.frame -= 1;
        return;
    }
    #[cfg(target_arch = "wasm32")]
    let end = {
        let range = RANGE.load(Ordering::Relaxed);
        if range == 0 {
            return;
        }
        state.next = state.next.max(range >> 8);
        range & 255
    };
    #[cfg(not(target_arch = "wasm32"))]
    let end = if std::env::var_os("L2_SCALE_ARRAYS").is_some() {
        state.next = state.next.max(96);
        102
    } else if std::env::var_os("L2_SCALE_MASK").is_some() {
        state.next = state.next.max(96);
        120
    } else if std::env::var_os("L2_SCALE_PAN").is_some() {
        state.next = state.next.max(72);
        96
    } else {
        144
    };
    let (mode, side, n) = loop {
        let i = state.next;
        if i >= end {
            if i == end {
                report("done".into());
                state.next += 1;
                exit.write(AppExit::Success);
            }
            return;
        }
        state.next += 1;
        let n = COUNTS[i % 6];
        let side = SIZES[i / 6 % 4];
        let mode = i / 24;
        if mode == 2 && side * side * 4 * n > LIMIT {
            report(format!("skip,{},{side},{n}", MODES[mode]));
            continue;
        }
        break (mode, side, n);
    };
    let title = format!("L2 Next | {} | {side} | {n}", MODES[mode]);
    if let Ok(mut window) = windows.single_mut() {
        window.title = title;
    }
    report(format!("start,{},{side},{n}", MODES[mode]));
    #[cfg(not(target_arch = "wasm32"))]
    let arrays = mode == 4 && std::env::var_os("L2_SCALE_ARRAYS").is_some();
    #[cfg(target_arch = "wasm32")]
    let arrays = false;
    let inputs: Vec<_> = (0..match mode {
        2 => n,
        4 if arrays => n + 2,
        4 => 3,
        _ => 1,
    })
        .map(|i| texture(side, i, &mut images))
        .collect();
    if mode == 3 {
        use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
        // Keep every tile moving throughout warm-up and measurement.
        images.get_mut(&inputs[0]).unwrap().sampler =
            ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
    }
    let cols = ((n as f32 * 4. / 3.).sqrt().ceil()) as usize;
    let rows = n.div_ceil(cols);
    let spacing = (7.6 / rows as f32).min(10.2 / cols as f32);
    let mesh = meshes.add(Rectangle::new(spacing * 0.94, spacing * 0.94));
    let mut common = None;
    if mode == 4 {
        let ids: Vec<_> = (0..inputs.len()).map(|i| format!("tex-{i:032x}")).collect();
        let bindings = (0..n)
            .map(|i| {
                Some(serde_json::from_value(serde_json::json!({
     "mode":"opaque","twoSided":false,"plan":{"ids":[ids[if arrays{i+2}else{0}],ids[1],ids[if arrays{0}else{2}]],"ops":[
     {"op":"map","index":0,"uv":[]},
     {"op":"map","index":1,"uv":[{"type":"pan","speed":[0.05+i as f32/n as f32,-0.2]}]},
     {"op":"map","index":2,"uv":[]},
     {"op":"mix","a":0,"b":1,"mask":2,"rgb":5,"alpha":3,"gain":1,"invert":false}]}
   })).unwrap())
            })
            .collect();
        let mut s = Surfaces::with_images(bindings, |id| {
            inputs[ids.iter().position(|v| v == id).unwrap()].clone()
        });
        s.enable_masks();
        s.update(&mut images, 0., Vec3::ZERO);
        state.batch = Some(s);
    }
    let mut pages = l2_scene::renderer::MixPages::default();
    for i in 0..n {
        let x = (i % cols) as f32 - (cols - 1) as f32 * 0.5;
        let y = (i / cols) as f32 - (rows - 1) as f32 * 0.5;
        let mut e = c.spawn((
            Tile,
            Mesh3d(mesh.clone()),
            Transform::from_xyz(x * spacing, y * spacing, 0.),
        ));
        if mode == 3 {
            let base = StandardMaterial {
                base_color_texture: Some(inputs[0].clone()),
                unlit: true,
                ..default()
            };
            let speed = 0.05 + i as f32 / n as f32;
            e.insert(MeshMaterial3d(pans.add(pan_material(
                base,
                [-speed, 0.],
                &clock,
            ))));
        } else if let Some(s) = &state.batch {
            let base = s.material(i, &mut mesh.clone(), &mut meshes);
            e.insert(pages.bind(s, i, &clock, &mut masks, &base, true).unwrap());
        } else {
            let mut create = || {
                materials.add(StandardMaterial {
                    base_color_texture: Some(inputs[if mode == 2 { i } else { 0 }].clone()),
                    base_color: if mode == 1 || mode == 5 {
                        Color::srgb(0.5 + i as f32 / (2 * n) as f32, 1., 1.)
                    } else {
                        Color::WHITE
                    },
                    alpha_mode: if mode == 5 {
                        AlphaMode::Blend
                    } else {
                        AlphaMode::Opaque
                    },
                    unlit: true,
                    ..default()
                })
            };
            let mat = if mode == 0 {
                common.get_or_insert_with(create).clone()
            } else {
                create()
            };
            e.insert(MeshMaterial3d(mat));
        }
    }
    state.count = n;
    state.side = side;
    state.mode = mode;
}

fn sample(
    mut state: ResMut<State>,
    time: Res<Time<Real>>,
    mut c: Commands,
    tiles: Query<(Entity, &ViewVisibility), With<Tile>>,
    mut images: ResMut<Assets<Image>>,
) {
    if state.count == 0 {
        return;
    }
    let t = time.elapsed_secs();
    let before = Instant::now();
    if let Some(s) = &mut state.batch {
        s.update(&mut images, t, Vec3::ZERO);
    }
    let ms = before.elapsed().as_secs_f32() * 1000.;
    state.frame += 1;
    if state.frame <= WARM {
        return;
    }
    state.work.push(ms);
    state.times.push(time.delta_secs() * 1000.);
    if state.times.len() < N {
        return;
    }
    let visible = tiles.iter().filter(|(_, v)| v.get()).count();
    state.times.sort_by(f32::total_cmp);
    let mean = state.times.iter().sum::<f32>() / N as f32;
    let cpu = state.work.iter().sum::<f32>() / N as f32;
    report(format!(
        "row,{},{},{},{visible},{:.2},{mean:.3},{:.3},{:.3},{cpu:.3},{}",
        if state.mode == 4
            && cfg!(not(target_arch = "wasm32"))
            && std::env::var_os("L2_SCALE_ARRAYS").is_some()
        {
            "arrays"
        } else {
            MODES[state.mode]
        },
        state.side,
        state.count,
        1000. / mean,
        state.times[N / 2],
        state.times[N * 95 / 100 - 1],
        BATCHES.load(Ordering::Relaxed)
    ));
    for (entity, _) in &tiles {
        c.entity(entity).despawn();
    }
    state.batch = None;
    state.frame = 6;
    state.count = 0;
    state.times.clear();
    state.work.clear();
}
fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::var("L2_SCALE_TEST").as_deref() != Ok("1") {
        return;
    }
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            resolution:
                bevy::window::WindowResolution::new(960, 720).with_scale_factor_override(1.),
            resizable: false,
            ..default()
        }),
        ..default()
    }))
    .add_plugins((install_masks, install_pan))
    .init_resource::<State>()
    .add_systems(Startup, start)
    .add_systems(Update, (sample, advance).chain());
    app.sub_app_mut(RenderApp)
        .add_systems(Render, batches.in_set(RenderSystems::Cleanup));
    app.run();
}
