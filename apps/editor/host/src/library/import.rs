use super::*;
use std::collections::BTreeSet;

#[derive(Serialize)]
struct Row {
    reference: i32,
    name: String,
    triangles: usize,
    sections: usize,
    problem: Option<String>,
}

pub(super) fn manifest(root: &Path) -> io::Result<Option<Vec<u8>>> {
    registry::revision(root)
}

/// Preview with "preview", or publish the exact selected exports with "<hash>/<refs>".
pub fn static_mesh(
    root: &Path,
    library: &mut Library,
    file: &str,
    data: &[u8],
    selection: &str,
) -> io::Result<Vec<u8>> {
    if file.len() > 200
        || file.starts_with('.')
        || !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.- ".contains(&c))
        || !matches!(
            file.to_ascii_lowercase()
                .rsplit_once('.')
                .map(|(_, ext)| ext),
            Some("unr" | "usx" | "utx" | "ukx" | "uix" | "u" | "uax" | "ugx")
        )
    {
        return Err(invalid("Expected a supported ASCII package filename"));
    }
    if !data.starts_with(&[0xc1, 0x83, 0x2a, 0x9e]) {
        return Err(invalid(
            "Expected a plain UE2 package. Wrapped or unknown formats are unsupported.",
        ));
    }
    let source = l2_import::Source::new(file, data).map_err(invalid)?;
    let (mode, selection) = selection
        .strip_prefix("lod-")
        .and_then(|s| s.split_once('/'))
        .unwrap_or(("auto", selection));
    let preview = selection == "preview";
    let mut ids = BTreeSet::new();
    if !preview {
        let (hash, refs) = selection
            .split_once('/')
            .ok_or_else(|| invalid("Missing selection"))?;
        if hash != source.hash {
            return Err(invalid("Package changed. Preview again."));
        }
        for item in refs.split(',') {
            if !ids.insert(
                item.parse::<i32>()
                    .map_err(|_| invalid("Invalid reference"))?,
            ) {
                return Err(invalid("Duplicate reference"));
            }
        }
    }
    let old = manifest(root)?;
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
    let mut rows = Vec::new();
    let mut pending = Vec::new();
    let mut remaining = TOTAL_LIMIT;
    for (index, (reference, name)) in source.meshes().enumerate() {
        if index >= 4096 || name.len() > 1024 {
            return Err(invalid("Package exceeds preview limits"));
        }
        if !preview && !ids.remove(&reference) {
            continue;
        }
        let mut row = Row {
            reference,
            name,
            triangles: 0,
            sections: 0,
            problem: None,
        };
        let result = (|| -> io::Result<()> {
            let bytes = source.convert(reference).map_err(invalid)?;
            if bytes.len() > MODEL_LIMIT {
                return Err(invalid("Model exceeds 16 MiB"));
            }
            (_, row.triangles, row.sections) = geometry(&bytes)?;
            let key = format!("{}#Engine.StaticMesh:{}", file, row.name);
            let digest = blake3::hash(key.to_ascii_lowercase().as_bytes()).to_hex();
            let id = format!("mesh-{}", &digest[..32]);
            let (path, leaf) = AssetFormat::StaticMesh.destination(&row.name)?;
            let hash = blake3::hash(&bytes).to_hex().to_string();
            if let Some(asset) = project
                .assets
                .iter()
                .find(|a| a.id == id || a.path.to_lowercase() == path.to_lowercase())
            {
                let current = read_limited(&local(root, &asset.path)?, MODEL_LIMIT)?;
                return Err(invalid(
                    if asset.id == id
                        && asset.path == path
                        && asset.imported_blake3 == hash
                        && current == bytes
                    {
                        "Already imported"
                    } else {
                        "Conflict with existing model"
                    },
                ));
            }
            if root.join(&path).try_exists()? {
                return Err(invalid("Output file exists"));
            }
            if !preview {
                remaining = remaining
                    .checked_sub(bytes.len())
                    .ok_or_else(|| invalid("Batch exceeds 64 MiB"))?;
                project.assets.push(Asset {
                    id,
                    path: path.clone(),
                    kind: "model".into(),
                    name: leaf.into(),
                    source: key,
                    imported_blake3: hash,
                });
                pending.push((path, bytes));
            }
            Ok(())
        })();
        if let Err(e) = result {
            if !preview {
                return Err(invalid(format!("{}: {e}", row.name)));
            }
            row.problem = Some(e.to_string());
        }
        rows.push(row);
    }
    if !ids.is_empty() {
        return Err(invalid("Unknown Static Mesh reference"));
    }
    let lod = if preview {
        serde_json::Value::Null
    } else {
        lod::generate_new(
            root,
            &mut project,
            &mut pending,
            mode,
            remaining,
            &mut |_| Ok(()),
        )?
    };
    let report =
        serde_json::to_vec(&serde_json::json!({"hash":source.hash,"rows":rows,"lod":lod}))?;
    if !preview {
        *library = publish(root, old, project, pending)?;
    }
    Ok(report)
}

