mod cache;
mod local;
pub(super) use local::localize;
mod graph;
pub(super) mod material;
#[cfg(test)]
mod tests;
use super::*;
use l2_import::package::mesh::Source;
use std::collections::HashMap;

#[derive(Default, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(skip)]
    preview: std::sync::Mutex<Preview>,

    // Derived from immutable rows. Keep indexes out of the persisted catalog.
    #[serde(skip)]
    lookups: material::ImportLookups,
    pub(super) warning: String,
    pub(super) metadata: material::Metadata,
    pub packages: Vec<Package>,
    pub rows: Vec<Row>,
    pub folders: BTreeMap<String, usize>,
    pub types: BTreeMap<String, usize>,
    pub revision: String,
}
#[derive(Default, Deserialize, Serialize)]
pub struct Package {
    pub file: String,
    pub hash: String,
    status: String,
    version: Option<u32>,
    pub direct: bool,
    count: usize,
    imports: usize,
}
#[derive(Deserialize, Serialize, Default)]
pub struct Row {
    pub package: usize,
    pub reference: i32,
    pub path: String,
    pub class: String,
    pub kind: String,
    pub issue: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    surface: Option<Box<Surface>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) audio: Option<(usize, usize, String)>,
    links: Vec<Link>,
    #[serde(skip)]
    users: Vec<(usize, usize)>,
}
#[derive(Deserialize, Serialize, Default)]
struct Link {
    field: String,
    reference: Option<i32>,
    path: String,
    expected: String,
    status: String,
    targets: Vec<usize>,
}
#[derive(Serialize, Deserialize)]
struct Registry {
    assets: Vec<Record>,
}
#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    surface: Option<Value>,
    #[serde(default, rename = "id")]
    uid: String,
    ir: Option<material::Ir>,
    file: String,
    #[serde(rename = "packageHash")]
    hash: String,
    #[serde(rename = "ref")]
    id: i32,
    path: String,
    #[serde(rename = "classPath")]
    class: String,
    kind: String,
    #[serde(default)]
    links: Vec<Value>,
}
fn kind(class: &str) -> &'static str {
    match class {
        "Engine.Sound" => "sound",
        "Engine.StaticMesh" => "mesh",
        "Engine.VertMesh" => "vertex",
        "Engine.SkeletalMesh" => "skeletal",
        "Engine.Texture" | "Engine.Cubemap" => "texture",
        "Engine.Shader"
        | "Engine.Combiner"
        | "Engine.FinalBlend"
        | "Engine.TexPanner"
        | "Engine.TexScaler"
        | "Engine.MaterialSequence"
        | "Engine.TexRotator"
        | "Engine.TexOscillator"
        | "Engine.TexCoordSource"
        | "Engine.TexEnvMap"
        | "Engine.ColorModifier"
        | "Engine.OpacityModifier"
        | "Engine.GlowModifier"
        | "Engine.ConstantColor"
        | "Engine.FadeColor"
        | "Engine.VertexColor"
        | "Engine.TexPannerTriggered"
        | "Engine.TexOscillatorTriggered"
        | "Engine.UserDefinableMaterial"
        | "Fire.FireTexture"
        | "Fire.WetTexture" => "material",
        "Engine.MeshAnimation" => "animation",
        "Engine.Level" => "region",
        "Engine.TerrainInfo" => "terrain",
        _ => "other",
    }
}
fn direct_rows(
    pkg: usize,
    stem: &str,
    data: &[u8],
) -> Result<(u32, Vec<Row>, Vec<(usize, material::Profile)>), &'static str> {
    let source = Source::new(data, stem)?;
    let p = source.table();
    let schema = crate::library::material::schema();
    let mut profiles = vec![];
    let mut out = vec![];
    for (i, e) in p.exports.iter().enumerate() {
        let id = i as i32 + 1;
        let class = if e.class == 0 {
            "Core.Class".into()
        } else {
            p.path(stem, e.class)?
        };
        let mut row = Row {
            package: pkg,
            reference: id,
            path: p.path(stem, id)?,
            kind: kind(&class).into(),
            class,
            ..Default::default()
        };
        for (field, r) in [
            ("Class", e.class),
            ("Outer", e.object.outer),
            ("Base", e.base),
        ] {
            if r != 0 {
                row.links.push(Link {
                    field: field.into(),
                    reference: Some(r),
                    path: p.path(stem, r)?,
                    ..Default::default()
                })
            }
        }
        if row.kind == "material" || row.class == "Engine.Cubemap" {
            let defs = &schema[&row.class];
            match material::direct(data, p, stem, &mut row, defs) {
                Ok(profile) => profiles.push((i, profile)),
                Err(reason) => row.issue = reason.into(),
            }
        }
        if row.kind == "sound" {
            match l2_import::package::sound::wave(p, data, id) {
                Ok(w) => {
                    row.audio = Some((
                        w.as_ptr() as usize - data.as_ptr() as usize,
                        w.len(),
                        blake3::hash(w).to_hex().to_string(),
                    ))
                }
                Err(reason) => row.issue = reason.into(),
            }
        }
        if row.kind == "mesh" {
            match source.mesh(id) {
                Ok(m) => {
                    for (i, slot) in m.slots.into_iter().enumerate() {
                        row.links.push(Link {
                            field: format!("Slot {i}"),
                            reference: slot.reference,
                            path: slot.path.unwrap_or_default(),
                            ..Default::default()
                        })
                    }
                }
                Err(e) => row.issue = e.into(),
            }
        }
        out.push(row)
    }
    for (i, e) in p.imports.iter().enumerate() {
        let id = -(i as i32) - 1;
        let class = format!("{}.{}", p.names[e.package], p.names[e.class]);
        out.push(Row {
            package: pkg,
            reference: id,
            path: p.path(stem, id)?,
            kind: "import".into(),
            class,
            ..Default::default()
        })
    }
    Ok((p.version, out, profiles))
}

