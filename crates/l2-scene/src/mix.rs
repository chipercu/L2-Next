use super::*;

impl Slot {
    pub(super) fn compile_mix(
        &self,
        images: &mut Assets<Image>,
        variants: &mut Variants,
        clips: [Option<&animation::Animation>; 3],
    ) -> Option<MixInput> {
        let map = self.maps[0].as_ref()?;
        let (indices, modes) = map.plan.mix_layout()?;
        let mut rows = [Vec4::ZERO; 6];
        let mut timing = [Vec4::ZERO; 3];
        let mut sequence = Vec::new();
        let mut layers: [Handle<Image>; 3] = default();
        let mut selection = 0u32;
        let mut size = IVec2::ZERO;
        for (i, index) in indices.into_iter().enumerate() {
            if i == 2 && modes[3] & 2 != 0 {
                layers[2] = layers[0].clone();
                break;
            }
            let src = map.inputs.get(index)?;
            let (width, height);
            if let Some(clip) = clips[i] {
                let im = images.get(&clip.layers)?;
                (width, height) = (im.width(), im.height());
                layers[i] = clip.layers.clone();
                timing[i] = clip.timing;
                let order = images.get(&clip.order)?.data.as_deref()?;
                if sequence.is_empty() {
                    sequence.resize(64 * 64 * 4, 0);
                }
                for (dst, frame) in sequence.chunks_exact_mut(4).zip(order.chunks_exact(4)) {
                    dst[i] = frame[0]
                }
            } else {
                let im = images.get(src)?;
                if !variants.1.packed.contains_key(map.plan.ids.get(index)?)
                    && !matches!(
                        im.texture_descriptor.format,
                        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
                    )
                {
                    return None;
                }
                (width, height) = (im.width(), im.height());
                let (handle, layer) = variants.1.resolve(images, src, map.plan.ids.get(index)?)?;
                layers[i] = handle;
                selection |= layer << (8 * (i + 1));
            }
            let [x, y] = map.plan.linear_uv(i, [width, height])?;
            rows[i * 2] = Vec4::from_array(x);
            rows[i * 2 + 1] = Vec4::from_array(y);
            if i == 0 {
                let (w, h) = output_size(width as usize, height as usize, true);
                size = IVec2::new(w as i32, h as i32);
            }
        }
        let order_image = |bytes: Vec<u8>, side| {
            Image::new(
                Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                bytes,
                TextureFormat::Rgba8Uint,
                default(),
            )
        };
        let order = if sequence.is_empty() {
            variants
                .2
                .get_or_insert_with(|| images.add(order_image(vec![0; 4], 1)))
                .clone()
        } else {
            images.add(order_image(sequence, 64))
        };
        let [base, layer, mask] = layers;
        Some(MixInput {
            selection,
            base,
            layer,
            mask,
            order,
            params: MixParams {
                rows,
                timing,
                modes: UVec4::from_array(modes),
                size,
                start: 0.,
                channel: self.channels[0] as u32,
            },
        })
    }
}

#[derive(Clone, Debug)]
pub(super) struct MixInput {
    selection: u32,
    base: Handle<Image>,
    layer: Handle<Image>,
    mask: Handle<Image>,
    order: Handle<Image>,
    pub(super) params: MixParams,
}

/// A page is scoped to one scene build. MeshTag selects a row, even after visibility sorting.
#[derive(Default)]
pub struct MixPages(Vec<(Handle<MaskMaterial>, usize)>);

