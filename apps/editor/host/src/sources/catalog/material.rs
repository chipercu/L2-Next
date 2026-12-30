//! Resolve UE2 surfaces against the active catalog, including texture-as-material slots.
use super::*;
use crate::library::{
    Library,
    material::{self, Graph, Input},
};

use std::collections::BTreeSet;
#[path = "program.rs"]
mod program;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Profile {
    digest: String,
    tags: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    ramp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wet_source: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    faces: Option<[usize; 6]>,
    steps: Vec<(usize, f32, bool)>,
    output_blending: Option<i32>,
    two_sided: Option<bool>,
    double_sided: Option<bool>,
    alpha_ref: Option<u8>,
    mode: Option<String>,
    frame: Option<i32>,
    #[serde(rename = "type")]
    kind: String,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Ir {
    #[serde(default)]
    tags: Vec<Tag>,
}
#[derive(Serialize, Deserialize)]
struct Tag {
    name: String,
    #[serde(default)]
    value: Value,
}
#[derive(Default, Serialize, Deserialize)]
pub(in crate::sources) struct Metadata {
    pub(super) profiles: HashMap<usize, Profile>,
}
impl Metadata {
    pub(super) fn finish(&mut self, path: &Path, ids: &HashMap<String, usize>) -> io::Result<()> {
        program::attributes(path, ids, &mut self.profiles)
    }
}
pub(super) fn from_record(a: &Record) -> io::Result<Option<Profile>> {
    if !matches!(
        a.class.as_str(),
        "Engine.Cubemap" | "Fire.FireTexture" | "Fire.WetTexture"
    ) && a.kind == "unsupported"
        && a.ir.as_ref().is_none_or(|v| v.tags.is_empty())
        && a.links.is_empty()
    {
        return Ok(None);
    }
    let mut p: Profile = match &a.surface {
        Some(v) => serde_json::from_value(v.clone())?,
        None => Profile::default(),
    };
    let mut tags = serde_json::Map::new();
    for t in a.ir.iter().flat_map(|ir| &ir.tags) {
        if a.class == "Engine.Texture" && t.value == true {
            match t.name.as_str() {
                "bMasked" => p.output_blending = Some(1),
                "bAlphaTexture" if p.output_blending.is_none() => p.output_blending = Some(2),
                "bTwoSided" => p.two_sided = Some(true),
                _ => (),
            }
        }
        tags.insert(t.name.clone(), t.value.clone());
    }
    p.tags = Value::Object(tags);
    Ok(Some(p))
}
fn source(p: &Package, r: &Row) -> String {
    format!("{}#{}:{}", p.file, r.class, r.path)
}

struct AudioRange<'a> {
    offset: usize,
    len: usize,
    hash: blake3::Hash,
    data: Option<&'a [u8]>,
}
fn audio_range<'a>(row: &Row, size: u64, raw: Option<&'a [u8]>) -> io::Result<AudioRange<'a>> {
    let &(offset, len, ref expected) = row
        .audio
        .as_ref()
        .ok_or_else(|| err("Unsupported sound payload"))?;
    let end = offset
        .checked_add(len)
        .filter(|&n| n as u64 <= size)
        .ok_or_else(|| err("Invalid sound bounds"))?;
    let hash = blake3::Hash::from_hex(expected).map_err(|_| err("Invalid sound digest"))?;
    let data = if let Some(bytes) = raw {
        let sound = bytes
            .get(offset..end)
            .ok_or_else(|| err("Invalid sound bounds"))?;
        if blake3::hash(sound) != hash {
            return Err(err("Package changed. Rescan"));
        }
        Some(sound)
    } else {
        None
    };
    Ok(AudioRange {
        offset,
        len,
        hash,
        data,
    })
}
fn stage_audio(
    batch: &mut crate::library::Batch<'_>,
    package: &Package,
    row: &Row,
    root: &Path,
    a: AudioRange<'_>,
) -> io::Result<()> {
    batch.sound(
        &source(package, row),
        &package.file,
        &row.path,
        a.data,
        root,
        a.offset,
        a.len,
        a.hash,
    )
}
type Paths = HashMap<String, Option<usize>>;

#[derive(Default)]
pub(super) struct ImportLookups {
    meshes: std::sync::OnceLock<Paths>,
    surfaces: std::sync::OnceLock<Paths>,
    textures: std::sync::OnceLock<Paths>,
    local_textures: std::sync::OnceLock<HashMap<(usize, i32), usize>>,
}

