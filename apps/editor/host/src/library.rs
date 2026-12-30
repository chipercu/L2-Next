pub type Progress<'a> = dyn FnMut(serde_json::Value) -> io::Result<()> + 'a;
mod batch;
pub(crate) mod data_browser;
mod effects;
mod paging;
mod queue;
mod registry;
pub(crate) use effects::editor::api as effect_editor;
pub use effects::import_effects;
pub(crate) use queue::queue;
mod destination;
use destination::AssetFormat;
pub(crate) mod lod;
mod mesh_settings;
mod pack;
pub(crate) mod skin;
mod sound;
pub(crate) mod vertex;
pub(crate) use batch::Batch;
pub(crate) use texture::encode_for_preview;
#[cfg(test)]
pub(crate) use texture::encode_pixels;
mod index;
pub(crate) mod material;
pub use index::Index;
mod character;
mod emblem;
mod equipment;
pub use equipment::client::import_client_data;
pub use equipment::cloth::import_cloth;
pub(crate) use equipment::equipment;
pub use equipment::import_equipment;
pub(crate) use equipment::outfits::save as save_outfit;
pub(crate) use equipment::warrior::character_data;
pub use equipment::warrior::import_character_data;
mod motion;
mod texture;
mod texture_display;
pub use texture::texture;
use texture_display::{DisplaySettings, TextureDisplay};
// Local asset library and validated editor snapshot.
mod import;
pub use import::static_mesh;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const MODEL_LIMIT: usize = 16 * 1024 * 1024;
const TOTAL_LIMIT: usize = 64 * 1024 * 1024;
const MANIFEST: &str = "project.sqlite";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Project {
    version: u32,
    root_maps: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    mesh_settings: BTreeMap<String, mesh_settings::Settings>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sound_settings: BTreeMap<String, sound::Settings>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    lods: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    assignments: BTreeMap<String, BTreeMap<usize, material::SurfaceRef>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    texture_modes: BTreeMap<String, TextureDisplay>,
    assets: Vec<Asset>,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum TextureMode {
    Opaque,
    Mask,
    Blend,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    id: String,
    kind: String,
    name: String,
    path: String,
    source: String,
    imported_blake3: String,
}

#[derive(Serialize, Deserialize)]
struct Model {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<l2_motion::profile::BodyProfile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skeleton: Vec<[f32; 3]>,
    bones: Vec<String>,
    settings: mesh_settings::Settings,
    lods: Vec<String>,
    id: String,
    name: String,
    path: String,
    bytes: usize,
    vertices: usize,
    triangles: usize,
    sections: usize,
    modified: bool,
    slots: Vec<Option<material::Graph>>,
    assignments: BTreeMap<usize, material::SurfaceRef>,
    slot_numbers: Vec<usize>,
    #[serde(default)]
    original_slots: BTreeMap<usize, Option<material::Graph>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    source_materials: BTreeMap<usize, String>,
}

// Overflow previews retain only a verified source identity. Never serve changed bytes
// under a URL belonging to an older library snapshot.
struct DiskModel {
    root: PathBuf,
    path: String,
    hash: blake3::Hash,
    skinned: bool,
}
impl DiskModel {
    fn read(&self) -> io::Result<Vec<u8>> {
        let data = read_limited(&local(&self.root, &self.path)?, MODEL_LIMIT)?;
        if blake3::hash(&data) != self.hash {
            return Err(invalid("Model changed since library scan"));
        }
        if self.skinned {
            skin::bind_view(&data)
        } else {
            Ok(data)
        }
    }
}

mod scan;
pub struct Library {
    scan: scan::Scan,
    disk_models: BTreeMap<String, DiskModel>,
    models: Vec<Model>,
    by_id: BTreeMap<String, usize>,
    sounds: Vec<serde_json::Value>,
    graphs: Vec<material::Document>,
    pub catalog: Vec<u8>,
    files: BTreeMap<String, Vec<u8>>,
    recent_avatars: std::collections::VecDeque<String>,
    textures: BTreeMap<String, String>,
    audio: BTreeMap<String, String>,
}

fn read_limited(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Expected a regular file"));
    }
    file.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("Preview size limit exceeded"));
    }
    Ok(bytes)
}

