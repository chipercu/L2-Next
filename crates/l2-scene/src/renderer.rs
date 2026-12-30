//! Shared GLB material renderer and single-model inspection scene.
use bevy::{
    asset::LoadState,
    gltf::{GltfAssetLabel, GltfMesh},
    mesh::VertexAttributeValues,
    prelude::*,
};
use std::sync::{
    Mutex,
    atomic::{AtomicU8, Ordering},
};

use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    render::render_resource::{
        AsBindGroup, CompareFunction, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
};

#[derive(Asset, TypePath, AsBindGroup, Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
#[bind_group_data(Depth)]
pub struct Depth {
    write: Option<bool>,
    test: Option<bool>,
}
impl From<&Depth> for Depth {
    fn from(d: &Depth) -> Self {
        *d
    }
}
impl MaterialExtension for Depth {
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.apply(descriptor);
        Ok(())
    }
}
impl Depth {
    fn apply(self, descriptor: &mut RenderPipelineDescriptor) {
        if let Some(d) = &mut descriptor.depth_stencil {
            if let Some(write) = self.write {
                d.depth_write_enabled = Some(write)
            }
            if self.test == Some(false) {
                d.depth_compare = Some(CompareFunction::Always)
            }
        }
    }
}
#[path = "reflection.rs"]
mod reflection;
pub use reflection::{Reflected, Reflection};
type SceneMaterial = ExtendedMaterial<StandardMaterial, Depth>;
const IDLE: u8 = 0;
const LOADING: u8 = 1;
const READY: u8 = 2;
const FAILED: u8 = 3;
const MISSING_UV: u8 = 4;

pub use l2_material::{Binding, Bindings};
pub fn parse_slots(json: &str) -> Option<Bindings> {
    let slots: Bindings = serde_json::from_str(json).ok()?;
    l2_material::valid_slots(&slots).then_some(slots)
}

struct Map {
    shared: Option<usize>,
    plan: l2_material::surface::Plan,
    inputs: Vec<Handle<Image>>,
    output: Option<Handle<Image>>,
    linear: bool,
    coverage: bool,
}
impl Map {
    fn new(
        resolve: &impl Fn(&String) -> Handle<Image>,
        plan: l2_material::surface::Plan,
        linear: bool,
        coverage: bool,
    ) -> Self {
        let inputs = plan.ids.iter().map(resolve).collect();
        Self {
            shared: None,
            plan,
            inputs,
            output: None,
            linear,
            coverage,
        }
    }
}
fn repeat() -> bevy::image::ImageSampler {
    sampler([false; 2])
}
fn sampler(clamp: [bool; 2]) -> bevy::image::ImageSampler {
    use bevy::image::*;
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: if clamp[0] {
            ImageAddressMode::ClampToEdge
        } else {
            ImageAddressMode::Repeat
        },
        address_mode_v: if clamp[1] {
            ImageAddressMode::ClampToEdge
        } else {
            ImageAddressMode::Repeat
        },
        anisotropy_clamp: 4,
        ..ImageSamplerDescriptor::linear()
    })
}
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct MaskLayers {
    #[texture(100, dimension = "2d_array")]
    base: Handle<Image>,
    #[texture(101, dimension = "2d_array")]
    layer: Handle<Image>,
    #[texture(102, dimension = "2d_array")]
    mask: Handle<Image>,
    #[texture(103, sample_type = "u_int")]
    order: Handle<Image>,
    #[uniform(104)]
    params: MixParams,
    #[uniform(105)]
    motion: [MixMotion; 64],
}
#[derive(Clone, Copy, Debug, Default, bevy::render::render_resource::ShaderType)]
struct MixMotion {
    ab: Vec4,
    mask: Vec2,
    start: f32,
    selection: u32,
}
#[derive(PartialEq, Clone, Copy, Debug, Default, bevy::render::render_resource::ShaderType)]
struct MixParams {
    rows: [Vec4; 6],
    timing: [Vec4; 3],
    modes: UVec4,
    size: IVec2,
    start: f32,
    channel: u32,
}
impl MaterialExtension for MaskLayers {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "embedded://l2_scene/masked.wesl".into()
    }
}
use mix::MixInput;
pub use mix::MixPages;
pub type MaskMaterial = ExtendedMaterial<StandardMaterial, MaskLayers>;
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[data(100, Vec4, binding_array(102))]
#[bindless(index_table(range(100..101), binding(101)))]
pub struct PanLayer {
    motion: Vec4,
}
impl From<&PanLayer> for Vec4 {
    fn from(layer: &PanLayer) -> Self {
        layer.motion
    }
}
impl MaterialExtension for PanLayer {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "embedded://l2_scene/pan.wesl".into()
    }
}
pub type PanMaterial = ExtendedMaterial<StandardMaterial, PanLayer>;
pub fn pan_material(base: StandardMaterial, speed: [f32; 2], clock: &Time) -> PanMaterial {
    PanMaterial {
        base,
        extension: PanLayer {
            motion: Vec4::new(speed[0], speed[1], clock.elapsed_secs_wrapped(), 0.),
        },
    }
}
// Bevy wraps globals.time periodically. Shift existing origins only on wrap,
// before Update creates new materials in the new clock interval.
fn sync_pan_origins(
    clock: Res<Time>,
    mut epoch: Local<std::time::Duration>,
    mut materials: ResMut<Assets<PanMaterial>>,
) {
    let now = clock.elapsed() - clock.elapsed_wrapped();
    if now != *epoch {
        let shift = (now.as_secs_f64() - epoch.as_secs_f64()) as f32;
        for (_, m) in materials.iter_mut() {
            m.extension.motion.z -= shift;
        }
        *epoch = now;
    }
}
pub fn install_pan(app: &mut App) {
    bevy::asset::embedded_asset!(app, "pan.wesl");
    app.add_plugins(MaterialPlugin::<PanMaterial>::default())
        .add_systems(PreUpdate, sync_pan_origins);
}
pub fn install_masks(app: &mut App) {
    bevy::asset::embedded_asset!(app, "masked.wesl");
    app.init_asset_loader::<mix::Loader>();
    app.add_plugins(MaterialPlugin::<MaskMaterial>::default())
        .add_systems(PreUpdate, wrap_masks);
}
fn wrap_masks(
    clock: Res<Time>,
    mut epoch: Local<std::time::Duration>,
    mut masks: ResMut<Assets<MaskMaterial>>,
) {
    let now = clock.elapsed() - clock.elapsed_wrapped();
    if now != *epoch {
        let dt = (now.as_secs_f64() - epoch.as_secs_f64()) as f32;
        for (_, m) in masks.iter_mut() {
            for row in &mut m.extension.motion {
                row.start -= dt;
            }
        }
        *epoch = now;
    }
}
#[path = "mix.rs"]
mod mix;
fn output_size(w: usize, h: usize, moving: bool) -> (usize, usize) {
    let limit = if moving { 256 } else { 1024 };
    let scale = (w.max(h) as f32 / limit as f32).max(1.);
    (
        ((w as f32 / scale) as usize).max(1),
        ((h as f32 / scale) as usize).max(1),
    )
}
struct Slot {
    allow_mask: bool,
    mask_layers: Option<MixInput>,
    composite: Option<l2_material::surface::Plan>,
    checked: bool,
    packed: bool,
    shader_pan: bool,
    wireframe: bool,
    gpu: Option<(bevy::math::Affine2, Option<Handle<SceneMaterial>>)>,
    z_write: Option<bool>,
    z_test: Option<bool>,
    triggered: bool,
    glow: Option<[f32; 3]>,

