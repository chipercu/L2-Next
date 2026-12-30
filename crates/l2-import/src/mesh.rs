//! Resolve USX mesh exports and signed material references within one package.
use super::actor::{body, tags};
use super::{Package, Reader, Result, parse};

pub struct Source<'a> {
    data: &'a [u8],
    pub(crate) table: std::sync::Arc<Package>,
    stem: &'a str,
}

#[derive(Default)]
pub struct Properties {
    pub lods: [Option<String>; 2],
    pub flags: std::collections::BTreeMap<String, bool>,
    pub numbers: std::collections::BTreeMap<String, f32>,
}
pub struct Material {
    pub reference: Option<i32>,
    pub path: Option<String>,
}

pub struct Mesh<'a> {
    pub path: String,
    pub slots: Vec<Material>,
    pub size: usize,
    pub native: &'a [u8],
}

fn supported(version: u32) -> bool {
    matches!(
        (version & 65535, version >> 16),
        (118, 0 | 11)
            | (123, 12 | 14..=16 | 18..=20 | 22 | 23 | 25 | 28 | 30 | 31 | 33 | 35..=37)
            | (125, 38 | 39)
            | (127 | 128, 39)
            | (130..=132, 40)
    )
}

impl<'a> Source<'a> {
    pub fn table(&self) -> &Package {
        &self.table
    }
    pub fn new(data: &'a [u8], stem: &'a str) -> Result<Self> {
        Ok(Self {
            data,
            table: parse(data)?.into(),
            stem,
        })
    }

    pub(crate) fn indexed(data: &'a [u8], stem: &'a str, table: std::sync::Arc<Package>) -> Self {
        Self { data, stem, table }
    }
    fn slots(&self, data: &[u8]) -> Result<Vec<Material>> {
        let p = &self.table;
        let mut r = Reader::new(data);
        let count = r.compact()?;
        if !(1..=1024).contains(&count) {
            return Err("material count");
        }
        let mut slots = Vec::new();
        for _ in 0..count {
            let mut reference = None;
            r.data = tags(Reader::new(r.data), p, true, |name, tag| {
                if name == "Material" {
                    let mut value = Reader::new(tag.data);
                    if tag.ty != 5
                        || reference.replace(value.compact()?).is_some()
                        || value.remaining() != 0
                    {
                        return Err("material link");
                    }
                }
                Ok(())
            })?;
            let path = match reference {
                Some(id) if id != 0 => Some(p.path(self.stem, id)?),
                _ => None,
            };
            slots.push(Material { reference, path });
        }
        if r.remaining() != 0 {
            return Err("material extent");
        }
        Ok(slots)
    }

    pub fn hull(&self, id: i32) -> Result<Vec<[[f32; 3]; 3]>> {
        if id <= 0 {
            return Err("model reference");
        }
        self.check_model(id)?;
        collision(body(self.data, &self.table.exports[id as usize - 1])?)
    }
    pub fn properties(&self, id: i32) -> Result<Properties> {
        let e = self
            .table
            .exports
            .get((id as usize).wrapping_sub(1))
            .ok_or("mesh reference")?;
        let mut out = Properties::default();
        tags(
            Reader::new(body(self.data, e)?),
            &self.table,
            true,
            |name, t| {
                match (name, t.ty) {
                    ("StaticMeshLod01" | "StaticMeshLod02", 5) => {
                        let mut r = Reader::new(t.data);
                        let n = r.compact()?;
                        if r.remaining() != 0 {
                            return Err("LOD reference");
                        }
                        if n != 0 {
                            out.lods[usize::from(name.ends_with('2'))] =
                                Some(self.table.path(self.stem, n)?);
                        }
                    }
                    (_, 3) => {
                        out.flags.insert(name.to_string(), t.flag);
                    }
                    (_, 4) => {
                        let n = f32::from_le_bytes(t.data.try_into().map_err(|_| "mesh float")?);
                        if !n.is_finite() {
                            return Err("mesh float");
                        }
                        out.numbers.insert(name.to_string(), n);
                    }
                    _ => {}
                }
                Ok(())
            },
        )?;
        Ok(out)
    }
    pub fn references(&self) -> Result<Vec<i32>> {
        let mut result = vec![];
        for (i, e) in self.table.exports.iter().enumerate() {
            if e.class != 0 && self.table.path(self.stem, e.class)? == "Engine.StaticMesh" {
                result.push((i + 1) as i32);
            }
        }
        Ok(result)
    }

    pub fn check_model(&self, id: i32) -> Result<()> {
        if id == 0 {
            return Ok(());
        }
        let export = self
            .table
            .exports
            .get((id as usize).wrapping_sub(1))
            .ok_or("model reference")?;
        if self.table.path(self.stem, export.class)? != "Engine.Model" {
            return Err("model reference class");
        }
        Ok(())
    }

    pub fn mesh(&self, reference: i32) -> Result<Mesh<'a>> {
        let p = &self.table;
        if !supported(p.version) {
            return Err("version");
        }
        let e = p
            .exports
            .get((reference as usize).wrapping_sub(1))
            .ok_or("export")?;
        if e.size > 64 * 1024 * 1024 || p.path(self.stem, e.class)? != "Engine.StaticMesh" {
            return Err("export");
        }
        let data = body(self.data, e)?;
        let mut materials = None;
        let native = tags(Reader::new(data), p, true, |name, tag| {
            if name == "Materials" && (tag.ty != 9 || materials.replace(tag.data).is_some()) {
                return Err("Materials");
            }
            Ok(())
        })?;
        Ok(Mesh {
            path: p.path(self.stem, reference)?,
            slots: self.slots(materials.ok_or("Materials")?)?,
            size: data.len(),
            native,
        })
    }
}

