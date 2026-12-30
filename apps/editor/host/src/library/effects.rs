//! Resolve imported animation notify references in their owning package.
//! Missing fields stay NULL. UE2 class defaults are not inferred here.
use super::*;
mod cast;
pub(crate) mod editor;
mod sprites;
pub(super) use editor::preview;
use l2_import::package::{self, Package, Reader, actor};
use registry::sql;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Default)]
struct Properties {
    effect: Option<String>,
    simple: Option<String>,
    mesh: Option<String>,
    texture: Option<String>,
    bone: Option<String>,
    tag: Option<String>,
    attach: Option<bool>,
    expire: Option<bool>,
    location: [Option<f32>; 3],
    rotation: [Option<i32>; 3],
    draw: Option<f32>,
    scale: Option<f32>,
    particles: Option<i32>,
    rate: Option<f32>,
    opacity: Option<f32>,
    fade_in: Option<f32>,
    fade_out: Option<f32>,
}
fn props(
    bytes: &[u8],
    p: &Package,
    e: &package::Export,
    stem: &str,
) -> Result<Properties, &'static str> {
    let mut fields = Properties::default();
    actor::properties(bytes, p, e, |key, t| {
        let mut r = Reader::new(t.data);
        let number = |r: &mut Reader<'_>| {
            let v = f32::from_bits(r.word()?);
            if v.is_finite() {
                Ok(v)
            } else {
                Err("non-finite FX value")
            }
        };
        match (key, t.ty) {
            ("bExpireParticles", 3) => fields.expire = Some(t.flag),
            (
                "EffectClass" | "SimpleEffectClass" | "Texture" | "StaticMesh" | "VertexMesh"
                | "VertMesh" | "Mesh",
                5,
            ) => {
                let reference = r.compact()?;
                let val = if reference == 0 {
                    None
                } else {
                    Some(p.path(stem, reference)?)
                };
                match key {
                    "EffectClass" => fields.effect = val,
                    "SimpleEffectClass" => fields.simple = val,
                    "Texture" => fields.texture = val,
                    _ => fields.mesh = val,
                }
            }
            ("Bone" | "AttachBoneName" | "DestroyTag" | "Tag", 6) => {
                let name = p
                    .names
                    .get(r.compact()? as usize)
                    .ok_or("Invalid FX name")?
                    .clone();
                if matches!(key, "Bone" | "AttachBoneName") {
                    fields.bone = Some(name)
                } else {
                    fields.tag = Some(name)
                }
            }
            ("Attach", 3) => fields.attach = Some(t.flag),
            ("OffsetLocation", 10) if t.data.len() == 12 => {
                for v in &mut fields.location {
                    *v = Some(number(&mut r)?)
                }
            }
            ("OffsetRotation", 10) if t.data.len() == 12 => {
                for v in &mut fields.rotation {
                    *v = Some(r.word()? as i32)
                }
            }
            ("DrawScale", 4) => fields.draw = Some(number(&mut r)?),
            ("EffectScale" | "ScaleSize", 4) => fields.scale = Some(number(&mut r)?),
            ("MaxParticles", 2) => fields.particles = Some(r.word()? as i32),
            ("InitialParticlesPerSecond", 4) => fields.rate = Some(number(&mut r)?),
            ("Opacity", 4) => fields.opacity = Some(number(&mut r)?),
            ("FadeInEndTime", 4) => fields.fade_in = Some(number(&mut r)?),
            ("FadeOutStartTime", 4) => fields.fade_out = Some(number(&mut r)?),
            _ => return Ok(()),
        }
        if r.remaining() != 0 {
            return Err("Unexpected FX property length");
        }
        Ok(())
    })?;
    Ok(fields)
}
fn load_package(db: &Connection, path: &Path, is_animation: bool) -> io::Result<()> {
    let file = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("Package file name"))?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("Package stem"))?;
    let bytes = read_limited(path, 512 << 20)?;
    let digest = blake3::hash(&bytes).to_hex().to_string();
    if is_animation {
        sql(db.execute_batch("CREATE TABLE IF NOT EXISTS notification_stops(package TEXT COLLATE NOCASE,reference INTEGER,expire INTEGER NOT NULL,PRIMARY KEY(package,reference),FOREIGN KEY(package,reference) REFERENCES notifications ON DELETE CASCADE) WITHOUT ROWID"))?;
    }
    if sql(db.query_row(
        if is_animation{
         "SELECT EXISTS(SELECT 1 FROM effect_packages WHERE file=?1 AND digest=?2 AND NOT EXISTS(
           SELECT 1 FROM notifications n WHERE n.package=?1 AND n.kind='DestroyEffect' AND n.issue IS NULL AND NOT EXISTS(
           SELECT 1 FROM notification_stops s WHERE s.package=n.package AND s.reference=n.reference)))"
        }else{"SELECT EXISTS(SELECT 1 FROM effect_packages WHERE file=? AND digest=?)"},
        params![file, digest],
        |r| r.get::<_, bool>(0),
    ))? {
        return Ok(());
    }
    let p = package::parse(&bytes).map_err(|e| invalid(format!("{file}: {e}")))?;
    sql(db.execute(
        "INSERT OR REPLACE INTO effect_packages VALUES(?,?)",
        params![file, digest],
    ))?;
    let mut notify =
        sql(db.prepare("INSERT INTO notifications VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"))?;
    let mut classes = sql(db.prepare("INSERT OR IGNORE INTO effects VALUES(?,?,?,?)"))?;
    let mut emit = sql(db.prepare("INSERT INTO emitters VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"))?;
    // Negative references name imports. Keep their original owner and signed index.
    if is_animation {
        for (i, entry) in p.imports.iter().enumerate() {
            if let Some(kind) = p.names[entry.class].strip_prefix("AnimNotify_") {
                let id = -i32::try_from(i + 1).map_err(|_| invalid("invalid import index"))?;
                let path = p.path(stem, id).map_err(invalid)?;
                sql(db.execute(
                    "INSERT INTO notifications(package,reference,kind,issue) VALUES(?,?,?,?)",
                    params![file, id, kind, format!("External object {path}")],
                ))?;
            }
        }
    }
    let mut count = 0;
    for (i, e) in p.exports.iter().enumerate() {
        if e.class == 0 {
            continue;
        }
        let class = p.path(stem, e.class).map_err(invalid)?;
        let id = (i + 1) as i64;
        if is_animation {
            let Some(kind) = class.strip_prefix("Engine.AnimNotify_") else {
                continue;
            };
            let result = if matches!(kind, "Effect" | "DestroyEffect") {
                props(&bytes, &p, e, stem)
            } else {
                Ok(Properties::default())
            };
            let issue = result.as_ref().err().copied();
            let f = result.unwrap_or_default();
            let [x, y, z] = f.location;
            let [pitch, yaw, roll] = f.rotation;
            sql(notify.execute(params![
                file, id, kind, f.effect, f.bone, f.tag, f.attach, x, y, z, pitch, yaw, roll,
                f.draw, f.scale, issue
            ]))?;
            if kind == "DestroyEffect" && issue.is_none() {
                // AnimNotify_DestroyEffect defaults to bExpireParticles=true in Salvation.
                sql(db.execute(
                    "INSERT INTO notification_stops VALUES(?,?,?)",
                    params![file, id, f.expire.unwrap_or(true)],
                ))?;
            }
        } else {
            if !class.ends_with("Emitter") || e.object.outer <= 0 {
                continue;
            }
            let owner = e.object.outer;
            let Some(parent) = p.exports.get((owner - 1) as usize) else {
                return Err(invalid("Invalid FX owner"));
            };
            let effect = p.path(stem, owner).map_err(invalid)?;
            let base = if parent.base == 0 {
                None
            } else {
                Some(p.path(stem, parent.base).map_err(invalid)?)
            };
            sql(classes.execute(params![effect, file, owner, base]))?;
            let result = props(&bytes, &p, e, stem);
            let issue = result.as_ref().err().copied();
            let f = result.unwrap_or_default();
            sql(emit.execute(params![
                effect,
                id,
                p.names[e.object.name],
                class.strip_prefix("Engine.").unwrap_or(&class),
                f.texture,
                f.mesh,
                f.effect,
                f.simple,
                f.bone,
                f.particles,
                f.rate,
                f.opacity,
                f.fade_in,
                f.fade_out,
                f.scale,
                issue
            ]))?;
        }
        count += 1;
    }
    println!("{file}: {count}");
    Ok(())
}

