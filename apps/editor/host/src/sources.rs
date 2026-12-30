//! Host-only connections. The browser never supplies filesystem paths.
mod catalog;
pub fn localize(content: &Path) -> io::Result<()> {
    catalog::localize(content)
}
mod native;
use catalog::Catalog;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread,
};

fn err(s: &str) -> io::Error {
    io::Error::other(s)
}
fn uid() -> String {
    format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}
fn string<'a>(q: &'a Value, k: &str) -> &'a str {
    q[k].as_str().unwrap_or_default()
}
#[derive(Serialize, Deserialize, Clone)]
struct Config {
    id: String,
    name: String,
    root: PathBuf,
    snapshot: Option<PathBuf>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
struct Saved {
    active: String,
    list: Vec<Config>,
}
fn location() -> io::Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .ok_or_else(|| err("No settings directory"))?,
    )
    .join("L2Next/sources-v1.json"))
}
impl Saved {
    fn load() -> io::Result<Self> {
        match fs::read(location()?) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    fn save(&self) -> io::Result<()> {
        let path = location()?;
        fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension(uid());
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temp, path)
    }
}
fn checked(root: &Path, content: &Path) -> io::Result<PathBuf> {
    let path = root.canonicalize().map_err(|_| err("Source offline"))?;
    for protected in [
        content.canonicalize()?,
        content.parent().unwrap().join("target").canonicalize()?,
    ] {
        if path.starts_with(&protected) || protected.starts_with(&path) {
            return Err(err("Source overlaps project data"));
        }
    }
    if !path.is_dir() {
        return Err(err("Expected a directory"));
    }
    Ok(path)
}
struct Job {
    cancel: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
}
impl Default for Job {
    fn default() -> Self {
        Self {
            cancel: false.into(),
            done: 0.into(),
            total: 0.into(),
        }
    }
}
impl Job {
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Relaxed) {
            Err(err("Cancelled"))
        } else {
            Ok(())
        }
    }
}
type Worker = thread::JoinHandle<io::Result<Catalog>>;
#[derive(Default)]
struct Entry {
    catalog: Option<Catalog>,
    worker: Option<(Arc<Job>, Worker)>,
    error: String,
}
pub struct Sources {
    index: Option<crate::library::Index>,
    saved: Saved,
    draft: Saved,
    entries: BTreeMap<String, Entry>,
    content: PathBuf,
    picker: Option<thread::JoinHandle<io::Result<PathBuf>>>,
}
impl Sources {
    pub fn new(content: &Path) -> io::Result<Self> {
        let saved = Saved::load()?;
        let s = Self {
            draft: saved.clone(),
            saved,
            entries: BTreeMap::new(),
            content: content.into(),
            picker: None,
            index: None,
        };
        Ok(s)
    }
    fn open_active(&mut self) -> io::Result<()> {
        let id = self.saved.active.clone();
        if !id.is_empty()
            && self
                .entries
                .get(&id)
                .is_none_or(|e| e.catalog.is_none() && e.worker.is_none())
        {
            self.start(&id, true)?;
        }
        Ok(())
    }
    fn start(&mut self, id: &str, startup: bool) -> io::Result<()> {
        let cfg = self
            .draft
            .list
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| err("Unknown source"))?
            .clone();
        let e = self.entries.entry(id.into()).or_default();
        if e.worker.is_some() {
            return Err(err("Scan already running"));
        }
        let job = Arc::new(Job::default());
        let progress = job.clone();
        let content = self.content.clone();
        e.error.clear();
        e.worker = Some((
            job,
            thread::spawn(move || {
                checked(&cfg.root, &content)?;
                catalog::scan(&cfg, &progress, startup)
            }),
        ));
        Ok(())
    }
    fn update(&mut self) {
        for e in self.entries.values_mut() {
            if e.worker.as_ref().is_some_and(|(_, w)| w.is_finished()) {
                let (job, w) = e.worker.take().unwrap();
                let out = w.join().unwrap_or_else(|_| Err(err("Scan failed")));
                if !job.cancel.load(Relaxed) {
                    match out {
                        Ok(c) if c.packages.iter().any(|p| p.direct) || !c.rows.is_empty() => {
                            e.error = c.warning.clone();
                            e.catalog = Some(c)
                        }
                        Ok(c) => {
                            e.error = "No readable packages".into();
                            if e.catalog.is_none() {
                                e.catalog = Some(c)
                            }
                        }
                        Err(x) => e.error = x.to_string(),
                    }
                }
            }
        }
    }
    fn state(&self) -> Value {
        let list=self.draft.list.iter().map(|cfg|{
 let e=self.entries.get(&cfg.id);
 let c=e.and_then(|e|e.catalog.as_ref());
 let progress=e.and_then(|e|e.worker.as_ref()).map(|(j,_)|[j.done.load(Relaxed),j.total.load(Relaxed)]);
 json!({"id":cfg.id,"name":cfg.name,"folder":cfg.root.file_name().unwrap_or_default().to_string_lossy(),"metadata":cfg.snapshot.is_some(),"progress":progress,"error":e.map(|e|&e.error),"rev":c.map(|c|&c.revision),"count":c.map(|c|c.packages.len()),"folders":c.map(|c|&c.folders),"types":c.map(|c|&c.types)})
 }).collect::<Vec<_>>();
        json!({"list":list,"active":self.saved.active,"picking":self.picker.is_some()})
    }
    pub fn preview_bytes(&self, path: &str) -> Option<Arc<Vec<u8>>> {
        self.entries
            .get(&self.saved.active)?
            .catalog
            .as_ref()?
            .preview_bytes(path)
    }
    pub fn api(
        &mut self,
        q: Value,
        library: &mut crate::library::Library,
        progress: &mut crate::library::Progress<'_>,
    ) -> io::Result<Vec<u8>> {
        self.update();
        let id = string(&q, "id");
        let op = string(&q, "op");
        let mut selected = None;
        match op {
            "saveClip" => return library.save_clip(&self.content, &q),
            "saveTextureDisplay" => return library.save_texture_display(&self.content, &q),
            "importEmblem" => return library.import_emblem(&self.content, &q),
            "characterData" => return crate::library::character_data(&self.content),
            "equipment" => {
                return crate::library::equipment(
                    &self.content,
                    Some(
                        q["profile"]
                            .as_u64()
                            .filter(|v| *v < 19)
                            .ok_or_else(|| io::Error::other("Expected character profile"))?
                            as u32,
                    ),
                );
            }
            "saveOutfit" => return crate::library::save_outfit(&self.content, &q),
            "character" => return library.character(&self.content, &q),
            "effectEditor" => return crate::library::effect_editor(&self.content, &q),
            "meshMotion" => return library.mesh_motion(&self.content, &q),
            "socketFrame" => return library.socket_frame(&self.content, id),
            "saveMesh" => return library.save_mesh(&self.content, &q),
            "saveSound" => return library.save_sound(&self.content, &q),
            "packSounds" => return library.pack_sounds(&self.content),
            "packScene" => return library.pack(&self.content, &q),
            "state" => self.open_active()?,
            "releaseSources" => {
                for e in self.entries.values() {
                    if let Some((job, _)) = &e.worker {
                        job.cancel.store(true, Relaxed);
                    }
                }
                self.entries.clear();
                return Ok(b"{}".to_vec());
            }
            "browse" => {
                if self.picker.is_none() {
                    self.picker = Some(thread::spawn(native::folder))
                }
            }
            "poll" => {
                if self.picker.as_ref().is_some_and(|p| p.is_finished()) {
                    let root = self
                        .picker
                        .take()
                        .unwrap()
                        .join()
                        .map_err(|_| err("Dialog failed"))??;
                    let root = checked(&root, &self.content)?;
                    if let Some(c) = self.draft.list.iter().find(|c| c.root == root) {
                        selected = Some(c.id.clone())
                    } else {
                        let id = uid();
                        self.draft.list.push(Config {
                            id: id.clone(),
                            name: root
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into(),
                            root,
                            snapshot: None,
                        });
                        self.start(&id, false)?;
                        selected = Some(id);
                    }
                }
            }
            "scan" => self.start(id, false)?,
            "stop" => {
                if let Some((j, _)) = self.entries.get(id).and_then(|e| e.worker.as_ref()) {
                    j.cancel.store(true, Relaxed)
                }
            }
            "cancel" => {
                self.discard_new();
                self.draft = self.saved.clone()
            }
            "save" => {
                let mut saved = Saved {
                    active: string(&q, "active").into(),
                    list: vec![],
                };
                for item in q["list"].as_array().ok_or_else(|| err("Invalid list"))? {
                    let mut c = self
                        .draft
                        .list
                        .iter()
                        .find(|c| c.id == string(item, "id"))
                        .ok_or_else(|| err("Unknown source"))?
                        .clone();
                    c.name = string(item, "name").trim().into();
                    if c.name.is_empty()
                        || c.name.len() > 200
                        || saved
                            .list
                            .iter()
                            .any(|a| a.id == c.id || a.name.eq_ignore_ascii_case(&c.name))
                    {
                        return Err(err("Choose unique source names"));
                    }
                    if !self.saved.list.iter().any(|a| a.id == c.id)
                        || c.id == saved.active && c.id != self.saved.active
                    {
                        let e = self.entries.get(&c.id).ok_or_else(|| err("Scan first"))?;
                        if e.catalog.is_none() || e.worker.is_some() || !e.error.is_empty() {
                            return Err(err("Complete a successful scan first"));
                        }
                    }
                    saved.list.push(c);
                }
                if !saved.active.is_empty() && !saved.list.iter().any(|c| c.id == saved.active) {
                    return Err(err("Invalid active source"));
                }
                saved.save()?;
                self.saved = saved.clone();
                self.discard_new();
                self.draft = saved;
            }
            "clearMeshPreview" | "materialPlan" | "importSelection" => {
                let active = &self.saved.active;
                let cfg = self
                    .saved
                    .list
                    .iter()
                    .find(|cfg| cfg.id == *active)
                    .ok_or_else(|| err("Connect a client in Source settings."))?;
                let catalog = self
                    .entries
                    .get(active)
                    .and_then(|e| e.catalog.as_ref())
                    .ok_or_else(|| err("Refresh catalog"))?;
                if string(&q, "id") != *active {
                    return Err(err("Refresh catalog"));
                }
                if string(&q, "rev") != catalog.revision {
                    return Err(err("Refresh catalog"));
                }
                if op == "clearMeshPreview" {
                    catalog.clear_preview();
                    return Ok(b"{}".to_vec());
                }
                return catalog.import_selection(
                    cfg,
                    &self.content,
                    library,
                    &q,
                    &catalog.metadata,
                    progress,
                );
            }
            "meshLod" => return crate::library::lod::manage(&self.content, library, &q),
            "newMaterial" | "deleteMaterial" => {
                return crate::library::material::manage(&self.content, library, &q);
            }
            "saveMaterial" => return crate::library::material::save(&self.content, library, &q),
            "dataRows" => return crate::library::data_browser::rows(&self.content, &q),
            "libraryContext" => return library.context(&q),
            "surfaceUsers" => return library.surface_users(&q),
            "textureSnapshot" | "textures" | "libraryPage" => {
                if self.index.is_none() {
                    self.index = Some(crate::library::Index::open(&self.content)?);
                }
                let index = self.index.as_mut().unwrap();
                return if op == "textureSnapshot" {
                    index.texture_snapshot(&self.content, library, &q)
                } else if op == "libraryPage" {
                    index.page(&self.content, library, &q)
                } else {
                    Ok(serde_json::to_vec(&index.textures(
                        &self.content,
                        Some(library),
                        id,
                    )?)?)
                };
            }
            "packages" | "page" | "details" | "sound" | "texture" | "plan" | "packageRefs"
            | "selectMany" | "pendingImports" | "startQueue" | "advanceQueue" => {
                let c = self
                    .entries
                    .get(id)
                    .and_then(|e| e.catalog.as_ref())
                    .filter(|c| c.revision == string(&q, "rev"))
                    .ok_or_else(|| err("Refresh catalog"))?;
                let result = match op {
                    "pendingImports" | "startQueue" | "advanceQueue" => {
                        crate::library::queue(&self.content, id, &c.revision, &q)?
                    }
                    "selectMany" => {
                        json!(c.select_many(&serde_json::from_value(q["packages"].clone())?))
                    }
                    "packageRefs" => c.package_refs(
                        q["package"]
                            .as_u64()
                            .ok_or_else(|| err("Unknown package"))?
                            as usize,
                    )?,
                    "plan" => c.plan(
                        q["roots"]
                            .as_array()
                            .ok_or_else(|| err("Missing selection"))?,
                    )?,
                    "packages" => c.package_list(),
                    "page" => {
                        let mut page = c.page(&q);
                        crate::library::Batch::annotate(&self.content, &mut page)?;
                        page
                    }
                    "details" => c.details(
                        q["index"].as_u64().ok_or_else(|| err("Unknown object"))? as usize,
                    )?,
                    _ => {
                        if id != self.saved.active {
                            return Err(err("Save active source first"));
                        }
                        let cfg = self
                            .saved
                            .list
                            .iter()
                            .find(|a| a.id == id)
                            .ok_or_else(|| err("Source offline"))?;
                        let pkg = c
                            .packages
                            .get(
                                q["package"]
                                    .as_u64()
                                    .ok_or_else(|| err("Unknown package"))?
                                    as usize,
                            )
                            .filter(|p| p.direct)
                            .ok_or_else(|| err("Metadata only"))?;
                        if op == "sound" {
                            use base64::{Engine, engine::general_purpose::STANDARD};
                            use std::io::{Read, Seek, SeekFrom};
                            let row = c
                                .rows
                                .get(q["index"].as_u64().ok_or_else(|| err("Unknown sound"))?
                                    as usize)
                                .filter(|r| {
                                    r.kind == "sound"
                                        && r.package as u64 == q["package"].as_u64().unwrap()
                                })
                                .ok_or_else(|| err("Unknown sound"))?;
                            let (start, len, hash) = row
                                .audio
                                .as_ref()
                                .ok_or_else(|| err("Unsupported sound payload"))?;
                            if *len > 32 << 20 {
                                return Err(err("Sound exceeds 32 MiB"));
                            }
                            let root = checked(&cfg.root, &self.content)?;
                            let path = root.join(&pkg.file).canonicalize()?;
                            if !path.starts_with(&root) {
                                return Err(err("Outside source"));
                            }
                            let mut f = fs::File::open(path)?;
                            f.seek(SeekFrom::Start(*start as u64))?;
                            let mut bytes = vec![0; *len];
                            f.read_exact(&mut bytes)?;
                            if blake3::hash(&bytes).to_hex().as_str() != hash {
                                return Err(err("Package changed. Rescan"));
                            }
                            return Ok(serde_json::to_vec(
                                &json!({"data":STANDARD.encode(bytes),"mime":if row.class=="Audio.Ogg"{"audio/ogg"}else{"audio/wav"}}),
                            )?);
                        }
                        let bytes = catalog::bytes(&checked(&cfg.root, &self.content)?, &pkg.file)?;
                        if native::digest(&bytes)? != pkg.hash {
                            return Err(err("Package changed. Rescan"));
                        }
                        if op == "texture" {
                            let reference = i32::try_from(q["ref"].as_i64().unwrap_or_default())
                                .map_err(|_| err("Invalid ref"))?;
                            let row = c
                                .rows
                                .iter()
                                .find(|r| {
                                    r.package == q["package"].as_u64().unwrap() as usize
                                        && r.reference == reference
                                        && r.class == "Engine.Texture"
                                })
                                .ok_or_else(|| err("Unknown texture"))?;
                            return crate::library::texture(
                                &self.content,
                                library,
                                &format!("{}#Engine.Texture:{}", pkg.file, row.path),
                                &row.path,
                                &bytes,
                                reference,
                                string(&q, "selection"),
                            );
                        }
                        return Err(err("Invalid sources command"));
                    }
                };
                return Ok(serde_json::to_vec(&result)?);
            }
            _ => return Err(err("Invalid sources command")),
        }
        let mut v = self.state();
        v["selected"] = json!(selected);
        Ok(serde_json::to_vec(&v)?)
    }
    fn discard_new(&mut self) {
        self.entries.retain(|id, e| {
            if self.saved.list.iter().any(|a| a.id == *id) {
                return true;
            }
            if let Some((j, _)) = &e.worker {
                j.cancel.store(true, Relaxed)
            }
            false
        })
    }
}

pub fn register(
    content: &Path,
    root: &Path,
    name: String,
    snapshot: Option<PathBuf>,
) -> io::Result<()> {
    let mut saved = Saved::load()?;
    let root = checked(root, content)?;
    let snapshot = snapshot.map(|p| p.canonicalize()).transpose()?;
    let id = saved
        .list
        .iter()
        .find(|c| c.root == root)
        .map(|c| c.id.clone())
        .unwrap_or_else(uid);
    if name.trim().is_empty()
        || saved
            .list
            .iter()
            .any(|c| c.id != id && c.name.eq_ignore_ascii_case(&name))
    {
        return Err(err("Invalid name"));
    }
    let cfg = Config {
        id: id.clone(),
        name,
        root,
        snapshot,
    };
    let c = catalog::scan(&cfg, &Job::default(), false)?;
    if c.rows.is_empty() {
        return Err(err("No readable objects"));
    }
    println!(
        "{} packages, {} objects and imports, {:?}",
        c.packages.len(),
        c.rows.len(),
        c.types
    );
    saved.list.retain(|a| a.id != id);
    saved.list.push(cfg);
    saved.active = id;
    saved.save()
}