impl Catalog {
    // None marks ambiguous exports, even across packages with identical stems.
    fn export_paths(&self, accept: impl Fn(&Row) -> bool) -> Paths {
        let mut paths = HashMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            if r.reference > 0 && accept(r) {
                paths
                    .entry(r.path.to_ascii_lowercase())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(i));
            }
        }
        paths
    }

    pub(super) fn texture_ref(&self, package: usize, id: i32) -> io::Result<usize> {
        let local = self.lookups.local_textures.get_or_init(|| {
            self.rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.reference > 0 && r.class == "Engine.Texture")
                .map(|(i, r)| ((r.package, r.reference), i))
                .collect()
        });
        local
            .get(&(package, id))
            .copied()
            .ok_or_else(|| err("AnimNext: missing local texture"))
    }

    pub(super) fn texture_path(&self, path: &str) -> io::Result<usize> {
        let paths = self
            .lookups
            .textures
            .get_or_init(|| self.export_paths(|r| r.class == "Engine.Texture"));
        match paths.get(&path.to_ascii_lowercase()) {
            Some(Some(i)) => Ok(*i),
            Some(None) => Err(err(&format!("AnimNext: ambiguous {path}"))),
            None => Err(err(&format!("AnimNext: missing {path}"))),
        }
    }

    pub(in crate::sources) fn package_refs(&self, package: usize) -> io::Result<Value> {
        self.packages
            .get(package)
            .ok_or_else(|| err("Unknown package"))?;
        Ok(json!(
            self.select_many(&BTreeSet::from([package]))
                .remove(&package)
                .unwrap_or_default()
        ))
    }
    pub(in crate::sources) fn select_many(
        &self,
        packages: &BTreeSet<usize>,
    ) -> BTreeMap<usize, Vec<usize>> {
        let mut groups = BTreeMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            if packages.contains(&r.package)
                && r.reference > 0
                && (r.class == "Engine.SkeletalMesh"
                    || r.kind != "other" && r.kind != "unsupported"
                    || matches!(
                        r.class.as_str(),
                        "Engine.Cubemap" | "Fire.FireTexture" | "Fire.WetTexture"
                    ))
            {
                groups.entry(r.package).or_insert_with(Vec::new).push(i);
            }
        }
        groups
    }
    pub(in crate::sources) fn import_selection(
        &self,
        cfg: &Config,
        content: &Path,
        library: &mut Library,
        q: &Value,
        meta: &Metadata,
        progress: &mut crate::library::Progress<'_>,
    ) -> io::Result<Vec<u8>> {
        if string(q, "op") == "materialPlan" {
            return self.stage_package(cfg, content, library, q, meta, progress, None);
        }
        let ids: BTreeSet<usize> = serde_json::from_value(q["indices"].clone())?;
        if ids.is_empty() {
            return Err(err("Invalid selection"));
        }
        let mut batch = crate::library::Batch::new(content)?;
        batch.configure(q)?;
        let existing = batch.existing_sources();
        let known = |i: usize| {
            let r = &self.rows[i];
            let pack = &self.packages[r.package];
            let key = if matches!(
                r.class.as_str(),
                "Engine.SkeletalMesh" | "Engine.StaticMesh" | "Engine.VertMesh"
            ) {
                format!(
                    "{}#{}:{}",
                    pack.file.rsplit('/').next().unwrap(),
                    r.class,
                    r.path
                )
            } else {
                source(pack, r)
            };
            existing
                .get(key.as_str())
                .is_some_and(|path| content.join(path).is_file())
        };
        let mut prior = BTreeSet::new();
        let mut groups = BTreeMap::new();
        for &i in &ids {
            let row = self
                .rows
                .get(i)
                .filter(|r| r.reference > 0)
                .ok_or_else(|| err("Unknown object"))?;
            if let Some(pkg) = q["package"].as_u64()
                && pkg != row.package as u64
            {
                return Err(err("Unknown object"));
            }
            if known(i) {
                prior.insert(i);
                continue;
            }
            groups.entry(row.package).or_insert_with(Vec::new).push(i);
        }
        let selected = ids;
        let ids = selected
            .difference(&prior)
            .copied()
            .collect::<BTreeSet<_>>();
        let mut originals = Vec::new();
        let mut missing = Vec::new();
        // Resolve only referenced sections. Empty equipment slots are intentional.
        if ids.iter().any(|&i| {
            matches!(
                self.rows[i].class.as_str(),
                "Engine.SkeletalMesh" | "Engine.VertMesh"
            )
        }) {
            let root = checked(&cfg.root, content)?;
            let mut paths = BTreeSet::new();
            for (&pkg, indices) in &groups {
                if !indices.iter().any(|&i| {
                    matches!(
                        self.rows[i].class.as_str(),
                        "Engine.SkeletalMesh" | "Engine.VertMesh"
                    )
                }) {
                    continue;
                }
                let snap = self.mesh_bytes(&root, pkg)?;
                let selected = indices
                    .iter()
                    .copied()
                    .filter(|&i| {
                        matches!(
                            self.rows[i].class.as_str(),
                            "Engine.SkeletalMesh" | "Engine.VertMesh"
                        )
                    })
                    .collect::<Vec<_>>();
                let refs = crate::workers::map(&selected, crate::workers::limit(), |&i| {
                    let source = snap.source();
                    let row = &self.rows[i];
                    let mut paths = Vec::new();
                    let mut missing = Vec::new();
                    if row.class == "Engine.VertMesh" {
                        if let Ok(part) = source.vertex_mesh(row.reference) {
                            for &slot in part.sections.keys() {
                                if let Some(id) = part.materials[slot] {
                                    match source.object_path(id) {
                                        Ok(path) => paths.push(path.to_ascii_lowercase()),
                                        Err(_) => missing.push((
                                            row.path.clone(),
                                            format!("Слот {slot}: ссылка {id} недоступна"),
                                        )),
                                    }
                                }
                            }
                        }
                    } else if let Ok(part) = source.skeletal(row.reference) {
                        for &(slot, n) in part.levels.iter().flat_map(|level| &level.sections) {
                            if n == 0 {
                                continue;
                            }
                            if let Some(id) = part.header.material_ref(slot) {
                                match source.object_path(id) {
                                    Ok(path) => {
                                        paths.push(path.to_ascii_lowercase());
                                    }
                                    Err(_) => missing.push((
                                        row.path.clone(),
                                        format!("Слот {slot}: ссылка {id} недоступна"),
                                    )),
                                }
                            }
                        }
                    }
                    (paths, missing)
                })?;
                for (found, errors) in refs {
                    paths.extend(found);
                    missing.extend(errors);
                }
            }
            let surfaces = self.lookups.surfaces.get_or_init(|| {
                let schema = material::schema();
                self.export_paths(|r| r.class == "Engine.Texture" || schema[&r.class].is_object())
            });
            for path in paths {
                if let Some(&Some(i)) = surfaces.get(&path) {
                    if !ids.contains(&i) {
                        groups.entry(self.rows[i].package).or_default().push(i);
                    }
                } else {
                    missing.push((path, "Поверхность отсутствует или неоднозначна".to_owned()));
                }
            }
        }
        if ids
            .iter()
            .any(|&i| self.rows[i].kind == "mesh" && self.packages[self.rows[i].package].direct)
        {
            let root = checked(&cfg.root, content)?;
            let lookup = self
                .lookups
                .meshes
                .get_or_init(|| self.export_paths(|r| r.kind == "mesh"));
            let mut visited = ids.clone();
            let mut queue = groups.clone();
            while let Some((pkg, rows)) = queue.pop_first() {
                if !self.packages[pkg].direct || !rows.iter().any(|&i| self.rows[i].kind == "mesh")
                {
                    continue;
                }
                let snap = self.mesh_bytes(&root, pkg)?;
                let src = snap.source();
                for i in rows {
                    let row = &self.rows[i];
                    if row.kind != "mesh" {
                        continue;
                    }
                    let props = src.properties(row.reference).map_err(err)?;
                    let mut links = [None, None];
                    for (slot, path) in props.lods.iter().enumerate() {
                        let Some(path) = path else { continue };
                        let Some(&Some(j)) = lookup.get(&path.to_ascii_lowercase()) else {
                            missing.push((
                                row.path.clone(),
                                format!("LOD: {path} — отсутствует или неоднозначен"),
                            ));
                            continue;
                        };
                        let to = &self.rows[j];
                        let k = to.package;
                        links[slot] = Some(crate::library::Batch::mesh_key(
                            self.packages[k].file.rsplit('/').next().unwrap(),
                            &to.path,
                        ));
                        if visited.insert(j) {
                            queue.entry(k).or_default().push(j);
                            groups.entry(k).or_default().push(j);
                        }
                    }
                    originals.push((i, props, links));
                }
            }
        }
        groups.retain(|_, group| {
            // Explicit selections were already checked before resolving dependencies.
            group.retain(|&i| ids.contains(&i) || !known(i));
            !group.is_empty()
        });
        let count: usize = groups.values().map(Vec::len).sum();

        let mut report = json!({"ids":selected,"ready":[],"skipped":prior,"issues":missing,"levels":0,"rev":self.revision,"packages":groups.len(),"lodMode":q["lodMode"].as_str().unwrap_or("auto")});
        let mut done = 0;

        let root = checked(&cfg.root, content)?;
        let workers = if q["serial"] == true {
            1
        } else {
            crate::workers::limit()
        };
        // The catalog already holds verified ranges. Only a dry run for new assets
        // can omit the bytes. Updates and every commit re-read and verify the package.
        let plan_only =
            q["importMode"].as_str().unwrap_or("new") == "new" && string(q, "selection").is_empty();
        let mut groups = groups.into_iter().peekable();
        while let Some((pkg, group)) = groups.next() {
            let audio = |g: &[usize]| g.iter().all(|&i| self.rows[i].kind == "sound");
            if audio(&group) {
                // Read adjacent small packages concurrently. Keep large UAX
                // files isolated and distribute their sound ranges instead.
                let mut jobs = vec![(pkg, group)];
                let size = |k: usize| {
                    fs::metadata(root.join(&self.packages[k].file)).map_or(u64::MAX, |m| m.len())
                };
                let mut bytes_total = size(pkg);
                while jobs.len() < workers && bytes_total < (64 << 20) {
                    let Some((k, g)) = groups.peek() else { break };
                    if !audio(g) {
                        break;
                    }
                    bytes_total = bytes_total.saturating_add(size(*k));
                    if bytes_total > (64 << 20) {
                        break;
                    }
                    jobs.push(groups.next().unwrap());
                }
                progress(
                    json!({"step":"objects","done":done,"total":count,"name":self.packages[pkg].file}),
                )?;
                let loaded = crate::workers::map(&jobs, workers, |(k, _)| -> io::Result<_> {
                    let p = &self.packages[*k];
                    if plan_only {
                        let path = root.join(&p.file).canonicalize()?;
                        if !path.starts_with(&root) || !path.is_file() {
                            return Err(err("Outside source"));
                        }
                        let len = path.metadata()?.len();
                        if len > 512 << 20 {
                            return Err(err("Package exceeds 512 MiB"));
                        }
                        return Ok((len, None));
                    }
                    let raw = bytes(&root, &p.file)?;
                    if native::digest(&raw)? != p.hash {
                        return Err(err("Package changed. Rescan"));
                    }
                    Ok((raw.len() as u64, Some(raw)))
                })?;
                for ((k, indices), raw) in jobs.into_iter().zip(loaded) {
                    let (len, raw) = raw?;
                    let package = &self.packages[k];
                    for chunk in indices.chunks(256) {
                        let verified = crate::workers::map(
                            chunk,
                            if plan_only { 1 } else { workers },
                            |&i| audio_range(&self.rows[i], len, raw.as_deref()),
                        )?;
                        for (&i, sound) in chunk.iter().zip(verified) {
                            let row = &self.rows[i];
                            match batch.attempt(|b| stage_audio(b, package, row, &root, sound?)) {
                                Ok(changed) => report[if changed { "ready" } else { "skipped" }]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(json!(i)),
                                Err(e) => report["issues"]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(json!([row.path, e.to_string()])),
                            }
                            done += 1;
                        }
                        if indices.len() > 256 || done == count {
                            progress(
                                json!({"step":"objects","done":done,"total":count,"name":package.file}),
                            )?;
                        }
                    }
                }
                continue;
            }
            let args =
                json!({"op":"importSelection","indices":group,"package":pkg,"serial":q["serial"]});
            let mut emit = |mut p: Value| {
                if report["packages"] != 1 {
                    p["total"] = json!(count);
                    p["done"] =
                        json!(done + group.len().min(p["done"].as_u64().unwrap_or(0) as usize));
                    p["name"] = json!(self.packages[pkg].file);
                }
                progress(p)
            };
            let bytes = self.stage_package(
                cfg,
                content,
                library,
                &args,
                meta,
                &mut emit,
                Some(&mut batch),
            )?;
            let mut r: Value = serde_json::from_slice(&bytes)?;
            for key in ["ready", "skipped", "issues"] {
                report[key]
                    .as_array_mut()
                    .unwrap()
                    .append(r[key].as_array_mut().unwrap());
            }
            report["levels"] =
                json!(report["levels"].as_u64().unwrap() + r["levels"].as_u64().unwrap());
            done += group.len();
        }
        for (i, props, links) in originals {
            let row = &self.rows[i];
            batch.original_mesh(
                self.packages[row.package].file.rsplit('/').next().unwrap(),
                &row.path,
                props,
                links,
            );
        }
        // A selected dependency may have been staged by another package.
        let changed = batch.changed_sources();
        let skipped: Vec<usize> = serde_json::from_value(report["skipped"].take())?;
        let (included, unchanged): (Vec<_>, Vec<_>) = skipped.into_iter().partition(|&i| {
            let row = &self.rows[i];
            changed.contains(source(&self.packages[row.package], row).as_str())
        });
        report["ready"]
            .as_array_mut()
            .unwrap()
            .extend(included.into_iter().map(Value::from));
        report["skipped"] = json!(unchanged);
        batch.finish(library, report, string(q, "selection"), progress)
    }
    fn stage_package(
        &self,
        cfg: &Config,
        content: &Path,
        library: &mut Library,
        q: &Value,
        meta: &Metadata,
        progress: &mut crate::library::Progress<'_>,
        batch: Option<&mut crate::library::Batch<'_>>,
    ) -> io::Result<Vec<u8>> {
        let ids: BTreeSet<usize> = serde_json::from_value(q["indices"].clone())?;
        let preview = string(q, "op") == "materialPlan";
        if ids.is_empty() || preview && (ids.len() != 1 || q["preview"] != true) {
            return Err(err("Invalid selection"));
        }
        let root = checked(&cfg.root, content)?;
        let schema = material::schema();
        let pkg = if preview {
            self.rows
                .get(*ids.first().unwrap())
                .ok_or_else(|| err("Unknown object"))?
                .package
        } else {
            q["package"]
                .as_u64()
                .ok_or_else(|| err("Unknown package"))? as usize
        };
        let package = self
            .packages
            .get(pkg)
            .ok_or_else(|| err("Unknown package"))?;
        if preview
            && let Some(row) = ids.first().and_then(|i| self.rows.get(*i))
            && matches!(
                row.class.as_str(),
                "Engine.SkeletalMesh" | "Engine.VertMesh"
            )
        {
            let snap = self.mesh_bytes(&root, pkg)?;
            let (bytes, mut info) = if row.class == "Engine.VertMesh" {
                crate::library::vertex::convert(&snap.source(), row.reference)?
            } else {
                let (bytes, info) = crate::library::skin::convert(&snap.source(), row.reference)?;
                (crate::library::skin::bind_view(&bytes)?, info)
            };
            let id = format!("preview-{}", &blake3::hash(&bytes).to_hex()[..32]);
            let mut cache = self.preview.lock().unwrap();
            cache.files.clear();
            cache
                .files
                .insert(format!("/assets/library/{id}.glb"), Arc::new(bytes));
            info["id"] = json!(id);
            return Ok(serde_json::to_vec(&info)?);
        }
        let file = package.file.rsplit('/').next().unwrap();
        let mut plans = HashMap::new();
        let mut groups = std::collections::BTreeMap::<usize, BTreeSet<usize>>::new();
        groups.entry(pkg).or_default();
        for &i in &ids {
            let r = self
                .rows
                .get(i)
                .filter(|r| r.package == pkg && r.reference > 0)
                .ok_or_else(|| err("Unknown object"))?;
            if r.class == "Engine.Texture" {
                groups.entry(pkg).or_default().insert(i);
            } else if schema[&r.class].is_object()
                || (package.direct && r.class == "Engine.StaticMesh")
            {
                let plan = program::compile(self, meta, i, &schema);
                if let Ok(p) = &plan {
                    for &k in &p.packages {
                        groups.entry(k).or_default();
                    }
                    for &j in &p.targets {
                        groups.entry(self.rows[j].package).or_default().insert(j);
                    }
                }
                plans.insert(i, plan);
            }
        }
        let mesh_preview = preview && self.rows[*ids.first().unwrap()].kind == "mesh";
        let snapshot = mesh_preview
            .then(|| self.mesh_bytes(&root, pkg))
            .transpose()?;
        let raw_file;
        let data = if let Some(s) = &snapshot {
            s.bytes()
        } else {
            raw_file = bytes(&root, &package.file)?;
            &raw_file
        };
        let mut cache = HashMap::new();
        let mut failed = HashMap::new();
        let mut flags = HashMap::new();
        let mut budget = 128usize << 20;
        let workers = crate::workers::limit();
        #[cfg(test)]
        let workers = if q["serial"] == true { 1 } else { workers };
        let mut links = HashMap::new();
        let mut total: usize = groups.values().map(BTreeSet::len).sum();
        while let Some((k, mut jobs)) = groups.pop_first() {
            let pack = &self.packages[k];
            let external;
            let raw = if k == pkg {
                data
            } else {
                external = match bytes(&root, &pack.file) {
                    Ok(v) => v,
                    Err(e) => {
                        failed.insert(k, e.to_string());
                        continue;
                    }
                };
                &external
            };
            if !(mesh_preview && k == pkg) && native::digest(raw)? != pack.hash {
                if k == pkg {
                    return Err(err("Package changed. Rescan"));
                }
                failed.insert(k, "Package changed. Rescan".to_string());
                continue;
            }
            let table = if pack.direct && !jobs.is_empty() {
                l2_import::package::parse(raw).ok()
            } else {
                None
            };
            if let Some(table) = table.as_ref().filter(|p| {
                p.names.iter().any(|n| {
                    n == "AnimNext"
                        || n == "MinFrameRate"
                        || n == "MaxFrameRate"
                        || n == "PrimeCount"
                })
            }) {
                let mut todo: Vec<_> = jobs.iter().copied().collect();
                while let Some(i) = todo.pop() {
                    if links.contains_key(&i) {
                        continue;
                    }
                    let link = (|| -> io::Result<_> {
                        let a = l2_import::package::texture::animation(
                            table,
                            raw,
                            &pack.file,
                            self.rows[i].reference,
                        )
                        .map_err(err)?;
                        let next = match a.next.unwrap_or(0) {
                            0 => None,
                            id if id > 0 => Some(self.texture_ref(k, id)?),
                            id => {
                                let path = table.path(&pack.file, id).map_err(err)?;
                                Some(self.texture_path(&path)?)
                            }
                        };
                        Ok((a, next))
                    })();
                    if let Ok((_, Some(j))) = &link {
                        let other = self.rows[*j].package;
                        if other == k {
                            if jobs.insert(*j) {
                                todo.push(*j);
                                total += 1
                            }
                        } else if !cache.contains_key(j)
                            && !failed.contains_key(&other)
                            && groups.entry(other).or_default().insert(*j)
                        {
                            total += 1
                        }
                    }
                    links.insert(i, link);
                }
            }
            for &i in &jobs {
                let row = &self.rows[i];
                if row.class != "Engine.Texture" || row.reference <= 0 {
                    continue;
                }
                let mut v = (false, false, false, 128u8);
                if let Some(p) = table.as_ref() {
                    use l2_import::package::material::{Field, properties};
                    let Some(e) = p.exports.get(row.reference as usize - 1) else {
                        continue;
                    };
                    if properties(raw, p, e, |name, _, field| {
                        match (name, field) {
                            ("bMasked", Field::Bool(b)) => v.0 = b,
                            ("bAlphaTexture", Field::Bool(b)) => v.1 = b,
                            ("bTwoSided", Field::Bool(b)) => v.2 = b,
                            ("AlphaRef", Field::Byte(n)) => v.3 = n,
                            _ => (),
                        }
                        Ok(())
                    })
                    .is_err()
                    {
                        continue;
                    }
                } else if let Some(t) = meta.profiles.get(&i).map(|p| &p.tags) {
                    v = (
                        t["bMasked"] == true,
                        t["bAlphaTexture"] == true,
                        t["bTwoSided"] == true,
                        t["AlphaRef"]
                            .as_u64()
                            .and_then(|n| u8::try_from(n).ok())
                            .unwrap_or(128),
                    );
                } else {
                    continue;
                }
                flags.insert(source(pack, row), v);
            }
            let decode = |i: usize| -> io::Result<(Vec<u8>, bool, bool)> {
                let row = &self.rows[i];
                if let Some(b) = batch.as_ref()
                    && b.reuse_texture(&source(pack, row))?
                {
                    // Existing dependencies are resolved by ID. Batch::add checks identity and does not stage bytes.
                    return Ok((Vec::new(), false, false));
                }
                if pack.direct {
                    let t = l2_import::package::texture::decode_from(
                        table.as_ref().ok_or_else(|| err("Invalid package"))?,
                        raw,
                        &pack.file,
                        row.reference,
                    )
                    .map_err(err)?;
                    let gray = t.format == "G16";
                    Ok((
                        crate::library::encode_for_preview(
                            t.width,
                            t.height,
                            &t.pixels,
                            gray,
                            mesh_preview,
                        )?,
                        t.levels > 1,
                        gray,
                    ))
                } else {
                    let s = row
                        .surface
                        .as_ref()
                        .ok_or_else(|| err("Texture data missing"))?;
                    let p = meta
                        .profiles
                        .get(&i)
                        .ok_or_else(|| err("Texture data missing"))?;
                    let (w, h, pixels) = registry_pixels(cfg, s, &p.digest)?;
                    Ok((material::png(w, h, &pixels)?, s.levels > 1, false))
                }
            };
            let jobs = jobs.into_iter().collect::<Vec<_>>();
            let mut pending = jobs.as_slice();
            while !pending.is_empty() {
                // Keep at most 128 MiB of estimated RGBA surfaces in a batch.
                let mut pixels = 0u64;
                let mut count = 0;
                for &i in pending.iter().take(workers * 4) {
                    let area = self.rows[i]
                        .surface
                        .as_ref()
                        .map_or(8 << 20, |s| u64::from(s.width) * u64::from(s.height));
                    if count > 0 && pixels.saturating_add(area) > 32 << 20 {
                        break;
                    }
                    pixels = pixels.saturating_add(area);
                    count += 1;
                }
                let (chunk, tail) = pending.split_at(count);
                pending = tail;
                if !preview {
                    progress(
                        json!({"step":"objects","done":cache.len(),"total":total+ids.len(),"name":self.rows[chunk[0]].path}),
                    )?;
                }
                let results = crate::workers::map(chunk, workers, |&i| decode(i))?;
                for (&i, result) in chunk.iter().zip(results) {
                    if let Ok((png, _, _)) = &result {
                        budget = budget
                            .checked_sub(png.len())
                            .ok_or_else(|| err("Batch exceeds 128 MiB"))?;
                    }
                    cache.insert(i, result);
                }
            }
        }
        let texture = |i: usize| {
            let r = &self.rows[i];
            if let Some(e) = failed.get(&r.package) {
                return Err(err(e));
            }
            cache
                .get(&i)
                .ok_or_else(|| err("Texture data missing"))?
                .as_ref()
                .map_err(|e| err(&format!("{} - {e}", r.path)))
        };
        let clip_for = |i: usize| -> io::Result<Option<(Vec<usize>, l2_material::clip::Clip)>> {
            use l2_material::clip::{Clip, Timing, trace};
            let next = |j: usize| -> io::Result<Option<usize>> {
                texture(j)?;
                match links.get(&j) {
                    Some(Ok((_, n))) => Ok(*n),
                    Some(Err(e)) => Err(err(&format!("{}: {e}", self.rows[j].path))),
                    None if !self.packages[self.rows[j].package].direct => {
                        Err(err("AnimNext: frame metadata unavailable"))
                    }
                    None => Ok(None),
                }
            };
            if !links.contains_key(&i) || next(i)?.is_none() {
                return Ok(None);
            }
            let (order, loop_start) = trace(i, next, err("AnimNext: frame limit"))?;
            let mut clip = Clip {
                version: 1,
                loop_start,
                frames: vec![],
                fps: None,
                timing: vec![],
            };
            for &j in &order {
                let row = &self.rows[j];
                let a = links
                    .get(&j)
                    .and_then(|r| r.as_ref().ok())
                    .map(|(a, _)| *a)
                    .unwrap_or_default();
                clip.frames.push(material::key(
                    "tex",
                    &source(&self.packages[row.package], row),
                ));
                clip.timing.push(Timing {
                    min_frame_rate: a.min,
                    max_frame_rate: a.max,
                    prime_count: a.prime,
                });
            }
            clip.validate().map_err(err)?;
            Ok(Some((order, clip)))
        };
        let collect = |i: usize, staged: &BTreeSet<usize>| -> io::Result<_> {
            let plan = plans
                .get(&i)
                .ok_or_else(|| err("No importer for this class"))?
                .as_ref()
                .map_err(|e| err(&e.to_string()))?;
            for k in &plan.packages {
                if let Some(e) = failed.get(k) {
                    return Err(err(e));
                }
            }
            let mut textures = plan.palettes.clone();
            for &j in &plan.targets {
                let r = &self.rows[j];
                let (png, _, gray) = texture(j)?;
                if *gray {
                    return Err(err("Unsupported color format"));
                }
                if staged.contains(&j) {
                    continue;
                }
                textures.push((
                    source(&self.packages[r.package], r),
                    r.path.clone(),
                    png.clone(),
                ));
            }
            Ok((plan, textures))
        };
        if preview {
            let index = *ids.first().unwrap();
            if mesh_preview {
                if !package.direct {
                    return Err(err("Metadata only"));
                }
                let row = &self.rows[index];
                let src = snapshot.as_ref().unwrap().source();
                let mut inputs = BTreeMap::new();
                let mut files = HashMap::new();
                let mut remap = HashMap::new();
                let (bindings, graphs, issue) = match collect(index, &BTreeSet::new()) {
                    Ok((plan, textures)) => {
                        for (source, _, png) in textures {
                            let key = material::key("tex", &source);
                            let temp = material::key(
                                "tex",
                                &format!("preview-{}-{key}", blake3::hash(&png)),
                            );
                            files.insert(format!("/assets/textures/{temp}.png"), Arc::new(png));
                            remap.insert(key.clone(), temp);
                            inputs.insert(key, source);
                        }
                        (plan.bindings.clone(), plan.graphs.clone(), String::new())
                    }
                    Err(e) => (BTreeMap::new(), vec![], e.to_string()),
                };
                let bytes = src.convert_bound(row.reference, &bindings).map_err(err)?;
                let mut info = material::preview_slots(&bytes, &graphs, &inputs)?;
                fn replace(v: &mut Value, ids: &HashMap<String, String>) {
                    match v {
                        Value::String(key) => {
                            if let Some(new) = ids.get(key) {
                                key.clone_from(new)
                            }
                        }
                        Value::Array(a) => {
                            for item in a {
                                replace(item, ids)
                            }
                        }
                        Value::Object(o) => {
                            for item in o.values_mut() {
                                replace(item, ids)
                            }
                        }
                        _ => {}
                    }
                }
                replace(&mut info, &remap);
                let id = format!("preview-{}", &blake3::hash(&bytes).to_hex()[..32]);
                files.insert(format!("/assets/library/{id}.glb"), Arc::new(bytes));
                info["id"] = json!(id);
                info["issue"] = json!(issue);
                self.preview.lock().unwrap().files = files;
                return Ok(serde_json::to_vec(&info)?);
            }
            if self.rows[index].class == "Engine.Texture" {
                use base64::{Engine, engine::general_purpose::STANDARD};
                let (png, _, _) = texture(index)?;
                return Ok(serde_json::to_vec(
                    &json!({"png":STANDARD.encode(png),"animation":clip_for(index)?.map(|(_,c)|c)}),
                )?);
            }
            let (plan, textures) = collect(index, &BTreeSet::new())?;
            let keys = textures
                .iter()
                .map(|t| material::key("tex", &t.0))
                .collect::<Vec<_>>();
            let mut graphs = plan.graphs.clone();
            let graph = graphs.pop().ok_or_else(|| err("Unknown material"))?;
            let mut result: Value = serde_json::from_slice(&material::publish(
                content,
                library,
                vec![Input { graph, textures }],
                "",
                true,
            )?)?;
            let row = &mut result["rows"][0];
            row["keys"] = json!(keys);
            row["children"] = json!(
                graphs
                    .iter()
                    .map(|g| json!({"id":material::key("mat",&g.source),"graph":g}))
                    .collect::<Vec<_>>()
            );
            return Ok(serde_json::to_vec(&result)?);
        }
        let batch = batch.ok_or_else(|| err("Missing batch"))?;
        let stage_clip = |b: &mut crate::library::Batch<'_>, i: usize| -> io::Result<()> {
            if let Some((order, clip)) = clip_for(i)? {
                for j in order.into_iter().skip(1) {
                    let r = &self.rows[j];
                    b.texture(
                        &source(&self.packages[r.package], r),
                        &r.path,
                        texture(j)?.0.clone(),
                    )?;
                }
                let r = &self.rows[i];
                b.clip(&source(&self.packages[r.package], r), &r.path, &clip)?;
            }
            Ok(())
        };
        let mut ready = vec![];
        let mut skipped = vec![];
        let mut issues = vec![];
        let meshes = if package.direct
            && ids.iter().any(|i| {
                self.rows
                    .get(*i)
                    .is_some_and(|r| matches!(r.kind.as_str(), "mesh" | "vertex" | "skeletal"))
            }) {
            l2_import::Source::new(file, data).ok()
        } else {
            None
        };
        // Only successful attempts own their dependencies. Never reuse a rolled-back row.
        let mut staged = BTreeSet::new();
        let animation_table = std::cell::OnceCell::new();
        let mut levels = 0;
        // Stage explicit textures first. Otherwise a material can stage a later
        // selected texture, making it look like a pre-existing project asset.
        let mut order = ids.iter().copied().collect::<Vec<_>>();
        order.sort_by_key(|i| {
            self.rows
                .get(*i)
                .is_none_or(|r| r.class != "Engine.Texture")
        });
        for (done, i) in order.into_iter().enumerate() {
            let row = self
                .rows
                .get(i)
                .filter(|r| r.package == pkg && r.reference > 0)
                .ok_or_else(|| err("Unknown object"))?;
            progress(
                json!({"step":"objects","done":total+done,"total":total+ids.len(),"name":row.path}),
            )?;
            let result = batch.attempt(|b| {
                if row.class == "Engine.MeshAnimation" {
                    let table = animation_table
                        .get_or_init(|| l2_import::package::parse(data))
                        .as_ref()
                        .map_err(|e| err(*e))?;
                    b.motions(table, data, file, &row.path, row.reference, &mut issues)
                } else if row.class == "Engine.VertMesh" {
                    let src = meshes.as_ref().ok_or_else(|| err("Metadata only"))?;
                    let (glb, _) = crate::library::vertex::convert(src, row.reference)?;
                    b.vertex(file, &row.path, glb)
                } else if row.class == "Engine.SkeletalMesh" {
                    let src = meshes.as_ref().ok_or_else(|| err("Metadata only"))?;
                    b.skeletal(
                        file,
                        &row.path,
                        crate::library::skin::all_levels(src, row.reference)?,
                    )
                } else if row.kind == "sound" {
                    stage_audio(
                        b,
                        package,
                        row,
                        &root,
                        audio_range(row, data.len() as u64, Some(data))?,
                    )
                } else if row.class == "Engine.Texture" {
                    let (png, mips, _) = texture(i)?;
                    levels += usize::from(*mips);
                    b.texture(&source(package, row), &row.path, png.clone())?;
                    stage_clip(b, i)
                } else if row.class == "Engine.StaticMesh" || schema[&row.class].is_object() {
                    if row.class == "Engine.StaticMesh" && meshes.is_none() {
                        return Err(err("Metadata only"));
                    }
                    let (plan, textures) = collect(i, &staged)?;
                    for &j in &plan.targets {
                        stage_clip(b, j)?;
                    }
                    for (src, path, png) in textures {
                        b.texture(&src, &path, png)?;
                    }
                    for graph in &plan.graphs {
                        b.material(Input {
                            graph: graph.clone(),
                            textures: vec![],
                        })?;
                    }
                    if row.class == "Engine.StaticMesh" {
                        let src = meshes.as_ref().ok_or_else(|| err("Metadata only"))?;
                        let (glb, hull) = src
                            .convert_resource(row.reference, &plan.bindings)
                            .map_err(err)?;
                        b.mesh(file, &row.path, glb)?;
                        b.set_hull(file, &row.path, hull);
                    }
                    Ok(())
                } else {
                    Err(err("No importer for this class"))
                }
            });
            batch.check_staging()?;
            if result.is_ok() {
                if row.class == "Engine.Texture" {
                    staged.insert(i);
                } else if let Some(Ok(plan)) = plans.get(&i) {
                    staged.extend(plan.targets.iter().copied());
                }
            }
            match result {
                Ok(true) => ready.push(i),
                Ok(false) => skipped.push(i),
                Err(e) => {
                    let message = e.to_string();
                    let reason = match message.as_str() {
                        "no drawable faces" => "В уровне модели нет треугольников",
                        "nonfinite UV" => "В развёртке есть недопустимые координаты UV",
                        "nonfinite vertex position" => {
                            "Координаты вершин содержат NaN или бесконечность"
                        }
                        "nonfinite vertex normal" => "Нормали содержат NaN или бесконечность",
                        "nonfinite bind transform" => {
                            "Недопустимое преобразование кости в исходной позе"
                        }
                        _ => &message,
                    };
                    issues.push((row.path.clone(), reason.to_owned()))
                }
            }
        }
        progress(
            json!({"step":"objects","done":total+ids.len(),"total":total+ids.len(),"name":""}),
        )?;
        batch.texture_modes(&flags);
        let report = json!({
            "ids":ids,"ready":ready,"skipped":skipped,"issues":issues,
            "levels":levels,"rev":self.revision,"package":pkg,"lodMode":q["lodMode"].as_str().unwrap_or("auto")
        });
        Ok(serde_json::to_vec(&report)?)
    }
}

