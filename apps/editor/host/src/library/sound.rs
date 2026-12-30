use super::*;
use serde_json::{Value, json};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Settings {
    pub(super) category: String,
    pub(super) volume: f32,
    pub(super) pitch: f32,
    pub(super) repeat: bool,
    pub(super) spatial: bool,
    pub(super) near: f32,
    pub(super) far: f32,
    pub(super) priority: u8,
    pub(super) loading: String,
}
impl Settings {
    pub(super) fn validate(&self) -> io::Result<()> {
        if !matches!(
            self.category.as_str(),
            "music" | "voice" | "effect" | "ambient"
        ) || !matches!(self.loading.as_str(), "stream" | "memory")
            || !(0.0..=1.0).contains(&self.volume)
            || !(0.25..=4.0).contains(&self.pitch)
            || !(0.1..10000.).contains(&self.near)
            || !(self.near < self.far && self.far <= 10000.)
        {
            return Err(invalid("Invalid sound settings"));
        }
        Ok(())
    }
}
pub(super) fn settings(map: &BTreeMap<String, Settings>, a: &Asset) -> Settings {
    map.get(&a.id).cloned().unwrap_or_else(|| {
        let dir = a.path.split('/').nth(1).unwrap_or("").to_ascii_lowercase();
        let category = match dir.as_str() {
            "music" => "music",
            "voice" => "voice",
            _ => "effect",
        };
        Settings {
            category: category.into(),
            volume: 1.,
            pitch: 1.,
            repeat: false,
            spatial: false,
            near: 1.,
            far: 30.,
            priority: 128,
            loading: if category == "effect" {
                "memory"
            } else {
                "stream"
            }
            .into(),
        }
    })
}
impl Library {
    pub(crate) fn save_sound(&mut self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let old = import::manifest(root)?;
        let mut project: Project = registry::read(
            root,
            old.as_deref().ok_or_else(|| invalid("Project required"))?,
        )?;
        let a = project
            .assets
            .iter()
            .find(|a| a.kind == "sound" && q["id"] == a.id)
            .ok_or_else(|| invalid("Unknown sound"))?;
        let previous: Settings = serde_json::from_value(q["previous"].clone())?;
        if previous != settings(&project.sound_settings, a) {
            return Err(invalid("Sound changed on disk"));
        }
        let next: Settings = serde_json::from_value(q["settings"].clone())?;
        next.validate()?;
        let key = a.id.clone();
        let index = self
            .sounds
            .iter()
            .position(|r| r["id"] == key)
            .ok_or_else(|| invalid("Unknown sound"))?;
        let mut sounds = self.sounds.clone();
        sounds[index]["settings"] = serde_json::to_value(&next)?;
        let mut catalog: Value = serde_json::from_slice(&self.catalog)?;
        catalog["sounds"] = json!(sounds);
        let bytes = serde_json::to_vec(&catalog)?;
        project.sound_settings.insert(key.clone(), next);
        registry::save_settings(
            root,
            old.as_deref().ok_or_else(|| invalid("Project required"))?,
            project,
            &[&key],
        )?;
        self.sounds = sounds;
        self.catalog = bytes;
        Ok(self.catalog.clone())
    }
}

impl Library {
    pub(crate) fn pack_sounds(&self, root: &Path) -> io::Result<Vec<u8>> {
        let manifest = import::manifest(root)?.ok_or_else(|| invalid("Project required"))?;
        let project: Project = registry::read(root, &manifest)?;
        let target = pack::dir(
            root.parent().ok_or_else(|| invalid("Project required"))?,
            "target",
        )?;
        let folder = pack::dir(&pack::dir(&target, "client")?, "audio")?;
        let mut entries = BTreeMap::new();
        let mut files = std::collections::BTreeSet::new();
        for asset in project.assets.iter().filter(|a| a.kind == "sound") {
            let opts = settings(&project.sound_settings, asset);
            opts.validate()?;
            if self.audio.get(&asset.id) != Some(&asset.path) {
                return Err(invalid("Sound changed on disk"));
            }
            let data = read_limited(&local(root, &asset.path)?, 32 << 20)?;
            let ext = if asset.path.to_lowercase().ends_with(".ogg") {
                "ogg"
            } else {
                "wav"
            };
            let hash = blake3::hash(&data);
            let key = format!("{}.{ext}", hash.to_hex());
            if files.insert(key.clone()) {
                let path = folder.join(&key);
                if !path.try_exists()?
                    || blake3::hash(&read_limited(&local(&folder, &key)?, 32 << 20)?) != hash
                {
                    pack::store(&path, &data)?
                }
            }
            entries.insert(
                asset.id.clone(),
                json!({"file":key,"settings":opts,"bytes":data.len()}),
            );
        }
        let index = folder.join("index.json");
        pack::store(
            &index,
            &serde_json::to_vec(&json!({"version":1,"sounds":entries}))?,
        )?;
        Ok(serde_json::to_vec(
            &json!({"path":"target/client/audio/index.json","sounds":entries.len(),"files":files.len()}),
        )?)
    }
}
#[test]
fn invalid_radius_rejected() {
    let mut s:Settings=serde_json::from_value(json!({"category":"effect","volume":1,"pitch":1,"repeat":false,"spatial":true,"near":2,"far":1,"priority":128,"loading":"memory"})).unwrap();
    assert!(s.validate().is_err());
    s.far = 5.;
    assert!(s.validate().is_ok());
    s.pitch = 0.;
    assert!(s.validate().is_err());
}