pub fn import_effects(root: &Path, client: &Path) -> io::Result<()> {
    registry::update(root, |db| {
        let defaults = sprites::defaults(client)?;
        let mut files = BTreeSet::new();
        for dir in ["Animations", "System-ru"] {
            let mut paths = fs::read_dir(client.join(dir))?
                .map(|e| e.map(|x| x.path()))
                .collect::<io::Result<Vec<_>>>()?;
            paths.sort();
            for path in paths {
                let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
                    continue;
                };
                let animation = dir == "Animations";
                if animation {
                    if !path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("ukx"))
                    {
                        continue;
                    }
                } else if !matches!(
                    name,
                    "LineageEffect.u"
                        | "LineageEffect2.u"
                        | "LineageEffect_Br.u"
                        | "LineageSkillEffect.u"
                ) {
                    continue;
                }
                if !path.is_file() {
                    continue;
                }
                files.insert(name.to_lowercase());
                load_package(db, &path, animation)?;
                if !animation {
                    sprites::index(db, &path, &defaults)?;
                }
            }
        }
        if !files.contains("lineageeffect.u") {
            return Err(invalid("Missing LineageEffect.u"));
        }
        if files.contains("lineageskilleffect.u") {
            cast::index(db, &client.join("System-ru"))?;
        }
        let old = sql(sql(db.prepare("SELECT file FROM effect_packages"))?
            .query_map([], |r| r.get::<_, String>(0)))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(io::Error::other)?;
        for file in old {
            if !files.contains(&file.to_lowercase()) {
                sql(db.execute("DELETE FROM effect_packages WHERE file=?", [file]))?;
            }
        }
        Ok(())
    })
}

pub(super) fn cues(db: &Connection, id: &str) -> io::Result<Value> {
    let mut stmt=sql(db.prepare("SELECT DISTINCT reference,kind,effect,bone,tag,attach,x,y,z,pitch,yaw,roll,draw_scale,effect_scale,issue FROM clip_notifications WHERE clip=?"))?;
    let mut rows = sql(stmt.query([id]))?;
    let mut map = json!({});
    while let Some(row) = sql(rows.next())? {
        let name = |i: usize| sql(row.get::<_, Option<String>>(i));
        let num = |i: usize| sql(row.get::<_, Option<f64>>(i));
        let reference: i32 = sql(row.get(0))?;
        map[reference.to_string()] = json!({"kind":name(1)?,"effect":name(2)?,"bone":name(3)?,"tag":name(4)?,"attach":sql(row.get::<_,Option<bool>>(5))?,"offset":[num(6)?,num(7)?,num(8)?],"rotation":[num(9)?,num(10)?,num(11)?],"drawScale":num(12)?,"scale":num(13)?,"issue":name(14)?});
    }
    Ok(map)
}