pub(super) fn publish(
    root: &Path,
    old: Option<Vec<u8>>,
    project: Project,
    pending: Vec<(String, Vec<u8>)>,
) -> io::Result<Library> {
    publish_reporting(
        None,
        root,
        old,
        project,
        pending,
        BTreeMap::new(),
        BTreeMap::new(),
        &mut |_| Ok(()),
    )
}
pub(super) fn replace_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("importing");
    let mut f = fs::File::create_new(&tmp)?;
    let result = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
// Each temporary chunk is owned only by its writer and outstanding ranges.
// Original sound sources never acquire a deletion guard.
pub(super) struct TempChunk(pub PathBuf);
impl Drop for TempChunk {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub(super) struct SourceRange {
    pub chunk: Option<std::sync::Arc<TempChunk>>,
    pub root: PathBuf,
    pub file: String,
    pub offset: usize,
    pub len: usize,
    pub hash: blake3::Hash,
}
impl SourceRange {
    pub(super) fn read(
        self,
        last: &mut Option<(PathBuf, String, fs::File)>,
    ) -> io::Result<Vec<u8>> {
        use std::io::{Seek, SeekFrom};
        if !last
            .as_ref()
            .is_some_and(|(root, file, _)| root == &self.root && file == &self.file)
        {
            let path = self.root.join(&self.file).canonicalize()?;
            if !path.starts_with(&self.root) {
                return Err(invalid("Outside source"));
            }
            *last = Some((self.root, self.file, fs::File::open(path)?));
        }
        let f = &mut last.as_mut().unwrap().2;
        f.seek(SeekFrom::Start(self.offset as u64))?;
        let mut data = vec![0; self.len];
        f.read_exact(&mut data)?;
        if self
            .chunk
            .as_ref()
            .is_some_and(|chunk| std::sync::Arc::strong_count(chunk) == 1)
        {
            // Close the cached read handle before deleting the last range on Windows.
            *last = None;
        }
        if blake3::hash(&data) != self.hash {
            return Err(invalid("Package changed. Rescan"));
        }
        Ok(data)
    }
}
pub(super) fn publish_reporting(
    library: Option<&Library>,
    root: &Path,
    old: Option<Vec<u8>>,
    project: Project,
    pending: Vec<(String, Vec<u8>)>,
    previous: BTreeMap<String, String>,
    deferred: BTreeMap<String, SourceRange>,
    progress: &mut Progress<'_>,
) -> io::Result<Library> {
    let plan = registry::Plan::new(&project, old.as_deref())?;
    publish_with(
        plan,
        root,
        old,
        project,
        pending,
        previous,
        deferred,
        progress,
        |p, prev, db| Library::refresh(root, p, library, prev, Some(db)),
    )
}
pub(super) fn publish_with<T>(
    plan: registry::Plan,

    root: &Path,
    old: Option<Vec<u8>>,
    project: Project,
    pending: Vec<(String, Vec<u8>)>,
    previous: BTreeMap<String, String>,
    mut deferred: BTreeMap<String, SourceRange>,
    progress: &mut Progress<'_>,
    finish: impl FnOnce(Project, &BTreeMap<String, String>, &rusqlite::Connection) -> io::Result<T>,
) -> io::Result<T> {
    let temp = root.join(".import.tmp");
    let mut transaction = fs::File::create_new(&temp)?;
    let mut created = Vec::new();
    let mut created_dirs = Vec::new();
    let mut undo = Vec::new();
    let result = (|| {
        transaction.write_all(&plan.header)?;
        transaction.sync_all()?;
        drop(transaction);
        for dir in pending
            .iter()
            .filter_map(|(p, _)| p.rsplit_once('/').map(|x| x.0))
            .collect::<BTreeSet<_>>()
        {
            for name in dir
                .match_indices('/')
                .map(|(i, _)| &dir[..i])
                .chain(std::iter::once(dir))
            {
                if !root.join(name).try_exists()? {
                    fs::create_dir(root.join(name))?;
                    created_dirs.push(root.join(name));
                }
                local(root, name)?;
            }
        }
        let total = pending.len();
        let next = registry::publish(root, old.as_deref(), plan, total, |db| {
            let mut last_source = None;
            for (done, (name, data)) in pending.into_iter().enumerate() {
                progress(
                    serde_json::json!({"step":"files","done":done,"total":total,"name":name}),
                )?;
                let data = if let Some(span) = deferred.remove(&name) {
                    span.read(&mut last_source)?
                } else {
                    data
                };
                if registry::is_document(&name) {
                    if let Some(expected) = previous.get(&name) {
                        let current = registry::document(db, &name, 24 << 20)?;
                        if blake3::hash(&current).to_hex().as_str() != expected {
                            return Err(invalid("Local document conflict"));
                        }
                    }
                    registry::store_document(db, &name, &data)?;
                    continue;
                }
                registry::sql(db.execute(
                    "UPDATE assets SET bytes=? WHERE path=?",
                    rusqlite::params![data.len() as i64, name],
                ))?;
                let path = root.join(&name);
                if let Some(expected) = previous.get(&name) {
                    let current = read_limited(&local(root, &name)?, 24 << 20)?;
                    if blake3::hash(&current).to_hex().as_str() != expected {
                        return Err(invalid("Local file conflict"));
                    }
                    replace_file(&path, &data)?;
                    undo.push((path, current));
                    continue;
                }
                let mut output = fs::File::create_new(&path)?;
                created.push(path);
                output.write_all(&data)?;
                output.sync_all()?;
            }
            progress(serde_json::json!({"step":"finalize","done":total,"total":total,"name":""}))?;
            finish(project, &previous, db)
        })?;
        let _ = fs::remove_file(&temp);
        Ok(next)
    })();
    if result.is_err() {
        let mut rollback = Ok(());
        for (file, data) in undo.into_iter().rev() {
            if let Err(e) = replace_file(&file, &data) {
                rollback = Err(e);
            }
        }
        for file in created.into_iter().chain([temp]) {
            let _ = fs::remove_file(file);
        }
        // Only empty folders created by this transaction, deepest first.
        for dir in created_dirs.into_iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        rollback?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_package_before_writing() {
        let mut library = Library {
            recent_avatars: Default::default(),
            scan: Default::default(),
            models: vec![],
            by_id: Default::default(),
            sounds: vec![],
            graphs: vec![],
            audio: Default::default(),
            textures: Default::default(),
            disk_models: Default::default(),
            files: BTreeMap::new(),
            catalog: Vec::new(),
        };
        for (file, bytes) in [
            ("../bad.usx", &[0xc1, 0x83, 0x2a, 0x9e]),
            ("test.unr", b"data"),
            ("test.usx", &[0xc1, 0x83, 0x2a, 0x9e]),
        ] {
            assert!(static_mesh(Path::new("."), &mut library, file, bytes, "preview").is_err());
        }
    }

    #[test]
    fn failed_batch_keeps_existing_files_and_manifest() {
        let dir = std::env::temp_dir().join(format!("l2-publish-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let project = Project {
            version: 1,
            root_maps: vec![],
            lods: Default::default(),
            mesh_settings: Default::default(),
            sound_settings: Default::default(),
            texture_modes: Default::default(),
            assignments: Default::default(),
            assets: vec![],
        };
        registry::commit(&root, None, registry::Plan::new(&project, None).unwrap()).unwrap();
        let old = manifest(&root).unwrap().unwrap();
        let pending = vec![
            ("animations/new/clip.json".into(), vec![1]),
            ("models/imported/existing.glb".into(), vec![2]),
        ];
        fs::create_dir_all(root.join("models/imported")).unwrap();
        fs::write(root.join(&pending[1].0), [3]).unwrap();
        assert!(publish(&root, Some(old.clone()), project, pending).is_err());
        assert_eq!(registry::revision(&root).unwrap().unwrap(), old);
        assert_eq!(
            fs::read(root.join("models/imported/existing.glb")).unwrap(),
            [3]
        );
        assert!(!root.join("animations").exists());
        assert!(root.join("models/imported").is_dir());
        assert!(!root.join(".import.tmp").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires L2_MAP_17_10 pointing to the original unwrapped 17_10.unr"]
    fn original_map_selection_and_conflicts() {
        let bytes = fs::read(std::env::var_os("L2_MAP_17_10").unwrap()).unwrap();
        let dir = std::env::temp_dir().join(format!("l2-original-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let mut library = Library::open(&root).unwrap();
        let mut request =
            |selection: &str| static_mesh(&root, &mut library, "17_10.unr", &bytes, selection);
        let plan: serde_json::Value = serde_json::from_slice(&request("preview").unwrap()).unwrap();
        assert_eq!(plan["rows"].as_array().unwrap().len(), 3);
        let hash = plan["hash"].as_str().unwrap();
        assert!(request("stale/300").is_err());
        assert!(request(&format!("{hash}/300,0")).is_err());
        assert!(!root.join(MANIFEST).exists());
        request(&format!("{hash}/307")).unwrap();
        assert_eq!(Library::open(&root).unwrap().count(), 1);
        let manifest = manifest(&root).unwrap().unwrap();
        let project: Project = registry::read(&root, &manifest).unwrap();
        let path = root.join(&project.assets[0].path);
        let saved = fs::read(&path).unwrap();
        assert_eq!(geometry(&saved).unwrap(), (111, 148, 2));
        assert!(
            request(&format!("{hash}/307"))
                .unwrap_err()
                .to_string()
                .contains("Already imported")
        );
        fs::write(&path, b"local edit").unwrap();
        assert!(
            request(&format!("{hash}/300,307"))
                .unwrap_err()
                .to_string()
                .contains("Conflict")
        );
        assert_eq!(fs::read(&path).unwrap(), b"local edit");
        assert_eq!(registry::revision(&root).unwrap().unwrap(), manifest);
        fs::write(&path, saved).unwrap();
        request(&format!("{hash}/300,316")).unwrap();
        assert_eq!(library.count(), 3);
        fs::remove_dir_all(root).unwrap();
    }
}