    epoch: Option<f32>,
    reflection: Option<usize>,
    atlas: Option<crate::atlas::Atlas>,
    eye: Option<(Vec3, Quat)>,
    channels: [bool; 5],
    maps: [Option<Map>; 5],
    mode: String,
    two_sided: bool,
    cloth: bool,
    alpha_ref: Option<u8>,
    power: Option<f32>,
    strength: Option<f32>,
}
// Bevy shares the original image by path. Never change its sampler or color space in place.
#[derive(Default)]
struct Variants(
    std::collections::HashMap<(AssetId<Image>, [bool; 2], bool, bool), Handle<Image>>,
    mix::Maps,
    Option<Handle<Image>>,
);
impl Variants {
    fn get(
        &mut self,
        images: &mut Assets<Image>,
        source: &Handle<Image>,
        clamp: [bool; 2],
        linear: bool,
        coverage: bool,
    ) -> Handle<Image> {
        if !linear
            && clamp == [false; 2]
            && images.get(source).is_some_and(|im| {
                im.texture_descriptor.mip_level_count > 1 || im.width().max(im.height()) == 1
            })
        {
            return source.clone();
        }
        self.0
            .entry((source.id(), clamp, linear, coverage))
            .or_insert_with(|| {
                let mut image = images.get(source).expect("loaded surface image").clone();
                image.sampler = sampler(clamp);
                if linear {
                    image.texture_descriptor.format =
                        bevy::render::render_resource::TextureFormat::Rgba8Unorm;
                }
                mip_chain(&mut image, coverage);
                images.add(image)
            })
            .clone()
    }
}
impl Map {
    fn source(&self) -> Option<(&Handle<Image>, [bool; 2])> {
        let (index, clamp) = self.plan.sampler()?;
        Some((self.inputs.get(index)?, clamp))
    }
}
impl Slot {
    fn prepare_composite(&mut self, images: &Assets<Image>) {
        if self.checked || self.atlas.is_some() {
            return;
        }
        self.checked = true;
        if self.maps[1..].iter().any(Option::is_some) {
            return;
        }
        let Some(base) = &mut self.maps[0] else {
            return;
        };
        if base.output.is_some() || base.inputs.is_empty() {
            return;
        }
        let Some(first) = images.get(&base.inputs[0]) else {
            self.checked = false;
            return;
        };
        let (w, h) = (first.width(), first.height());
        if w.max(h) > 1024 {
            return;
        }
        for input in &base.inputs {
            let Some(img) = images.get(input) else {
                self.checked = false;
                return;
            };
            if (img.width(), img.height()) != (w, h) {
                return;
            }
        }
        self.composite = base.plan.detach_composite_uv(w as usize, h as usize);
    }

    fn shared_matrix(
        &self,
        images: &Assets<Image>,
        time: f32,
        elapsed: f32,
    ) -> Option<bevy::math::Affine2> {
        let base = self.maps[0].as_ref()?;
        let dimensions = |map: &Map| {
            let image = images.get(map.source()?.0)?;
            Some([image.width(), image.height()])
        };
        let motion = self.composite.as_ref().unwrap_or(&base.plan);
        let size = if self.composite.is_some() {
            let image = images.get(base.inputs.first()?)?;
            [image.width(), image.height()]
        } else {
            dimensions(base)?
        };
        for map in self.maps[1..].iter().flatten() {
            if !base.plan.common_uv(&map.plan, size, dimensions(map)?) {
                return None;
            }
        }
        let [u, v] = motion.affine_at(size[0] as usize, size[1] as usize, time, elapsed)?;
        Some(bevy::math::Affine2::from_cols(
            Vec2::new(u[0], v[0]),
            Vec2::new(u[1], v[1]),
            Vec2::new(u[2], v[2]),
        ))
    }
}
// Batch uniform animation into one upload per palette. The constant UV points
// at a texel centre. Only single-map slots can dedicate their UV transform to it.
#[derive(Default)]
struct Palette {
    sources: Vec<usize>,
    members: Vec<(usize, usize)>,
    texture: Option<Handle<Image>>,
    pixels: Vec<u8>,
}
impl Palette {
    fn update(&mut self, slots: &mut [Option<Slot>], images: &mut Assets<Image>, time: f32) {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        let width = self.sources.len();
        self.pixels.clear();
        for &index in &self.sources {
            let map = slots[index].as_ref().unwrap().maps[0].as_ref().unwrap();
            let Some(pixel) = map.plan.render(&[], 1, 1, time) else {
                return;
            };
            self.pixels.extend_from_slice(&pixel);
        }
        if let Some(handle) = &self.texture {
            if images.get(handle).and_then(|im| im.data.as_ref()) != Some(&self.pixels)
                && let Some(mut im) = images.get_mut(handle)
            {
                im.data.as_mut().unwrap().copy_from_slice(&self.pixels);
            }
            return;
        }
        let mut image = Image::new(
            Extent3d {
                width: width as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.pixels.clone(),
            TextureFormat::Rgba8UnormSrgb,
            default(),
        );
        image.sampler = bevy::image::ImageSampler::nearest();
        let handle = images.add(image);
        for &(index, offset) in &self.members {
            let slot = slots[index].as_mut().unwrap();
            slot.maps[0].as_mut().unwrap().output = Some(handle.clone());
            let centre = Vec2::new((offset as f32 + 0.5) / width as f32, 0.5);
            slot.gpu = Some((
                bevy::math::Affine2::from_cols(Vec2::ZERO, Vec2::ZERO, centre),
                None,
            ));
            slot.packed = true;
        }
        self.texture = Some(handle);
    }
}
#[derive(Default)]
pub struct Surfaces(
    Vec<Option<Slot>>,
    Vec<Option<Handle<Image>>>,
    Variants,
    Vec<Palette>,
);
impl Surfaces {
    /// A single unlit particle surface has its own seekable clock. Reuse
    /// the model renderer for mask composition, texture variants and UVs.
    fn particle(server: &AssetServer, b: Binding) -> Self {
        let mut surface = Self::load(server, vec![Some(b)]);
        if let Some(slot) = surface.0[0].as_mut() {
            slot.epoch = Some(0.);
            if slot.triggered {
                for map in slot.maps.iter_mut().flatten() {
                    map.plan.trigger_sequences(0.)
                }
            }
        }
        surface
    }
    // The same texture can feed both color and opacity. Change the input
    // before evaluation so nested combiners and UV motion keep their clock.
    fn particle_input(&mut self, index: usize, image: &Handle<Image>) {
        if let Some(slot) = self.0.first_mut().and_then(Option::as_mut)
            && let Some(map) = slot.maps[0].as_mut()
            && let Some(input) = map.inputs.get_mut(index)
            && *input != *image
        {
            *input = image.clone();
            map.output = None;
        }
    }
    fn particle_texture(&self, id: &str) -> Option<&Handle<Image>> {
        let map = self.0.first()?.as_ref()?.maps[0].as_ref()?;
        map.inputs.get(map.plan.ids.iter().position(|v| v == id)?)
    }
    fn particle_frame(
        &mut self,
        images: &mut Assets<Image>,
        seconds: f32,
    ) -> Option<(Handle<Image>, bevy::math::Affine2)> {
        self.update(images, seconds, Vec3::ZERO);
        let slot = self.0.first()?.as_ref()?;
        Some((
            slot.maps[0].as_ref()?.output.clone()?,
            slot.gpu.as_ref().map(|m| m.0).unwrap_or_default(),
        ))
    }
    // Retain only immutable, model-independent baked maps referenced by the next
    // model. A sampled map can switch between GPU UVs and baked pixels depending
    // on its neighbours, so never substitute its source for a baked image.
    fn reuse_static(
        &mut self,
        previous: &Self,
        images: &Assets<Image>,
        dirty: &std::collections::HashSet<AssetId<Image>>,
    ) {
        fn key(map: &Map) -> Option<Vec<u8>> {
            map.shared?;
            if map.plan.moving() || map.plan.sampler().is_some() {
                return None;
            }
            serde_json::to_vec(&(map.linear, map.coverage, &map.plan)).ok()
        }
        let mut cache = std::collections::HashMap::new();
        for map in previous
            .0
            .iter()
            .flatten()
            .filter(|s| s.composite.is_none())
            .flat_map(|s| s.maps.iter().flatten())
        {
            if let Some(handle) = &map.output
                && images.get(handle).is_some()
                && let Some(k) = key(map)
                && map
                    .inputs
                    .iter()
                    .all(|h| !dirty.contains(&h.id()) && images.get(h).is_some())
            {
                cache.insert(k, (&map.inputs, handle));
            }
        }
        if cache.is_empty() {
            return;
        }
        for map in self
            .0
            .iter_mut()
            .flatten()
            .flat_map(|s| s.maps.iter_mut().flatten())
        {
            if let Some(k) = key(map)
                && let Some((inputs, handle)) = cache.get(&k)
                && **inputs == map.inputs
            {
                map.output = Some((*handle).clone());
            }
        }
    }