impl MixPages {
    /// Use the StandardMaterial produced by Surfaces::material for this slot.
    pub fn bind(
        &mut self,
        s: &Surfaces,
        index: usize,
        time: &Time,
        assets: &mut Assets<MaskMaterial>,
        base: &StandardMaterial,
        unlit: bool,
    ) -> Option<(MeshMaterial3d<MaskMaterial>, bevy::mesh::MeshTag)> {
        let input = s.mask_layers(index, time)?;
        let mut base = base.clone();
        base.base_color_texture = None;
        base.unlit = unlit;
        Some(self.allocate(input, assets, base))
    }
    fn allocate(
        &mut self,
        mut input: MixInput,
        assets: &mut Assets<MaskMaterial>,
        base: StandardMaterial,
    ) -> (MeshMaterial3d<MaskMaterial>, bevy::mesh::MeshTag) {
        use bevy::mesh::MeshTag;
        // Keep uniform branches and texture addressing independent of the instance index.
        let p = &mut input.params;
        let speeds = p.rows.map(|row| row.z);
        let instance = MixMotion {
            ab: Vec4::new(speeds[0], speeds[1], speeds[2], speeds[3]),
            mask: Vec2::new(speeds[4], speeds[5]),
            start: p.start,
            selection: input.selection | (p.modes.w & 1),
        };
        for row in &mut p.rows {
            row.z = 0.;
        }
        p.start = 0.;
        p.modes.w &= !1;
        for (handle, count) in self.0.iter_mut().rev() {
            if *count == 64 {
                continue;
            }
            let Some(m) = assets.get(handle.id()) else {
                continue;
            };
            let a = &m.extension;
            let b = &m.base;
            // Compare all non-default state supplied by Surfaces. Per-row UV and timing are independent.
            if a.params == input.params
                && a.base == input.base
                && a.layer == input.layer
                && a.mask == input.mask
                && a.order == input.order
                && b.unlit == base.unlit
                && b.double_sided == base.double_sided
                && b.diffuse_transmission == base.diffuse_transmission
                && b.cull_mode == base.cull_mode
                && b.alpha_mode == base.alpha_mode
                && b.uv_transform == base.uv_transform
                && b.base_color_channel == base.base_color_channel
                && b.normal_map_channel == base.normal_map_channel
                && b.normal_map_texture == base.normal_map_texture
                && b.specular_channel == base.specular_channel
                && b.specular_texture == base.specular_texture
                && b.specular_tint_channel == base.specular_tint_channel
                && b.specular_tint_texture == base.specular_tint_texture
                && b.emissive_channel == base.emissive_channel
                && b.emissive_texture == base.emissive_texture
                && b.emissive == base.emissive
                && b.reflectance == base.reflectance
                && b.perceptual_roughness == base.perceptual_roughness
            {
                let tag = MeshTag::new(*count as u32);
                assets.get_mut(handle.id()).unwrap().extension.motion[*count] = instance;
                *count += 1;
                return (MeshMaterial3d(handle.clone()), tag);
            }
        }
        let mut motion = [MixMotion::default(); 64];
        motion[0] = instance;
        let handle = assets.add(MaskMaterial {
            base,
            extension: MaskLayers {
                base: input.base,
                layer: input.layer,
                mask: input.mask,
                order: input.order,
                params: input.params,
                motion,
            },
        });
        self.0.push((handle.clone(), 1));
        (MeshMaterial3d(handle), MeshTag::new(0))
    }
}

#[test]
fn page_preserves_motion_and_separates_incompatible_draws() {
    let mut pages = MixPages::default();
    let mut assets = Assets::default();
    let mut images = Assets::<Image>::default();
    let different = images.add(Image::default());
    let input = |speed| {
        let mut params = MixParams::default();
        params.rows[0].z = speed;
        MixInput {
            selection: 0,
            base: default(),
            layer: default(),
            mask: default(),
            order: default(),
            params,
        }
    };
    let mut handles = Vec::new();
    for i in 0..129 {
        let (material, tag) = pages.allocate(input(i as f32), &mut assets, default());
        assert_eq!(tag.value, i % 64);
        handles.push(material.0);
    }
    assert_eq!(assets.len(), 3);
    for (i, h) in handles.iter().enumerate() {
        assert_eq!(h, &handles[i / 64 * 64]);
        assert_eq!(
            assets.get(h).unwrap().extension.motion[i % 64].ab.x,
            i as f32
        );
    }
    let mut other = input(0.);
    other.mask = different;
    pages.allocate(other, &mut assets, default());
    pages.allocate(
        input(0.),
        &mut assets,
        StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            ..default()
        },
    );
    assert_eq!(assets.len(), 5);
}

use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use l2_material::arrays;

