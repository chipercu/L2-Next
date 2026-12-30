//! Based on l2-bevy l2-ue2 fighter reader (MIT). Offsets are absolute in UKX.
use super::{Package, Reader, Result, actor};
#[path = "skeletal/motion.rs"]
mod motion;
#[path = "skeletal/part.rs"]
mod part;
#[path = "skeletal/vertex.rs"]
pub mod vertex;
pub use motion::{Animation, Clip, Motion, Track};
pub fn animation(pkg: &Package, bytes: &[u8], id: i32) -> Result<Animation> {
    let e = pkg
        .exports
        .get((id as usize).wrapping_sub(1))
        .ok_or("animation export")?;
    check(
        pkg.path("", e.class)? == "Engine.MeshAnimation",
        "animation class",
    )?;
    motion::read(
        &mut Cursor {
            r: Reader::new(actor::body(bytes, e)?),
            names: &pkg.names,
            end: e.offset as usize + e.size as usize,
        },
        id,
    )
}
pub fn motion(pkg: &Package, bytes: &[u8], a: &Animation, index: usize) -> Result<Motion> {
    let c = a.clips.get(index).ok_or("clip index")?;
    let data = bytes.get(c.range.clone()).ok_or("clip range")?;
    motion::tracks(
        &mut Cursor {
            r: Reader::new(data),
            end: c.range.end,
            names: &pkg.names,
        },
        c.frames,
        a.bones.len(),
    )
}

pub use part::{Header, Level, Part, Vertex};
fn cursor<'a>(pkg: &'a Package, bytes: &'a [u8], index: usize) -> Result<Cursor<'a>> {
    let e = pkg.exports.get(index).ok_or("export")?;
    if pkg.path("", e.class)? != "Engine.SkeletalMesh" {
        return Err("mesh class");
    }
    Ok(Cursor {
        r: Reader::new(actor::body(bytes, e)?),
        names: &pkg.names,
        end: e.offset as usize + e.size as usize,
    })
}
pub fn header(pkg: &Package, bytes: &[u8], index: usize) -> Result<Header> {
    part::header(&mut cursor(pkg, bytes, index)?)
}
pub fn decode(pkg: &Package, bytes: &[u8], index: usize) -> Result<Part> {
    part::read(&mut cursor(pkg, bytes, index)?)
}
#[derive(Clone)]
pub struct Bone {
    pub name: String,
    pub parent: usize,
    pub pose: [f64; 7],
}
fn check(ok: bool, reason: &'static str) -> Result<()> {
    ok.then_some(()).ok_or(reason)
}
struct Cursor<'a> {
    r: Reader<'a>,
    end: usize,
    names: &'a [String],
}
impl Cursor<'_> {
    fn pos(&self) -> usize {
        self.end - self.r.remaining()
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.r.take(n)?;
        Ok(())
    }
    fn int(&mut self) -> Result<i32> {
        Ok(self.r.word()? as i32)
    }
    fn word(&mut self) -> Result<usize> {
        Ok(u16::from_le_bytes(self.r.take(2)?.try_into().unwrap()) as usize)
    }
    fn float(&mut self) -> Result<f64> {
        let x = f32::from_bits(self.r.word()?);
        check(x.is_finite(), "nonfinite float")?;
        Ok(x.into())
    }
    fn vec<const N: usize>(&mut self) -> Result<[f64; N]> {
        let mut row = [0.; N];
        for x in &mut row {
            *x = self.float()?
        }
        Ok(row)
    }
    fn name(&mut self) -> Result<String> {
        let s = &self.names[self.r.id(self.names.len())?];
        check(!s.is_empty(), "empty name")?;
        Ok(s.clone())
    }
    fn count(&mut self, limit: usize) -> Result<usize> {
        let n = self.r.compact()? as usize;
        check(n <= limit, "invalid count")?;
        Ok(n)
    }
    fn array(&mut self, width: usize) -> Result<()> {
        let n = self.count(1_000_000)?;
        self.skip(n * width)
    }
    fn list<T>(
        &mut self,
        limit: usize,
        mut value: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        (0..self.count(limit)?).map(|_| value(self)).collect()
    }
    fn skeleton(&mut self, bind: bool) -> Result<Vec<Bone>> {
        let n = self.count(1024)?;
        check(n > 0, "empty skeleton")?;
        let mut bones = vec![];
        for i in 0..n {
            let name = self.name()?;
            self.skip(4)?;
            let mut pose = [0.; 7];
            if bind {
                pose = self.vec().map_err(|e| {
                    if e == "nonfinite float" {
                        "nonfinite bind transform"
                    } else {
                        e
                    }
                })?;
                check((norm(&pose[..4]) - 1.).abs() < 0.001, "bind rotation")?;
                self.skip(20)?;
            }
            let parent = self.int()? as usize;
            check(parent < i.max(1), "bone parent")?;
            bones.push(Bone { name, parent, pose });
        }
        Ok(bones)
    }
}
pub fn norm(v: &[f64]) -> f64 {
    let max = v.iter().fold(0f64, |m, x| m.max(x.abs()));
    if max == 0. {
        return 0.;
    }
    let mut sum = 0.;
    let mut correction = 0.;
    for x in v {
        let y = x.abs() / max;
        let term = y * y - correction;
        let next = sum + term;
        correction = (next - sum) - term;
        sum = next;
    }
    sum.sqrt() * max
}