    pub fn load(server: &AssetServer, bindings: Bindings) -> Self {
        Self::load_arrays(server, bindings, ArrayIndex::new(), &[])
    }
    fn load_arrays(
        server: &AssetServer,
        bindings: Bindings,
        arrays: ArrayIndex,
        bc: &[u32],
    ) -> Self {
        let mut s = Self::with_images(bindings, |id| {
            if let Some((page, _)) = arrays.get(id) {
                let ext = if bc.contains(page) { "l2bc" } else { "l2array" };
                return server.load(format!("textures/{page}.{ext}"));
            }
            server
                .load_builder()
                .with_settings(|s: &mut bevy::image::ImageLoaderSettings| {
                    s.sampler = repeat();
                })
                .load(format!("textures/{id}.png"))
        });
        s.2.1.packed = arrays;
        s
    }
    pub fn with_images(bindings: Bindings, resolve: impl Fn(&String) -> Handle<Image>) -> Self {
        let mut surfaces = Self(
            bindings
                .into_iter()
                .map(|b| {
                    b.map(|b| Slot {
                        packed: false,
                        shader_pan: false,
                        allow_mask: false,
                        mask_layers: None,
                        composite: None,
                        checked: false,
                        wireframe: b.wireframe,
                        gpu: None,
                        z_write: b.z_write,
                        z_test: b.z_test,
                        triggered: b.triggered,
                        glow: b.glow,

                        epoch: None,
                        reflection: None,
                        atlas: None,
                        eye: None,
                        channels: b.channels,
                        maps: [
                            Some(Map::new(
                                &resolve,
                                b.plan,
                                false,
                                matches!(b.mode.as_str(), "mask" | "blend" | "add"),
                            )),
                            b.normal.map(|p| Map::new(&resolve, p, true, false)),
                            b.specular.map(|p| Map::new(&resolve, p, false, false)),
                            b.mask.map(|p| Map::new(&resolve, p, true, false)),
                            b.emissive.map(|p| Map::new(&resolve, p, false, false)),
                        ],
                        mode: b.mode,
                        two_sided: b.two_sided,
                        cloth: b.cloth,
                        alpha_ref: b.alpha_ref,
                        power: b.power,
                        strength: b.strength,
                    })
                })
                .collect(),
            vec![],
            Variants::default(),
            vec![],
        );
        surfaces.group_outputs();
        surfaces
    }
    // Compare complete plans once, never per pixel or per frame. Atlas projections
    // and trigger clocks are specific to a slot and cannot share an output.
    fn group_outputs(&mut self) {
        let mut groups = std::collections::HashMap::new();
        for slot in self.0.iter_mut().flatten() {
            if slot.triggered
                || slot
                    .maps
                    .iter()
                    .flatten()
                    .any(|m| m.plan.environment() || m.plan.mixed() || m.plan.vertex())
            {
                continue;
            }
            let single = slot.maps[1..].iter().all(Option::is_none);
            for map in slot.maps.iter_mut().flatten() {
                if map.plan.direct() && !map.linear {
                    continue;
                }
                let Ok(key) = serde_json::to_vec(&(
                    single && map.plan.moving(),
                    map.linear,
                    map.coverage,
                    &map.plan,
                )) else {
                    continue;
                };
                let next = groups.len();
                map.shared = Some(*groups.entry(key).or_insert(next));
            }
        }
        self.1.resize(groups.len(), None);
        let mut offsets = std::collections::HashMap::new();
        for (i, slot) in self.0.iter().enumerate() {
            let Some(slot) = slot else { continue };
            let Some(map) = &slot.maps[0] else { continue };
            let Some(group) = map.shared else { continue };
            if !map.plan.uniform_color()
                || !map.plan.moving()
                || !map.inputs.is_empty()
                || slot.maps[1..].iter().any(Option::is_some)
            {
                continue;
            }
            let next = offsets.len();
            let offset = *offsets.entry(group).or_insert(next);
            let page = offset / 1024;
            if page == self.3.len() {
                self.3.push(Palette::default());
            }
            let palette = &mut self.3[page];
            if offset == next {
                palette.sources.push(i);
            }
            palette.members.push((i, offset % 1024));
        }
        self.3.retain(|p| p.sources.len() > 1);
    }
    pub fn enable_masks(&mut self) {
        for slot in self.0.iter_mut().flatten() {
            slot.allow_mask = matches!(
                slot.mode.as_str(),
                "opaque" | "mask" | "blend" | "add" | "multiply"
            ) && !slot.triggered
                && slot.glow.is_none()
                && slot.z_write != Some(false)
                && slot.z_test != Some(false)
                && slot.maps[1..].iter().all(Option::is_none)
                && slot.maps[0]
                    .as_ref()
                    .is_some_and(|m| m.plan.animated_mask());
        }
    }
    fn mask_layers(&self, i: usize, time: &Time) -> Option<MixInput> {
        let mut mix = self.0.get(i)?.as_ref()?.mask_layers.clone()?;
        mix.params.start = time.elapsed_secs_wrapped();
        Some(mix)
    }
    fn valid_arrays(&self, images: &Assets<Image>) -> bool {
        let index = &self.2.1.packed;
        if index.is_empty() {
            return true;
        }
        let mut maps = std::collections::BTreeMap::new();
        for slot in self.0.iter().flatten() {
            for map in slot.maps.iter().flatten() {
                for (id, handle) in map.plan.ids.iter().zip(&map.inputs) {
                    if index.contains_key(id) {
                        maps.insert(id, handle);
                    }
                }
            }
        }
        let mut layout = l2_material::arrays::Layout::default();
        let mut sizes = std::collections::BTreeMap::new();
        for (id, &addr) in index {
            let Some(img) = maps.get(id).and_then(|h| images.get(*h)) else {
                return false;
            };
            if layout.push(img.width(), img.height()) != Some(addr) {
                return false;
            }
            sizes.insert(addr.0, img.texture_descriptor.size.depth_or_array_layers);
        }
        layout
            .pages
            .iter()
            .enumerate()
            .all(|(i, page)| sizes.get(&(i as u32)) == Some(&page[2]))
    }
    pub fn ready(&self, server: &AssetServer) -> Option<bool> {
        let mut ready = true;
        for image in self
            .0
            .iter()
            .flatten()
            .flat_map(|s| s.maps.iter().flatten())
            .flat_map(|m| &m.inputs)
        {
            match server.load_state(image.id()) {
                LoadState::Failed(_) => return None,
                LoadState::Loaded => (),
                _ => ready = false,
            }
        }
        Some(ready)
    }