#[test]
fn only_measured_version_pairs() {
    assert!(supported(123 | 30 << 16));
    assert!(supported(123 | 37 << 16));
    assert!(!supported(123));
    assert!(!supported(129 | 40 << 16));
}

#[test]
#[ignore = "requires L2_SOURCE_ROOT"]
fn salvation_static_properties() {
    let mut counts = std::collections::BTreeMap::new();
    let mut refs = std::collections::BTreeMap::new();
    let mut stats = std::collections::BTreeMap::new();
    let mut models = 0;
    let mut linked = 0;
    let mut total = 0;
    let mut bad = 0;
    for f in std::fs::read_dir(
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap()).join("StaticMeshes"),
    )
    .unwrap()
    .flatten()
    {
        let path = f.path();
        if !path.to_string_lossy().to_lowercase().ends_with(".usx") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let Ok(src) = Source::new(&bytes, path.file_stem().unwrap().to_str().unwrap()) else {
            bad += 1;
            continue;
        };
        for e in &src.table.exports {
            if e.class != 0 && src.table.path(src.stem, e.class).unwrap() == "Engine.Model" {
                models += 1;
            }
        }
        for id in src.references().unwrap() {
            let mesh = src.mesh(id).unwrap();
            if let Ok(g) = crate::geometry::decode(
                &mesh,
                mesh.native.as_ptr() as usize - bytes.as_ptr() as usize,
            ) && g.model_ref > 0
            {
                linked += 1;
                let d = body(&bytes, &src.table.exports[g.model_ref as usize - 1]).unwrap();
                *stats
                    .entry(collision(d).map(|_| "ok").unwrap_or_else(|e| e))
                    .or_insert(0usize) += 1;
            }
            let e = &src.table.exports[id as usize - 1];
            total += 1;
            src.properties(id).unwrap();
            tags(
                Reader::new(body(&bytes, e).unwrap()),
                &src.table,
                true,
                |name, tag| {
                    if name.starts_with("StaticMeshLod") {
                        let n = Reader::new(tag.data).compact()?;
                        *refs.entry(n.signum()).or_insert(0usize) += 1;
                        if refs[&n.signum()] < 10 {
                            println!(
                                "{:?} {:?}",
                                src.table.path(src.stem, id),
                                src.table.path(src.stem, n)
                            );
                        }
                    }
                    *counts
                        .entry((
                            name.to_owned(),
                            tag.ty,
                            tag.structure.unwrap_or("").to_owned(),
                        ))
                        .or_insert(0usize) += 1;
                    Ok(())
                },
            )
            .unwrap();
        }
    }
    println!(
        "stats={stats:?} models={models} linked={linked} refs={refs:?} total={total} bad={bad} {counts:?}"
    );
    assert!(total > 0);
    assert_eq!(stats.get("ok").copied().unwrap_or(0), linked);
}

// UE2 Model tables, matching l2-bevy/l2-ue2 BSP node layout.
fn collision(data: &[u8]) -> Result<Vec<[[f32; 3]; 3]>> {
    collision_layout(data, 24).or_else(|_| collision_layout(data, 20))
}
fn collision_layout(data: &[u8], surface_tail: usize) -> Result<Vec<[[f32; 3]; 3]>> {
    let mut r = Reader::new(data);
    fn count(r: &mut Reader) -> Result<usize> {
        let n = r.compact()? as usize;
        if n > 100000 {
            return Err("table count");
        }
        Ok(n)
    }
    if r.compact()? != 0 {
        return Err("tags");
    }
    r.take(41)?;
    let vectors = count(&mut r)?;
    r.take(vectors * 12)?;
    let np = count(&mut r)?;
    let mut points = vec![];
    for _ in 0..np {
        let mut v = [0.; 3];
        for k in [0, 2, 1] {
            v[k] = f32::from_bits(r.word()?) / 100.;
            if !v[k].is_finite() {
                return Err("coordinate");
            }
        }
        points.push(v);
    }
    let mut nodes = vec![];
    for _ in 0..count(&mut r)? {
        r.take(25)?;
        let start = r.compact()? as usize;
        let surface = r.compact()? as usize;
        for _ in 0..5 {
            r.compact()?;
        }
        r.take(34)?;
        let n = r.take(1)?[0] as usize;
        r.take(20)?;
        if n > 0 {
            nodes.push((start, n, surface));
        }
    }
    let ns = count(&mut r)?;
    for _ in 0..ns {
        r.compact()?;
        r.word()?;
        for _ in 0..6 {
            r.compact()?;
        }
        r.take(surface_tail)?;
    }
    let mut pool = vec![];
    for _ in 0..count(&mut r)? {
        pool.push(r.compact()? as usize);
        r.compact()?;
    }
    let mut tris = vec![];
    for (start, n, surf) in nodes {
        if surf >= ns || n < 3 {
            return Err("face");
        }
        let polygon = pool
            .get(start..start.checked_add(n).ok_or("range")?)
            .ok_or("pool")?;
        for i in 2..n {
            if tris.len() >= 100000 {
                return Err("limit");
            }
            let mut tri = [[0.; 3]; 3];
            for (j, k) in [0, i, i - 1].into_iter().enumerate() {
                tri[j] = *points.get(polygon[k]).ok_or("point")?;
            }
            tris.push(tri);
        }
    }
    if tris.is_empty() {
        return Err("empty");
    }
    Ok(tris)
}