fn collect(dir: &Path, root: &Path, files: &mut Vec<PathBuf>, job: &Job) -> io::Result<()> {
    for item in fs::read_dir(dir)? {
        job.check()?;
        let item = item?;
        let p = item.path();
        if item.file_type()?.is_symlink() || !p.canonicalize()?.starts_with(root) {
            continue;
        }
        if item.file_type()?.is_dir() {
            collect(&p, root, files, job)?
        } else if item.file_type()?.is_file()
            && (matches!(
                p.extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "usx" | "utx" | "unr" | "ukx" | "uix" | "uax" | "ugx" | "u"
            ) || (p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ogg"))
                && p.strip_prefix(root)
                    .ok()
                    .and_then(|p| p.iter().next())
                    .is_some_and(|d| {
                        d.eq_ignore_ascii_case("Music")
                            || d.eq_ignore_ascii_case("Voice")
                            || d.eq_ignore_ascii_case("Sounds")
                    })))
        {
            files.push(p);
        }
    }
    Ok(())
}
fn probe(root: &Path, file: &str) -> Result<(), &'static str> {
    use std::io::Read;
    let p = root.join(file).canonicalize().map_err(|_| "Unreadable")?;
    if !p.starts_with(root) {
        return Err("Outside source");
    }
    let mut reader = fs::File::open(p).map_err(|_| "Unreadable")?;
    let size = reader.metadata().map_err(|_| "Unreadable")?.len();
    let mut signature = [0; 4];
    reader
        .read_exact(&mut signature)
        .map_err(|_| "Truncated header")?;
    l2_import::package::check_prefix(
        size.try_into().map_err(|_| "package size limit")?,
        signature,
    )
}
pub fn bytes(root: &Path, file: &str) -> io::Result<Vec<u8>> {
    let p = root.join(file).canonicalize()?;
    if !p.starts_with(root) || !p.is_file() {
        return Err(err("Outside source"));
    }
    let size = p.metadata()?.len();
    if size > 512 * 1024 * 1024 {
        return Err(err("Package exceeds 512 MiB"));
    }
    let mut v = Vec::with_capacity(size as usize + 1);
    use std::io::Read;
    fs::File::open(p)?
        .take(512 * 1024 * 1024 + 1)
        .read_to_end(&mut v)?;
    if v.len() > 512 * 1024 * 1024 {
        return Err(err("Package exceeds 512 MiB"));
    }
    Ok(v)
}
pub fn scan(cfg: &Config, job: &Job, startup: bool) -> io::Result<Catalog> {
    let root = cfg.root.canonicalize().map_err(|_| err("Source offline"))?;
    if root != cfg.root {
        return Err(err("Source path changed"));
    }
    let mut files = vec![];
    collect(&root, &root, &mut files, job)?;
    files.sort();
    job.total.store(files.len(), Relaxed);
    let key = cache::key(cfg, &files);
    if startup && let Some(cat) = key.as_deref().and_then(|k| cache::load(cfg, k)) {
        job.check()?;
        return Ok(cat);
    }
    let mut ids = HashMap::new();
    let schema = crate::library::material::schema();
    let mut registry: HashMap<String, Vec<Record>> = HashMap::new();
    let mut warning = String::new();
    if let Some(path) = &cfg.snapshot {
        match fs::read(path)
            .map_err(|_| "Metadata snapshot unavailable")
            .and_then(|raw| {
                serde_json::from_slice::<Registry>(&raw).map_err(|_| "Invalid metadata snapshot")
            }) {
            Ok(db) => {
                for a in db.assets {
                    registry.entry(a.file.to_lowercase()).or_default().push(a)
                }
            }
            Err(reason) => warning = reason.to_string(),
        }
    }
    let mut cat = Catalog {
        revision: uid(),
        warning,
        ..Default::default()
    };
    for path in files {
        job.check()?;
        let file = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let stem = path.file_stem().unwrap().to_string_lossy();
        *cat.folders
            .entry(file.rsplit_once('/').map_or(".", |x| x.0).into())
            .or_default() += 1;
        let index = cat.packages.len();
        let mut pkg = Package {
            file: file.clone(),
            hash: String::new(),
            status: "Unreadable".into(),
            direct: false,
            version: None,
            count: 0,
            imports: 0,
        };
        if file.to_ascii_lowercase().ends_with(".ogg") {
            pkg.status = "Unsupported OGG".into();
            if let Ok(data) = bytes(&root, &file)
                && l2_import::package::sound::ogg(&data)
            {
                pkg.hash = native::digest(&data)?;
                pkg.direct = true;
                pkg.count = 1;
                pkg.status = "Ogg".into();
                cat.rows.push(Row {
                    package: index,
                    reference: 1,
                    path: stem.to_string(),
                    class: "Audio.Ogg".into(),
                    kind: "sound".into(),
                    audio: Some((0, data.len(), blake3::hash(&data).to_hex().to_string())),
                    ..Default::default()
                });
                *cat.types.entry("sound".into()).or_default() += 1;
            }
        } else if !registry.contains_key(&file.to_lowercase())
            && let Err(reason) = probe(&root, &file)
        {
            pkg.status = reason.into();
        } else if let Ok(data) = bytes(&root, &file) {
            pkg.hash = native::digest(&data)?;
            let start = cat.rows.len();
            match direct_rows(index, &stem, &data) {
                Ok((v, rows, profiles)) => {
                    cat.metadata
                        .profiles
                        .extend(profiles.into_iter().map(|(i, p)| (start + i, p)));
                    pkg.direct = true;
                    pkg.version = Some(v);
                    pkg.status = "Tables".into();
                    cat.rows.extend(rows)
                }
                Err(reason) => {
                    pkg.status = reason.into();
                    if let Some(records) = registry.remove(&file.to_lowercase()) {
                        let hash = &records[0].hash;
                        if cfg!(windows)
                            && pkg.hash == *hash
                            && records.iter().all(|a| a.hash == *hash && a.id > 0)
                        {
                            pkg.status = "Metadata · partial".into();
                            for a in records {
                                if schema[&a.class].is_object()
                                    && let Some(profile) = material::from_record(&a)?
                                {
                                    let i = cat.rows.len();
                                    if !a.uid.is_empty() {
                                        ids.insert(a.uid.clone(), i);
                                    }
                                    cat.metadata.profiles.insert(i, profile);
                                }
                                let links = a
                                    .links
                                    .iter()
                                    .map(|l| Link {
                                        field: l["slot"]
                                            .as_u64()
                                            .map(|i| format!("Slot {i}"))
                                            .unwrap_or_else(|| {
                                                l["property"].as_str().unwrap_or("Link").into()
                                            }),
                                        reference: l["ref"]
                                            .as_i64()
                                            .and_then(|i| i.try_into().ok()),
                                        path: l["path"].as_str().unwrap_or("").into(),
                                        ..Default::default()
                                    })
                                    .collect();
                                cat.rows.push(Row {
                                    package: index,
                                    reference: a.id,
                                    path: a.path,
                                    class: a.class,
                                    surface: a
                                        .surface
                                        .map(serde_json::from_value)
                                        .transpose()?
                                        .filter(Surface::valid)
                                        .map(Box::new),
                                    kind: a.kind,
                                    links,
                                    ..Default::default()
                                });
                            }
                        } else {
                            pkg.status = "Metadata mismatch".into()
                        }
                    }
                }
            }
            for r in &cat.rows[start..] {
                if r.reference < 0 {
                    pkg.imports += 1
                } else {
                    pkg.count += 1;
                    *cat.types.entry(r.kind.clone()).or_default() += 1
                }
            }
        }
        cat.packages.push(pkg);
        job.done.fetch_add(1, Relaxed);
    }
    job.check()?;
    if let Some(path) = &cfg.snapshot
        && !ids.is_empty()
        && let Err(e) = cat.metadata.finish(path, &ids)
    {
        cat.warning = e.to_string();
    }
    if cat.warning.is_empty()
        && !cat.rows.is_empty()
        && let Some(k) = key
    {
        let _ = cache::save(cfg, &k, &cat);
    }
    job.check()?;
    cat.resolve();
    Ok(cat)
}