    pub fn prepare(
        &mut self,
        model: &GltfMesh,
        pose: Transform,
        meshes: &mut Assets<Mesh>,
    ) -> bool {
        let mut ok = true;
        for (slot, part) in self.0.iter_mut().zip(&model.primitives) {
            if let Some(s) = slot
                && s.maps
                    .iter()
                    .flatten()
                    .any(|m| m.plan.environment() || m.plan.mixed() || m.plan.vertex())
            {
                s.atlas = crate::atlas::Atlas::new(
                    &part.mesh,
                    pose,
                    meshes,
                    s.maps.iter().flatten().any(|m| m.plan.vertex()),
                );
                ok &= s.atlas.is_some();
            }
        }
        ok
    }
    pub fn update(&mut self, images: &mut Assets<Image>, time: f32, eye: Vec3) {
        self.update_view(images, time, eye, Quat::IDENTITY, false)
    }
    fn update_view(
        &mut self,
        images: &mut Assets<Image>,
        time: f32,
        eye: Vec3,
        view: Quat,
        progressive: bool,
    ) {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        self.1.fill(None);
        for palette in &mut self.3 {
            palette.update(&mut self.0, images, time);
        }
        for slot in self.0.iter_mut().flatten() {
            if slot.packed || slot.shader_pan || slot.mask_layers.is_some() {
                continue;
            }
            let elapsed = slot.epoch.map_or(0., |t| (time - t).max(0.));
            if !slot.allow_mask {
                slot.prepare_composite(images);
            }
            if slot.allow_mask
                && slot.composite.is_none()
                && slot.atlas.is_none()
                && let Some(mix) = slot.compile_mix(images, &mut self.2, [None; 3])
            {
                slot.mask_layers = Some(mix);
                continue;
            }
            let composite_clamp = slot
                .composite
                .as_ref()
                .and_then(|p| p.sampler())
                .map(|(_, c)| c);
            let atlas = slot.atlas.as_ref();
            // StandardMaterial applies one matrix to all maps. Independent layers
            // require the evaluator, otherwise send only six coefficients to Bevy.
            if atlas.is_none()
                && let Some(matrix) = slot.shared_matrix(images, time, elapsed)
            {
                slot.gpu.get_or_insert((matrix, None)).0 = matrix;
                for map in slot
                    .maps
                    .iter_mut()
                    .flatten()
                    .filter(|m| m.output.is_none())
                {
                    if let Some((source, clamp)) = map.source() {
                        map.output =
                            Some(self.2.get(images, source, clamp, map.linear, map.coverage));
                    }
                }
                if slot.composite.is_none() {
                    continue;
                }
            }
            let changed = slot.eye.replace((eye, view)) != Some((eye, view));
            for Map {
                shared,
                plan,
                inputs,
                output,
                linear,
                coverage,
            } in slot.maps.iter_mut().flatten()
            {
                if progressive
                    && output.is_some()
                    && atlas.is_some()
                    && projection::scheduled(
                        plan.environment(),
                        plan.moving(),
                        plan.uniform_color(),
                    )
                {
                    continue;
                }
                if output.is_some() && !plan.moving() && !(changed && plan.environment()) {
                    continue;
                }
                if atlas.is_none()
                    && plan.direct()
                    && let Some((index, clamp)) = plan.sampler()
                    && let Some(source) = inputs.get(index)
                    && images.get(source).is_some()
                {
                    *output = Some(self.2.get(images, source, clamp, *linear, *coverage));
                    continue;
                }
                if let Some(i) = *shared
                    && let Some(cached) = &self.1[i]
                {
                    if output.as_ref() != Some(cached) {
                        *output = Some(cached.clone());
                    }
                    continue;
                }
                let Some(src) = inputs
                    .iter()
                    .map(|key| {
                        let image = images.get(key)?;
                        Some(l2_material::surface::Pixels {
                            bytes: image.data.as_deref()?,
                            width: image.width() as usize,
                            height: image.height() as usize,
                        })
                    })
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                let (w, h) = if plan.fire() {
                    (256, 256)
                } else {
                    src.first().map_or((256, 256), |p| (p.width, p.height))
                };
                let (w, h) = output_size(w, h, plan.moving());
                let (w, h) = if plan.uniform_color() {
                    (1, 1)
                } else {
                    atlas.map_or((w, h), |a| (a.side, a.side))
                };
                let result = match atlas {
                    Some(a) => {
                        plan.project_at(&src, w, h, time, elapsed, |x, y| a.sample(x, y, eye, view))
                    }
                    None => plan.render_at(&src, w, h, time, elapsed),
                };
                let Some(bytes) = result else {
                    continue;
                };
                if let Some(handle) = output {
                    if let Some(mut image) = images.get_mut(&*handle) {
                        image.data = Some(bytes)
                    }
                } else {
                    let mut image = Image::new(
                        Extent3d {
                            width: w as u32,
                            height: h as u32,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        bytes,
                        if *linear {
                            TextureFormat::Rgba8Unorm
                        } else {
                            TextureFormat::Rgba8UnormSrgb
                        },
                        default(),
                    );
                    image.sampler = if let Some(clamp) = composite_clamp {
                        use bevy::image::*;
                        let ImageSampler::Descriptor(mut desc) = sampler(clamp) else {
                            unreachable!()
                        };
                        desc.anisotropy_clamp = 1;
                        desc.mag_filter = ImageFilterMode::Nearest;
                        desc.min_filter = ImageFilterMode::Nearest;
                        ImageSampler::Descriptor(desc)
                    } else {
                        sampler(plan.sampler().map_or([false; 2], |(_, c)| c))
                    };
                    if !plan.moving() && atlas.is_none() && composite_clamp.is_none() {
                        mip_chain(&mut image, *coverage);
                    }
                    *output = Some(images.add(image));
                }
                if let Some(i) = *shared {
                    self.1[i] = output.clone();
                }
            }
        }
    }
    pub fn material(
        &self,
        index: usize,
        handle: &mut Handle<Mesh>,
        meshes: &mut Assets<Mesh>,
    ) -> StandardMaterial {
        let Some(Some(slot)) = self.0.get(index) else {
            return clay();
        };
        if let Some(a) = &slot.atlas {
            *handle = a.mesh.clone();
        }
        let map = |i: usize| slot.maps[i].as_ref().and_then(|m| m.output.clone());
        use bevy::mesh::UvChannel;
        let has_uv1 = slot.atlas.is_none()
            && meshes
                .get(&*handle)
                .is_some_and(|m| m.contains_attribute(Mesh::ATTRIBUTE_UV_1));
        let channel = |i: usize| {
            if slot.channels[i] && has_uv1 {
                UvChannel::Uv1
            } else {
                UvChannel::Uv0
            }
        };
        let mut normal = map(1);
        if normal.is_some()
            && let Some(mesh) = meshes.get(&*handle)
            && (slot.channels[1] && has_uv1 || !mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT))
        {
            let mut copy = mesh.clone();
            let second = slot.channels[1] && has_uv1;
            if second {
                copy.insert_attribute(
                    Mesh::ATTRIBUTE_UV_0,
                    mesh.attribute(Mesh::ATTRIBUTE_UV_1).unwrap().clone(),
                );
            }
            let result = copy.generate_tangents();
            if second {
                copy.remove_attribute(Mesh::ATTRIBUTE_UV_0);
                if let Some(original) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
                    copy.insert_attribute(Mesh::ATTRIBUTE_UV_0, original.clone());
                }
            }
            if result.is_err()
                || !matches!(copy.attribute(Mesh::ATTRIBUTE_TANGENT),Some(VertexAttributeValues::Float32x4(v)) if v.iter().flatten().all(|x|x.is_finite()))
            {
                normal = None;
            } else {
                *handle = meshes.add(copy);
            }
        }
        if slot.wireframe
            && let Some(mesh) = meshes.get(&*handle).and_then(edge_mesh)
        {
            *handle = meshes.add(mesh);
        }
        let mask = map(3);
        let spec = map(2);
        let enabled = slot.reflection == Some(2)
            || spec.is_some()
            || mask.is_some()
            || slot.power.unwrap_or_default() > 0.
            || slot.strength.unwrap_or_default() > 0.;
        let (roughness, reflectance) = l2_material::surface::specular_params(
            slot.power.unwrap_or_default(),
            slot.strength.unwrap_or_default(),
            enabled,
            mask.is_some(),
        );
        StandardMaterial {
            uv_transform: slot.gpu.as_ref().map(|g| g.0).unwrap_or_default(),
            base_color_channel: channel(0),
            normal_map_channel: channel(1),
            specular_tint_channel: channel(2),
            specular_channel: channel(3),
            base_color_texture: map(0),
            normal_map_texture: normal,
            specular_texture: mask,
            specular_tint_texture: spec,
            emissive_channel: channel(4),
            emissive_texture: if slot.reflection == Some(4) {
                None
            } else {
                map(4).or_else(|| slot.glow.and_then(|_| map(0)))
            },
            emissive: slot
                .glow
                .map_or(LinearRgba::BLACK, |[r, g, b]| LinearRgba::rgb(r, g, b)),
            reflectance,
            alpha_mode: match slot.mode.as_str() {
                "mask" => AlphaMode::Mask(slot.alpha_ref.map_or(0.5, |v| v as f32 / 255.0)),
                "blend" => AlphaMode::Blend,
                "add" => AlphaMode::Add,
                "multiply" => AlphaMode::Multiply,
                _ => AlphaMode::Opaque,
            },
            perceptual_roughness: roughness,
            // Thin fabric scatters some incident light to the opposite side.
            // This preview coefficient does not affect alpha or the imported graph.
            diffuse_transmission: if slot.cloth { 0.22 } else { 0.0 },
            double_sided: slot.two_sided,
            cull_mode: if slot.two_sided {
                None
            } else {
                Some(bevy::render::render_resource::Face::Back)
            },
            ..default()
        }
    }
}

#[path = "animation.rs"]
mod animation;
type ClipSlots = std::collections::BTreeMap<(usize, usize), String>;
pub use l2_material::arrays::Index as ArrayIndex;
static NEXT: Mutex<
    Option<(
        String,
        Bindings,
        ClipSlots,
        ArrayIndex,
        Vec<u32>,
        Option<CharacterFrame>,
    )>,
> = Mutex::new(None);
static STATUS: AtomicU8 = AtomicU8::new(IDLE);

pub fn preview_model(id: &str, slots: &str, animations: &str) -> bool {
    preview_packed(id, slots, animations, ArrayIndex::new(), vec![])
}