#[test]
#[ignore = "L2_SOURCE_ROOT points to original client"]
fn salvation_ukx() {
    use std::{collections::BTreeMap, fs};
    let root =
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap()).join("Animations");
    let mut classes = BTreeMap::new();
    let mut counts = BTreeMap::new();
    let mut errors = BTreeMap::new();
    let mut levels = BTreeMap::new();
    let mut files = 0;
    let mut links = BTreeMap::new();
    for f in fs::read_dir(root).unwrap() {
        let path = f.unwrap().path();
        if !path.to_string_lossy().to_lowercase().ends_with(".ukx") {
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        let pkg = super::parse(&bytes).unwrap();
        files += 1;
        let weapon = path.to_string_lossy().to_lowercase().contains("weapon");
        let mut decoded = 0;
        let mut total = 0;
        for (i, e) in pkg.exports.iter().enumerate() {
            let class = if e.class == 0 {
                "Class".into()
            } else {
                pkg.path("", e.class).unwrap()
            };
            *classes.entry(class.clone()).or_insert(0usize) += 1;
            if class != "Engine.SkeletalMesh" {
                continue;
            }
            total += 1;
            match header(&pkg, &bytes, i) {
                Err(reason) => {
                    *errors.entry(("header", reason)).or_insert(0usize) += 1;
                }
                Ok(h) => {
                    *counts
                        .entry((weapon, h.bones.len().min(2), h.reference != 0))
                        .or_insert(0usize) += 1;
                    match decode(&pkg, &bytes, i) {
                        Ok(part) => {
                            decoded += 1;
                            let n = levels.entry(part.levels.len()).or_insert(0usize);
                            if *n == 0 {
                                println!(
                                    "levels {} {:?} {} {:?}",
                                    part.levels.len(),
                                    path,
                                    i + 1,
                                    part.levels
                                        .iter()
                                        .map(|g| g.indices.len() / 3)
                                        .collect::<Vec<_>>()
                                );
                            }
                            *n += 1;
                            let mut bound = 0;
                            for &(slot, _) in &part.levels[0].sections {
                                if let Some(id) = h.material_ref(slot) {
                                    if pkg.path("", id).is_ok() {
                                        bound += 1;
                                    }
                                }
                            }
                            *links
                                .entry((
                                    !h.materials.is_empty(),
                                    !h.texture_indices.is_empty(),
                                    bound > 0,
                                ))
                                .or_insert(0usize) += 1;
                        }
                        Err(reason) => *errors.entry(("geometry", reason)).or_insert(0usize) += 1,
                    }
                }
            }
        }
        println!(
            "{} {} {} {decoded}/{total}",
            path.file_name().unwrap().to_string_lossy(),
            pkg.version & 65535,
            pkg.version >> 16
        );
    }
    println!(
        "levels={levels:?} links={links:?} files={files} classes={classes:?} counts={counts:?} errors={errors:?}"
    );
    assert!(files > 0);
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn darkelf_clips() {
    let data = std::fs::read(
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap())
            .join("Animations/DarkElf.ukx"),
    )
    .unwrap();
    let pkg = super::parse(&data).unwrap();
    let mut total = 0;
    for (i, e) in pkg.exports.iter().enumerate() {
        let id = i as i32 + 1;
        if pkg.path("", e.class).ok().as_deref() != Some("Engine.MeshAnimation") {
            continue;
        }
        let name = pkg.path("", id).unwrap();
        match animation(&pkg, &data, id) {
            Ok(a) => {
                let mut counts = std::collections::BTreeMap::new();
                for j in 0..a.clips.len() {
                    let reason = motion(&pkg, &data, &a, j).err().unwrap_or("ok");
                    if reason == "ok" {
                        total += 1;
                    } else {
                        let clip = &a.clips[j];
                        let buf = &data[clip.range.clone()];
                        println!(
                            "{} frames={} bytes={} header={:02x?}",
                            clip.name,
                            clip.frames,
                            buf.len(),
                            &buf[..buf.len().min(36)]
                        );
                    }
                    *counts.entry(reason).or_insert(0usize) += 1;
                }
                println!("{id} {name} bones={} {counts:?}", a.bones.len());
            }
            Err(e) => println!("{id} {name} {e}"),
        }
    }
    assert_eq!(total, 869);
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn monster_clips() {
    let bytes = std::fs::read(
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap())
            .join("Animations/LineageMonsters.ukx"),
    )
    .unwrap();
    let pkg = super::parse(&bytes).unwrap();
    let mut total = 0;
    let mut failed = 0;
    let mut empty = 0;
    let mut duplicate = 0;
    for (i, e) in pkg.exports.iter().enumerate() {
        if pkg.path("", e.class).ok().as_deref() != Some("Engine.MeshAnimation") {
            continue;
        }
        let id = i as i32 + 1;
        let name = pkg.path("", id).unwrap();
        let a = animation(&pkg, &bytes, id).unwrap();
        let mut seen = std::collections::BTreeMap::new();
        for (j, c) in a.clips.iter().enumerate() {
            if let Some(prev) = seen.insert(c.name.to_ascii_lowercase(), j) {
                duplicate += 1;
                println!(
                    "duplicate {name} {prev} {j} {} identical={}",
                    c.name,
                    bytes[a.clips[prev].range.clone()] == bytes[c.range.clone()]
                );
            }
            match motion(&pkg, &bytes, &a, j) {
                Err(reason) => {
                    println!("{name} {} {reason}", c.name);
                    failed += 1
                }
                Ok(m) => empty += m.tracks.iter().filter(|t| t.rotations == [[0.; 4]]).count(),
            }
            total += 1;
        }
    }
    println!("total={total} failed={failed}");
    assert_eq!((total, failed, empty, duplicate), (3774, 0, 874, 1));
}