fn registry_pixels(cfg: &Config, s: &Surface, digest: &str) -> io::Result<(usize, usize, Vec<u8>)> {
    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) || s.format == "G16" {
        return Err(err("Texture data missing"));
    }
    let root = cfg
        .snapshot
        .as_ref()
        .and_then(|p| p.parent()?.parent())
        .ok_or_else(|| err("Texture data missing"))?
        .canonicalize()?;
    let name = format!(
        "textures/{digest}-{}x{}-{}.ktx2",
        s.width, s.height, s.levels
    );
    let path = root
        .join(name)
        .canonicalize()
        .map_err(|_| err("Texture data missing"))?;
    if !path.starts_with(&root) || path.metadata()?.len() > 24 << 20 {
        return Err(err("Invalid texture path"));
    }
    let (w, h) = (s.width as usize, s.height as usize);
    let mut mips = ktx::read_rgba(&fs::read(path)?, w, h)?;
    let levels = s.levels as usize;
    if levels == 0 || levels > mips.len() || native::digest(&mips[..levels].concat())? != digest {
        return Err(err("Texture digest mismatch"));
    }
    Ok((w, h, mips.remove(0)))
}
#[path = "ktx.rs"]
mod ktx;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_references_share_inputs_and_reject_cycles() {
        let mut cat = Catalog::default();
        cat.packages = vec![Package::default(), Package::default()];
        let row = |class: &str, package, links| Row {
            class: format!("Engine.{class}"),
            package,
            reference: 1,
            path: class.into(),
            links,
            ..Default::default()
        };
        let edge = |field: &str, id| Link {
            field: field.into(),
            status: "external".into(),
            targets: vec![id],
            ..Default::default()
        };
        cat.rows = vec![
            row("Shader", 0, vec![edge("Diffuse", 1), edge("Specular", 1)]),
            row("TexPanner", 1, vec![edge("Material", 2)]),
            row("Texture", 1, vec![]),
        ];
        let meta = Metadata {
            profiles: HashMap::from([(0, Profile::default()), (1, Profile::default())]),
        };
        let schema = material::schema();
        let p = program::compile(&cat, &meta, 0, &schema).unwrap();
        assert_eq!(p.graphs.len(), 2);
        assert_eq!(p.targets, BTreeSet::from([2]));
        assert_eq!(
            p.graphs[1].fields["Diffuse"],
            p.graphs[1].fields["Specular"]
        );
        let mut slot = edge("Slot 3", 0);
        slot.reference = Some(-1);
        let mut duplicate = edge("Slot 9", 0);
        duplicate.reference = Some(-1);
        cat.rows.push(row("StaticMesh", 0, vec![slot, duplicate]));
        let model = program::compile(&cat, &meta, 3, &schema).unwrap();
        assert_eq!(model.bindings.len(), 2);
        assert_eq!(model.bindings[&3], model.bindings[&9]);
        assert_eq!(model.graphs.len(), 2);
        assert_eq!(model.targets, BTreeSet::from([2]));
        cat.rows[3].links[0].targets.clear();
        assert!(program::compile(&cat, &meta, 3, &schema).is_err());
        cat.rows[1].links[0] = edge("Material", 0);
        assert!(program::compile(&cat, &meta, 0, &schema).is_err());
        cat.rows[1].links[0] = edge("Unknown", 2);
        assert!(program::compile(&cat, &meta, 0, &schema).is_err());
    }
    #[test]
    fn accepts_only_verified_diffuse_graph() {
        let mut c = Catalog::default();
        c.rows.push(Row {
            reference: 1,
            class: "Engine.Shader".into(),
            links: vec![Link {
                field: "Diffuse".into(),
                status: "local".into(),
                targets: vec![1],
                ..Default::default()
            }],
            ..Default::default()
        });
        c.rows.push(Row {
            reference: 2,
            class: "Engine.Texture".into(),
            ..Default::default()
        });
        let meta = Metadata {
            profiles: HashMap::from([(
                0,
                Profile {
                    kind: "diffusePreview".into(),
                    ..Default::default()
                },
            )]),
        };
        c.packages.push(Package::default());
        assert_eq!(
            program::compile(&c, &meta, 0, &material::schema())
                .unwrap()
                .targets,
            BTreeSet::from([1])
        );
        c.rows[0].links[0].status = "ambiguous-package".into();
        assert!(program::compile(&c, &meta, 0, &material::schema()).is_err());
        c.rows[0].links[0].status = "local".into();
        c.rows[0].links.push(Link {
            field: "Opacity".into(),
            ..Default::default()
        });
        assert!(program::compile(&c, &meta, 0, &material::schema()).is_err());
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires configured FDarkElf source"]
fn import_boots_recursively() {
    let base = std::env::temp_dir().join(format!("l2-boots-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("content");
    fs::create_dir(&root).unwrap();
    fs::create_dir(base.join("target")).unwrap();
    let root = root.canonicalize().unwrap();
    let result = std::panic::catch_unwind(|| {
        let mut lib = Library::open(&root).unwrap();
        let mut s = crate::sources::Sources::new(&root).unwrap();
        s.open_active().unwrap();
        let id = s.saved.active.clone();
        for _ in 0..600 {
            s.update();
            if s.entries.get(&id).is_some_and(|e| e.catalog.is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let cat = s.entries[&id].catalog.as_ref().unwrap();
        let cfg = s.saved.list.iter().find(|c| c.id == id).unwrap();
        let meta = &cat.metadata;
        let i = cat
            .rows
            .iter()
            .position(|r| r.reference > 0 && r.path == "FDarkElf.Boots.FDarkelf_m004_t3110_b")
            .unwrap();
        let other = cat
            .rows
            .iter()
            .position(|r| {
                r.reference > 0 && r.path == "BranchPCAddTex.Heavy_UpBody.FMagic_m016_t801_u_sh"
            })
            .unwrap();
        let external = program::compile(cat, &meta, other, &material::schema()).unwrap();
        assert!(external.packages.len() >= 2);
        let args =
            json!({"op":"importSelection","package":cat.rows[other].package,"indices":[other]});
        let report: Value = serde_json::from_slice(
            &cat.import_selection(cfg, &root, &mut lib, &args, &meta, &mut |_| Ok(()))
                .unwrap(),
        )
        .unwrap();
        println!("external {report}");
        assert!(report["report"]["issues"].as_array().unwrap().is_empty());
        let batch: Vec<_> = cat
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.package == cat.rows[i].package && r.reference > 0 && r.class == "Engine.Shader"
            })
            .map(|(j, _)| j)
            .take(16)
            .collect();
        let mut baseline = None;
        for serial in [true, false, false, true] {
            let args = json!({"op":"importSelection","package":cat.rows[i].package,"indices":batch,"serial":serial});
            let start = std::time::Instant::now();
            let result = cat
                .import_selection(cfg, &root, &mut lib, &args, &meta, &mut |_| Ok(()))
                .unwrap();
            println!(
                "serial={serial} {:?} files={}",
                start.elapsed(),
                serde_json::from_slice::<Value>(&result).unwrap()["files"]
            );
            assert_eq!(baseline.get_or_insert(result.clone()), &result);
        }
        let mut run = |selection: &str| {
            let q = json!({"op":"importSelection","package":cat.rows[i].package,"indices":[i],"selection":selection});
            let data = cat
                .import_selection(cfg, &root, &mut lib, &q, &meta, &mut |_| Ok(()))
                .unwrap();
            serde_json::from_slice::<Value>(&data).unwrap()
        };
        let plan = run("");
        println!("{}", plan);
        assert_eq!(plan["report"]["materials"], 4);
        assert_eq!(plan["report"]["textures"], 5);
        assert_eq!(run(plan["digest"].as_str().unwrap())["files"], 9);
        for name in [
            "Boots/FDarkelf_m004_t3110_b.json",
            "Boots/FDarkelf_m004_t3110_b_co.json",
            "Boots/FDarkelf_m004_t3110_b_ori.png",
            "UpBody/p_r1.json",
            "UpBody/pp11.png",
            "UpBody/Vesper_Cube_t.json",
            "UpBody/Vesper_Cube.png",
        ] {
            if name.ends_with(".json") {
                assert!(
                    crate::library::test_document(&root, &format!("materials/FDarkElf/{name}"))
                        .is_ok()
                );
            } else {
                assert!(
                    root.join("textures/FDarkElf").join(name).is_file(),
                    "{name}"
                );
            }
        }
        assert_eq!(run("")["files"], 0);
        assert_eq!(serde_json::from_slice::<Value>(&Library::open(&root).unwrap().catalog).unwrap()["materials"].as_array().unwrap().len(),4);
    });
    fs::remove_dir_all(base).unwrap();
    if let Err(e) = result {
        std::panic::resume_unwind(e)
    }
}

pub(super) fn direct(
    data: &[u8],
    package: &l2_import::package::Package,
    stem: &str,
    row: &mut Row,
    defs: &Value,
) -> Result<Profile, &'static str> {
    use l2_import::package::material::{Field, properties};
    let mut tags = serde_json::Map::new();
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ramp = None;
    let export = &package.exports[row.reference as usize - 1];
    properties(data, package, export, |field, index, value| {
        let key = match (row.class.as_str(), field, index) {
            // Cubemap pixels are supplied by the six face textures, each with its own palette.
            ("Engine.Cubemap", "Palette", None) if matches!(value, Field::Object(_)) => {
                return Ok(());
            }
            ("Fire.FireTexture", "Palette", None) => {
                let Field::Object(id) = value else {
                    return Err("Invalid palette reference");
                };
                if ramp.is_some() {
                    return Err("Duplicate palette");
                }
                let raw = l2_import::package::material::palette(data, package, stem, id)?;
                ramp = Some(raw.iter().map(|v| format!("{v:02x}")).collect::<String>());
                return Ok(());
            }
            ("Fire.FireTexture", "FX_Heat", None) => "Heat".to_string(),
            ("Engine.Cubemap", "Faces", Some(6..)) => return Err("Invalid cube face"),
            ("Engine.Cubemap", "Faces", i) => format!("Face{}", i.unwrap_or(0)),
            (_, _, Some(_)) if !defs[field].is_null() => return Err("Indexed material property"),
            _ => field.to_string(),
        };
        let def = &defs[&key];
        if def.is_null() {
            if matches!(value,Field::Object(i) if i!=0) {
                return Err("Unknown material reference");
            }
            return Ok(());
        }
        if !seen.insert(key.clone()) {
            return Err("Duplicate material property");
        }
        let value = match value {
            Field::Object(id) if def == "" => {
                if id != 0 {
                    links.push(Link {
                        field: key,
                        reference: Some(id),
                        path: package.path(stem, id)?,
                        ..Default::default()
                    })
                }
                return Ok(());
            }
            Field::Int(n) if def.is_number() => json!(n),
            Field::Byte(n) if def.is_number() => json!(n),
            Field::Float(n) if def.is_number() => json!(n),
            Field::Bool(b) if def.is_boolean() => json!(b),
            Field::Color(color) if def.as_str().is_some_and(|s| s.starts_with('#')) => json!(color),
            Field::Rotator(rot) if def.is_number() => json!(rot),
            _ => return Err("Unsupported material property type"),
        };
        tags.insert(key, value);
        Ok(())
    })?;
    row.links.extend(links);
    Ok(Profile {
        ramp,
        two_sided: tags.get("TwoSided").and_then(Value::as_bool),
        frame: tags
            .get("FrameBufferBlending")
            .and_then(|v| v.as_i64()?.try_into().ok()),
        tags: Value::Object(tags),
        ..Default::default()
    })
}
#[cfg(test)]
#[test]
#[ignore = "requires readable Aden and deco01 packages"]
fn standalone_utx() {
    check_direct_utx(true);
}

#[test]
#[ignore = "requires readable Aden package"]
fn aden_utx() {
    check_direct_utx(false);
}

#[cfg(test)]
fn check_direct_utx(include_deco: bool) {
    let settings = crate::sources::Saved::load().unwrap();
    let mut cfg = settings
        .list
        .into_iter()
        .find(|v| v.id == settings.active)
        .unwrap();
    cfg.snapshot = None;
    let mut cat = Catalog::default();
    let mut files = vec!["Textures/Aden_blazingswampstone_T.utx"];
    if include_deco {
        files.push("Textures/deco01.utx");
    }
    for file in files {
        let data = bytes(&cfg.root, file).unwrap();
        let stem = Path::new(file).file_stem().unwrap().to_str().unwrap();
        let (v, rows, profiles) =
            direct_rows(cat.packages.len(), stem, &data).unwrap_or_else(|e| panic!("{file}: {e}"));
        let start = cat.rows.len();
        cat.metadata
            .profiles
            .extend(profiles.into_iter().map(|(i, p)| (start + i, p)));
        cat.rows.extend(rows);
        cat.packages.push(Package {
            file: file.into(),
            hash: native::digest(&data).unwrap(),
            direct: true,
            version: Some(v),
            ..Default::default()
        });
    }
    let mut cat: Catalog = serde_json::from_slice(&serde_json::to_vec(&cat).unwrap()).unwrap();
    cat.resolve();
    let base = std::env::temp_dir().join(format!("l2-direct-{}", uid()));
    fs::create_dir(&base).unwrap();
    let root = base.join("content");
    fs::create_dir(&root).unwrap();
    fs::create_dir(base.join("target")).unwrap();
    let root = root.canonicalize().unwrap();
    let test = std::panic::catch_unwind(|| {
        let mut lib = Library::open(&root).unwrap();
        if include_deco {
            let box_id = cat
                .rows
                .iter()
                .position(|r| r.package == 1 && r.reference == 25 && r.path == "deco01.Box01")
                .unwrap();
            let run_box = |lib: &mut Library, selection: &str| -> Value {
                let args = json!({"op":"importSelection","package":1,"indices":[box_id],"selection":selection});
                serde_json::from_slice(
                    &cat.import_selection(&cfg, &root, lib, &args, &cat.metadata, &mut |_| Ok(()))
                        .unwrap(),
                )
                .unwrap()
            };
            let one = run_box(&mut lib, "");
            assert_eq!(one["files"], 2, "{one}");
            run_box(&mut lib, one["digest"].as_str().unwrap());
            let opened: Value =
                serde_json::from_slice(&Library::open(&root).unwrap().catalog).unwrap();
            assert_eq!(opened["models"][0]["slots"][0]["object"], "deco01.O_wood5");
            assert!(
                opened["models"][0]["slots"][0]["texture"]
                    .as_str()
                    .unwrap()
                    .starts_with("tex-")
            );
            assert_eq!(run_box(&mut lib, "")["files"], 0);
        }
        for pkg in 0..cat.packages.len() {
            let indices = cat.package_refs(pkg).unwrap();
            let mut run = |selection: &str| {
                let args = json!({"op":"importSelection","package":pkg,"indices":indices,"selection":selection});
                let data = cat
                    .import_selection(&cfg, &root, &mut lib, &args, &cat.metadata, &mut |_| Ok(()))
                    .unwrap();
                serde_json::from_slice::<Value>(&data).unwrap()
            };
            let plan = run("");
            println!("package {pkg} {}", plan["report"]);
            assert_eq!(plan["report"]["issues"], json!([]));
            assert_eq!(plan["report"]["materials"], if pkg == 0 { 12 } else { 0 });
            assert_eq!(plan["report"]["textures"], if pkg == 0 { 28 } else { 13 });
            run(plan["digest"].as_str().unwrap());
        }
        let result = Library::open(&root).unwrap();
        let result: Value = serde_json::from_slice(&result.catalog).unwrap();
        let docs = result["materials"].as_array().unwrap();
        assert_eq!(docs.len(), 12);
        for g in docs {
            assert!(
                g["graph"]["fields"]["Diffuse"]
                    .as_str()
                    .unwrap()
                    .starts_with("tex-")
            )
        }
    });
    fs::remove_dir_all(base).unwrap();
    if let Err(e) = test {
        std::panic::resume_unwind(e)
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the Salvation catalog with cube attributes"]
fn import_cubemaps() {
    let base = std::env::temp_dir().join(format!("l2-cubes-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("content");
    fs::create_dir(&root).unwrap();
    fs::create_dir(base.join("target")).unwrap();
    let root = root.canonicalize().unwrap();
    let result = std::panic::catch_unwind(|| {
        let mut lib = Library::open(&root).unwrap();
        let mut s = crate::sources::Sources::new(&root).unwrap();
        s.open_active().unwrap();
        let id = s.saved.active.clone();
        for _ in 0..3000 {
            s.update();
            if s.entries.get(&id).is_some_and(|e| e.catalog.is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let cat = s.entries[&id].catalog.as_ref().unwrap();
        let cfg = s.saved.list.iter().find(|c| c.id == id).unwrap();
        let meta = &cat.metadata;

        let mut count = 0;
        for (&i, p) in &meta.profiles {
            if cat.rows[i].class != "Engine.Cubemap" || p.faces.is_none() {
                continue;
            }
            let plan = program::compile(cat, meta, i, &material::schema()).unwrap();
            for (n, j) in p.faces.unwrap().into_iter().enumerate() {
                let face = &cat.rows[j];
                assert_eq!(
                    plan.graphs[0].fields[&format!("Face{n}")],
                    material::key("tex", &source(&cat.packages[face.package], face))
                );
            }
            count += 1;
        }
        println!("Verified {count} cubes");
        assert!(count > 0);
        let i = cat
            .rows
            .iter()
            .position(|r| r.path == "Magmell_Orbis_T.Base.orbis_acub_cb" && r.reference > 0)
            .unwrap();
        let args = json!({"op":"importSelection","package":cat.rows[i].package,"indices":[i]});
        let report: Value = serde_json::from_slice(
            &cat.import_selection(cfg, &root, &mut lib, &args, meta, &mut |_| Ok(()))
                .unwrap(),
        )
        .unwrap();
        println!("{report}");
        assert!(report["report"]["issues"].as_array().unwrap().is_empty());

        assert_eq!(report["report"]["textures"], 1);
        assert_eq!(report["report"]["materials"], 1);
        let mut write = args;
        write["selection"] = report["digest"].clone();
        cat.import_selection(cfg, &root, &mut lib, &write, meta, &mut |_| Ok(()))
            .unwrap();
        let graph: Value = serde_json::from_slice(
            &crate::library::test_document(
                &root,
                "materials/Magmell_Orbis_T/Base/orbis_acub_cb.json",
            )
            .unwrap(),
        )
        .unwrap();
        assert!(graph["fields"]["Face0"].is_string());
        for n in 1..6 {
            assert_eq!(
                graph["fields"][format!("Face{n}")],
                graph["fields"]["Face0"]
            );
        }
        assert!(
            root.join("textures/Magmell_Orbis_T/Base/orbis_out_acube.png")
                .is_file()
        );
    });
    fs::remove_dir_all(base).unwrap();
    if let Err(e) = result {
        std::panic::resume_unwind(e)
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires Salvation procedural attributes"]
fn import_procedural() {
    let base = std::env::temp_dir().join(format!("l2-effects-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("content");
    fs::create_dir(&root).unwrap();
    fs::create_dir(base.join("target")).unwrap();
    let root = root.canonicalize().unwrap();
    let result = std::panic::catch_unwind(|| {
        let mut lib = Library::open(&root).unwrap();
        let mut s = crate::sources::Sources::new(&root).unwrap();
        s.open_active().unwrap();
        let id = s.saved.active.clone();
        for _ in 0..3000 {
            s.update();
            if s.entries.get(&id).is_some_and(|e| e.catalog.is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let cat = s.entries[&id].catalog.as_ref().unwrap();
        let cfg = s.saved.list.iter().find(|c| c.id == id).unwrap();
        let meta = &cat.metadata;

        let mut counts = [0, 0];
        for (i, r) in cat.rows.iter().enumerate() {
            if r.reference <= 0
                || !matches!(r.class.as_str(), "Fire.FireTexture" | "Fire.WetTexture")
            {
                continue;
            }
            let q = json!({"op":"importSelection","package":r.package,"indices":[i]});
            let run = |lib: &mut Library, q: &Value| -> Value {
                serde_json::from_slice(
                    &cat.import_selection(cfg, &root, lib, q, meta, &mut |_| Ok(()))
                        .unwrap(),
                )
                .unwrap()
            };
            let plan = run(&mut lib, &q);
            assert_eq!(plan["report"]["materials"], 1, "{} {plan}", r.path);
            assert_eq!(plan["report"]["textures"], 1, "{} {plan}", r.path);
            let mut write = q.clone();
            write["selection"] = plan["digest"].clone();
            run(&mut lib, &write);
            counts[usize::from(r.class == "Fire.WetTexture")] += 1;
        }
        println!("Fire and Wet {counts:?}");
        assert_eq!(counts, [56, 1]);
        let library = Library::open(&root).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&library.catalog).unwrap()["materials"]
                .as_array()
                .unwrap()
                .len(),
            57
        );
    });
    fs::remove_dir_all(base).unwrap();
    if let Err(e) = result {
        std::panic::resume_unwind(e)
    }
}

#[test]
fn direct_fire_uses_local_palette_and_heat() {
    use l2_import::package::{Export, Import, Object, Package};
    let mut data = vec![1, 5, 2, 2, 1, 90, 0, 0, 0x40, 4];
    data.extend([23, 44, 80, 255].repeat(256));
    let p = Package {
        version: 123,
        flags: 0,
        names: ["None", "Palette", "FX_Heat", "Engine", "ColorTable"]
            .map(String::from)
            .to_vec(),
        imports: vec![
            Import {
                object: Object { name: 3, outer: 0 },
                package: 0,
                class: 0,
            },
            Import {
                object: Object { name: 1, outer: -1 },
                package: 0,
                class: 0,
            },
        ],
        exports: vec![
            Export {
                object: Object { name: 0, outer: 0 },
                class: 0,
                base: 0,
                flags: 0,
                size: 7,
                offset: 0,
            },
            Export {
                object: Object { name: 4, outer: 0 },
                class: -2,
                base: 0,
                flags: 0,
                size: 1027,
                offset: 7,
            },
        ],
    };
    let mut row = Row {
        reference: 1,
        class: "Fire.FireTexture".into(),
        ..Default::default()
    };
    let defs = &material::schema()["Fire.FireTexture"];
    let profile = direct(&data, &p, "Test", &mut row, defs).unwrap();
    assert_eq!(profile.tags["Heat"], 90);
    assert_eq!(profile.ramp.unwrap(), "172c50ff".repeat(256));
    data[2] = 1;
    assert!(direct(&data, &p, "Test", &mut row, defs).is_err());
}

#[test]
fn animated_utx_selection() {
    let mut data = vec![0u8; 36];
    for name in [
        "None", "Engine", "Texture", "Format", "First", "Core", "Class", "Package", "AnimNext",
        "Second",
    ] {
        data.push(name.len() as u8 + 1);
        data.extend(name.as_bytes());
        data.extend([0; 5]);
    }
    let imports = data.len() as u32;
    data.extend([5, 7, 0, 0, 0, 0, 1, 5, 6, 255, 255, 255, 255, 2]);
    let exports = data.len() as u32;
    for i in 0..2 {
        let offset = exports + 28 + 27 * i;
        data.extend([
            0x82,
            0,
            0,
            0,
            0,
            0,
            if i == 0 { 4 } else { 9 },
            0,
            0,
            0,
            0,
            27,
            64 | (offset as u8 & 63),
            (offset >> 6) as u8,
        ]);
    }
    for i in 0..2 {
        let offset = data.len() as u32;
        data.extend([3, 1, 5, 8, 5, 2 - i, 0, 1]);
        data.extend((offset + 17).to_le_bytes());
        data.extend([4, 2, 1, i, 255]);
        data.extend(1u32.to_le_bytes());
        data.extend(1u32.to_le_bytes());
        data.extend([0, 0]);
    }
    for (i, v) in [
        0x9e2a83c1u32,
        123 | (12 << 16),
        0,
        10,
        36,
        2,
        exports,
        2,
        imports,
    ]
    .into_iter()
    .enumerate()
    {
        data[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    let base = std::env::temp_dir().join(format!("l2-anim-{}", uid()));
    fs::create_dir(&base).unwrap();
    for dir in ["content", "target", "source"] {
        fs::create_dir(base.join(dir)).unwrap();
    }
    let root = base.join("content").canonicalize().unwrap();
    let cfg = Config {
        id: "test".into(),
        name: "test".into(),
        root: base.join("source").canonicalize().unwrap(),
        snapshot: None,
    };
    fs::write(cfg.root.join("Test.utx"), &data).unwrap();
    let (v, rows, profiles) = direct_rows(0, "Test", &data).unwrap();
    let mut cat = Catalog::default();
    cat.metadata.profiles.extend(profiles);
    cat.rows = rows;
    cat.packages.push(Package {
        file: "Test.utx".into(),
        hash: native::digest(&data).unwrap(),
        direct: true,
        version: Some(v),
        ..Default::default()
    });
    cat.resolve();
    let index = cat.rows.iter().position(|r| r.reference == 1).unwrap();
    let mut lib = Library::open(&root).unwrap();
    let mut run = |selection: &str| -> Value {
        let args =
            json!({"op":"importSelection","package":0,"indices":[index],"selection":selection});
        serde_json::from_slice(
            &cat.import_selection(&cfg, &root, &mut lib, &args, &cat.metadata, &mut |_| Ok(()))
                .unwrap(),
        )
        .unwrap()
    };
    let first = run("");
    assert_eq!(first["files"], 3, "{first}");
    run(first["digest"].as_str().unwrap());
    // New-only skips a known export even if the source is now unavailable.
    fs::remove_file(cfg.root.join("Test.utx")).unwrap();
    let repeated = run("");
    assert_eq!(repeated["files"], 0);
    assert_eq!(repeated["report"]["skipped"], json!([index]));
    assert_eq!(repeated["report"]["issues"], json!([]));
    fs::write(cfg.root.join("Test.utx"), &data).unwrap();
    let reopened = Library::open(&root).unwrap();
    let doc: Value = serde_json::from_slice(&reopened.catalog).unwrap();
    let clip = doc["textureAnimations"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    assert_eq!(clip["loopStart"], 0);
    assert_eq!(clip["frames"].as_array().unwrap().len(), 2);
    let entry = doc["textureAnimations"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap();
    let mut updated = clip.clone();
    updated["fps"] = json!(12);
    let q = json!({"entry":entry,"previous":clip,"clip":updated});
    let mut reopened = reopened;
    reopened.save_clip(&root, &q).unwrap();
    assert!(reopened.save_clip(&root, &q).is_err());
    let page = reopened.animation_page(&root, entry).unwrap();
    assert_eq!(l2_material::clip::page(&page).unwrap().fps, 12.);
    let other = clip["frames"][1].as_str().unwrap();
    let create = json!({"entry":other,"previous":null,"clip":updated});
    reopened.save_clip(&root, &create).unwrap();
    assert!(reopened.save_clip(&root, &create).is_err());
    assert!(
        Library::open(&root)
            .unwrap()
            .animation_page(&root, other)
            .is_ok()
    );
    fs::remove_dir_all(base).unwrap();
}

#[test]
#[ignore = "requires configured UKX and UTX catalog"]
fn ukx_dependencies() {
    check_ukx(false)
}
#[test]
#[ignore = "requires configured LineageMonsters and texture packages"]
fn ukx_monsters() {
    check_ukx(true)
}
#[cfg(test)]
fn check_ukx(monsters: bool) {
    let base = std::env::temp_dir().join(format!("l2-deps-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("content");
    fs::create_dir(&root).unwrap();
    fs::create_dir(base.join("target")).unwrap();
    let root = root.canonicalize().unwrap();
    let result = std::panic::catch_unwind(|| {
        let mut lib = Library::open(&root).unwrap();
        let mut s = crate::sources::Sources::new(&root).unwrap();
        s.open_active().unwrap();
        let id = s.saved.active.clone();
        for _ in 0..3000 {
            s.update();
            if s.entries.get(&id).is_some_and(|e| e.catalog.is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let cat = s.entries[&id].catalog.as_ref().unwrap();
        let cfg = s.saved.list.iter().find(|c| c.id == id).unwrap();
        let meta = &cat.metadata;

        let indices: Vec<_> = cat
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.reference > 0
                    && if monsters {
                        r.path.starts_with("LineageMonsters.")
                            && matches!(
                                r.class.as_str(),
                                "Engine.SkeletalMesh" | "Engine.MeshAnimation"
                            )
                    } else {
                        r.class == "Engine.SkeletalMesh" && r.path.ends_with("._00_FDarkElf_ALL")
                    }
            })
            .map(|(i, _)| i)
            .collect();
        let i = indices[0];
        let mut run = |selection: &str| {
            let q = json!({"op":"importSelection","package":cat.rows[i].package,"indices":indices,"selection":selection});
            serde_json::from_slice::<Value>(
                &cat.import_selection(cfg, &root, &mut lib, &q, meta, &mut |_| Ok(()))
                    .unwrap(),
            )
            .unwrap()
        };
        let plan = run("");
        println!(
            "files={} issues={}",
            plan["files"], plan["report"]["issues"]
        );
        run(plan["digest"].as_str().unwrap());
        let data: Value = serde_json::from_slice(&lib.catalog).unwrap();
        if monsters {
            let models = data["models"].as_array().unwrap();
            let slots: Vec<_> = models
                .iter()
                .flat_map(|m| m["slots"].as_array().unwrap())
                .collect();
            println!(
                "models={} bound={}/{}",
                models.len(),
                slots.iter().filter(|v| v.is_object()).count(),
                slots.len()
            );
            assert_eq!(models.len(), 226);
            assert!(slots.iter().any(|s| s.is_object()));
            assert!(!plan["report"]["issues"].to_string().contains("128 MiB"));
            return;
        }
        let m = &data["models"][0];
        assert_eq!(m["slots"][7]["mode"], "mask");
        assert!(m["slots"][0].is_object());
        let frames: Value =
            serde_json::from_slice(&lib.socket_frame(&root, m["id"].as_str().unwrap()).unwrap())
                .unwrap();
        assert_eq!(
            frames["frames"].as_array().unwrap().len(),
            m["bones"].as_array().unwrap().len()
        );
    });
    fs::remove_dir_all(base).unwrap();
    result.unwrap();
}

#[test]
#[ignore = "requires active Salvation catalog; dry run for the entire Animations folder"]
fn animations_folder_plan() -> io::Result<()> {
    check_animation_queue(false, false)
}

#[test]
#[ignore = "requires Salvation DarkElf and Dwarf UKX; publishes into an empty temporary library"]
fn animations_two_packages() -> io::Result<()> {
    check_animation_queue(true, false)
}

#[test]
#[ignore = "Requires active Eternity Salvation catalog, writes only to a temporary library"]
fn animations_vertex_packages() -> io::Result<()> {
    check_animation_queue(true, true)
}
#[cfg(test)]
fn check_animation_queue(publish: bool, vertex: bool) -> io::Result<()> {
    let base = std::env::temp_dir().join(format!("l2-animations-{}", uid()));
    fs::create_dir(&base)?;
    fs::create_dir(base.join("target"))?;
    fs::create_dir(base.join("content"))?;
    let root = base.join("content").canonicalize()?;
    let result = (|| -> io::Result<()> {
        let mut lib = Library::open(&root)?;
        let mut s = crate::sources::Sources::new(&root)?;
        s.open_active().unwrap();
        let id = s.saved.active.clone();
        for _ in 0..3000 {
            s.update();
            if s.entries.get(&id).is_some_and(|e| e.catalog.is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let cat = s.entries[&id].catalog.as_ref().unwrap();
        let cfg = s.saved.list.iter().find(|c| c.id == id).unwrap();
        let packages = cat
            .packages
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let selected = if publish && !vertex {
                    ["Animations/DarkElf.ukx", "Animations/Dwarf.ukx"]
                        .iter()
                        .any(|name| p.file.eq_ignore_ascii_case(name))
                } else {
                    p.file.starts_with("Animations/")
                };
                selected.then_some(i)
            })
            .collect();
        let mut groups = cat.select_many(&packages);
        assert!(!groups.is_empty());
        if vertex {
            groups.retain(|_, ids| {
                ids.retain(|&i| cat.rows[i].class == "Engine.VertMesh");
                !ids.is_empty()
            });
            assert_eq!(groups.len(), 4);
            assert_eq!(groups.values().map(Vec::len).sum::<usize>(), 200);
        } else if publish {
            assert_eq!(groups.len(), 2);
        }
        let mut good = 0;
        let mut issues = 0;
        let mut bytes = 0u64;
        for (key, indices) in groups {
            let mut q =
                json!({"op":"importSelection","indices":indices,"package":key,"importMode":"new"});
            let plan: Value = serde_json::from_slice(&cat.import_selection(
                cfg,
                &root,
                &mut lib,
                &q,
                &cat.metadata,
                &mut |_| Ok(()),
            )?)?;
            let r = &plan["report"];
            if vertex {
                println!(
                    "vertex={} issues={:?}",
                    r["vertexFiles"],
                    r["issues"].as_array().unwrap().first()
                );
                assert_eq!(r["vertexFiles"], indices.len());
            }
            good += r["ready"].as_array().unwrap().len();
            issues += r["issues"].as_array().unwrap().len();
            bytes += r["stagedBytes"].as_u64().unwrap();
            println!(
                "{} new={} issues={} clips={} staged={}",
                cat.packages[key].file,
                plan["files"],
                r["issues"].as_array().unwrap().len(),
                r["motionFiles"],
                r["stagedBytes"]
            );
            assert!(!r["issues"].to_string().contains("Import staging exceeds"));
            if publish {
                assert!(plan["files"].as_u64().unwrap() > 0);
                q["selection"] = plan["digest"].clone();
                let saved: Value = serde_json::from_slice(&cat.import_selection(
                    cfg,
                    &root,
                    &mut lib,
                    &q,
                    &cat.metadata,
                    &mut |_| Ok(()),
                )?)?;
                assert_eq!(saved, plan);
                assert!(lib.count() > 0);
                let previous = fs::read(root.join("project.sqlite"))?;
                q["selection"] = json!("invalid");
                assert!(
                    cat.import_selection(cfg, &root, &mut lib, &q, &cat.metadata, &mut |_| Ok(()))
                        .is_err()
                );
                assert_eq!(fs::read(root.join("project.sqlite"))?, previous);
            }
        }
        println!("ready={good} issues={issues} staged={bytes}");
        if publish {
            let reopened = Library::open(&root)?;
            assert_eq!(reopened.count(), lib.count());
            if vertex {
                // Vertex meshes fit in memory. stagedBytes counts only temporary disk ranges.
                let catalog: Value = serde_json::from_slice(&reopened.test_catalog())?;
                assert_eq!(catalog["models"].as_array().unwrap().len(), 200);
            } else {
                assert!(bytes > 0);
            }
        } else {
            assert_eq!(fs::read_dir(&root)?.count(), 0);
            assert!(good > 10000);
        }
        Ok(())
    })();
    fs::remove_dir_all(base)?;
    result
}