/// Wardrobe frame in scene units. Radius zero hides the collision overlay.
#[derive(Clone, Copy)]
pub struct CharacterFrame {
    pub height: f32,
    pub radius: f32,
    pub half: f32,
}
impl CharacterFrame {
    fn valid(self) -> bool {
        [self.height, self.radius, self.half]
            .into_iter()
            .all(f32::is_finite)
            && self.height > 0.
            && self.half > 0.
            && self.radius >= 0.
            && self.radius <= self.half
            && self.height >= self.half * 2.
    }
}
pub fn preview_character(
    id: &str,
    slots: &str,
    animations: &str,
    height: f32,
    radius: f32,
    half: f32,
) -> bool {
    let frame = CharacterFrame {
        height: height / 100.,
        radius: radius / 100.,
        half: half / 100.,
    };
    frame.valid()
        && queue_preview(
            id,
            slots,
            animations,
            ArrayIndex::new(),
            vec![],
            Some(frame),
        )
}
pub fn preview_packed(
    id: &str,
    slots: &str,
    animations: &str,
    arrays: ArrayIndex,
    bc: Vec<u32>,
) -> bool {
    queue_preview(id, slots, animations, arrays, bc, None)
}
fn queue_preview(
    id: &str,
    slots: &str,
    animations: &str,
    arrays: ArrayIndex,
    bc: Vec<u32>,
    frame: Option<CharacterFrame>,
) -> bool {
    let Some(bindings) = parse_slots(slots) else {
        return false;
    };
    if id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return false;
    }
    let Ok(ids) = serde_json::from_str::<std::collections::HashMap<String, String>>(animations)
    else {
        return false;
    };
    let allowed = l2_material::arrays::candidates(&bindings);
    if arrays.iter().any(|(name, &(page, n))| {
        !allowed.contains(name)
            || ids.contains_key(name)
            || page as usize >= arrays.len()
            || n >= 64
    }) {
        return false;
    }
    let mut clips = ClipSlots::new();
    for (i, b) in bindings.iter().enumerate() {
        let Some(b) = b else { continue };
        for plan in b.plans() {
            for key in plan.ids.iter().filter(|k| ids.contains_key(*k)) {
                let single = plan
                    .sampler()
                    .is_some_and(|(j, _)| plan.ids.get(j) == Some(key))
                    && plan.linear_uv(0, [1, 1]).is_some();
                let mix = plan.linear_mix()
                    && b.normal.is_none()
                    && b.specular.is_none()
                    && b.emissive.is_none()
                    && b.mask.is_none()
                    && b.glow.is_none();
                if !std::ptr::eq(plan, &b.plan)
                    || b.triggered
                    || b.z_write == Some(false)
                    || b.z_test == Some(false)
                    || !(single || mix)
                {
                    error!("Unsupported animated material operation in slot {i}");
                    return false;
                }
                let rev = &ids[key];
                if rev.is_empty() || rev.len() > 64 || !rev.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return false;
                }
                if single {
                    clips.insert((i, 3), format!("{key}.{rev}"));
                } else if let Some((indices, modes)) = plan.mix_layout() {
                    for (layer, j) in indices.into_iter().enumerate() {
                        if layer == 2 && modes[3] & 2 != 0 {
                            break;
                        }
                        if plan.ids.get(j) == Some(key) {
                            clips.insert((i, layer), format!("{key}.{rev}"));
                        }
                    }
                }
            }
        }
    }
    NEXT.lock()
        .unwrap()
        .replace((id.to_owned(), bindings, clips, arrays, bc, frame));
    STATUS.store(
        if id.is_empty() { IDLE } else { LOADING },
        Ordering::Relaxed,
    );
    true
}

pub fn preview_status() -> u8 {
    STATUS.load(Ordering::Relaxed)
}

#[derive(Component)]
struct Part;
#[path = "motion.rs"]
mod motion;
pub use motion::{aerial_offset, crowd, sprites};
#[path = "vertex.rs"]
mod vertex;
pub use motion::{
    MotionAsset, MotionLoader, Rig, cloth_clip, cloth_control, cloth_pause, cloth_points,
    cloth_source, joint_lines, load_motion, motion_frame,
};
#[derive(Component)]
pub struct InspectionRoot(pub Vec<Handle<Mesh>>, pub Option<CharacterFrame>);
#[path = "collision_view.rs"]
mod collision_view;
pub use collision_view::{hide_geometry, show_collision};

#[derive(Resource, Default)]
struct Job(
    Option<Handle<GltfMesh>>,
    Surfaces,
    std::collections::BTreeMap<(usize, usize), Handle<animation::Animation>>,
    Option<CharacterFrame>,
);

pub fn install(app: &mut App) {
    install_masks(app);
    install_pan(app);
    animation::install(app);
    bevy::asset::embedded_asset!(app, "reflection.wesl");
    bevy::asset::embedded_asset!(app, "particle.wesl");
    app.add_plugins(MaterialPlugin::<Reflected>::default());
    app.add_plugins(MaterialPlugin::<SceneMaterial>::default())
        .add_message::<TriggerMaterial>()
        .init_resource::<Job>()
        .add_systems(
            Update,
            (
                select,
                display,
                motion::animate,
                vertex::animate,
                collision_view::sync,
            )
                .chain(),
        );
}

fn select(
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    mut commands: Commands,
    server: Res<AssetServer>,
    mut job: ResMut<Job>,
    parts: Query<Entity, With<InspectionRoot>>,
    images: Res<Assets<Image>>,
    mut events: MessageReader<AssetEvent<Image>>,
    mut sources: Local<std::collections::HashSet<AssetId<Image>>>,
    mut dirty: Local<std::collections::HashSet<AssetId<Image>>>,
) {
    for event in events.read() {
        if let AssetEvent::Modified { id } = event
            && sources.contains(id)
        {
            dirty.insert(*id);
        }
    }
    let Some((id, bindings, clips, arrays, bc, frame)) = NEXT.lock().unwrap().take() else {
        return;
    };
    motion::select(&id);
    for part in &parts {
        commands.entity(part).despawn();
    }
    let supported = device.is_some_and(|d| {
        d.features()
            .contains(bevy::render::settings::WgpuFeatures::TEXTURE_COMPRESSION_BC)
    });
    let mut next =
        Surfaces::load_arrays(&server, bindings, arrays, if supported { &bc } else { &[] });
    next.enable_masks();
    next.reuse_static(&job.1, &images, &dirty);
    dirty.clear();
    sources.clear();
    sources.extend(
        next.0
            .iter()
            .flatten()
            .flat_map(|s| s.maps.iter().flatten())
            .flat_map(|m| m.inputs.iter().map(|h| h.id())),
    );
    job.2 = clips
        .into_iter()
        .map(|(i, id)| (i, server.load(format!("textures/{id}.l2anim"))))
        .collect();
    job.1 = next;
    job.3 = frame;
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
    let translation = -center * scale;
    (scale.is_finite() && translation.is_finite())
        .then(|| Transform::from_translation(translation).with_scale(Vec3::splat(scale)))
}

#[derive(Message)]
pub struct TriggerMaterial(pub usize);
#[path = "projection.rs"]
mod projection;
use projection::ProjectionView;

