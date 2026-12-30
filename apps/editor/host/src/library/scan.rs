//! In-memory facts for batch publication. Rebuild bindings against the new
//! project, even if the geometry that references a material hasn't changed.
use super::*;
mod cache;
use std::{collections::HashMap, sync::Arc, time::SystemTime};

#[derive(PartialEq, Eq)]
struct Stamp(u64, SystemTime, Option<SystemTime>);
#[derive(Default)]
pub(super) struct Scan {
    root: PathBuf,
    stamps: HashMap<String, Stamp>,
    pub rewritten: std::collections::HashSet<String>,
    pub folders: Vec<String>,
    pub targets: HashMap<String, Vec<Option<String>>>,
    pub graph_index: HashMap<String, usize>,
    pub inputs: BTreeMap<String, String>,
    pub modes: BTreeMap<String, TextureDisplay>,
    pub meshes: HashMap<String, Arc<MeshFacts>>,
}

impl Scan {
    // The folder listing already visits each directory. On Windows it also
    // supplies file size and timestamps without opening every file again.
    pub fn collect(root: &Path) -> io::Result<Self> {
        let mut scan = Self {
            root: root.to_owned(),
            ..Default::default()
        };
        let mut pending = vec![String::new()];
        while let Some(parent) = pending.pop() {
            for entry in fs::read_dir(root.join(&parent))? {
                let entry = entry?;
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if name.starts_with('.') || name.contains(['\\', ':']) {
                    continue;
                }
                let relative = if parent.is_empty() {
                    name
                } else {
                    format!("{parent}/{name}")
                };
                let ty = entry.file_type()?;
                if ty.is_dir() {
                    if local(root, &relative).is_err() {
                        continue;
                    }
                    pending.push(relative.clone());
                    scan.folders.push(relative);
                } else if ty.is_file() && relative.ends_with(".glb") {
                    if let Ok(meta) = entry.metadata()
                        && let Ok(time) = meta.modified()
                    {
                        scan.stamps
                            .insert(relative, Stamp(meta.len(), time, meta.created().ok()));
                    }
                }
            }
        }
        scan.folders.sort();
        Ok(scan)
    }
    pub fn unchanged(&self, old: &Self, path: &str) -> bool {
        self.root == old.root
            && !self.rewritten.contains(path)
            && self
                .stamps
                .get(path)
                .is_some_and(|s| Some(s) == old.stamps.get(path))
    }
}

pub(super) struct MeshFacts {
    pub path: String,
    pub skinned: bool,
    pub hash: blake3::Hash,
    pub bytes: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub sections: usize,
    pub bone_count: usize,
    pub has_head: bool,
    pub slot_numbers: Vec<usize>,
    pub links: Vec<Option<material::Slot>>,
}
impl MeshFacts {
    fn decode(root: &Path, asset: &Asset, skinned: bool) -> io::Result<Self> {
        let bytes = read_limited(&local(root, &asset.path)?, MODEL_LIMIT)?;
        let g = gltf::Gltf::from_slice(&bytes).map_err(|e| invalid(format!("Invalid GLB: {e}")))?;
        let (vertices, triangles, sections) = inspect_glb(&g, skinned)?;
        let doc = material::mesh_json(&bytes)?;
        let (bone_count, has_head) = if skinned {
            skin::skeleton(&g)?;
            let skin = g.skins().next().ok_or_else(|| invalid("Missing skin"))?;
            (
                skin.joints().count(),
                skin.joints().any(|n| {
                    doc["nodes"][n.index()]["name"]
                        .as_str()
                        .is_some_and(|s| s.replace(' ', "_").eq_ignore_ascii_case("bip01_head"))
                }),
            )
        } else {
            (0, false)
        };
        let hash = blake3::hash(&bytes);
        let slot_numbers = material::numbers_from_doc(&doc)?;
        let links = material::slots_from_doc(&doc)?;
        let len = bytes.len();

        Ok(Self {
            path: asset.path.clone(),
            skinned,
            hash,
            bytes: len,
            vertices,
            triangles,
            sections,
            bone_count,
            has_head,
            slot_numbers,
            links,
        })
    }
}

