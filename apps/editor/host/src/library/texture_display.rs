use super::*;
use serde_json::Value;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DisplaySettings {
    pub mode: TextureMode,
    pub alpha_ref: u8,
    pub two_sided: bool,
}
impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            mode: TextureMode::Opaque,
            alpha_ref: 128,
            two_sided: false,
        }
    }
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct TextureDisplay {
    pub source: DisplaySettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<DisplaySettings>,
}
impl TextureDisplay {
    pub fn effective(self) -> DisplaySettings {
        self.custom.unwrap_or(self.source)
    }
    pub fn update(&mut self, value: DisplaySettings) {
        self.custom = (value != self.source).then_some(value);
    }
}
impl Library {
    pub(crate) fn save_texture_display(&mut self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let id = q["id"].as_str().ok_or_else(|| invalid("Invalid texture"))?;
        let manifest = import::manifest(root)?.ok_or_else(|| invalid("Missing project"))?;
        let mut project: Project = registry::read(root, &manifest)?;
        if !project
            .assets
            .iter()
            .any(|a| a.kind == "texture" && a.id == id)
        {
            return Err(invalid("Missing texture"));
        }
        let display = project.texture_modes.entry(id.into()).or_default();
        let previous: TextureDisplay = serde_json::from_value(q["previous"].clone())?;
        if *display != previous {
            return Err(invalid("Texture settings changed on disk"));
        }
        display.update(serde_json::from_value(q["value"].clone())?);
        *self = import::publish(root, Some(manifest), project, vec![])?;
        Ok(self.catalog.clone())
    }
}

#[test]
fn custom_display_and_reset() {
    let mut d = TextureDisplay::default();
    let custom = DisplaySettings {
        mode: TextureMode::Mask,
        alpha_ref: 207,
        two_sided: true,
    };
    d.update(custom);
    let mut reopened: TextureDisplay =
        serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert!(reopened.effective() == custom);
    reopened.update(reopened.source);
    assert!(reopened.custom.is_none());
    assert!(
        serde_json::from_str::<DisplaySettings>(
            r#"{"mode":"mask","alphaRef":256,"twoSided":true}"#
        )
        .is_err()
    );
}