fn display(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut job: ResMut<Job>,
    cameras: Query<(&Camera, &Transform), With<Camera3d>>,
    models: Res<Assets<GltfMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    (mut materials, mut reflected): (ResMut<Assets<SceneMaterial>>, ResMut<Assets<Reflected>>),
    mut masks: ResMut<Assets<MaskMaterial>>,
    mut pans: ResMut<Assets<PanMaterial>>,
    clock: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    time: Res<Time<Real>>,
    mut triggers: MessageReader<TriggerMaterial>,
    (mut last, mut projection): (Local<f32>, Local<ProjectionView>),
    mut start: Local<f32>,
    (clips, mut sequences): (
        Res<Assets<animation::Animation>>,
        ResMut<Assets<animation::Animated>>,
    ),
) {
    for event in triggers.read() {
        for (index, binding) in job.1.0.iter_mut().enumerate() {
            let Some(slot) = binding else { continue };
            if !slot.triggered || (event.0 != usize::MAX && index != event.0) {
                continue;
            }
            let t = time.elapsed_secs() - *start;
            slot.epoch = Some(t);
            for map in slot.maps.iter_mut().flatten() {
                map.plan.trigger_sequences(t);
            }
        }
    }
    let camera = cameras
        .iter()
        .find(|(c, _)| c.order == 0)
        .map_or_else(crate::camera_pose, |(_, t)| *t);
    let eye = camera.translation;
    let view = camera.rotation.inverse();
    let Some(handle) = &job.0 else {
        if matches!(STATUS.load(Ordering::Relaxed), READY | MISSING_UV | 5) {
            projection.advance(
                &job.1,
                &mut images,
                (eye, view),
                time.elapsed_secs() - *start,
            );
        }
        if matches!(STATUS.load(Ordering::Relaxed), READY | MISSING_UV | 5)
            && time.elapsed_secs() - *last >= 0.05
        {
            *last = time.elapsed_secs();
            job.1
                .update_view(&mut images, *last - *start, eye, view, true);
            for s in job.1.0.iter().flatten() {
                if let Some((uv, Some(h))) = &s.gpu
                    && materials.get(h).is_some_and(|m| m.base.uv_transform != *uv)
                    && let Some(mut m) = materials.get_mut(h)
                {
                    m.base.uv_transform = *uv;
                }
            }
        }
        return;
    };
    if matches!(server.load_state(handle.id()), LoadState::Failed(_)) {
        STATUS.store(FAILED, Ordering::Relaxed);
        *job = Job::default();
        return;
    }
    let Some(model) = models.get(handle) else {
        return;
    };
    for clip in job.2.values() {
        if matches!(server.load_state(clip.id()), LoadState::Failed(_)) {
            STATUS.store(FAILED, Ordering::Relaxed);
            *job = Job::default();
            return;
        }
        if !clips.contains(clip) {
            return;
        }
    }
    match job.1.ready(&server) {
        Some(false) => return,
        None => {
            STATUS.store(FAILED, Ordering::Relaxed);
            *job = Job::default();
            return;
        }
        _ => (),
    }
    if !job.1.valid_arrays(&images) {
        STATUS.store(FAILED, Ordering::Relaxed);
        *job = Job::default();
        return;
    }
    *start = time.elapsed_secs();
    *last = *start;

    let mut playback = vertex::Playback::load(model, *start);
    if let Some(transform) = job
        .3
        .and_then(|frame| fit(Vec3::ZERO, Vec3::Y * frame.height))
        .or_else(|| playback.as_ref().and_then(vertex::Playback::transform))
        .or_else(|| model_transform(model, &meshes))
    {
        let root = crate::placement::spawn(&mut commands, None, transform);
        commands.entity(root).insert(InspectionRoot(
            model.primitives.iter().map(|p| p.mesh.clone()).collect(),
            job.3,
        ));
        let mut reflections = job.1.reflections(&mut images);
        let mut status = if job.1.prepare(model, transform, &mut meshes) {
            READY
        } else {
            5
        };
        let Job(_, surfaces, handles, _) = &mut *job;
        for (index, slot) in surfaces.0.iter_mut().enumerate() {
            let frames = std::array::from_fn(|layer| {
                handles.get(&(index, layer)).and_then(|h| clips.get(h))
            });
            if frames.iter().all(Option::is_none) {
                continue;
            }
            let Some(slot) = slot else { continue };
            let Some(mix) = slot.compile_mix(&mut images, &mut surfaces.2, frames) else {
                STATUS.store(FAILED, Ordering::Relaxed);
                *job = Job::default();
                return;
            };
            slot.mask_layers = Some(mix);
        }
        *projection = ProjectionView::new((eye, view));
        job.1.update_view(&mut images, 0., eye, view, false);
        let mut pages = MixPages::default();
        for (index, part) in model.primitives.iter().enumerate() {
            if job
                .1
                .0
                .get(index)
                .and_then(Option::as_ref)
                .is_some_and(|s| s.channels.contains(&true))
                && meshes
                    .get(&part.mesh)
                    .is_none_or(|m| !m.contains_attribute(Mesh::ATTRIBUTE_UV_1))
            {
                status = MISSING_UV;
            }
            if job
                .1
                .0
                .get(index)
                .and_then(Option::as_ref)
                .is_some_and(|s| s.mode == "hidden")
            {
                continue;
            }
            let mut mesh = part.mesh.clone();
            let material = job.1.material(index, &mut mesh, &mut meshes);
            if let Some(p) = &mut playback {
                p.attach(&mut mesh, &mut meshes)
            }
            if let Some(extension) = reflections.get_mut(index).and_then(Option::take) {
                let handle = reflected.add(Reflected {
                    base: material,
                    extension,
                });
                commands.spawn((
                    Part,
                    ChildOf(root),
                    Mesh3d(mesh),
                    MeshMaterial3d(handle),
                    Transform::IDENTITY,
                ));
                continue;
            }
            if let Some(clip) = job.2.get(&(index, 3)).and_then(|h| clips.get(h)) {
                let slot = job.1.0[index].as_mut().unwrap();
                let plan = &slot.maps[0].as_ref().unwrap().plan;
                let handle = sequences.add(clip.bind(material, plan, &clock));
                slot.shader_pan = true;
                commands.spawn((
                    Part,
                    ChildOf(root),
                    Mesh3d(mesh),
                    MeshMaterial3d(handle),
                    Transform::IDENTITY,
                ));
                continue;
            }
            if let Some(binding) = pages.bind(&job.1, index, &clock, &mut masks, &material, false) {
                commands.spawn((
                    Part,
                    ChildOf(root),
                    Mesh3d(mesh),
                    binding,
                    Transform::IDENTITY,
                ));
                continue;
            }
            if let Some(Some(slot)) = job.1.0.get_mut(index)
                && !slot.triggered
                && slot.mode == "opaque"
                && !slot.channels[0]
                && slot.gpu.is_some()
                && slot.z_test != Some(false)
                && slot.z_write != Some(false)
                && slot.maps[1..].iter().all(Option::is_none)
                && let Some(speed) = slot.maps[0].as_ref().and_then(|m| m.plan.continuous_pan())
            {
                let handle = pans.add(pan_material(material, speed, &clock));
                slot.shader_pan = true;
                commands.spawn((
                    Part,
                    ChildOf(root),
                    Mesh3d(mesh),
                    MeshMaterial3d(handle),
                    Transform::IDENTITY,
                ));
                continue;
            }
            let extension = job
                .1
                .0
                .get(index)
                .and_then(Option::as_ref)
                .map(|s| Depth {
                    write: s.z_write,
                    test: s.z_test,
                })
                .unwrap_or_default();
            let handle = materials.add(SceneMaterial {
                base: material,
                extension,
            });
            if let Some(Some(slot)) = job.1.0.get_mut(index)
                && let Some(g) = &mut slot.gpu
            {
                g.1 = Some(handle.clone())
            }
            commands.spawn((
                Part,
                ChildOf(root),
                Mesh3d(mesh),
                MeshMaterial3d(handle),
                Transform::IDENTITY,
            ));
        }
        if let Some(p) = playback {
            commands.entity(root).insert(p);
        }
        STATUS.store(status, Ordering::Relaxed);
    } else {
        STATUS.store(FAILED, Ordering::Relaxed);
        *job = Job::default();
        return;
    }
    job.release_staging();
}
impl Job {
    fn release_staging(&mut self) {
        self.0 = None;
        self.2.clear();
        let Surfaces(slots, outputs, variants, _) = &mut self.1;
        // Only the rendered material keeps these GPU pages alive. CPU evaluators
        // and palettes still need their inputs for subsequent updates.
        for slot in slots {
            if slot
                .as_ref()
                .is_some_and(|s| !s.packed && (s.mask_layers.is_some() || s.shader_pan))
            {
                *slot = None
            }
        }
        outputs.fill(None);
        variants.1 = default();
        variants.2 = None;
    }
}

pub fn clay() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb_u8(176, 202, 221),
        perceptual_roughness: 0.8,
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

// Line topology works without the optional GPU polygon-mode feature.
fn edge_mesh(mesh: &Mesh) -> Option<Mesh> {
    use bevy::mesh::{Indices, PrimitiveTopology};
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    let indices = mesh
        .indices()
        .map(|i| i.iter().collect::<Vec<_>>())
        .unwrap_or_else(|| (0..mesh.count_vertices()).collect());
    let mut edges = std::collections::HashSet::new();
    let mut lines = Vec::new();
    for t in indices.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if a != b && edges.insert((a.min(b), a.max(b))) {
                lines.extend([a as u32, b as u32]);
            }
        }
    }
    let mut out = Mesh::new(PrimitiveTopology::LineList, mesh.asset_usage);
    for (attr, data) in mesh.attributes() {
        out.insert_attribute(attr.clone(), data.clone());
    }
    out.insert_indices(Indices::U32(lines));
    Some(out)
}

