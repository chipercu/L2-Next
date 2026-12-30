//! WASM adapter for the shared material evaluator.
use bevy::prelude::*;
pub(crate) use l2_material::surface::{Pixels, Plan};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct SurfacePreview {
    plan: Plan,
    inputs: Vec<(Vec<u8>, usize, usize)>,
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl SurfacePreview {
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(constructor))]
    pub fn new(json: &str) -> Result<SurfacePreview, String> {
        let plan: Plan = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if !plan.valid() {
            return Err("Invalid material graph".into());
        }
        Ok(Self {
            plan,
            inputs: vec![],
        })
    }
    pub fn add_png(&mut self, bytes: &[u8]) -> bool {
        use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
        if self.inputs.len() >= self.plan.ids.len() {
            return false;
        }
        let Ok(image) = Image::from_buffer(
            bytes,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::linear(),
            default(),
        ) else {
            return false;
        };
        let (w, h) = (image.width() as usize, image.height() as usize);
        let Some(data) = image.data else { return false };
        if data.len() != w * h * 4 {
            return false;
        }
        self.inputs.push((data, w, h));
        true
    }
    pub fn trigger_sequences(&mut self, t: f32) {
        self.plan.trigger_sequences(t);
    }
    pub fn moving(&self) -> bool {
        self.plan.moving()
    }
    pub fn width(&self) -> usize {
        if self.plan.environment() {
            512
        } else if self.plan.fire() {
            256
        } else {
            self.inputs.first().map_or(256, |v| v.1)
        }
    }
    pub fn height(&self) -> usize {
        if self.plan.environment() || self.plan.fire() {
            256
        } else {
            self.inputs.first().map_or(256, |v| v.2)
        }
    }
    pub fn mask_image(&self, layer: usize) -> Option<Vec<u8>> {
        let i = *self.plan.mix_layout()?.0.get(layer)?;
        let (bytes, w, h) = self.inputs.get(i)?;
        let mut data = Vec::with_capacity(bytes.len() + 8);
        data.extend((*w as u32).to_le_bytes());
        data.extend((*h as u32).to_le_bytes());
        data.extend(bytes);
        Some(data)
    }
    pub fn mix_parameters(&self) -> Option<Vec<f32>> {
        if !self.plan.linear_mix() {
            return None;
        }
        let (indices, modes) = self.plan.mix_layout()?;
        let mut params = Vec::with_capacity(28);
        for (i, key) in indices.into_iter().enumerate() {
            let (_, w, h) = self.inputs.get(key)?;
            let layer = if i == 2 && modes[3] & 2 != 0 { 0 } else { i };
            params.extend(
                self.plan
                    .linear_uv(layer, [*w as u32, *h as u32])?
                    .into_iter()
                    .flatten(),
            );
        }
        params.extend(modes.map(|n| n as f32));
        Some(params)
    }
    pub fn frame(&self, w: usize, h: usize, time: f32, elapsed: Option<f32>) -> Option<Vec<u8>> {
        let src = self
            .inputs
            .iter()
            .map(|(b, w, h)| Pixels {
                bytes: b,
                width: *w,
                height: *h,
            })
            .collect::<Vec<_>>();
        self.plan
            .render_at(&src, w, h, time, elapsed.unwrap_or(time))
    }
}