fn local(root: &Path, name: &str) -> io::Result<PathBuf> {
    if name.contains(['\\', ':'])
        || name
            .split('/')
            .any(|c| c.is_empty() || c == "." || c == "..")
    {
        return Err(invalid("Invalid relative path"));
    }
    let mut file = root.to_owned();
    for part in Path::new(name).components() {
        let Component::Normal(part) = part else {
            return Err(invalid("Invalid component"));
        };
        file.push(part);
        let meta = fs::symlink_metadata(&file)?;
        if meta.is_symlink() || file.canonicalize()? != file {
            return Err(invalid("Links are not permitted in the library"));
        }
    }
    Ok(file)
}

pub(crate) fn geometry(data: &[u8]) -> io::Result<(usize, usize, usize)> {
    inspect_geometry(data, false)
}
fn inspect_geometry(data: &[u8], skinned: bool) -> io::Result<(usize, usize, usize)> {
    let glb = gltf::Gltf::from_slice(data).map_err(|e| invalid(format!("Invalid GLB: {e}")))?;
    inspect_glb(&glb, skinned)
}
fn inspect_glb(glb: &gltf::Gltf, skinned: bool) -> io::Result<(usize, usize, usize)> {
    let bin = glb
        .blob
        .as_deref()
        .ok_or_else(|| invalid("Missing GLB binary chunk"))?;
    if glb.buffers().len() != 1
        || glb
            .buffers()
            .any(|b| !matches!(b.source(), gltf::buffer::Source::Bin) || b.length() > bin.len())
        || glb.images().len() != 0
        || glb.skins().len() != usize::from(skinned)
        || glb.animations().len() != 0
        || (!skinned && glb.nodes().len() != 1)
        || glb.meshes().len() != 1
    {
        return Err(invalid(
            "Expected one static mesh without images or external buffers",
        ));
    }
    let node = glb
        .nodes()
        .find(|n| n.mesh().is_some())
        .ok_or_else(|| invalid("Missing mesh node"))?;
    let joints = node.skin().map_or(0, |s| s.joints().count());
    if skinned && !(1..=1024).contains(&joints) {
        return Err(invalid("Invalid skeleton"));
    }
    if node.mesh().is_none()
        || node.transform().decomposed() != ([0.; 3], [0., 0., 0., 1.], [1.; 3])
    {
        return Err(invalid("Expected a single untransformed mesh node"));
    }
    let mesh = glb.meshes().next().unwrap();
    let mut vertices = BTreeMap::new();
    let mut triangles = 0;
    for primitive in mesh.primitives() {
        if primitive.mode() != gltf::mesh::Mode::Triangles || primitive.morph_targets().len() != 0 {
            return Err(invalid("Only static triangles can be previewed"));
        }
        let reader = primitive.reader(|_| Some(bin));
        let positions = reader
            .read_positions()
            .ok_or_else(|| invalid("Missing positions"))?;
        let count = positions.len();
        if count == 0 || positions.flatten().any(|x| !x.is_finite()) {
            return Err(invalid("Invalid vertex positions"));
        }
        let normals = reader
            .read_normals()
            .ok_or_else(|| invalid("Missing normals"))?;
        let uv = reader
            .read_tex_coords(0)
            .ok_or_else(|| invalid("Missing UV0"))?
            .into_f32();
        if normals.len() != count
            || uv.len() != count
            || normals.flatten().any(|x| !x.is_finite())
            || uv.flatten().any(|x| !x.is_finite())
        {
            return Err(invalid("Invalid normals or UVs"));
        }
        if skinned {
            let js = reader
                .read_joints(0)
                .ok_or_else(|| invalid("Missing joints"))?
                .into_u16();
            let ws = reader
                .read_weights(0)
                .ok_or_else(|| invalid("Missing weights"))?
                .into_f32();
            if js.len() != count
                || ws.len() != count
                || js.flatten().any(|j| j as usize >= joints)
                || ws.into_iter().any(|w| {
                    w.iter().any(|v| !v.is_finite() || *v < 0.)
                        || (w.iter().sum::<f32>() - 1.).abs() > 0.0001
                })
            {
                return Err(invalid("Invalid skin"));
            }
        }
        let pos = primitive.get(&gltf::Semantic::Positions).unwrap();
        vertices.insert(pos.index(), count);
        let indices = reader
            .read_indices()
            .ok_or_else(|| invalid("Missing indices"))?
            .into_u32();
        let n = indices.len();
        if n == 0 || n % 3 != 0 || indices.into_iter().any(|i| i as usize >= count) {
            return Err(invalid("Invalid triangle indices"));
        }
        triangles += n / 3;
    }
    if triangles == 0 {
        return Err(invalid("Empty mesh"));
    }
    Ok((vertices.values().sum(), triangles, mesh.primitives().len()))
}

