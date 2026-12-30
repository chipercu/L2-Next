//! Particle blend state shared by dynamic batches and regular GLB sections.
use super::*;
use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Style {
    Regular,
    Alpha,
    Modulated,
    Translucent,
    AlphaModulate,
    Darken,
    Invisible,
    Brighten,
    Mask(u8),
}
impl Style {
    pub(super) fn resolve(draw: i32, mode: Option<&str>, cutoff: Option<u8>) -> Self {
        match mode {
            Some("opaque") => Self::Regular,
            Some("mask") => Self::Mask(cutoff.unwrap_or(128)),
            Some("blend") => Self::Alpha,
            Some("add") => Self::Brighten,
            Some("screen") => Self::Translucent,
            Some("modulate2x") => Self::Modulated,
            Some("darken") => Self::Darken,
            Some("invisible") => Self::Invisible,
            Some("multiply") => Self::AlphaModulate,
            _ => match draw {
                0 => Self::Regular,
                1 => Self::Alpha,
                2 => Self::Modulated,
                3 => Self::Translucent,
                4 => Self::AlphaModulate,
                5 => Self::Darken,
                _ => Self::Brighten,
            },
        }
    }
    pub(super) fn sorted(self) -> bool {
        matches!(self, Self::Alpha)
    }
    pub(super) fn material(
        self,
        texture: Option<Handle<Image>>,
        color: Color,
        uv: bevy::math::Affine2,
        two_sided: bool,
    ) -> ParticleMaterial {
        let mode = match self {
            Self::Regular => AlphaMode::Opaque,
            Self::Mask(v) => AlphaMode::Mask(v as f32 / 255.),
            Self::Alpha => AlphaMode::Blend,
            Self::Modulated | Self::AlphaModulate => AlphaMode::Multiply,
            // Bevy Add emits (rgb * alpha, 0). Specialize only the color
            // factors so fading out a screen/darken layer leaves the scene intact.
            _ => AlphaMode::Add,
        };
        let base_color = if self == Self::Modulated {
            let c = color.to_linear();
            Color::linear_rgba(2. * c.red, 2. * c.green, 2. * c.blue, c.alpha)
        } else {
            color
        };
        ParticleMaterial {
            base: StandardMaterial {
                base_color,
                base_color_texture: texture,
                uv_transform: uv,
                alpha_mode: mode,
                unlit: true,
                cull_mode: (!two_sided).then_some(bevy::render::render_resource::Face::Back),
                ..default()
            },
            extension: ParticleBlend {
                key: BlendKey {
                    screen: self == Self::Translucent,
                    darken: self == Self::Darken,
                },
                ..default()
            },
        }
    }
}

