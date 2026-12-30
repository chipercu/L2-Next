//! Stage one selection across packages before publishing any files.
use super::*;
use serde_json::{Value, json};

const RAM: usize = 128 << 20;
struct Spill {
    path: PathBuf,
    file: fs::File,
    chunk: std::sync::Arc<import::TempChunk>,
    len: usize,
}
impl Spill {
    fn new(root: &Path) -> io::Result<Self> {
        let parent = root
            .parent()
            .ok_or_else(|| invalid("Missing project root"))?;
        let dir = super::pack::dir(parent, "target")?;
        let path = dir.join(format!(
            "import-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let file = fs::File::create_new(&path)?;
        Ok(Self {
            chunk: std::sync::Arc::new(import::TempChunk(path.clone())),
            path,
            file,
            len: 0,
        })
    }
    fn append(&mut self, bytes: &[u8]) -> io::Result<import::SourceRange> {
        use std::io::Write;
        let offset = self.len;
        self.file.write_all(bytes)?;
        self.len += bytes.len();
        Ok(import::SourceRange {
            chunk: Some(self.chunk.clone()),
            root: self.path.parent().unwrap().into(),
            file: self
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            offset,
            len: bytes.len(),
            hash: blake3::hash(bytes),
        })
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    New,
    Update,
    Overwrite,
}
pub(crate) struct Batch<'a> {
    root: &'a Path,
    old: Option<Vec<u8>>,
    project: Project,
    spill: Option<Spill>,
    planning: bool,
    staging_error: Option<String>,
    staged_bytes: u64,
    by_id: BTreeMap<String, usize>,
    by_path: BTreeMap<String, usize>,
    pending: Vec<(String, Vec<u8>)>,
    deferred: BTreeMap<String, import::SourceRange>,
    size: usize,
    metadata_changes: usize,
    mode: Mode,
    initial: usize,
    updates: Vec<(usize, Vec<u8>)>,
    update_positions: std::collections::HashMap<usize, usize>,
    checked: BTreeMap<String, String>,
    preserved: std::collections::BTreeSet<String>,
}
impl<'a> Batch<'a> {
    pub fn new(root: &'a Path) -> io::Result<Self> {
        let old = import::manifest(root)?;
        let project: Project = match &old {
            Some(data) => registry::read(root, data)?,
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
        Ok(Self {
            root,
            old,
            mode: Mode::Update,
            metadata_changes: 0,
            spill: None,
            planning: false,
            staging_error: None,
            staged_bytes: 0,
            by_id: project
                .assets
                .iter()
                .enumerate()
                .map(|(i, a)| (a.id.clone(), i))
                .collect(),
            by_path: project
                .assets
                .iter()
                .enumerate()
                .map(|(i, a)| (a.path.to_lowercase(), i))
                .collect(),
            initial: project.assets.len(),
            updates: vec![],
            update_positions: Default::default(),
            checked: Default::default(),
            preserved: Default::default(),
            project,
            pending: vec![],
            deferred: Default::default(),
            size: 0,
        })
    }

    pub(crate) fn configure(&mut self, q: &Value) -> io::Result<()> {
        self.planning =
            q["op"] == "importSelection" && q["selection"].as_str().unwrap_or_default().is_empty();
        self.mode = match q.get("importMode").and_then(Value::as_str).unwrap_or("new") {
            "new" => Mode::New,
            "update" => Mode::Update,
            "overwrite" => {
                if !q["selection"].as_str().unwrap_or_default().is_empty()
                    && q["overwriteConfirmed"] != true
                {
                    return Err(invalid("Overwrite confirmation required"));
                }
                Mode::Overwrite
            }
            _ => return Err(invalid("Invalid import mode")),
        };
        Ok(())
    }
    pub(crate) fn existing_sources(&self) -> std::collections::HashMap<&str, &str> {
        if self.mode != Mode::New {
            return Default::default();
        }
        self.project.assets[..self.initial]
            .iter()
            .filter(|a| a.kind != "textureAnimation")
            .map(|a| (a.source.as_str(), a.path.as_str()))
            .collect()
    }
    pub(super) fn reuse_asset(&self, key: &str, source: &str) -> io::Result<bool> {
        if self.mode == Mode::New
            && let Some(&i) = self.by_id.get(key)
            && i < self.initial
            && self.project.assets[i].source == source
        {
            if !registry::is_document(&self.project.assets[i].path) {
                local(self.root, &self.project.assets[i].path)?;
            }
            return Ok(true);
        }
        Ok(false)
    }
    pub(crate) fn reuse_texture(&self, source: &str) -> io::Result<bool> {
        self.reuse_asset(&material::key("tex", source), source)
    }
    pub(crate) fn annotate(root: &Path, page: &mut Value) -> io::Result<()> {
        use rusqlite::OptionalExtension;
        if !root.join(MANIFEST).try_exists()? {
            return Ok(());
        }
        let db = registry::open(root)?;
        let mut stmt = registry::sql(
            db.prepare("SELECT path FROM assets WHERE source=? ORDER BY ordinal DESC LIMIT 1"),
        )?;
        if let Some(rows) = page["rows"].as_array_mut() {
            for row in rows {
                let file = row["file"].as_str().unwrap_or_default();
                let name = row["row"]["path"].as_str().unwrap_or_default();
                let class = row["row"]["class"].as_str().unwrap_or_default();
                for prefix in std::iter::once(file).chain(file.rsplit_once('/').map(|p| p.1)) {
                    let key = format!("{prefix}#{class}:{name}");
                    if let Some(path) =
                        registry::sql(stmt.query_row([key], |r| r.get::<_, String>(0)).optional())?
                    {
                        row["local"] = json!(path);
                        break;
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn add(
        &mut self,
        kind: &str,
        id: String,
        path: String,
        name: &str,
        source: &str,
        data: Vec<u8>,
    ) -> io::Result<()> {
        let hash = blake3::hash(&data);
        self.add_verified(kind, id, path, name, source, data, hash)
    }
    fn add_verified(
        &mut self,
        kind: &str,
        id: String,
        path: String,
        name: &str,
        source: &str,
        data: Vec<u8>,
        hash: blake3::Hash,
    ) -> io::Result<()> {
        let hash = hash.to_hex().to_string();
        let lower = path.to_lowercase();
        if let Some(&i) = self.by_id.get(&id).or_else(|| self.by_path.get(&lower)) {
            let existing = &self.project.assets[i];
            if existing.id != id
                || existing.path != path
                || existing.kind != kind
                || existing.source != source
                || (i >= self.initial && existing.imported_blake3 != hash)
            {
                return Err(invalid("Local file conflict"));
            }
            if i < self.initial && self.mode == Mode::New {
                if !registry::is_document(&path) {
                    local(self.root, &path)?;
                }
                return Ok(());
            }
            if i < self.initial
                && (existing.imported_blake3 != hash || self.mode == Mode::Overwrite)
            {
                if let Some(&position) = self.update_positions.get(&i) {
                    return if self.updates[position].1 == data {
                        Ok(())
                    } else {
                        Err(invalid("Conflicting dependency"))
                    };
                }
                let current = registry::asset_bytes(self.root, &path, 24 << 20)?;
                let actual = blake3::hash(&current).to_hex().to_string();
                if self.mode == Mode::Overwrite {
                    self.checked.insert(id, actual);
                    if current == data && existing.imported_blake3 == hash {
                        return Ok(());
                    }
                } else if actual != existing.imported_blake3 {
                    return Err(invalid("Local file conflict"));
                }
                if self.size + data.len() + current.len() > 128 << 20 {
                    return Err(invalid("Batch exceeds 128 MiB"));
                }
                self.size += data.len() + current.len();
                self.update_positions.insert(i, self.updates.len());
                self.updates.push((i, data));
                return Ok(());
            }
            if i < self.initial && !self.checked.contains_key(&id) {
                let current = registry::asset_bytes(self.root, &path, 24 << 20)?;
                if current != data {
                    if kind == "material" {
                        let g: material::Graph = serde_json::from_slice(&current)?;
                        if g.source != source {
                            return Err(invalid("Local file conflict"));
                        }
                    } else if kind == "textureAnimation" {
                        let clip: l2_material::clip::Clip = serde_json::from_slice(&current)?;
                        clip.validate().map_err(invalid)?;
                    } else if kind == "motion" {
                        serde_json::from_slice::<super::motion::Sequence>(&current)?;
                    } else if kind == "sound" { /* preserve local recording */
                    } else if kind != "texture" || !current.starts_with(b"\x89PNG\r\n\x1a\n") {
                        return Err(invalid("Local file conflict"));
                    }
                    self.preserved.insert(path.clone());
                }
                self.checked
                    .insert(id, blake3::hash(&current).to_hex().to_string());
            }
            return Ok(());
        }
        if self.root.join(&path).try_exists()? {
            return Err(invalid("Local file conflict"));
        }
        let data = if kind != "sound" && kind != "model" && self.size + data.len() > RAM / 2 {
            // Planning needs the manifest digest, not a second copy of every clip.
            // Keep the same RAM accounting for LOD generation on both passes.
            if !self.planning {
                let span = self.stage_bytes(&data).map_err(|e| {
                    self.staging_error = Some(format!("Cannot stage import: {e}"));
                    e
                })?;
                self.deferred.insert(path.clone(), span);
            }
            self.staged_bytes += data.len() as u64;
            Vec::new()
        } else {
            data
        };
        if kind != "sound" && self.size + data.len() > RAM {
            return Err(invalid("Model staging exceeds 128 MiB"));
        }
        self.size += data.len();
        self.by_id.insert(id.clone(), self.project.assets.len());
        self.by_path.insert(lower, self.project.assets.len());
        self.project.assets.push(Asset {
            id,
            kind: kind.into(),
            path: path.clone(),
            source: source.into(),
            name: name.into(),
            imported_blake3: hash,
        });
        self.pending.push((path, data));
        Ok(())
    }
    pub fn clip(
        &mut self,
        source: &str,
        name: &str,
        clip: &l2_material::clip::Clip,
    ) -> io::Result<()> {
        let (path, leaf) = AssetFormat::Clip.destination(name)?;
        self.add(
            "textureAnimation",
            material::key("ani", source),
            path,
            leaf,
            source,
            serde_json::to_vec_pretty(clip)?,
        )
    }
    pub fn texture(&mut self, source: &str, name: &str, png: Vec<u8>) -> io::Result<()> {
        let (path, leaf) = AssetFormat::Texture.destination(name)?;
        self.add(
            "texture",
            material::key("tex", source),
            path,
            leaf,
            source,
            png,
        )
    }
    pub fn material(&mut self, input: material::Input) -> io::Result<()> {
        let g = input.graph;
        let id = material::key("mat", &g.source);
        let (path, name) = AssetFormat::Material.destination(&g.object)?;
        for (source, name, png) in input.textures {
            self.texture(&source, &name, png)?
        }
        self.add(
            "material",
            id,
            path,
            name,
            &g.source,
            serde_json::to_vec_pretty(&g)?,
        )
    }
    pub fn sound(
        &mut self,
        source: &str,
        file: &str,
        name: &str,
        data: Option<&[u8]>,
        root: &Path,
        offset: usize,
        len: usize,
        hash: blake3::Hash,
    ) -> io::Result<()> {
        let parent = file.rsplit_once('/').map_or("Sounds", |v| v.0);
        if file
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == ".." || s.contains([':', '\\']))
        {
            return Err(invalid("Invalid asset path"));
        }
        let (path, leaf) = if file.to_ascii_lowercase().ends_with(".ogg") {
            (format!("audio/{file}"), name)
        } else {
            let (p, leaf) = AssetFormat::Sound.destination(name)?;
            (format!("audio/{parent}/{}", &p["sounds/".len()..]), leaf)
        };
        if len > 32 << 20 {
            return Err(invalid("Sound exceeds 32 MiB"));
        }
        let before = self.pending.len();
        let id = material::key("snd", source);
        // Only existing files need bytes for conflict checks. New files are
        // streamed from verified source ranges when the plan is committed.
        let owned = if self.mode != Mode::New && self.by_id.contains_key(&id) {
            data.ok_or_else(|| invalid("Missing update bytes"))?
                .to_vec()
        } else {
            Vec::new()
        };
        self.add_verified("sound", id, path, leaf, source, owned, hash)?;
        if self.pending.len() > before {
            let (path, bytes) = &mut self.pending[before];
            self.size -= bytes.len();
            self.deferred.insert(
                path.clone(),
                import::SourceRange {
                    chunk: None,
                    root: root.into(),
                    file: file.into(),
                    offset,
                    len,
                    hash,
                },
            );
            *bytes = vec![];
        }
        Ok(())
    }
    pub fn skeletal(&mut self, file: &str, name: &str, levels: Vec<Vec<u8>>) -> io::Result<()> {
        let mut ids = vec![];
        for (index, data) in levels.into_iter().enumerate() {
            if data.len() > MODEL_LIMIT {
                return Err(invalid("Model exceeds 16 MiB"));
            }
            inspect_geometry(&data, true)?;
            let mut source = format!("{file}#Engine.SkeletalMesh:{name}");
            let mut dest = name.to_owned();
            if index > 0 {
                source.push_str(&format!("#LOD{index}"));
                dest.push_str(&format!("_LOD{index}"));
            }
            let (path, leaf) = AssetFormat::SkeletalMesh.destination(&dest)?;
            let id = material::key("skin", &source.to_ascii_lowercase());
            self.add("skeletal", id.clone(), path, leaf, &source, data)?;
            ids.push(id);
        }
        let base = ids.first().ok_or_else(|| invalid("Missing LOD0"))?.clone();
        let links = ids.split_off(1);
        if !links.is_empty() || self.project.mesh_settings.contains_key(&base) {
            let s = self.project.mesh_settings.entry(base).or_default();
            if s.skeletal_lods != links {
                s.skeletal_lods = links;
                self.metadata_changes += 1;
            }
        }
        Ok(())
    }
    pub fn mesh(&mut self, file: &str, name: &str, data: Vec<u8>) -> io::Result<()> {
        self.model(file, name, data, "Engine.StaticMesh")
    }
    pub fn vertex(&mut self, file: &str, name: &str, data: Vec<u8>) -> io::Result<()> {
        self.model(file, name, data, "Engine.VertMesh")
    }
    fn model(&mut self, file: &str, name: &str, data: Vec<u8>, class: &str) -> io::Result<()> {
        if data.len() > MODEL_LIMIT {
            return Err(invalid("Model exceeds 16 MiB"));
        }
        geometry(&data)?;
        let (path, leaf) = AssetFormat::StaticMesh.destination(name)?;
        let source = format!("{file}#{class}:{name}");
        let id = material::key("mesh", &source.to_ascii_lowercase());
        self.add("model", id.clone(), path, leaf, &source, data)
    }
    pub fn set_hull(&mut self, file: &str, path: &str, hull: Vec<[[f32; 3]; 3]>) {
        let s = self
            .project
            .mesh_settings
            .entry(Self::mesh_key(file, path))
            .or_default();
        if s.hull != hull {
            self.metadata_changes += 1;
            if hull.is_empty() && matches!(s.collision, mesh_settings::Collision::Original) {
                s.collision = mesh_settings::Collision::None;
            } else if s.hull.is_empty() && matches!(s.collision, mesh_settings::Collision::None) {
                s.collision = mesh_settings::Collision::Original;
            }
            s.hull = hull;
        }
    }
    pub fn original_mesh(
        &mut self,
        file: &str,
        path: &str,
        props: l2_import::package::mesh::Properties,
        links: [Option<String>; 2],
    ) {
        let id = Self::mesh_key(file, path);
        if self.by_id.contains_key(&id) {
            let s = self.project.mesh_settings.entry(id).or_default();
            if s.original != links || s.flags != props.flags || s.numbers != props.numbers {
                self.metadata_changes += 1;
            }
            s.original = links;
            s.flags = props.flags;
            s.numbers = props.numbers;
        }
    }
    pub fn mesh_key(file: &str, path: &str) -> String {
        material::key(
            "mesh",
            &format!("{file}#Engine.StaticMesh:{path}").to_ascii_lowercase(),
        )
    }
    fn stage_bytes(&mut self, data: &[u8]) -> io::Result<import::SourceRange> {
        if self
            .spill
            .as_ref()
            .is_none_or(|s| s.len.saturating_add(data.len()) > RAM)
        {
            self.spill = Some(Spill::new(self.root)?);
        }
        self.spill.as_mut().unwrap().append(data)
    }
    pub(crate) fn check_staging(&self) -> io::Result<()> {
        if let Some(message) = &self.staging_error {
            return Err(invalid(message.clone()));
        }
        Ok(())
    }
    pub fn attempt(&mut self, f: impl FnOnce(&mut Self) -> io::Result<()>) -> io::Result<bool> {
        let n = self.pending.len();
        let updates = self.updates.len();
        let size = self.size;
        let staged_bytes = self.staged_bytes;
        if let Err(e) = f(self) {
            for (i, _) in self.updates.drain(updates..) {
                self.update_positions.remove(&i);
            }
            self.pending.truncate(n);
            for a in self.project.assets.drain(self.initial + n..) {
                self.by_id.remove(&a.id);
                self.by_path.remove(&a.path.to_lowercase());
                self.deferred.remove(&a.path);
            }
            self.size = size;
            self.staged_bytes = staged_bytes;
            return Err(e);
        }
        Ok(n != self.pending.len() || updates != self.updates.len())
    }
    pub(crate) fn changed_sources(&self) -> std::collections::BTreeSet<&str> {
        self.project.assets[self.initial..]
            .iter()
            .chain(self.updates.iter().map(|(i, _)| &self.project.assets[*i]))
            .map(|a| a.source.as_str())
            .collect()
    }
    pub(crate) fn texture_modes(
        &mut self,
        flags: &std::collections::HashMap<String, (bool, bool, bool, u8)>,
    ) {
        if flags.is_empty() {
            return;
        }
        for (i, a) in self.project.assets.iter().enumerate() {
            if a.kind != "texture" || (i < self.initial && !self.checked.contains_key(&a.id)) {
                continue;
            }
            let Some(&(masked, alpha, two_sided, alpha_ref)) = flags.get(&a.source) else {
                continue;
            };
            let mode = if masked {
                TextureMode::Mask
            } else if alpha {
                TextureMode::Blend
            } else {
                TextureMode::Opaque
            };
            let source = DisplaySettings {
                mode,
                two_sided,
                alpha_ref,
            };
            let display = self.project.texture_modes.entry(a.id.clone()).or_default();
            if display.source != source {
                display.source = source;
                self.metadata_changes += 1;
            }
        }
    }
    pub fn finish(
        mut self,
        library: &mut Library,
        report: Value,
        selection: &str,
        progress: &mut Progress<'_>,
    ) -> io::Result<Vec<u8>> {
        self.check_staging()?;
        if self.planning && !selection.is_empty() {
            return Err(invalid("Cannot publish a dry run"));
        }
        // Unreferenced chunks are removed now. Others live until their last read.
        drop(self.spill.take());
        let mut report = report;
        if report.is_object() {
            report["importMode"] = json!(match self.mode {
                Mode::New => "new",
                Mode::Update => "update",
                Mode::Overwrite => "overwrite",
            });
        }
        if let Some(mode) = report["lodMode"].as_str() {
            let counts = lod::generate_new(
                self.root,
                &mut self.project,
                &mut self.pending,
                mode,
                (128usize << 20).saturating_sub(self.size),
                progress,
            )?;
            report["lod"] = counts;
        }
        let mut previous = BTreeMap::new();
        for (i, data) in &self.updates {
            let a = &mut self.project.assets[*i];
            previous.insert(
                a.path.clone(),
                if self.mode == Mode::Overwrite {
                    self.checked[&a.id].clone()
                } else {
                    a.imported_blake3.clone()
                },
            );
            a.imported_blake3 = blake3::hash(data).to_hex().to_string();
        }
        if report.is_object() {
            report["meshMetadata"] = json!(self.metadata_changes);
            report["updates"] = json!(previous.keys().collect::<Vec<_>>());
        }
        if report.is_object() {
            report["preserved"] = json!(self.preserved);
            let new = &self.project.assets[self.initial..];
            report["animations"] =
                json!(new.iter().filter(|a| a.kind == "textureAnimation").count());
            report["stagedBytes"] = json!(self.staged_bytes);
            report["vertexFiles"] = json!(
                new.iter()
                    .filter(|a| a.source.contains("#Engine.VertMesh:"))
                    .count()
            );
            report["skeletalFiles"] = json!(new.iter().filter(|a| a.kind == "skeletal").count());
            report["motionFiles"] = json!(new.iter().filter(|a| a.kind == "motion").count());
            report["sounds"] = json!(new.iter().filter(|a| a.kind == "sound").count());
            report["materials"] = json!(new.iter().filter(|a| a.kind == "material").count());
            report["textures"] = json!(new.iter().filter(|a| a.kind == "texture").count());
        }
        let plan = registry::Plan::new(&self.project, self.old.as_deref())?;
        let mut hash = blake3::Hasher::new();
        hash.update(self.old.as_deref().unwrap_or_default())
            .update(&plan.header)
            .update(&serde_json::to_vec(&self.checked)?)
            .update(&serde_json::to_vec(&report)?);
        let digest = hash.finalize().to_hex().to_string();
        let files = self.pending.len() + self.updates.len();
        if !selection.is_empty() {
            if selection != digest || (files == 0 && self.metadata_changes == 0) {
                return Err(invalid("Stale or conflicting plan"));
            }
            for (i, data) in self.updates {
                self.pending
                    .push((self.project.assets[i].path.clone(), data));
            }
            // Motion pages are read directly from SQLite. No model bindings change.
            let only_clips = self.metadata_changes == 0
                && !self.pending.is_empty()
                && self.pending.iter().all(|(name, _)| {
                    name.starts_with("animations/") && registry::is_document(name)
                });
            let root = self.root;
            let mut folders = library.scan.folders.clone();
            if only_clips {
                for (path, _) in &self.pending {
                    for (pos, _) in path.match_indices('/') {
                        folders.push(path[..pos].to_string());
                    }
                }
                folders.sort();
                folders.dedup();
            }
            let mut catalog = None;
            if only_clips && folders != library.scan.folders {
                let mut doc: Value = serde_json::from_slice(&library.catalog)?;
                doc["folders"] = json!(folders);
                catalog = Some(serde_json::to_vec(&doc)?);
            }
            let next = import::publish_with(
                plan,
                root,
                self.old,
                self.project,
                self.pending,
                previous,
                self.deferred,
                progress,
                |p, prev, db| {
                    if only_clips {
                        Ok(None)
                    } else {
                        Library::refresh(root, p, Some(library), prev, Some(db)).map(Some)
                    }
                },
            )?;
            if let Some(next) = next {
                *library = next;
            } else if let Some(doc) = catalog {
                library.scan.folders = folders;
                library.catalog = doc;
            }
        }
        Ok(serde_json::to_vec(
            &json!({"digest":digest,"files":files,"report":report}),
        )?)
    }
}

#[test]
fn spill_discards_failed_rows_and_cleans_file() {
    let dir = std::env::temp_dir().join(format!("l2-spill-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = dir.join("content");
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut batch = Batch::new(&root).unwrap();
    batch.size = RAM / 2;
    let add = |b: &mut Batch<'_>| {
        b.add(
            "motion",
            "clip".into(),
            "animations/test.json".into(),
            "test",
            "test",
            vec![7; 10],
        )
    };
    assert!(
        batch
            .attempt(|b| {
                add(b)?;
                Err(invalid("rollback"))
            })
            .is_err()
    );
    assert!(batch.by_path.is_empty() && batch.by_id.is_empty() && batch.deferred.is_empty());
    assert!(batch.attempt(add).unwrap());
    assert!(batch.pending[0].1.is_empty());
    let path = batch.spill.as_ref().unwrap().path.clone();
    assert!(path.exists());
    // Force a chunk boundary without allocating a multi-gigabyte fixture.
    batch.spill.as_mut().unwrap().len = RAM;
    let next = batch.stage_bytes(&[8; 11]).unwrap();
    let other = batch.spill.as_ref().unwrap().path.clone();
    assert_ne!(path, other);
    assert!(path.exists());
    drop(batch.spill.take());
    let mut reader = None;
    let span = batch.deferred.remove("animations/test.json").unwrap();
    assert_eq!(span.read(&mut reader).unwrap(), vec![7; 10]);
    assert!(!path.exists());
    assert_eq!(next.read(&mut reader).unwrap(), vec![8; 11]);
    assert!(!other.exists());
    drop(batch);
    assert!(!path.exists());
    fs::remove_dir(root).unwrap();
    fs::remove_dir(dir.join("target")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn update_index_rollback() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("l2-update-index-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let root = dir.canonicalize()?;
    let mut batch = Batch::new(&root)?;
    let add = |b: &mut Batch<'_>, value| {
        b.add(
            "motion",
            "clip".into(),
            "clip.json".into(),
            "clip",
            "source",
            vec![value],
        )
    };
    add(&mut batch, 1)?;
    fs::write(root.join("clip.json"), [1])?;
    batch.initial = 1;
    batch.pending.clear();
    assert!(
        batch
            .attempt(|b| {
                add(b, 2)?;
                Err(invalid("rollback"))
            })
            .is_err()
    );
    assert!(batch.update_positions.is_empty());
    assert!(batch.attempt(|b| add(b, 3))?);
    assert!(!batch.attempt(|b| add(b, 3))?);
    assert!(batch.attempt(|b| add(b, 4)).is_err());
    assert_eq!(batch.updates, vec![(0, vec![3])]);
    fs::remove_file(root.join("clip.json"))?;
    fs::remove_dir(dir)?;
    Ok(())
}