impl Library {
    pub fn open(root: &Path) -> io::Result<Self> {
        let project = if let Some(bytes) = registry::revision(root)? {
            let db = registry::open(root)?;
            let check: String =
                registry::sql(db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0)))?;
            if check != "ok" {
                return Err(invalid(check));
            }
            let missing:bool=registry::sql(db.query_row("SELECT EXISTS(SELECT 1 FROM assets LEFT JOIN documents USING(id) WHERE kind IN ('material','motion','textureAnimation') AND documents.id IS NULL)",[],|r|r.get(0)))?;
            if missing {
                return Err(invalid("Missing project document"));
            }
            let project = registry::fresh(root, &bytes)?;
            drop(db);
            return registry::write(root, Some(&bytes), |db| {
                Self::refresh(root, project, None, &BTreeMap::new(), Some(db))
            });
        } else {
            Project {
                version: 1,
                root_maps: vec![],
                lods: Default::default(),
                mesh_settings: Default::default(),
                sound_settings: Default::default(),
                texture_modes: Default::default(),
                assignments: Default::default(),
                assets: vec![],
            }
        };
        Self::snapshot(root, project)
    }

    fn snapshot(root: &Path, project: Project) -> io::Result<Self> {
        Self::refresh(root, project, None, &BTreeMap::new(), None)
    }
    fn refresh(
        root: &Path,
        project: Project,
        previous: Option<&Library>,
        rewritten: &BTreeMap<String, String>,
        db: Option<&rusqlite::Connection>,
    ) -> io::Result<Self> {
        if project.version != 1 || !project.root_maps.is_empty() {
            return Err(invalid("Expected project v1 without maps"));
        }
        let mut scan = scan::Scan::collect(root)?;
        scan.rewritten.extend(rewritten.keys().cloned());
        let graphs = material::load_cached(root, &project, previous.map(|old| (old, &scan)), db)?;
        Self::build(root, project, graphs, scan, previous, db)
    }
    fn with_graphs(
        previous: &Library,
        root: &Path,
        project: Project,
        graphs: Vec<material::Document>,
    ) -> io::Result<Self> {
        Self::build(
            root,
            project,
            graphs,
            scan::Scan::collect(root)?,
            Some(previous),
            None,
        )
    }
    fn build(
        root: &Path,
        project: Project,
        graphs: Vec<material::Document>,
        mut scan: scan::Scan,
        previous: Option<&Library>,
        db: Option<&rusqlite::Connection>,
    ) -> io::Result<Self> {
        let disk_models = scan.prepare(previous, &project.assets, db)?;
        let mut textures = BTreeMap::new();
        let mut models = Vec::new();
        let inputs = project
            .assets
            .iter()
            .filter(|a| a.kind == "texture")
            .map(|a| (a.id.clone(), a.source.clone()))
            .collect();
        let surfaces = material::Surfaces::new(&graphs, &inputs, &project.texture_modes);
        scan.graph_index = graphs
            .iter()
            .enumerate()
            .map(|(n, d)| (d.id.clone(), n))
            .collect();
        let mut sounds = Vec::new();
        let mut audio = BTreeMap::new();
        let mut animations = BTreeMap::new();
        for asset in project.assets {
            if asset.kind == "motion" {
                if !asset.path.starts_with("animations/") || !asset.path.ends_with(".json") {
                    return Err(invalid("Invalid animation path"));
                }

                continue;
            }
            if asset.kind == "sound" {
                if !asset.path.starts_with("audio/")
                    || asset.id != material::key("snd", &asset.source)
                    || !asset.path.to_lowercase().ends_with(".wav")
                        && !asset.path.to_lowercase().ends_with(".ogg")
                {
                    return Err(invalid("Invalid audio path"));
                }
                let size = fs::metadata(local(root, &asset.path)?)?.len();
                if audio.insert(asset.id.clone(), asset.path.clone()).is_some() {
                    return Err(invalid("Duplicate sound"));
                }
                let settings = sound::settings(&project.sound_settings, &asset);
                settings.validate()?;
                sounds.push(serde_json::json!({"settings":settings,"id":asset.id,"name":asset.name,"path":asset.path,"source":asset.source,"bytes":size,"audio":true}));
                continue;
            }
            if asset.kind == "textureAnimation" {
                if !asset.path.starts_with("texture-animations/")
                    || !asset.path.ends_with(".json")
                    || asset.id != material::key("ani", &asset.source)
                {
                    return Err(invalid("Invalid animation path or id"));
                }
                let clip: l2_material::clip::Clip = serde_json::from_slice(&match db {
                    Some(db) => registry::document(db, &asset.path, 1 << 20)?,
                    None => registry::asset_bytes(root, &asset.path, 1 << 20)?,
                })?;
                clip.validate().map_err(invalid)?;
                if animations
                    .insert(material::key("tex", &asset.source), clip)
                    .is_some()
                {
                    return Err(invalid("Duplicate texture animation"));
                }
                continue;
            }
            if asset.kind == "material" {
                continue;
            }
            if asset.kind == "texture"
                && asset.path.starts_with("textures/")
                && asset.path.ends_with(".png")
                && asset.id.len() == 36
                && asset.id.starts_with("tex-")
                && asset.id[4..].bytes().all(|x| x.is_ascii_hexdigit())
            {
                if textures.insert(asset.id, asset.path).is_some() {
                    return Err(invalid("Duplicate AssetId"));
                }
                continue;
            }
            let skinned = asset.kind == "skeletal";
            let facts = scan
                .meshes
                .get(&asset.id)
                .ok_or_else(|| invalid(format!("Invalid asset: {}", asset.id)))?;
            let hash = facts.hash;
            let slot_numbers = facts.slot_numbers.clone();
            let targets: Vec<_> = facts
                .links
                .iter()
                .map(|link| {
                    link.as_ref()
                        .and_then(|s| surfaces.target(s))
                        .map(str::to_owned)
                })
                .collect();
            let unchanged = previous.is_some_and(|old| {
                old.scan
                    .meshes
                    .get(&asset.id)
                    .is_some_and(|prev| std::sync::Arc::ptr_eq(prev, facts))
                    && old.scan.targets.get(&asset.id) == Some(&targets)
            }) || previous.is_none()
                && scan.targets.get(&asset.id) == Some(&targets);
            if !unchanged && let Some(db) = db {
                scan.record(db, &asset.id, &targets)?;
            }
            scan.targets.insert(asset.id.clone(), targets);
            let slots = Vec::new();
            let assignments = project
                .assignments
                .get(&asset.id)
                .cloned()
                .unwrap_or_default();
            let original_slots = BTreeMap::new();
            for (n, id) in &assignments {
                if !slot_numbers.contains(n) {
                    return Err(invalid("Invalid mesh slot"));
                }
                material::assigned(&graphs, &inputs, &project.texture_modes, id)?;
            }
            let settings = project
                .mesh_settings
                .get(&asset.id)
                .cloned()
                .unwrap_or_default();
            settings.validate()?;
            if !settings.sockets.is_empty() {
                settings.validate_sockets(&scan.rig(&asset.id)?.0)?;
            }
            let bones = vec![];
            let skeleton = vec![];
            let source_materials = if skinned {
                slot_numbers
                    .iter()
                    .copied()
                    .zip(facts.links.iter().cloned())
                    .filter_map(|(slot, link)| Some((slot, link?.path)))
                    .collect()
            } else {
                BTreeMap::new()
            };

            models.push(Model {
                skeleton,
                bones,
                settings,
                lods: project.lods.get(&asset.id).cloned().unwrap_or_default(),
                assignments,
                original_slots,
                profile: l2_motion::profile::profile(&asset.path, &slot_numbers, &source_materials),
                source_materials,
                slot_numbers,
                slots,
                id: asset.id,
                name: asset.name,
                path: asset.path,
                bytes: facts.bytes,
                vertices: facts.vertices,
                triangles: facts.triangles,
                sections: facts.sections,
                modified: hash.to_hex().as_str() != asset.imported_blake3,
            });
        }
        lod::validate(&models, &project.lods)?;
        for (entry, clip) in &animations {
            if !textures.contains_key(entry)
                || clip.frames.iter().any(|id| !textures.contains_key(id))
            {
                return Err(invalid("Texture animation references missing frame"));
            }
        }
        let by_id = models
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id.clone(), i))
            .collect();
        let catalog = serde_json::to_vec(
            &serde_json::json!({"version":2,"modelCount":models.len(),"models":[],"folders":scan.folders,"sounds":sounds,"textureModes":project.texture_modes,"textureAnimations":animations,"materials":graphs,"materialSchema":material::schema()}),
        )?;
        scan.inputs = inputs;
        scan.modes = project.texture_modes;
        scan.rewritten.clear();
        Ok(Self {
            scan,
            catalog,
            models,
            by_id,
            sounds,
            disk_models,
            graphs,
            files: Default::default(),
            recent_avatars: Default::default(),
            textures,
            audio,
        })
    }

    pub fn texture_image(&self, root: &Path, url: &str) -> Option<Vec<u8>> {
        let id = url
            .strip_prefix("/assets/textures/")?
            .split('?')
            .next()?
            .strip_suffix(".png")?;
        if let Some(key) = id.strip_prefix("equip-") {
            return equipment::icon(root, key);
        }
        let file = local(root, self.textures.get(id)?).ok()?;
        let bytes = read_limited(&file, 24 << 20).ok()?;
        bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some(bytes)
    }
    pub fn count(&self) -> usize {
        self.files.len() + self.disk_models.len()
    }

    pub fn audio_file(&self, root: &Path, url: &str) -> Option<(fs::File, &'static str)> {
        let path = self.audio.get(url.strip_prefix("/assets/audio/")?)?;
        let f = fs::File::open(local(root, path).ok()?).ok()?;
        Some((
            f,
            if path.to_lowercase().ends_with(".ogg") {
                "audio/ogg"
            } else {
                "audio/wav"
            },
        ))
    }
    pub fn response(&self, url: &str) -> Option<(std::borrow::Cow<'_, [u8]>, &'static str)> {
        if url == "/api/v1/library" {
            return Some((
                serde_json::to_vec(&serde_json::json!({"version":2,"modelCount":self.models.len(),"soundCount":self.audio.len(),"models":[],"folders":self.scan.folders})).ok()?.into(),
                "application/json; charset=utf-8",
            ));
        }
        let data = if let Some(bytes) = self.files.get(url) {
            std::borrow::Cow::Borrowed(bytes.as_slice())
        } else {
            std::borrow::Cow::Owned(self.disk_models.get(url)?.read().ok()?)
        };
        Some((data, "model/gltf-binary"))
    }
}

