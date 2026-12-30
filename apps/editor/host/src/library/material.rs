#[path = "material_editor.rs"]
mod editor;
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use editor::validate;
pub(crate) use editor::{import_fields, manage, schema};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Graph {
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub fields: serde_json::Map<String, Value>,
    pub version: u32,
    pub source: String,
    pub file: String,
    pub package_hash: String,
    pub reference: i32,
    pub object: String,
    pub class: String,
    pub texture: String,
    pub input: String,
    pub mode: String,
    pub two_sided: bool,
    pub uv: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpha_ref: Option<u8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opacity: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<l2_material::Program>,
}
#[derive(Clone)]
pub(crate) struct Input {
    pub graph: Graph,
    pub textures: Vec<(String, String, Vec<u8>)>,
}
#[derive(Clone)]
pub(crate) struct Slot {
    pub(super) asset: Option<String>,
    pub file: String,
    pub reference: i32,
    pub path: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub(super) enum SurfaceRef {
    None,
    Texture(String),
    Material(String),
}

pub(super) fn assigned(
    docs: &[Document],
    inputs: &BTreeMap<String, String>,
    modes: &BTreeMap<String, TextureDisplay>,
    surface: &SurfaceRef,
) -> io::Result<Option<Graph>> {
    match surface {
        SurfaceRef::None => Ok(None),
        SurfaceRef::Material(id) => docs
            .iter()
            .find(|d| &d.id == id)
            .map(|d| Some(d.graph.clone()))
            .ok_or_else(|| invalid("Unknown material")),
        SurfaceRef::Texture(id) => {
            let display = modes.get(id).copied().unwrap_or_default().effective();
            let input = inputs.get(id).ok_or_else(|| invalid("Unknown texture"))?;
            Ok(Some(Graph {
                version: 1,
                source: input.clone(),
                file: String::new(),
                reference: 0,
                object: input
                    .rsplit_once(':')
                    .map_or(input.as_str(), |(_, path)| path)
                    .to_owned(),
                class: "Engine.Texture".into(),
                fields: Default::default(),
                texture: id.clone(),
                input: input.clone(),
                package_hash: String::new(),
                mode: match display.mode {
                    TextureMode::Mask => "mask",
                    TextureMode::Blend => "blend",
                    TextureMode::Opaque => "opaque",
                }
                .into(),
                two_sided: display.two_sided,
                uv: 0,
                alpha_ref: (display.mode == TextureMode::Mask).then_some(display.alpha_ref),
                opacity: false,
                program: None,
            }))
        }
    }
}
pub(super) fn slot_numbers(bytes: &[u8]) -> io::Result<Vec<usize>> {
    numbers_from_doc(&mesh_json(bytes)?)
}
pub(super) fn numbers_from_doc(data: &Value) -> io::Result<Vec<usize>> {
    let primitives = data["meshes"][0]["primitives"]
        .as_array()
        .ok_or_else(|| invalid("Missing primitives"))?;
    Ok(primitives
        .iter()
        .enumerate()
        .map(|(i, p)| p["extras"]["sourceSlot"].as_u64().unwrap_or(i as u64) as usize)
        .collect())
}
pub(super) fn mesh_json(bytes: &[u8]) -> io::Result<Value> {
    let header = bytes.get(12..16).ok_or_else(|| invalid("Invalid GLB"))?;
    let n = u32::from_le_bytes(header.try_into().unwrap()) as usize;
    Ok(serde_json::from_slice(
        bytes
            .get(20..20 + n)
            .ok_or_else(|| invalid("Invalid GLB header"))?,
    )?)
}
pub(crate) fn slots(bytes: &[u8]) -> io::Result<Vec<Option<Slot>>> {
    slots_from_doc(&mesh_json(bytes)?)
}
pub(super) fn slots_from_doc(data: &Value) -> io::Result<Vec<Option<Slot>>> {
    let mesh = &data["meshes"][0];
    let extras = &mesh["extras"];
    Ok(mesh["primitives"]
        .as_array()
        .ok_or_else(|| invalid("Missing primitives"))?
        .iter()
        .map(|p| {
            let slot = p["extras"]["sourceSlot"].as_u64()? as usize;
            let section = extras["sections"]
                .as_array()?
                .iter()
                .find(|s| s["slot"].as_u64() == Some(slot as u64))?;
            let link = &section["material"];
            Some(Slot {
                asset: link["asset"].as_str().map(str::to_owned),
                file: extras["source"]["file"].as_str()?.to_owned(),
                reference: link["ref"].as_i64()?.try_into().ok()?,
                path: link["path"].as_str()?.to_owned(),
            })
        })
        .collect())
}
pub(crate) fn uses(lib: &Library) -> io::Result<Vec<(String, Slot)>> {
    let mut result = Vec::new();
    for m in &lib.models {
        if let Some(mesh) = lib.scan.meshes.get(&m.id) {
            result.extend(
                mesh.links
                    .iter()
                    .flatten()
                    .cloned()
                    .map(|slot| (m.name.clone(), slot)),
            );
        }
    }
    Ok(result)
}
impl Slot {
    pub fn matches(&self, file: &str, reference: i32, path: &str) -> bool {
        self.path.eq_ignore_ascii_case(path)
            && (self.reference < 0
                || (self.reference > 0
                    && self.reference == reference
                    && self
                        .file
                        .eq_ignore_ascii_case(file.rsplit('/').next().unwrap_or(file))))
    }
}
#[derive(Serialize)]
pub(super) struct Document {
    pub(super) id: String,
    path: String,
    name: String,
    modified: bool,
    digest: String,
    pub(super) graph: Graph,
}
// Build lookup tables once per snapshot instead of searching every material and
// texture for each slot of every previously imported model in the queue.
pub(super) struct Surfaces<'a> {
    by_id: HashMap<&'a str, &'a Graph>,
    materials: HashMap<String, Vec<&'a Document>>,
    textures: HashMap<String, Vec<&'a str>>,
    inputs: &'a BTreeMap<String, String>,
    modes: &'a BTreeMap<String, TextureDisplay>,
}
impl<'a> Surfaces<'a> {
    pub(super) fn new(
        graphs: &'a [Document],
        inputs: &'a BTreeMap<String, String>,
        modes: &'a BTreeMap<String, TextureDisplay>,
    ) -> Self {
        let mut index = Self {
            by_id: HashMap::new(),
            materials: HashMap::new(),
            textures: HashMap::new(),
            inputs,
            modes,
        };
        for doc in graphs {
            index.by_id.insert(&doc.id, &doc.graph);
            index
                .materials
                .entry(doc.graph.object.to_ascii_lowercase())
                .or_default()
                .push(doc);
        }
        for (id, source) in inputs {
            if let Some((_, path)) = source.split_once("#Engine.Texture:") {
                index
                    .textures
                    .entry(path.to_ascii_lowercase())
                    .or_default()
                    .push(id);
            }
        }
        index
    }