impl Catalog {
    /// Count local exports only. Availability of pixel data is checked on preview.
    pub fn package_list(&self) -> Value {
        let mut list = json!(self.packages);
        for package in list.as_array_mut().unwrap() {
            package["textureExports"] = json!(0);
        }
        for row in &self.rows {
            if row.reference > 0 && row.class == "Engine.Texture" {
                let count = &mut list[row.package]["textureExports"];
                *count = json!(count.as_u64().unwrap() + 1);
            }
        }
        list
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Surface {
    format: String,
    width: u32,
    height: u32,
    levels: u32,
}
impl Surface {
    fn valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.levels > 0
            && !self.format.is_empty()
            && self.format.len() < 32
    }
}

#[derive(Default)]
struct Preview {
    package: Option<(usize, std::time::SystemTime, Arc<l2_import::Snapshot>)>,
    files: HashMap<String, Arc<Vec<u8>>>,
}
impl Catalog {
    pub(super) fn preview_bytes(&self, path: &str) -> Option<Arc<Vec<u8>>> {
        self.preview.lock().ok()?.files.get(path).cloned()
    }
    pub(super) fn clear_preview(&self) {
        *self.preview.lock().unwrap() = Preview::default();
    }
    fn mesh_bytes(&self, root: &Path, pkg: usize) -> io::Result<Arc<l2_import::Snapshot>> {
        let pack = &self.packages[pkg];
        let path = root.join(&pack.file).canonicalize()?;
        if !path.starts_with(root) {
            return Err(err("Outside source"));
        }
        let stat = path.metadata()?;
        let stamp = stat.modified()?;
        let mut cache = self.preview.lock().unwrap();
        if let Some((key, time, bytes)) = &cache.package
            && *key == pkg
            && *time == stamp
            && bytes.bytes().len() as u64 == stat.len()
        {
            return Ok(bytes.clone());
        }
        cache.package = None;
        let data = bytes(root, &pack.file)?;
        if native::digest(&data)? != pack.hash {
            return Err(err("Package changed. Rescan"));
        }
        let data = Arc::new(
            l2_import::Snapshot::new(pack.file.rsplit('/').next().unwrap(), data).map_err(err)?,
        );
        if data.bytes().len() <= 256 << 20 {
            cache.package = Some((pkg, stamp, data.clone()));
        }
        Ok(data)
    }
}