// Explicit one-time bootstrap. Never run during discovery or web startup.
pub fn init(root: &Path, inputs: &[PathBuf]) -> io::Result<()> {
    if inputs.is_empty()
        || fs::read_dir(root)?.any(|entry| entry.map_or(true, |e| e.file_name() != ".gitkeep"))
    {
        return Err(invalid("Provide GLB files and an empty content directory"));
    }
    let mut project = Project {
        version: 1,
        root_maps: vec![],
        lods: Default::default(),
        mesh_settings: Default::default(),
        sound_settings: Default::default(),
        texture_modes: Default::default(),
        assignments: Default::default(),
        assets: vec![],
    };
    let mut models = Vec::new();
    let mut remaining = TOTAL_LIMIT;
    for (index, source) in inputs.iter().enumerate() {
        let data = read_limited(source, remaining.min(MODEL_LIMIT))?;
        geometry(&data).map_err(|e| invalid(format!("{}: {e}", source.display())))?;
        remaining -= data.len();
        let id = format!("sample-{:03}", index + 1);
        let name = source
            .file_stem()
            .and_then(|n| n.to_str())
            .ok_or_else(|| invalid("Invalid model name"))?;
        project.assets.push(Asset {
            path: format!("models/examples/{id}.glb"),
            id,
            kind: "model".into(),
            name: name.into(),
            source: source.file_name().unwrap().to_string_lossy().into_owned(),
            imported_blake3: blake3::hash(&data).to_hex().to_string(),
        });
        models.push(data);
    }
    for folder in [
        "models",
        "models/examples",
        "textures",
        "materials",
        "prefabs",
        "maps",
        "actors",
        "animations",
    ] {
        fs::create_dir(root.join(folder))?;
    }
    for (asset, data) in project.assets.iter().zip(models) {
        fs::File::create_new(root.join(&asset.path))?.write_all(&data)?;
    }
    registry::commit(root, None, registry::Plan::new(&project, None)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle() -> Vec<u8> {
        let mut bin = Vec::new();
        for value in [
            0_f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1.,
            0., 0., 1.,
        ] {
            bin.extend(value.to_le_bytes());
        }
        bin.extend([0, 0, 1, 0, 2, 0, 0, 0]);
        let mut json=serde_json::to_vec(&serde_json::json!({
            "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2},"indices":3}]}],
            "buffers":[{"byteLength":bin.len()}],
            "bufferViews":[
                {"buffer":0,"byteOffset":0,"byteLength":36},
                {"buffer":0,"byteOffset":36,"byteLength":36},
                {"buffer":0,"byteOffset":72,"byteLength":24},
                {"buffer":0,"byteOffset":96,"byteLength":6}
            ],
            "accessors":[
                {"type":"VEC3","componentType":5126,"bufferView":0,"count":3,"min":[0,0,0],"max":[1,1,0]},
                {"type":"VEC3","componentType":5126,"bufferView":1,"count":3},
                {"type":"VEC2","componentType":5126,"bufferView":2,"count":3},
                {"type":"SCALAR","componentType":5123,"bufferView":3,"count":3}
            ]
        })).unwrap();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let mut out = b"glTF".to_vec();
        out.extend(2_u32.to_le_bytes());
        out.extend(((28 + json.len() + bin.len()) as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(json);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(bin);
        out
    }

    #[test]
    fn incremental_batch_matches_reopen_and_keeps_last_commit_on_failure() -> io::Result<()> {
        use std::sync::Arc;
        let tmp = std::env::temp_dir().join(format!("l2-refresh-{}", std::process::id()));
        fs::create_dir(&tmp)?;
        let root = tmp.canonicalize()?;
        let mut lib = Library::open(&root)?;
        let publish = |lib: &mut Library, name: &str, bytes: &[u8]| -> io::Result<()> {
            let mut digest = String::new();
            for pass in 0..2 {
                let mut batch = Batch::new(&root)?;
                batch.mesh("Test.usx", name, bytes.to_vec())?;
                let response =
                    batch.finish(lib, serde_json::json!({}), &digest, &mut |_| Ok(()))?;
                if pass == 0 {
                    digest = serde_json::from_slice::<serde_json::Value>(&response)?["digest"]
                        .as_str()
                        .unwrap()
                        .to_owned();
                }
            }
            Ok(())
        };
        let mut bytes = triangle();
        publish(&mut lib, "Test.First", &bytes)?;
        let (id, first) = lib
            .scan
            .meshes
            .iter()
            .next()
            .map(|(p, m)| (p.clone(), m.clone()))
            .unwrap();
        let path = first.path.clone();
        publish(&mut lib, "Test.Second", &bytes)?;
        assert!(Arc::ptr_eq(&first, &lib.scan.meshes[&id]));
        assert_eq!(lib.test_catalog(), Library::open(&root)?.test_catalog());
        // Replacing a file of identical length must bypass the cached mesh.
        let len = bytes.len();
        bytes[len - 1] = 1;
        publish(&mut lib, "Test.First", &bytes)?;
        assert!(!Arc::ptr_eq(&first, &lib.scan.meshes[&id]));
        assert_eq!(lib.scan.meshes[&id].hash, blake3::hash(&bytes));
        let reopened = Library::open(&root)?;
        assert_eq!(lib.test_catalog(), reopened.test_catalog());
        assert_eq!(lib.files, reopened.files);
        let manifest = fs::read(root.join(MANIFEST))?;
        fs::write(root.join(&path), b"broken")?;
        assert!(publish(&mut lib, "Test.Third", &bytes).is_err());
        assert_eq!(lib.test_catalog(), reopened.test_catalog());
        assert_eq!(fs::read(root.join(MANIFEST))?, manifest);
        assert!(
            !root
                .join(AssetFormat::StaticMesh.destination("Test.Third")?.0)
                .exists()
        );
        assert!(!root.join(".import.tmp").exists());
        fs::remove_dir_all(tmp)
    }
    #[test]
    fn sql_pages_follow_imports() -> io::Result<()> {
        use serde_json::{Value, json};
        let dir = std::env::temp_dir().join(format!("l2-pages-{}", std::process::id()));
        fs::create_dir_all(dir.join("content"))?;
        let root = dir.join("content").canonicalize()?;
        let mut lib = Library::open(&root)?;
        let add = |lib: &mut Library, names: &[&str]| -> io::Result<()> {
            let mut key = String::new();
            for pass in 0..2 {
                let mut batch = Batch::new(&root)?;
                for name in names {
                    batch.mesh("Hero.usx", name, triangle())?
                }
                let result = batch.finish(lib, json!({}), &key, &mut |_| Ok(()))?;
                if pass == 0 {
                    key = serde_json::from_slice::<Value>(&result)?["digest"]
                        .as_str()
                        .unwrap()
                        .to_string()
                }
            }
            Ok(())
        };
        add(&mut lib, &["Hero.A", "Hero.B", "Hero.Sub.C"])?;
        let mut index = Index::open(&root)?;
        let query = |i: &mut Index, l: &Library, q: Value| -> io::Result<Value> {
            Ok(serde_json::from_slice(&i.page(&root, l, &q)?)?)
        };
        let folder = lib.models[0].path.rsplit_once('/').unwrap().0.to_owned();
        let page = query(
            &mut index,
            &lib,
            json!({"folder":folder,"offset":1,"limit":1}),
        )?;
        assert_eq!(page["total"], 2);
        let snap: Value =
            serde_json::from_slice(&index.texture_snapshot(&root, &lib, &json!({}))?)?;
        assert!(snap["rows"].is_array());
        let unchanged: Value = serde_json::from_slice(&index.texture_snapshot(
            &root,
            &lib,
            &json!({"cursor":snap["cursor"]}),
        )?)?;
        assert_eq!(unchanged, json!({"cursor":snap["cursor"]}));
        assert_eq!(page["rows"][0]["name"], "B");
        assert!(page["rows"][0].get("skeleton").is_none());
        let id = page["rows"][0]["id"].as_str().unwrap();
        let detail: Value = serde_json::from_slice(&lib.context(&json!({"ids":[id]}))?)?;
        assert_eq!(detail["models"][0]["id"], id);
        assert!(detail["models"][0].get("settings").is_some());
        assert_eq!(
            query(&mut index, &lib, json!({"folder":":recent","keys":[id]}))?["total"],
            1
        );
        assert_eq!(
            query(&mut index, &lib, json!({"folder":folder,"query":"hero"}))?["total"],
            3
        );
        add(&mut lib, &["Hero.D"])?;
        assert_eq!(
            query(&mut index, &lib, json!({"folder":folder}))?["total"],
            3
        );
        drop(index);
        fs::remove_dir_all(dir)
    }
    #[test]
    fn verifies_triangle_bounds() {
        let mut bytes = triangle();
        assert_eq!(geometry(&bytes).unwrap(), (3, 1, 1));
        let n = bytes.len();
        bytes[n - 4] = 3;
        assert!(geometry(&bytes).is_err());
        assert!(geometry(&bytes[..32]).is_err());
    }

    #[test]
    fn bootstrap_is_explicit_and_serves_only_the_manifest_snapshot() {
        let dir = std::env::temp_dir().join(format!(
            "next-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("content")).unwrap();
        let root = crate::content_root(&dir).unwrap();
        let source = dir.join("test.glb");
        fs::write(&source, triangle()).unwrap();
        assert_eq!(Library::open(&root).unwrap().count(), 0);
        assert!(!root.join(MANIFEST).exists());
        for bad in [
            "../test.glb",
            "models/../../test.glb",
            "C:/test.glb",
            "models\\test.glb",
            "/test.glb",
        ] {
            assert!(local(&root, bad).is_err());
        }
        let inputs = [source];
        init(&root, &inputs).unwrap();
        let before = fs::read(root.join(MANIFEST)).unwrap();
        assert!(init(&root, &inputs).is_err());
        assert_eq!(before, fs::read(root.join(MANIFEST)).unwrap());
        let snapshot = Library::open(&root).unwrap();
        assert_eq!(snapshot.count(), 1);
        let disk = Library::open(&root).unwrap();
        assert_eq!(disk.count(), 1);
        assert!(disk.files.is_empty());
        assert_eq!(
            disk.response("/assets/library/sample-001.glb").unwrap().0,
            triangle()
        );
        let catalog: serde_json::Value = serde_json::from_slice(&snapshot.test_catalog()).unwrap();
        assert_eq!(catalog["version"], 2);
        let dirs = catalog["folders"].as_array().unwrap();
        assert!(dirs.contains(&serde_json::json!("models/examples")));
        assert!(dirs.contains(&serde_json::json!("textures")));
        assert_eq!(catalog["models"][0]["name"], "test");
        for path in [
            "/assets/library/../test.glb",
            "/assets/library/test.glb",
            "/content/project.json",
            "/assets/library/sample-001.glb?x",
        ] {
            assert!(snapshot.response(path).is_none());
        }
        fs::write(root.join(MANIFEST), b"invalid sqlite").unwrap();
        assert!(Library::open(&root).is_err());
        fs::write(root.join(MANIFEST), before).unwrap();
        fs::write(root.join("models/examples/sample-001.glb"), b"damaged").unwrap();
        assert!(disk.response("/assets/library/sample-001.glb").is_none());
        assert!(Library::open(&root).is_err());
        assert!(
            snapshot
                .response("/assets/library/sample-001.glb")
                .is_none()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
#[ignore = "L2_SOURCE_ROOT points to Salvation"]
fn salvation_all_models() {
    use std::collections::{HashMap, HashSet};
    let mut seen = HashSet::new();
    let mut known = 0;
    let mut links = vec![];
    let mut stats = BTreeMap::new();
    let mut files = 0;
    let mut total = 0;
    let mut bytes = 0;
    let mut unique = HashMap::new();
    let mut saved = 0;
    let mut errors = BTreeMap::new();
    for entry in
        fs::read_dir(Path::new(&std::env::var("L2_SOURCE_ROOT").unwrap()).join("StaticMeshes"))
            .unwrap()
    {
        let path = entry.unwrap().path();
        if !path.to_string_lossy().to_lowercase().ends_with(".usx") {
            continue;
        }
        let raw = fs::read(&path).unwrap();
        let src =
            l2_import::Source::new(path.file_name().unwrap().to_str().unwrap(), &raw).unwrap();
        files += 1;
        for (id, name) in src.meshes() {
            total += 1;
            seen.insert(name.to_ascii_lowercase());
            let p = src.properties(id).unwrap();
            for (k, v) in &p.flags {
                *stats.entry(format!("{k}={v}")).or_insert(0usize) += 1;
            }
            for (n, t) in p.lods.iter().enumerate() {
                if let Some(t) = t {
                    links.push(t.to_ascii_lowercase());
                    *stats
                        .entry(format!("slot{n} self={}", t.eq_ignore_ascii_case(&name)))
                        .or_insert(0) += 1;
                }
            }

            let result = src
                .convert_resource(id, &Default::default())
                .map_err(str::to_string)
                .and_then(|(b, hull)| {
                    if !hull.is_empty() {
                        *stats.entry("hulls".into()).or_insert(0) += 1
                    }
                    geometry(&b).map_err(|e| e.to_string())?;
                    let start = 28 + u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
                    let bin = &b[start..];
                    bytes += b.len();
                    if unique.insert(blake3::hash(bin), bin.len()).is_some() {
                        saved += bin.len()
                    }
                    Ok(())
                });
            if let Err(e) = result {
                if e == "non-finite UV"
                    && matches!(
                        (id, name.as_str()),
                        (32, "FX_E_S.Flameset.fx_e_fire_ani10")
                            | (4, "Steel_castle_Ctower_S.Iron_C_side_cap")
                    )
                {
                    println!("Rejected known invalid UV0 {name} {}", src.hash);
                    known += 1;
                    continue;
                }
                println!("FAILED {name} {e}");
                *errors.entry(e).or_insert(0usize) += 1;
            }
        }
    }
    let missing = links.iter().filter(|s| !seen.contains(*s)).count();
    println!(
        "files={files} total={total} known={known} unique={} bytes={bytes} duplicate_bin={saved} missing={missing} {stats:?} {errors:?}",
        unique.len()
    );
    assert_eq!((files, total), (308, 14020));
    assert!(errors.is_empty() && missing == 0);
}

#[cfg(test)]
pub(crate) fn test_project(root: &Path) -> serde_json::Value {
    serde_json::to_value(registry::current(root).unwrap()).unwrap()
}

#[cfg(test)]
pub(crate) fn test_document(root: &Path, path: &str) -> io::Result<Vec<u8>> {
    registry::asset_bytes(root, path, MODEL_LIMIT)
}