    fn texture(&self, id: &str) -> Option<Graph> {
        assigned(
            &[],
            self.inputs,
            self.modes,
            &SurfaceRef::Texture(id.to_owned()),
        )
        .ok()
        .flatten()
    }

    pub(super) fn target(&self, slot: &Slot) -> Option<&'a str> {
        if let Some(id) = slot.asset.as_deref() {
            if let Some((k, _)) = self.inputs.get_key_value(id) {
                return Some(k);
            }
            return self.by_id.get_key_value(id).map(|(k, _)| *k);
        }
        let name = slot.path.to_ascii_lowercase();
        let mut docs = self
            .materials
            .get(&name)
            .into_iter()
            .flatten()
            .filter(|doc| {
                let g = &doc.graph;
                slot.matches(&g.file, g.reference, &g.object)
            });
        let images = self
            .textures
            .get(&name)
            .map(Vec::as_slice)
            .unwrap_or_default();
        match (docs.next(), images) {
            (Some(doc), []) if docs.next().is_none() => Some(&doc.id),
            (None, [id]) => Some(*id),
            _ => None,
        }
    }
    pub(super) fn bindings(&self, bytes: &[u8]) -> io::Result<Vec<Option<Graph>>> {
        Ok(self.bind_links(&slots(bytes)?))
    }
    pub(super) fn bind_links(&self, links: &[Option<Slot>]) -> Vec<Option<Graph>> {
        links
            .iter()
            .map(|s| {
                s.as_ref()
                    .and_then(|slot| self.target(slot))
                    .and_then(|id| {
                        if self.inputs.contains_key(id) {
                            self.texture(id)
                        } else {
                            self.by_id.get(id).map(|g| (**g).clone())
                        }
                    })
            })
            .collect()
    }
}
pub(super) fn load(root: &Path, project: &Project) -> io::Result<Vec<Document>> {
    load_cached(root, project, None, None)
}
pub(super) fn load_cached(
    root: &Path,
    project: &Project,
    cache: Option<(&Library, &scan::Scan)>,
    db: Option<&rusqlite::Connection>,
) -> io::Result<Vec<Document>> {
    let owned = if db.is_none() && project.assets.iter().any(|a| a.kind == "material") {
        Some(registry::open(root)?)
    } else {
        None
    };
    let db = db.or(owned.as_ref());
    let mut hashes = HashMap::<String, String>::new();
    if let Some(db) = db {
        let mut stmt =
            registry::sql(db.prepare("SELECT id,digest FROM assets WHERE kind='material'"))?;
        let mut rows = registry::sql(stmt.query([]))?;
        while let Some(row) = registry::sql(rows.next())? {
            hashes.insert(registry::sql(row.get(0))?, registry::sql(row.get(1))?);
        }
    }
    let cached: HashMap<_, _> = cache
        .into_iter()
        .flat_map(|(old, _)| old.graphs.iter())
        .map(|doc| (doc.path.as_str(), doc))
        .collect();
    let mut graphs = vec![];
    let mut seen = BTreeSet::new();
    let inputs: HashMap<_, _> = project
        .assets
        .iter()
        .filter(|a| a.kind == "texture")
        .map(|a| (a.id.as_str(), a.source.as_str()))
        .collect();
    for a in &project.assets {
        if !seen.insert(&a.id) {
            return Err(invalid("Duplicate AssetId"));
        }
        if a.kind != "material" {
            continue;
        }
        if !a.path.starts_with("materials/") || !a.path.ends_with(".json") {
            return Err(invalid("Invalid material path"));
        }
        let (g, digest) = if let Some(doc) = cached.get(a.path.as_str())
            && hashes.get(&a.id) == Some(&doc.digest)
        {
            (doc.graph.clone(), doc.digest.clone())
        } else {
            let bytes =
                registry::document(db.ok_or_else(|| invalid("No project"))?, &a.path, 65536)?;
            (
                serde_json::from_slice::<Graph>(&bytes)?,
                blake3::hash(&bytes).to_hex().to_string(),
            )
        };
        if g.program.as_ref().is_some_and(|p| {
            !p.valid()
                || p.layers[0].texture != g.texture
                || p.layers
                    .iter()
                    .any(|l| inputs.get(l.texture.as_str()).copied() != Some(l.input.as_str()))
        }) || g.version != 1
            || g.uv > 1
            || g.source != a.source
            || !matches!(g.mode.as_str(), "mask" | "blend" | "opaque")
            || !(g.texture.is_empty() && g.input.is_empty())
                && inputs.get(g.texture.as_str()).copied() != Some(g.input.as_str())
        {
            return Err(invalid("Invalid material graph"));
        }
        graphs.push(Document {
            id: a.id.clone(),
            path: a.path.clone(),
            name: a.name.clone(),
            modified: digest != a.imported_blake3,
            digest,
            graph: g,
        })
    }
    Ok(graphs)
}

