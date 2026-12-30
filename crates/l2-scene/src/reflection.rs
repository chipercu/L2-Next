use super::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Depth)]
pub struct Reflection {
    #[texture(100)]
    source: Handle<Image>,
    #[uniform(101)]
    flags: UVec4,
    depth: Depth,
}
impl From<&Reflection> for Depth {
    fn from(r: &Reflection) -> Self {
        r.depth
    }
}
impl MaterialExtension for Reflection {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "embedded://l2_scene/reflection.wesl".into()
    }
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
pub type Reflected = ExtendedMaterial<StandardMaterial, Reflection>;
type Cache = std::collections::HashMap<Vec<AssetId<Image>>, Handle<Image>>;
pub(super) fn source(
    images: &mut Assets<Image>,
    inputs: &[Handle<Image>],
    faces: &[usize],
    cache: &mut Cache,
) -> Option<Handle<Image>> {
    let first = inputs.get(*faces.first()?)?;
    if faces.len() == 1 {
        return Some(first.clone());
    }
    let ids: Vec<_> = faces
        .iter()
        .map(|&i| inputs.get(i).map(Handle::id))
        .collect::<Option<_>>()?;
    if let Some(handle) = cache.get(&ids) {
        return Some(handle.clone());
    }
    let im = images.get(first)?;
    let (w, h) = (im.width(), im.height());
    let format = im.texture_descriptor.format;
    if faces.len() != 6
        || !matches!(
            format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
        )
        || h > 8192 / 6
    {
        return None;
    }
    let mut data = Vec::new();
    for id in &ids {
        let image = images.get(*id)?;
        if image.width() != w || image.height() != h || image.texture_descriptor.format != format {
            return None;
        }
        data.extend_from_slice(image.data.as_ref()?.get(..w as usize * h as usize * 4)?);
    }
    let handle = images.add(Image::new(
        Extent3d {
            width: w,
            height: h * 6,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        format,
        default(),
    ));
    cache.insert(ids, handle.clone());
    Some(handle)
}
impl Surfaces {
    pub fn reflections(&mut self, images: &mut Assets<Image>) -> Vec<Option<Reflection>> {
        let mut cache = Cache::new();
        self.0
            .iter_mut()
            .map(|s| {
                let slot = s.as_mut()?;
                if slot.packed
                    || slot.allow_mask
                    || slot.maps.iter().flatten().any(|m| m.plan.moving())
                {
                    return None;
                }
                let channel = [2, 0, 4].into_iter().find(|&i| {
                    slot.maps[i]
                        .as_ref()
                        .is_some_and(|m| m.plan.reflection().is_some())
                })?;
                let map = slot.maps[channel].as_ref()?;
                let (faces, camera) = map.plan.reflection()?;
                let texture = source(images, &map.inputs, faces, &mut cache)?;
                let flags = UVec4::new(channel as u32, camera as u32, faces.len() as u32, 0);
                slot.maps[channel] = None;
                slot.reflection = Some(channel);
                Some(Reflection {
                    source: texture,
                    flags,
                    depth: Depth {
                        write: slot.z_write,
                        test: slot.z_test,
                    },
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bindings(count: usize, cube: bool) -> Bindings {
        let n = if cube { 6 } else { 1 };
        let ids = (0..n).map(|i| format!("tex-{i:032x}")).collect::<Vec<_>>();
        let faces = (0..n).collect::<Vec<_>>();
        (0..count).map(|i|Some(serde_json::from_value(serde_json::json!({
            "mode":"opaque","twoSided":true,
            "plan":{"ids":[],"ops":[{"op":"color","a":[255,255,255,255],"b":[255,255,255,255],"period":0.0,"phase":0.0,"sine":false}]},
            "specular":{"ids":ids,"ops":[{"op":"environment","faces":faces,"camera":i%2==1}]}
        })).unwrap())).collect()
    }
    #[test]
    fn repeated_reflections_share_pixels() {
        for cube in [true, false] {
            let mut images = Assets::<Image>::default();
            let handles = (0..6)
                .map(|i| {
                    images.add(Image::new(
                        Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        vec![i; 4],
                        TextureFormat::Rgba8UnormSrgb,
                        default(),
                    ))
                })
                .collect::<Vec<_>>();
            let mut surfaces = Surfaces::with_images(bindings(512, cube), |id| {
                handles[id[4..].parse::<usize>().unwrap()].clone()
            });
            let reflections = surfaces.reflections(&mut images);
            let first = &reflections[0].as_ref().unwrap().source;
            if cube {
                let im = images.get(first).unwrap();
                assert_eq!(im.height(), 6);
                assert_eq!(
                    im.data.as_ref().unwrap(),
                    &(0..6).flat_map(|i| [i; 4]).collect::<Vec<u8>>()
                );
            } else {
                assert_eq!(first, &handles[0]);
            }
            for (i, item) in reflections.iter().enumerate() {
                let r = item.as_ref().unwrap();
                assert_eq!(r.source, *first);
                assert_eq!(r.flags.y, i as u32 % 2);
                assert!(surfaces.0[i].as_ref().unwrap().maps[2].is_none());
            }
            assert_eq!(images.len(), 6 + usize::from(cube));
        }
    }
}