fn image(w: u32, h: u32, n: u32, data: Vec<u8>) -> Image {
    let mut im = Image::new_uninit(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: n,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        default(),
    );
    im.data = Some(data);
    im.texture_descriptor.mip_level_count = arrays::levels(w, h);
    im.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    im
}
#[derive(Default, TypePath)]
pub(super) struct Loader;
impl AssetLoader for Loader {
    type Asset = Image;
    type Settings = ();
    type Error = std::io::Error;
    fn extensions(&self) -> &[&str] {
        &["l2array", "l2bc"]
    }
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        ctx: &mut LoadContext<'_>,
    ) -> std::io::Result<Image> {
        let mut data = vec![];
        reader.read_to_end(&mut data).await?;
        let bc = ctx
            .path()
            .path()
            .extension()
            .is_some_and(|ext| ext == "l2bc");
        let ([w, h, n], pixels) = arrays::decode_page(&data, bc)
            .ok_or_else(|| std::io::Error::other("Invalid texture array"))?;
        let mut page = image(w, h, n, pixels);
        if bc {
            page.texture_descriptor.format = TextureFormat::Bc3RgbaUnorm;
        }
        page.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
        Ok(page)
    }
}

#[derive(Default)]
pub(super) struct Maps {
    pub(super) packed: ArrayIndex,
    layout: arrays::Layout,
    pages: Vec<Handle<Image>>,
    loaded: std::collections::HashMap<AssetId<Image>, (u32, u32)>,
}
impl Maps {
    fn resolve(
        &mut self,
        images: &mut Assets<Image>,
        src: &Handle<Image>,
        key: &str,
    ) -> Option<(Handle<Image>, u32)> {
        if let Some(&(_, layer)) = self.packed.get(key) {
            return (images
                .get(src)?
                .texture_descriptor
                .size
                .depth_or_array_layers
                > layer)
                .then(|| (src.clone(), layer));
        }
        if let Some(&(p, l)) = self.loaded.get(&src.id()) {
            return Some((self.pages[p as usize].clone(), l));
        }
        let im = images.get(src)?;
        let (w, h) = (im.width(), im.height());
        let len = arrays::length(w, h, 1)?;
        let pixels = im.data.as_ref()?.get(..(w * h * 4) as usize)?;
        let (page, layer) = self.layout.push(w, h)?;
        let mut bytes = vec![0; len];
        arrays::build_layer(pixels, &mut bytes, w, h);
        if layer == 0 {
            self.pages.push(images.add(image(w, h, 1, bytes)));
        } else {
            let mut page = images.get_mut(&self.pages[page as usize])?;
            page.data.as_mut()?.extend(bytes);
            page.texture_descriptor.size.depth_or_array_layers += 1;
        }
        self.loaded.insert(src.id(), (page, layer));
        Some((self.pages[page as usize].clone(), layer))
    }
}

#[test]
fn live_maps_share_layers_and_split_at_capacity() {
    let mut images = Assets::<Image>::default();
    let mut maps = Maps::default();
    let mut first = None;
    for i in 0..65 {
        let source = images.add(image(1, 1, 1, vec![i, 0, 0, 255]));
        let (h, l) = maps.resolve(&mut images, &source, "").unwrap();
        assert_eq!(l, i as u32 % 64);
        assert_eq!(maps.resolve(&mut images, &source, ""), Some((h.clone(), l)));
        if i == 0 {
            first = Some(h.clone())
        }
        assert_eq!(Some(&h) == first.as_ref(), i < 64);
    }
    let page = images.get(first.as_ref().unwrap()).unwrap();
    assert_eq!(page.texture_descriptor.size.depth_or_array_layers, 64);
    assert_eq!(page.data.as_ref().unwrap()[63 * 4], 63);
    assert_eq!(maps.pages.len(), 2);
}

#[test]
fn release_staging_keeps_only_live_page_owners() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
        .init_asset::<Image>();
    let mut job = Job::default();
    let (source, page) = {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let source = images.add(image(1, 1, 1, vec![4, 5, 6, 7]));
        let (page, _) = job.1.2.1.resolve(&mut images, &source, "").unwrap();
        (source.id(), page)
    };
    let second = page.clone();
    let id = page.id();
    job.release_staging();
    drop(page);
    app.update();
    app.update();
    let images = app.world().resource::<Assets<Image>>();
    assert!(!images.contains(source));
    assert!(images.contains(id));
    drop(second);
    app.update();
    app.update();
    assert!(!app.world().resource::<Assets<Image>>().contains(id));
}