pub(crate) fn key(prefix: &str, source: &str) -> String {
    format!(
        "{prefix}-{}",
        &blake3::hash(source.as_bytes()).to_hex()[..32]
    )
}
pub(crate) fn publish(
    root: &Path,
    library: &mut Library,
    items: Vec<Input>,
    selection: &str,
    preview: bool,
) -> io::Result<Vec<u8>> {
    if preview && !selection.is_empty() {
        return Err(invalid("Invalid preview"));
    }
    let old = import::manifest(root)?;
    let mut project: Project = match &old {
        Some(bytes) => registry::read(root, bytes)?,
        None => Project {
            version: 1,
            root_maps: vec![],
            lods: Default::default(),
            mesh_settings: Default::default(),
            sound_settings: Default::default(),
            texture_modes: Default::default(),
            assignments: Default::default(),
            assets: vec![],
        },
    };
    let mut pending = Vec::new();
    let mut seen = HashMap::new();
    let mut token = blake3::Hasher::new();
    token.update(old.as_deref().unwrap_or_default());
    let mut rows = vec![];
    let mut textures = 0;
    for Input {
        graph: g,
        textures: inputs,
    } in items
    {
        let graph_id = key("mat", &g.source);
        let (graph_path, _) = AssetFormat::Material.destination(&g.object)?;
        let mut images = Vec::new();
        let mut files = Vec::new();
        for (input, object, png) in &inputs {
            let (path, name) = AssetFormat::Texture.destination(object)?;
            if preview {
                images.push(STANDARD.encode(png));
            }
            files.push((
                "texture",
                key("tex", input),
                path,
                input,
                name,
                png.as_slice(),
            ));
        }
        let mut conflict = false;
        let mut created = false;
        let json = serde_json::to_vec_pretty(&g)?;
        files.push((
            "material",
            graph_id,
            graph_path.clone(),
            &g.source,
            g.object.rsplit('.').next().unwrap(),
            json.as_slice(),
        ));
        for (kind, id, path, source, label, bytes) in files {
            let hash = blake3::hash(bytes).to_hex().to_string();
            token.update(id.as_bytes()).update(hash.as_bytes());
            if let Some(first) = seen.insert(id.clone(), hash.clone()) {
                if first != hash {
                    return Err(invalid("Conflicting dependency"));
                }
                continue;
            }
            if let Some(existing) = project
                .assets
                .iter()
                .find(|a| a.id == id || a.path.to_lowercase() == path.to_lowercase())
            {
                if existing.id != id
                    || existing.source != *source
                    || existing.path != path
                    || existing.kind != kind
                    || existing.imported_blake3 != hash
                    || registry::asset_bytes(root, &existing.path, 24 << 20)? != bytes
                {
                    if preview {
                        conflict = true;
                        continue;
                    }
                    return Err(invalid(format!("Conflict · {path}")));
                }
                continue;
            }
            if root.join(&path).try_exists()? {
                if preview {
                    conflict = true;
                    continue;
                }
                return Err(invalid(format!("File exists · {path}")));
            }
            if kind == "texture" {
                textures += 1
            } else {
                created = true
            }
            project.assets.push(Asset {
                id,
                path: path.clone(),
                name: label.into(),
                kind: kind.into(),
                source: source.clone(),
                imported_blake3: hash,
            });
            pending.push((path, bytes.to_vec()));
        }
        rows.push(json!({"graph":g,"target":graph_path,"images":images,"created":created,"conflict":conflict}));
    }
    let digest = token.finalize().to_hex().to_string();
    if !selection.is_empty() {
        if digest != selection || pending.is_empty() {
            return Err(invalid("Stale or conflicting plan"));
        }
        *library = import::publish(root, old, project, pending)?;
    }
    Ok(serde_json::to_vec(
        &json!({"rows":rows,"token":digest,"textures":textures}),
    )?)
}
pub(crate) fn png(w: usize, h: usize, pixels: &[u8]) -> io::Result<Vec<u8>> {
    texture::encode_pixels(w, h, pixels, false)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_alpha_modes() {
        let inputs = BTreeMap::from([("a".into(), "p#Engine.Texture:p.a".into())]);
        for (flag, mode, threshold) in [
            (None, "opaque", None),
            (Some(TextureMode::Mask), "mask", Some(128)),
            (Some(TextureMode::Blend), "blend", None),
        ] {
            let modes = flag
                .map(|mode| {
                    (
                        "a".into(),
                        TextureDisplay {
                            source: DisplaySettings {
                                mode,
                                ..Default::default()
                            },
                            custom: None,
                        },
                    )
                })
                .into_iter()
                .collect();
            let g = assigned(&[], &inputs, &modes, &SurfaceRef::Texture("a".into()))
                .unwrap()
                .unwrap();
            assert_eq!((g.mode.as_str(), g.alpha_ref), (mode, threshold));
        }
    }
    fn item(name: &str) -> Input {
        let input = "Textures/Test.utx#Engine.Texture:Test.Wood";
        Input {
            graph: Graph {
                fields: Default::default(),
                version: 1,
                source: format!("Textures/Test.utx#Engine.Shader:Test.{name}"),
                file: "Textures/Test.utx".into(),
                package_hash: "a".repeat(64),
                reference: if name == "A" { 1 } else { 2 },
                object: format!("Test.{name}"),
                class: "Engine.Shader".into(),
                texture: key("tex", input),
                input: input.into(),
                mode: "opaque".into(),
                two_sided: true,
                uv: 0,
                alpha_ref: None,
                opacity: false,
                program: None,
            },
            textures: vec![(
                input.into(),
                "Test.Wood".into(),
                png(1, 1, &[1, 2, 3, 255]).unwrap(),
            )],
        }
    }

    #[test]
    fn reimport_preserves_edits_and_rolls_back_updates() {
        let root = std::env::temp_dir().join(format!("l2-repeat-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut library = Library::open(&root).unwrap();
        let mut run = |value: u8, selection: &str, fail: bool| {
            let mut batch = Batch::new(&root)?;
            let mut mat = item("A");
            mat.graph.alpha_ref = Some(value);
            batch.attempt(|b| b.material(mat))?;
            let data = batch.finish(&mut library, json!({}), selection, &mut |e| {
                if fail && e["step"] == "finalize" {
                    Err(invalid("cancel"))
                } else {
                    Ok(())
                }
            })?;
            Ok::<Value, io::Error>(serde_json::from_slice(&data)?)
        };
        let first = run(1, "", false).unwrap();
        run(1, first["digest"].as_str().unwrap(), false).unwrap();
        let p = "materials/Test/A.json";
        let save = |v: &[u8]| {
            registry::edit(&root, &registry::revision(&root).unwrap().unwrap(), p, v).unwrap()
        };
        let old = registry::asset_bytes(&root, p, 65536).unwrap();
        let plan = run(2, "", false).unwrap();
        assert_eq!(plan["files"], 1);
        let digest = plan["digest"].as_str().unwrap();
        assert!(run(2, digest, true).is_err());
        assert_eq!(old, registry::asset_bytes(&root, p, 65536).unwrap());
        run(2, digest, false).unwrap();
        assert_ne!(old, registry::asset_bytes(&root, p, 65536).unwrap());
        save(&old);
        let repeat = run(2, "", false).unwrap();
        assert_eq!(repeat["report"]["preserved"][0], "materials/Test/A.json");
        assert!(run(3, "", false).is_err());
        let mut mode_run = |mode: &str, selection: &str, confirm: bool| -> io::Result<Value> {
            let mut b = Batch::new(&root)?;
            b.configure(
                &json!({"importMode":mode,"selection":selection,"overwriteConfirmed":confirm}),
            )?;
            let mut mat = item("A");
            mat.graph.alpha_ref = Some(2);
            b.attempt(|b| b.material(mat))?;
            Ok(serde_json::from_slice(&b.finish(
                &mut library,
                json!({}),
                selection,
                &mut |_| Ok(()),
            )?)?)
        };
        assert_eq!(mode_run("new", "", false).unwrap()["files"], 0);
        assert_eq!(mode_run("update", "", false).unwrap()["files"], 0);
        let force = mode_run("overwrite", "", false).unwrap();
        assert_eq!(force["files"], 1);
        let digest = force["digest"].as_str().unwrap();
        assert!(mode_run("overwrite", digest, false).is_err());
        assert_eq!(old, registry::asset_bytes(&root, p, 65536).unwrap());
        let mut changed = old.clone();
        changed.push(b' ');
        save(&changed);
        assert!(mode_run("overwrite", digest, true).is_err());
        assert_eq!(registry::asset_bytes(&root, p, 65536).unwrap(), changed);
        save(&old);
        let fresh = mode_run("overwrite", "", false).unwrap();
        mode_run("overwrite", fresh["digest"].as_str().unwrap(), true).unwrap();
        assert_ne!(old, registry::asset_bytes(&root, p, 65536).unwrap());
        save(&old);
        assert_eq!(old, registry::asset_bytes(&root, p, 65536).unwrap());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn mixed_selection_publishes_once_and_deduplicates_shared_texture() {
        let root = std::env::temp_dir().join(format!(
            "l2-mixed-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut library = Library::open(&root).unwrap();
        let run = |library: &mut Library, selection: &str| {
            let mut batch = Batch::new(&root).unwrap();
            let mat = item("A");
            let (source, name, bytes) = mat.textures[0].clone();
            assert!(
                batch
                    .attempt(|b| b.texture(&source, &name, bytes.clone()))
                    .unwrap()
            );
            assert!(batch.attempt(|b| b.material(mat)).unwrap());
            assert!(
                batch
                    .attempt(|b| {
                        b.texture("new", "Test.Other", bytes)?;
                        Err(invalid("bad input"))
                    })
                    .is_err()
            );
            let mut events = Vec::new();
            let result = batch.finish(library, json!({"ids":[1,2]}), selection, &mut |e| {
                events.push(e);
                Ok(())
            });
            if result.is_ok() && !selection.is_empty() {
                assert_eq!(events.len(), 3);
                assert_eq!(events[0]["step"], "files");
                assert_eq!(events[0]["done"], 0);
                assert_eq!(events[1]["done"], 1);
                assert_eq!(events[2]["step"], "finalize");
                assert_eq!(events[2]["done"], 2);
            } else {
                assert!(events.is_empty());
            }
            result
        };
        let plan: Value = serde_json::from_slice(&run(&mut library, "").unwrap()).unwrap();
        assert_eq!(plan["files"], 2);
        assert!(run(&mut library, "stale").is_err());
        assert!(!root.join(MANIFEST).exists());
        run(&mut library, plan["digest"].as_str().unwrap()).unwrap();
        let project: Project = registry::current(&root).unwrap();
        assert_eq!(project.assets.len(), 2);
        assert!(!root.join("textures/Test/Other.png").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn material_batch_is_guarded_and_shares_texture() {
        let dir = std::env::temp_dir().join(format!(
            "l2-material-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let mut library = Library::open(&root).unwrap();
        let batch = || vec![item("A"), item("B")];
        let plan: Value =
            serde_json::from_slice(&publish(&root, &mut library, batch(), "", false).unwrap())
                .unwrap();
        assert_eq!(plan["textures"], 1);
        assert!(publish(&root, &mut library, batch(), "invalid", false).is_err());
        assert!(!root.join(MANIFEST).exists());
        publish(
            &root,
            &mut library,
            batch(),
            plan["token"].as_str().unwrap(),
            false,
        )
        .unwrap();
        let project: Project = registry::current(&root).unwrap();
        assert_eq!(project.assets.len(), 3);
        let again: Value =
            serde_json::from_slice(&publish(&root, &mut library, batch(), "", false).unwrap())
                .unwrap();
        assert_eq!(again["textures"], 0);
        assert!(
            again["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["created"] == false)
        );
        let catalog: Value = serde_json::from_slice(&library.catalog).unwrap();
        let a = &catalog["materials"][0];
        let mut q = json!({"id":a["id"],"digest":a["digest"],"changes":{"texture":"unknown","mode":"mask","alphaRef":76,"twoSided":false}});
        assert!(save(&root, &mut library, &q).is_err());
        q["changes"]["texture"] = a["graph"]["texture"].clone();
        save(&root, &mut library, &q).unwrap();
        let reopened: Value =
            serde_json::from_slice(&Library::open(&root).unwrap().catalog).unwrap();
        assert_eq!(reopened["materials"][0]["graph"]["alphaRef"], 76);
        assert_eq!(reopened["materials"][0]["modified"], true);
        assert_eq!(reopened["materials"][1], catalog["materials"][1]);
        assert!(save(&root, &mut library, &q).is_err());
        let path = root.join("textures/Test/Wood.png");
        fs::write(&path, b"local edit").unwrap();
        assert!(publish(&root, &mut library, batch(), "", false).is_err());
        let preview: Value = serde_json::from_slice(
            &publish(&root, &mut library, vec![item("A")], "", true).unwrap(),
        )
        .unwrap();
        assert_eq!(preview["rows"][0]["conflict"], true);
        assert!(!preview["rows"][0]["images"][0].as_str().unwrap().is_empty());
        assert!(publish(&root, &mut library, batch(), "invalid", true).is_err());
        assert_eq!(fs::read(path).unwrap(), b"local edit");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn section_order_and_local_package_are_preserved() {
        let extras = json!({"source":{"file":"deco.usx"},"sections":[
            {"slot":0,"material":{"path":"deco.Unused","ref":2}},
            {"slot":4,"material":{"path":"deco.Wood","ref":5}},
            {"slot":6,"material":{"path":"stone.Rock","ref":-3}}]});
        let body = serde_json::to_vec(&json!({"meshes":[{"extras":extras,"primitives":[
            {"extras":{"sourceSlot":6}},{"extras":{"sourceSlot":4}}]}]}))
        .unwrap();
        let mut data = vec![0; 20];
        data[12..16].copy_from_slice(&(body.len() as u32).to_le_bytes());
        data.extend(body);
        let slots = slots(&data).unwrap();
        assert!(
            slots[0]
                .as_ref()
                .unwrap()
                .matches("Textures/Stone.utx", 42, "Stone.Rock")
        );
        let local = slots[1].as_ref().unwrap();
        assert!(local.matches("StaticMeshes/deco.usx", 5, "deco.Wood"));
        assert!(!local.matches("Textures/deco.utx", 5, "deco.Wood"));
        assert!(!local.matches("StaticMeshes/deco.usx", 4, "deco.Wood"));
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Changes {
    texture: String,
    mode: String,
    two_sided: bool,
    alpha_ref: Option<u8>,
    #[serde(default)]
    fields: Option<serde_json::Map<String, Value>>,
    #[serde(default)]
    program: Option<l2_material::Program>,
}

pub(crate) fn save(root: &Path, library: &mut Library, q: &Value) -> io::Result<Vec<u8>> {
    let edit: Changes = serde_json::from_value(q["changes"].clone())
        .map_err(|_| invalid("Invalid material graph"))?;
    if !matches!(edit.mode.as_str(), "opaque" | "mask" | "blend")
        || (edit.mode == "mask") != edit.alpha_ref.is_some()
    {
        return Err(invalid("Invalid material graph"));
    }
    let manifest = import::manifest(root)?.ok_or_else(|| invalid("Project required"))?;
    let project: Project = registry::read(root, &manifest)?;
    let mut docs = load(root, &project)?;
    let doc = docs
        .iter_mut()
        .find(|d| q["id"] == d.id)
        .ok_or_else(|| invalid("Invalid material graph"))?;
    if q["digest"] != doc.digest {
        return Err(invalid("Material changed on disk"));
    }
    let path = doc.path.clone();
    let g = &mut doc.graph;
    if let Some(fields) = edit.fields {
        if g.class == "Engine.TexCoordSource" {
            g.uv = fields
                .get("SourceChannel")
                .map_or(Some(0), Value::as_u64)
                .filter(|v| *v <= 1)
                .ok_or_else(|| invalid("Unsupported UV channel"))? as u8;
        }
        g.fields = fields;
    }
    if edit.texture.is_empty() && !g.fields.is_empty() {
        g.texture.clear();
        g.input.clear()
    } else {
        let t = project
            .assets
            .iter()
            .find(|t| t.kind == "texture" && t.id == edit.texture)
            .ok_or_else(|| invalid("Invalid material graph"))?;
        g.texture = t.id.clone();
        g.input = t.source.clone();
    }
    if let Some(mut program) = edit.program {
        for layer in &mut program.layers {
            let t = project
                .assets
                .iter()
                .find(|t| t.kind == "texture" && t.id == layer.texture)
                .ok_or_else(|| invalid("Invalid material graph"))?;
            layer.input = t.source.clone();
        }
        if !program.valid() || program.layers[0].texture != g.texture {
            return Err(invalid("Invalid material graph"));
        }
        g.program = Some(program);
    } else if g.program.is_some() {
        return Err(invalid("Invalid material graph"));
    }
    g.mode = edit.mode;
    g.alpha_ref = edit.alpha_ref;
    g.two_sided = edit.two_sided;
    g.opacity = g.class == "Engine.Shader" && g.mode != "opaque";
    let data = serde_json::to_vec_pretty(g)?;
    if data.len() > 65536 {
        return Err(invalid("Invalid material graph"));
    }
    doc.digest = blake3::hash(&data).to_hex().to_string();
    doc.modified = project
        .assets
        .iter()
        .any(|a| a.id == doc.id && a.imported_blake3 != doc.digest);
    validate(&docs, &project, &schema())?;
    let next = Library::with_graphs(library, root, project, docs)?;
    registry::edit(root, &manifest, &path, &data)?;
    *library = next;
    Ok(library.catalog.clone())
}

pub(crate) fn preview_slots(
    bytes: &[u8],
    graphs: &[Graph],
    inputs: &BTreeMap<String, String>,
) -> io::Result<Value> {
    let docs: Vec<_> = graphs
        .iter()
        .map(|g| Document {
            id: key("mat", &g.source),
            graph: g.clone(),
            path: String::new(),
            modified: false,
            digest: String::new(),
            name: g.object.clone(),
        })
        .collect();
    let mesh = mesh_json(bytes)?;
    let extra = &mesh["meshes"][0]["extras"];
    let (vertices, triangles, sections) = super::geometry(bytes)?;
    let warnings = ["zeroNormals", "partialUV", "faceNormals", "shortNormals"]
        .map(|k| extra[k].as_array().map_or(0, Vec::len));
    Ok(
        json!({"vertices":vertices,"triangles":triangles,"sections":sections,"warnings":warnings,"slot_numbers":slot_numbers(bytes)?,"slots":Surfaces::new(&docs,inputs,&BTreeMap::new()).bindings(bytes)?,"materials":docs}),
    )
}
