use super::*;
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use std::io;

#[derive(Asset, TypePath)]
pub(super) struct Animation {
    pub(super) layers: Handle<Image>,
    pub(super) order: Handle<Image>,
    pub(super) timing: Vec4,
    extent: [u32; 2],
}
#[derive(Default, TypePath)]
struct Loader;
impl AssetLoader for Loader {
    type Asset = Animation;
    type Settings = ();
    type Error = io::Error;
    fn extensions(&self) -> &[&str] {
        &["l2anim"]
    }
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        ctx: &mut LoadContext<'_>,
    ) -> io::Result<Animation> {
        let mut data = vec![];
        reader.read_to_end(&mut data).await?;
        let page = l2_material::clip::page(&data)
            .ok_or_else(|| io::Error::other("Invalid texture animation"))?;
        let mut image = Image::new(
            Extent3d {
                width: page.width,
                height: page.height,
                depth_or_array_layers: page.layers,
            },
            TextureDimension::D2,
            page.pixels.to_vec(),
            TextureFormat::Rgba8UnormSrgb,
            default(),
        );
        image.texture_view_descriptor = Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..default()
        });
        image.sampler = repeat();
        let mut bytes = page.sequence.to_vec();
        bytes.resize(64 * 64 * 4, 0);
        let sequence = Image::new(
            Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            bytes,
            TextureFormat::R32Uint,
            default(),
        );
        Ok(Animation {
            layers: ctx.add_labeled_asset("layers", image),
            order: ctx.add_labeled_asset("order", sequence),
            extent: [page.width, page.height],
            timing: Vec4::new(
                page.fps,
                page.count as f32,
                if page.loop_start == u32::MAX {
                    -1.
                } else {
                    page.loop_start as f32
                },
                0.,
            ),
        })
    }
}
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub(super) struct Sequence {
    #[texture(100, dimension = "2d_array")]
    #[sampler(101)]
    layers: Handle<Image>,
    #[texture(102, sample_type = "u_int")]
    order: Handle<Image>,
    #[uniform(103)]
    timing: Vec4,
    #[uniform(104)]
    rows: [Vec4; 2],
    #[uniform(105)]
    channel: u32,
}
impl MaterialExtension for Sequence {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "embedded://l2_scene/animation.wesl".into()
    }
}
pub(super) type Animated = ExtendedMaterial<StandardMaterial, Sequence>;
pub(super) fn install(app: &mut App) {
    bevy::asset::embedded_asset!(app, "animation.wesl");
    app.init_asset::<Animation>()
        .init_asset_loader::<Loader>()
        .add_plugins(MaterialPlugin::<Animated>::default())
        .add_systems(PreUpdate, wrap);
}
fn wrap(
    time: Res<Time>,
    mut previous: Local<std::time::Duration>,
    mut materials: ResMut<Assets<Animated>>,
) {
    let epoch = time.elapsed() - time.elapsed_wrapped();
    if epoch != *previous {
        let delta = (epoch.as_secs_f64() - previous.as_secs_f64()) as f32;
        for (_, m) in materials.iter_mut() {
            m.extension.timing.w -= delta;
        }
        *previous = epoch;
    }
}
impl Animation {
    pub(super) fn bind(
        &self,
        mut base: StandardMaterial,
        plan: &l2_material::surface::Plan,
        time: &Time,
    ) -> Animated {
        base.base_color_texture = None;
        let rows = plan
            .linear_uv(0, self.extent)
            .expect("checked linear texture transform")
            .map(Vec4::from_array);
        let channel = matches!(base.base_color_channel, bevy::mesh::UvChannel::Uv1) as u32;
        let mut timing = self.timing;
        timing.w = time.elapsed_secs_wrapped();
        Animated {
            base,
            extension: Sequence {
                layers: self.layers.clone(),
                order: self.order.clone(),
                timing,
                rows,
                channel,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "visible GPU test"]
    fn animated_window() {
        use bevy::window::WindowResolution;
        use l2_material::clip::{Clip, Timing};
        let tmp = std::env::temp_dir().join(format!("l2-array-{}", std::process::id()));
        std::fs::create_dir(&tmp).unwrap();
        let clip = Clip {
            version: 1,
            frames: [1, 2].map(|n| format!("tex-{n:032}")).to_vec(),
            loop_start: Some(0),
            fps: Some(2.),
            timing: vec![Timing::default(), Timing::default()],
        };
        let bytes = clip
            .cook(|k| {
                Ok((
                    1,
                    1,
                    if k.ends_with('1') {
                        vec![255, 0, 0, 0]
                    } else {
                        vec![0, 255, 0, 255]
                    },
                ))
            })
            .unwrap();
        std::fs::write(tmp.join("clip.l2anim"), bytes).unwrap();
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(AssetPlugin {
                    file_path: tmp.to_string_lossy().into_owned(),
                    ..default()
                })
                .set(bevy::winit::WinitPlugin {
                    run_on_any_thread: true,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "L2 Next | Texture Array".into(),
                        resolution: WindowResolution::new(480, 360),
                        ..default()
                    }),
                    ..default()
                }),
        );
        install(&mut app);
        install_masks(&mut app);
        let mut colors_data = Vec::new();
        for color in [[255u8, 0, 0, 255], [0, 255, 0, 255]] {
            let mut layer = vec![0; l2_material::arrays::length(512, 512, 1).unwrap()];
            l2_material::arrays::build_layer(&color.repeat(512 * 512), &mut layer, 512, 512);
            // Force a visible failure if the shader reads mip zero on this minified quad.
            for p in layer[..512 * 512 * 4].chunks_exact_mut(4) {
                p.copy_from_slice(&[0, 0, 255, 255]);
            }
            colors_data.extend(layer);
        }
        let bc = std::env::var_os("L2_TEST_BC").is_some();
        let name = if bc { "colors.l2bc" } else { "colors.l2array" };
        let payload = if bc {
            l2_material::bc::cook([512, 512, 2], &colors_data).unwrap()
        } else {
            colors_data
        };
        let bytes = l2_material::arrays::encode_page([512, 512, 2], &payload, bc).unwrap();
        std::fs::write(tmp.join(name), bytes).unwrap();
        let colors = app.world().resource::<AssetServer>().load::<Image>(name);
        let handle = app
            .world()
            .resource::<AssetServer>()
            .load::<Animation>("clip.l2anim");
        app.add_systems(Update,move |mut commands:Commands,mut meshes:ResMut<Assets<Mesh>>,assets:Res<Assets<Animation>>,mut mats:ResMut<Assets<Animated>>,mut masks:ResMut<Assets<MaskMaterial>>,mut images:ResMut<Assets<Image>>,mut done:Local<bool>,time:Res<Time>|{
 if *done||images.get(&colors).is_none(){return}
 let Some(clip)=assets.get(&handle)else{return};
 *done=true;
 let plan=serde_json::from_str(r#"{"ids":["tex-00000000000000000000000000000001"],"ops":[{"op":"map","index":0,"uv":[],"clamp":[false,false]}]}"#).unwrap();
 let mat=mats.add(clip.bind(StandardMaterial{unlit:true,..default()},&plan,&time));
                 commands.spawn((
                    Camera3d::default(),
                    bevy::core_pipeline::tonemapping::Tonemapping::None,bevy::core_pipeline::tonemapping::DebandDither::Disabled,
                    Transform::from_xyz(0., 0., 3.),
                ));
 let rect=meshes.add(Rectangle::new(1.4,1.4));
 commands.spawn((Mesh3d(rect.clone()),MeshMaterial3d(mat),Transform::from_xyz(-0.8,0.,0.)));
 // Only the mask changes on the right. Its alpha must select the same
 // colors as the independent direct animation on the left.
 let ids=[1,2,3].map(|n|format!("tex-{n:032x}"));
 let binding=serde_json::from_value(serde_json::json!({
 "mode":"opaque","twoSided":false,"plan":{"ids":ids,"ops":[
 {"op":"map","index":0,"uv":[]},
 {"op":"map","index":1,"uv":[{"type":"pan","speed":[0.1,-0.2]}]},
 {"op":"map","index":2,"uv":[]},
 {"op":"mix","a":0,"b":1,"mask":2,"rgb":5,"alpha":3,"gain":1,"invert":false}]}})).unwrap();
 let mut batch=Surfaces::with_images(vec![Some(binding)],|_|colors.clone());
 batch.2.1.packed=ArrayIndex::from([(ids[0].clone(),(0,0)),(ids[1].clone(),(0,1))]);
 let slot=batch.0[0].as_ref().unwrap();
 let mut extension=slot.compile_mix(&mut images,&mut batch.2,[None,None,Some(clip)]).unwrap();
 extension.params.start=time.elapsed_secs_wrapped();
 let mut pages=MixPages::default();
 let mut inverted=extension.clone();
 inverted.params.modes.w^=1;
 for (row,input) in [extension,inverted].into_iter().enumerate(){
 batch.0[0].as_mut().unwrap().mask_layers=Some(input);
 let binding=pages.bind(&batch,0,&time,&mut masks,&StandardMaterial::default(),true).unwrap();
 assert_eq!(binding.1.value,row as u32);
 commands.spawn((Mesh3d(rect.clone()),binding,Transform::from_xyz(0.8,0.65-row as f32*1.3,0.).with_scale(Vec3::new(1.,0.8,1.))));
 }
             },
        );
        use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
        #[derive(Resource, Default)]
        struct Seen {
            red: bool,
            green: bool,
        }
        app.init_resource::<Seen>().add_systems(
            Update,
            |mut commands: Commands,
             time: Res<Time>,
             mut last: Local<f32>,
             seen: Res<Seen>,
             mut events: MessageWriter<AppExit>| {
                if seen.red && seen.green {
                    events.write(AppExit::Success);
                    return;
                }
                assert!(
                    time.elapsed_secs() < 12.,
                    "Both array layers must be visible"
                );
                if time.elapsed_secs() - *last > 0.2 {
                    *last = time.elapsed_secs();
                    commands.spawn(Screenshot::primary_window()).observe(
                        |capture: On<ScreenshotCaptured>, mut seen: ResMut<Seen>| {
                            let im = &capture.image;
                            let c = im
                                .get_color_at(im.width() / 4, im.height() / 2)
                                .unwrap()
                                .to_srgba();
                            let other = im
                                .get_color_at(im.width() * 3 / 4, im.height() / 4)
                                .unwrap()
                                .to_srgba();
                            let inverse = im
                                .get_color_at(im.width() * 3 / 4, im.height() * 3 / 4)
                                .unwrap()
                                .to_srgba();
                            seen.red |= inverse.green > 0.7
                                && inverse.red < 0.25
                                && other.red > 0.7
                                && other.green < 0.25
                                && c.red > 0.7
                                && c.green < 0.25;
                            seen.green |= inverse.red > 0.7
                                && inverse.green < 0.25
                                && other.green > 0.7
                                && other.red < 0.25
                                && c.green > 0.7
                                && c.red < 0.25;
                        },
                    );
                }
            },
        );
        assert!(app.run().is_success());
        std::fs::remove_file(tmp.join("clip.l2anim")).unwrap();
        std::fs::remove_file(tmp.join(name)).unwrap();
        std::fs::remove_dir(tmp).unwrap();
    }
}