pub fn model_transform(model: &GltfMesh, meshes: &Assets<Mesh>) -> Option<Transform> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for part in &model.primitives {
        let mesh = meshes.get(&part.mesh)?;
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            return None;
        };
        for &p in positions {
            min = min.min(Vec3::from_array(p));
            max = max.max(Vec3::from_array(p));
        }
    }
    fit(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wireframe_keeps_attributes_and_one_shared_edge() {
        use bevy::mesh::{Indices, PrimitiveTopology};
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0f32; 3]; 4]);
        mesh.insert_indices(Indices::U32(vec![0, 1, 2, 2, 1, 3]));
        let edges = edge_mesh(&mesh).unwrap();
        assert_eq!(edges.primitive_topology(), PrimitiveTopology::LineList);
        assert_eq!(edges.count_vertices(), 4);
        assert_eq!(edges.indices().unwrap().len(), 10);
        assert_eq!(mesh.indices().unwrap().len(), 6);
    }
    #[test]
    fn layered_motion_matches_cpu_and_keeps_texture() {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        use l2_material::surface::{Pixels, Plan};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        let server = app.world().resource::<AssetServer>();
        let mut images = Assets::<Image>::default();
        let bytes: Vec<Vec<u8>> = (0..3)
            .map(|i| (0..32).map(|j| ((j * 53 + i * 29) % 256) as u8).collect())
            .collect();
        let inputs: Vec<_> = bytes
            .iter()
            .map(|b| {
                images.add(Image::new(
                    Extent3d {
                        width: 4,
                        height: 2,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    b.clone(),
                    TextureFormat::Rgba8UnormSrgb,
                    default(),
                ))
            })
            .collect();
        let pixels: Vec<_> = bytes
            .iter()
            .map(|b| Pixels {
                bytes: b,
                width: 4,
                height: 2,
            })
            .collect();
        for synchronized in [true, false] {
            let map = |index, speed| serde_json::json!({"op":"map","index":index,"clamp":[false,true],"uv":[{"type":"pan","speed":[speed,-0.5]}]});
            let mut json = serde_json::json!({"ids":[],"ops":[map(0,0.25),map(1,0.25),map(2,if synchronized{0.25}else{0.5}),
            {"op":"mix","a":0,"b":1,"mask":2,"gain":1,"invert":false,"rgb":5,"alpha":4}]});
            let binding = serde_json::from_value(
                serde_json::json!({"mode":"opaque","twoSided":true,"plan":json}),
            )
            .unwrap();
            let mut surfaces = Surfaces::load(server, vec![Some(binding)]);
            json["ids"] =
                serde_json::json!((0..3).map(|i| format!("tex-{i:032x}")).collect::<Vec<_>>());
            let reference: Plan = serde_json::from_value(json).unwrap();
            let base = surfaces.0[0].as_mut().unwrap().maps[0].as_mut().unwrap();
            base.inputs = inputs.clone();
            base.plan.ids = reference.ids.clone();
            let mut first = None;
            for t in [0., 1., 2.5, 4.] {
                surfaces.update(&mut images, t, Vec3::ZERO);
                let slot = surfaces.0[0].as_ref().unwrap();
                assert_eq!(slot.gpu.is_some(), synchronized);
                let handle = slot.maps[0].as_ref().unwrap().output.as_ref().unwrap();
                let data = images.get(handle).unwrap().data.as_ref().unwrap();
                let expected = reference.render(&pixels, 4, 2, t).unwrap();
                if !synchronized {
                    assert_eq!(data, &expected);
                    continue;
                }
                assert_eq!(
                    first.get_or_insert((handle.id(), data.clone())),
                    &(handle.id(), data.clone())
                );
                let matrix = slot.gpu.as_ref().unwrap().0;
                for i in 0..8 {
                    let uv = matrix.transform_point2(
                        Vec2::new((i % 4) as f32 + 0.5, (i / 4) as f32 + 0.5) / Vec2::new(4., 2.),
                    );
                    let x = (uv.x.rem_euclid(1.) * 4.) as usize;
                    let y = ((uv.y.clamp(0., 1.) * 2.) as usize).min(1);
                    let j = 4 * (4 * y + x);
                    assert_eq!(&data[j..j + 4], &expected[4 * i..4 * i + 4]);
                }
            }
        }
    }
    #[test]
    fn only_cloth_transmits_diffuse_light_without_changing_alpha() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        let server = app.world().resource::<AssetServer>();
        let plan = serde_json::json!({"ids":[],"ops":[{"op":"map","index":0,"clamp":[true,false],"uv":[]}]});
        let mut binding =
            serde_json::json!({"mode":"mask","twoSided":true,"alphaRef":128,"plan":plan});
        let solid = serde_json::from_value(binding.clone()).unwrap();
        binding["cloth"] = true.into();
        let cloth = serde_json::from_value(binding).unwrap();
        let surfaces = Surfaces::load(server, vec![Some(solid), Some(cloth)]);
        let material =
            |slot| surfaces.material(slot, &mut Handle::default(), &mut Assets::default());
        let (solid, cloth) = (material(0), material(1));
        assert_eq!(solid.diffuse_transmission, 0.);
        assert!(cloth.diffuse_transmission > 0. && cloth.diffuse_transmission < 0.5);
        assert_eq!(cloth.alpha_mode, solid.alpha_mode);
        assert_eq!(cloth.emissive, solid.emissive);
        assert!(cloth.double_sided && cloth.cull_mode.is_none());
    }
    #[test]
    fn particle_surface_uses_mask_alpha_and_replays_uv_on_seek() {
        let mut images = Assets::<Image>::default();
        let handles = [[255, 0, 0, 255], [10, 20, 30, 83]].map(|pixel| {
            let mut im = Image::default();
            im.data = Some(pixel.to_vec());
            images.add(im)
        });
        let keys = [format!("tex-{:032x}", 1), format!("tex-{:032x}", 2)];
        let map = |index| serde_json::json!({"op":"map","index":index,"uv":[{"type":"pan","speed":[0.25,0.]}]});
        let binding:Binding=serde_json::from_value(serde_json::json!({"plan":{"ids":keys,"ops":[map(0),map(1),{"op":"mix","a":0,"b":1,"rgb":0,"alpha":4,"gain":1,"invert":false}]},"mode":"blend","twoSided":true})).unwrap();
        assert!(binding.valid());
        let mut s = Surfaces::with_images(vec![Some(binding)], |k| {
            handles[usize::from(k == &keys[1])].clone()
        });
        let (h, a) = s.particle_frame(&mut images, 0.).unwrap();
        let (h2, b) = s.particle_frame(&mut images, 1.).unwrap();
        assert_eq!(h, h2);
        assert_eq!(images.get(&h).unwrap().data.as_ref().unwrap()[3], 83);
        assert_ne!(a, b);
        assert_eq!(s.particle_frame(&mut images, 0.).unwrap().1, a);
        let mut im = Image::default();
        im.data = Some(vec![0, 255, 0, 255]);
        let alternate = images.add(im);
        for (input, channel) in [(&alternate, 1), (&handles[0], 0)] {
            s.particle_input(0, input);
            let (out, uv) = s.particle_frame(&mut images, 0.).unwrap();
            let rgba = images.get(&out).unwrap().data.as_ref().unwrap();
            assert_eq!(rgba[channel], 255);
            assert_eq!(rgba[3], 83);
            assert_eq!(uv, a);
        }
    }
    #[test]
    fn gpu_uv_reuses_variants_without_changing_source() {
        use bevy::render::render_resource::TextureFormat;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        let server = app.world().resource::<AssetServer>();
        let plan = serde_json::json!({"ids":[],"ops":[{"op":"map","index":0,"clamp":[true,false],"uv":[{"type":"pan","speed":[0.25,0]}]}]});
        let binding=serde_json::from_value(serde_json::json!({"mode":"opaque","twoSided":true,"plan":plan,"normal":plan,"emissive":plan})).unwrap();
        let mut surfaces = Surfaces::load(server, vec![Some(binding)]);
        let mut images = Assets::<Image>::default();
        let source = images.add(Image::default());
        let original = images.get(&source).unwrap().texture_descriptor.format;
        for m in surfaces.0[0].as_mut().unwrap().maps.iter_mut().flatten() {
            m.inputs.push(source.clone());
        }
        let mut matrices = vec![];
        for t in [0., 1.] {
            surfaces.update(&mut images, t, Vec3::ZERO);
            let slot = surfaces.0[0].as_ref().unwrap();
            matrices.push(slot.gpu.as_ref().unwrap().0);
            let out = |i: usize| slot.maps[i].as_ref().unwrap().output.as_ref().unwrap();
            assert_eq!(out(0), out(4));
            assert_ne!(out(0), &source);
            assert_ne!(out(0), out(1));
            assert_eq!(
                images.get(out(1)).unwrap().texture_descriptor.format,
                TextureFormat::Rgba8Unorm
            );
            assert_eq!(
                images.get(&source).unwrap().texture_descriptor.format,
                original
            );
            assert_eq!(images.len(), 3);
        }
        assert_ne!(matrices[0], matrices[1]);
    }
    #[test]
    #[ignore = "manual CPU load test, no GPU or window"]
    fn distinct_animated_surfaces() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        let server = app.world().resource::<AssetServer>();
        let mut bindings = Vec::new();
        for i in 0..300 {
            let value = serde_json::json!({"mode":"opaque","twoSided":true,
              "plan":{"ids":[],"ops":[{"op":"color","a":[0,0,0,255],"b":[255,255,255,255],
               "period":2.0,"phase":i as f32/300.0,"sine":false}]}
            });
            bindings.push(Some(serde_json::from_value(value).unwrap()));
        }
        let mut surfaces = Surfaces::load(server, bindings);
        let mut images = Assets::<Image>::default();
        for t in [0., 0.25, 0.5] {
            let start = std::time::Instant::now();
            surfaces.update(&mut images, t, Vec3::ZERO);
            let elapsed = start.elapsed();
            let bytes = images
                .iter()
                .map(|(_, v)| v.data.as_ref().map_or(0, Vec::len))
                .sum::<usize>();
            println!(
                "300 slots at {t}: {elapsed:?}, {bytes} bytes, {} outputs",
                images.len()
            );
            assert_eq!(images.len(), 1);
            assert_eq!(bytes, 1200);
            let pixels = images.iter().next().unwrap().1.data.as_ref().unwrap();
            for (slot, rgba) in surfaces.0.iter().zip(pixels.chunks_exact(4)) {
                let plan = &slot.as_ref().unwrap().maps[0].as_ref().unwrap().plan;
                assert_eq!(rgba, plan.render(&[], 1, 1, t).unwrap());
            }
        }
    }
    #[test]
    fn static_cache_between_models_respects_plan_and_clock() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        let server = app.world().resource::<AssetServer>();
        let mut images = Assets::<Image>::default();
        let model = |value: u8, triggered: bool| {
            let binding = serde_json::json!({
              "mode":"opaque","twoSided":true,"triggered":triggered,
              "plan":{"ids":[],"ops":[{"op":"color","a":[value,0,0,255],"b":[value,0,0,255],"period":0.0,"phase":0.0,"sine":false}]}
            });
            Surfaces::load(server, vec![Some(serde_json::from_value(binding).unwrap())])
        };
        let mut first = model(4, false);
        first.update(&mut images, 0., Vec3::ZERO);
        assert_eq!(images.len(), 1);
        for (color, triggered, count) in [(4, false, 1), (3, false, 2), (4, true, 3)] {
            let mut next = model(color, triggered);
            next.reuse_static(&first, &images, &Default::default());
            next.update(&mut images, 0., Vec3::ZERO);
            assert_eq!(images.len(), count);
        }
    }
    #[test]
    fn shared_animated_outputs_are_isolated_by_plan_and_trigger() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        let server = app.world().resource::<AssetServer>();
        let mut bindings = Vec::new();
        for i in 0..300 {
            let value = serde_json::json!({
              "mode":"opaque","twoSided":true,"triggered":i==299,
              "plan":{"ids":[],"ops":[{"op":"color","a":[0,0,0,255],"b":[255,255,255,255],
               "period":2.0,"phase":if i==298{0.25}else{0.0},"sine":false}]}
            });
            bindings.push(Some(serde_json::from_value(value).unwrap()));
        }
        let mut surfaces = Surfaces::load(server, bindings);
        let mut images = Assets::<Image>::default();
        for time in [0., 0.5] {
            surfaces.update(&mut images, time, Vec3::ZERO);
            let output = |i: usize| {
                surfaces.0[i].as_ref().unwrap().maps[0]
                    .as_ref()
                    .unwrap()
                    .output
                    .as_ref()
                    .unwrap()
                    .id()
            };
            assert_eq!(images.len(), 2);
            let texture = images.get(output(0)).unwrap();
            assert_eq!(texture.width(), 2);
            for (i, x) in [(0, 0.25), (297, 0.25), (298, 0.75)] {
                let slot = surfaces.0[i].as_ref().unwrap();
                let uv = slot
                    .gpu
                    .as_ref()
                    .unwrap()
                    .0
                    .transform_point2(Vec2::new(-2., 3.));
                assert_eq!(uv, Vec2::new(x, 0.5));
                let expected = slot.maps[0]
                    .as_ref()
                    .unwrap()
                    .plan
                    .render(&[], 1, 1, time)
                    .unwrap();
                let start = (x * 2.) as usize * 4;
                assert_eq!(
                    &texture.data.as_ref().unwrap()[start..start + 4],
                    expected.as_slice()
                );
            }
            assert_eq!(output(0), output(297));
            assert_eq!(output(0), output(298));
            assert_ne!(output(0), output(299));
            let pixel = images.get(output(0)).unwrap().data.as_ref().unwrap()[0];
            if time == 0. {
                assert_eq!(pixel, 0)
            } else {
                assert!(pixel > 0);
            }
        }
    }
    #[test]
    fn display_transform_preserves_proportions_and_centers_off_axis_bounds() {
        let pose = fit(Vec3::new(4., -5., -3.), Vec3::new(6., -3., 1.)).unwrap();
        assert_eq!(pose.scale, Vec3::splat(0.6));
        assert!(
            pose.transform_point(Vec3::new(5., -5., -1.))
                .abs_diff_eq(Vec3::new(0., -0.6, 0.), 0.0001)
        );
        assert!(fit(Vec3::ZERO, Vec3::ZERO).is_none());
        assert!(!preview_model("../models/other", "[]", "{}"));
    }
}