impl Scan {
    // Preserve the first reported error in manifest order.
    // Decode only misses on worker threads. Bound results retained by each
    // chunk by both source size and model count.
    pub fn prepare(
        &mut self,
        previous: Option<&Library>,
        assets: &[Asset],
        db: Option<&rusqlite::Connection>,
    ) -> io::Result<BTreeMap<String, DiskModel>> {
        let persisted = if let (None, Some(db)) = (previous, db) {
            self.restore(db)?
        } else {
            HashMap::new()
        };
        let mut disk = BTreeMap::new();
        let mut models = assets
            .iter()
            .filter(|a| matches!(a.kind.as_str(), "model" | "skeletal"))
            .peekable();
        let mut chunk = Vec::new();
        while models.peek().is_some() {
            chunk.clear();
            let mut misses = vec![];
            let mut bytes = 0;
            while let Some(asset) = models.next() {
                let skinned = asset.kind == "skeletal";
                if asset.id.is_empty()
                    || asset.id.len() > 64
                    || !asset
                        .id
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                    || asset.name.trim().is_empty()
                    || !asset.path.starts_with(if skinned {
                        "skeletal-meshes/"
                    } else {
                        "models/"
                    })
                    || !asset.path.ends_with(".glb")
                {
                    return Err(invalid(format!("Invalid model: {}", asset.id)));
                }
                let cached = previous
                    .filter(|old| self.unchanged(&old.scan, &asset.path))
                    .and_then(|old| old.scan.meshes.get(&asset.id))
                    .or_else(|| persisted.get(&asset.id))
                    .filter(|m| m.path == asset.path && m.skinned == skinned);
                if cached.is_none() {
                    misses.push(asset);
                    bytes += self
                        .stamps
                        .get(&asset.path)
                        .map_or(MODEL_LIMIT, |s| s.0.min(MODEL_LIMIT as u64) as usize);
                }
                chunk.push((asset, cached));
                if misses.len() >= 128 || bytes >= TOTAL_LIMIT {
                    break;
                }
            }
            let mut fresh = crate::workers::map(&misses, crate::workers::limit(), |asset| {
                MeshFacts::decode(&self.root, asset, asset.kind == "skeletal")
            })?
            .into_iter();
            for (asset, cached) in chunk.drain(..) {
                let url = format!("/assets/library/{}.glb", asset.id);
                let facts = if let Some(mesh) = cached {
                    mesh.clone()
                } else {
                    Arc::new(
                        fresh
                            .next()
                            .unwrap()
                            .map_err(|e| invalid(format!("{}: {e}", asset.path)))?,
                    )
                };
                disk.insert(
                    url,
                    DiskModel {
                        root: self.root.clone(),
                        path: asset.path.clone(),
                        hash: facts.hash,
                        skinned: facts.skinned,
                    },
                );
                if self.meshes.insert(asset.id.clone(), facts).is_some() {
                    return Err(invalid("Duplicate AssetId"));
                }
            }
        }
        Ok(disk)
    }
}

#[test]
#[ignore = "read-only benchmark of an existing content library"]
fn benchmark_import_refresh() -> io::Result<()> {
    use std::time::Instant;
    let root = crate::content_root(Path::new("../../.."))?;
    let manifest = registry::revision(&root)?.unwrap();
    let project = registry::read(&root, &manifest)?;
    let start = Instant::now();
    let cold = Library::snapshot(&root, project)?;
    eprintln!(
        "cold {:?}, {} models, {} catalog bytes",
        start.elapsed(),
        cold.scan.meshes.len(),
        cold.catalog.len()
    );
    for _ in 0..2 {
        let project = registry::read(&root, &manifest)?;
        let start = Instant::now();
        let warm = Library::refresh(&root, project, Some(&cold), &BTreeMap::new(), None)?;
        let elapsed = start.elapsed();
        let hits = warm
            .scan
            .meshes
            .iter()
            .filter(|(k, v)| Arc::ptr_eq(&cold.scan.meshes[*k], v))
            .count();
        eprintln!("warm {elapsed:?}, reused {hits} meshes");
        assert!(cold.catalog == warm.catalog);
        assert_eq!(
            cold.disk_models.keys().collect::<Vec<_>>(),
            warm.disk_models.keys().collect::<Vec<_>>()
        );
    }
    Ok(())
}
#[test]
#[ignore = "Rebuild mesh cache for a database copy against the installed content"]
fn staged_mesh_index() -> io::Result<()> {
    let root = crate::content_root(Path::new("../../.."))?;
    let copy = PathBuf::from(std::env::var_os("L2_INDEX_COPY").expect("Set L2_INDEX_COPY"))
        .canonicalize()?;
    assert_ne!(root, copy);
    let rev = registry::revision(&copy)?.unwrap();
    let mut last = None;
    for _ in 0..2 {
        let project = registry::fresh(&copy, &rev)?;
        let start = std::time::Instant::now();
        let lib = registry::write(&copy, Some(&rev), |db| {
            Library::refresh(&root, project, None, &BTreeMap::new(), Some(db))
        })?;
        eprintln!(
            "Indexed snapshot {:?}, {} models, {} preview bytes",
            start.elapsed(),
            lib.models.len(),
            lib.files.values().map(Vec::len).sum::<usize>()
        );
        assert_eq!(lib.scan.meshes.len(), lib.models.len());
        let mut summary = blake3::Hasher::new();
        for m in &lib.models {
            summary.update(&serde_json::to_vec(&lib.card(&m.id)?)?);
            if m.profile.is_some() {
                assert!(!lib.detail(m)?.bones.is_empty());
            }
        }
        let digest = summary.finalize();
        eprintln!("Cards {digest}");
        if let Some(old) = last {
            assert_eq!(digest, old)
        }
        last = Some(digest);
    }
    Ok(())
}