/// Part of the batch key. Do not merge differently lit or alpha-tested surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Draw {
    pub style: Style,
    pub lit: bool,
    pub threshold: u8,
    pub grid: [u8; 2],
    pub soft_mm: u16,
}
impl Draw {
    pub fn resolve(e: &Emitter, mode: Option<&str>, cutoff: Option<u8>) -> Self {
        let p = &e.params;
        let style = Style::resolve(e.style, mode, cutoff);
        let sprite = e.mesh.is_empty() && p.path.strip.is_empty();
        let soft_mm = if sprite
            && matches!(
                style,
                Style::Alpha | Style::Brighten | Style::Translucent | Style::Darken
            ) {
            // Ground-aligned decals should remain visible at contact.
            let default_cm = if matches!(p.use_direction_as, 4..=6) {
                0.
            } else {
                2.
            };
            (p.soft_distance_cm.unwrap_or(default_cm).clamp(0., 100.) * 10.).round() as u16
        } else {
            0
        };
        let grid = if p.blend_between_subdivisions
            && !p.use_random_subdivision
            && p.path.strip.is_empty()
            && p.atlas_range().len() > 1
        {
            [p.cols.clamp(1, 128) as u8, p.rows.clamp(1, 128) as u8]
        } else {
            [0, 0]
        };
        Self {
            style,
            grid,
            soft_mm,
            lit: !e.mesh.is_empty() && p.scene_lighting && p.dynamic_lights != Some(false),
            threshold: if p.alpha_test == Some(false) {
                0
            } else {
                p.alpha_ref.unwrap_or(0)
            },
        }
    }
    pub fn material(
        self,
        texture: Option<Handle<Image>>,
        color: Color,
        uv: bevy::math::Affine2,
        two_sided: bool,
    ) -> ParticleMaterial {
        let mut mat = self.style.material(texture, color, uv, two_sided);
        mat.extension.frames.w = self.soft_mm as f32 * 0.001;
        if self.grid[0] > 0 && mat.base.base_color_texture.is_some() {
            mat.extension.frames.x = 1. / self.grid[0] as f32;
            mat.extension.frames.y = 1. / self.grid[1] as f32;
            mat.extension.frames.z = -1.;
        }
        mat.base.unlit = !self.lit;
        if self.lit && mat.base.alpha_mode == AlphaMode::Add {
            // Specular layers are supplied explicitly by the effect material.
            mat.base.reflectance = 0.;
        }
        mat.base.double_sided = two_sided;
        mat.extension.alpha_threshold = if self.style == Style::Invisible {
            2.
        } else {
            self.threshold as f32 / 255.
        };
        mat
    }
}
pub(super) type ParticleMaterial = ExtendedMaterial<StandardMaterial, ParticleBlend>;
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default, PartialEq)]
#[bind_group_data(BlendKey)]
pub(super) struct ParticleBlend {
    key: BlendKey,
    #[texture(100)]
    pub(super) environment: Option<Handle<Image>>,
    #[uniform(101)]
    pub(super) reflection: Vec4,
    #[texture(102)]
    pub(super) specular_mask: Option<Handle<Image>>,
    #[uniform(103)]
    alpha_threshold: f32,
    // Batch: cell size and -1. Individual mesh: UV delta and weight. W in metres.
    #[uniform(104)]
    pub(super) frames: Vec4,
}
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct BlendKey {
    screen: bool,
    darken: bool,
}
impl From<&ParticleBlend> for BlendKey {
    fn from(v: &ParticleBlend) -> Self {
        v.key
    }
}
impl BlendKey {
    fn factors(self) -> Option<BlendComponent> {
        (self.screen || self.darken).then_some(BlendComponent {
            src_factor: if self.darken {
                BlendFactor::Zero
            } else {
                BlendFactor::One
            },
            dst_factor: BlendFactor::OneMinusSrc,
            operation: BlendOperation::Add,
        })
    }
}
impl MaterialExtension for ParticleBlend {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        "embedded://l2_scene/particle.wesl".into()
    }
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(color) = key.bind_group_data.factors()
            && let Some(frag) = descriptor.fragment.as_mut()
            && let Some(Some(target)) = frag.targets.first_mut()
            && let Some(blend) = target.blend.as_mut()
        {
            blend.color = color;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn soften_only_transparent_sprites_and_keep_ground_decals() {
        let mut e:Emitter=serde_json::from_str(r#"{"count":1,"rate":1,"texture":"","mesh":"","style":3,"params":{"TextureUSubdivisions":2,"TextureVSubdivisions":2,"BlendBetweenSubdivisions":true}}"#).unwrap();
        let resolve = |e: &Emitter| Draw::resolve(e, None, None);
        assert_eq!(resolve(&e).soft_mm, 20);
        assert_eq!(resolve(&e).grid, [2, 2]);
        e.params.subdivision_end = 1;
        assert_eq!(resolve(&e).grid, [0, 0]);
        e.params.subdivision_end = 0;
        e.params.use_direction_as = 4;
        assert_eq!(resolve(&e).soft_mm, 0);
        e.params.soft_distance_cm = Some(5.);
        assert_eq!(resolve(&e).soft_mm, 50);
        e.params.use_random_subdivision = true;
        assert_eq!(resolve(&e).grid, [0, 0]);
        e.style = 0;
        assert_eq!(resolve(&e).soft_mm, 0);
    }
    #[test]
    fn draw_flags_and_material_overrides_are_independent() {
        let mut e:Emitter=serde_json::from_str(r#"{"count":1,"rate":1,"texture":"","mesh":"model","style":6,"params":{"SceneLighting":true,"AlphaTest":true,"AlphaRef":64}}"#).unwrap();
        let draw = Draw::resolve(&e, Some("darken"), None);
        assert_eq!(draw.style, Style::Darken);
        let m = draw.material(None, Color::WHITE, bevy::math::Affine2::IDENTITY, true);
        assert!(!m.base.unlit && m.base.double_sided);
        assert_eq!(m.extension.alpha_threshold, 64. / 255.);
        for mode in [
            None,
            Some("screen"),
            Some("darken"),
            Some("blend"),
            Some("opaque"),
        ] {
            let draw = Draw::resolve(&e, mode, None);
            let mat = draw.material(None, Color::WHITE, bevy::math::Affine2::IDENTITY, true);
            assert!(!mat.base.unlit);
            let modulated = matches!(mode, None | Some("screen" | "darken"));
            assert_eq!(mat.base.alpha_mode == AlphaMode::Add, modulated);
            assert_eq!(mat.base.reflectance == 0., modulated);
        }
        e.params.dynamic_lights = Some(false);
        assert!(!Draw::resolve(&e, None, None).lit);
        e.params.alpha_test = Some(false);
        assert_eq!(Draw::resolve(&e, None, None).threshold, 0);
        assert_eq!(Style::resolve(6, Some("screen"), None), Style::Translucent);
        assert_eq!(
            Style::resolve(6, Some("modulate2x"), None),
            Style::Modulated
        );
        assert_eq!(Style::resolve(1, Some("invisible"), None), Style::Invisible);
    }
    #[test]
    fn fading_light_and_shadow_have_different_destination_factors_from_add() {
        let mat =
            |style: Style| style.material(None, Color::WHITE, bevy::math::Affine2::IDENTITY, true);
        assert!(mat(Style::Translucent).base.cull_mode.is_none());
        assert_eq!(
            Style::Translucent
                .material(None, Color::WHITE, bevy::math::Affine2::IDENTITY, false)
                .base
                .cull_mode,
            Some(bevy::render::render_resource::Face::Back)
        );
        let light = mat(Style::Translucent).extension.key.factors().unwrap();
        let dark = mat(Style::Darken).extension.key.factors().unwrap();
        assert_eq!(light.src_factor, BlendFactor::One);
        assert_eq!(dark.src_factor, BlendFactor::Zero);
        assert_eq!(dark.dst_factor, BlendFactor::OneMinusSrc);
        assert!(mat(Style::Brighten).extension.key.factors().is_none());
        assert_eq!(Style::resolve(5, Some("mask"), Some(96)), Style::Mask(96));
        assert_eq!(Style::resolve(5, None, None), Style::Darken);
    }
}