/// The editor presents only completed previews, including partial UV/projection modes.
pub fn preview_visible() -> bool {
    sprites::is_open() || matches!(preview_status(), READY | MISSING_UV | 5)
}

static SAMPLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static COUNTS: Mutex<[u32; 6]> = Mutex::new([0; 6]);

/// Only installed by the editor. No asset iteration while diagnostics are idle.
pub fn inspection_metrics(app: &mut App) {
    crowd::install(app);
    sprites::install(app);
    app.add_systems(
        Last,
        count_assets.run_if(|| SAMPLE.swap(false, Ordering::Relaxed)),
    );
}

pub fn request_counts() {
    SAMPLE.store(true, Ordering::Relaxed);
}

pub fn inspection_counts() -> [u32; 6] {
    *COUNTS.lock().unwrap()
}

fn count_assets(
    parts: Query<(), With<Part>>,
    models: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
    images: Res<Assets<Image>>,
    materials: Res<Assets<SceneMaterial>>,
    masks: Res<Assets<MaskMaterial>>,
    pans: Res<Assets<PanMaterial>>,
    sequences: Res<Assets<animation::Animated>>,
) {
    *COUNTS.lock().unwrap() = [
        parts.iter().count(),
        models.len(),
        meshes.len(),
        images.len(),
        materials.len() + masks.len() + pans.len() + sequences.len(),
        images
            .iter()
            .filter_map(|(_, im)| im.data.as_ref())
            .map(|d| d.len())
            .sum::<usize>()
            / 1024,
    ]
    .map(|v| v as u32);
}

fn mip_chain(im: &mut Image, coverage: bool) {
    use bevy::render::render_resource::TextureFormat;
    let (w, h) = (im.width(), im.height());
    let desc = &im.texture_descriptor;
    if desc.mip_level_count != 1
        || desc.size.depth_or_array_layers != 1
        || !matches!(
            desc.format,
            TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
        )
    {
        return;
    }
    let Some(len) = l2_material::arrays::length(w, h, 1) else {
        return;
    };
    let Some(data) = im
        .data
        .as_mut()
        .filter(|v| v.len() == w as usize * h as usize * 4)
    else {
        return;
    };
    let srgb = desc.format == TextureFormat::Rgba8UnormSrgb;
    let lut = LINEAR.get_or_init(|| {
        std::array::from_fn(|i| {
            let x = i as f32 / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    let (mut w, mut h) = (w as usize, h as usize);
    data.reserve(len - data.len());
    let mut start = 0;
    while w > 1 || h > 1 {
        let end = data.len();
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        for y in 0..nh {
            for x in 0..nw {
                let mut rgb = [0f32; 3];
                let mut alpha = 0.;
                let mut count = 0.;
                for j in y * h / nh..(y + 1) * h / nh {
                    for i in x * w / nw..(x + 1) * w / nw {
                        let at = start + (j * w + i) * 4;
                        let a = data[at + 3] as f32;
                        alpha += a;
                        count += 1.;
                        for k in 0..3 {
                            let v = data[at + k];
                            rgb[k] += if srgb {
                                lut[v as usize] * if coverage { a } else { 1. }
                            } else {
                                v as f32
                            };
                        }
                    }
                }
                for value in rgb {
                    data.push(if srgb {
                        let v = value / if coverage { alpha.max(1.) } else { count };
                        lut.partition_point(|p| *p < v).min(255) as u8
                    } else {
                        (value / count).round() as u8
                    })
                }
                data.push((alpha / count).round() as u8);
            }
        }
        start = end;
        w = nw;
        h = nh;
    }
    im.texture_descriptor.mip_level_count = l2_material::arrays::levels(im.width(), im.height());
}
static LINEAR: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
#[test]
fn odd_mips_include_edges() {
    use bevy::render::render_resource::*;
    let mut im = Image::new(
        Extent3d {
            width: 3,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0, 0, 0, 0, 0, 0, 0, 0, 255, 99, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        default(),
    );
    mip_chain(&mut im, true);
    mip_chain(&mut im, true);
    assert_eq!(im.texture_descriptor.mip_level_count, 2);
    assert_eq!(&im.data.unwrap()[12..], &[255, 99, 0, 85]);
}

#[test]
fn opaque_specular_alpha_preserves_diffuse_color() {
    use bevy::render::render_resource::*;
    let mut im = Image::new(
        Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![200, 80, 60, 0, 200, 80, 60, 0],
        TextureFormat::Rgba8UnormSrgb,
        default(),
    );
    mip_chain(&mut im, false);
    assert_eq!(&im.data.unwrap()[8..], &[200, 80, 60, 0]);
}
