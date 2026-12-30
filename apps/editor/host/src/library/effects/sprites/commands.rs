//! Non-particle class defaults. Keep them separate from sprite parameters.
use super::*;

fn shake(bytes: &[u8], p: &Package) -> Parse<Value> {
    let mut out = json!({});
    properties(bytes, p, |key, t| {
        match (key, t.ty) {
            ("bUseQuake", 3) => out[key] = json!(t.flag),
            ("ShakeCount", 2) => out[key] = json!(Reader::new(t.data).word()? as i32),
            ("ShakeTime" | "EQ_InitialDelay" | "ShakeRange" | "ShakeIntensity", 4) => {
                out[key] = json!(number(t.data)?)
            }
            ("ShakeVector", 10) if t.data.len() == 12 => {
                out[key] = json!([
                    number(&t.data[..4])?,
                    number(&t.data[4..8])?,
                    number(&t.data[8..])?
                ])
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}
pub(super) fn index(db: &Connection, data: &[u8], p: &Package, name: &str) -> io::Result<()> {
    let stem = name.trim_end_matches(".u");
    let mut insert = sql(db.prepare("INSERT OR IGNORE INTO effects VALUES(?,?,?,?)"))?;
    for (i, e) in p.exports.iter().enumerate() {
        if e.class != 0 || e.base == 0 {
            continue;
        }
        let base = p.path(stem, e.base).map_err(invalid)?;
        if !matches!(base.as_str(), "Engine.NSkillProjectile" | "Engine.Emitter") {
            continue;
        }
        let raw = data
            .get(e.offset as usize..)
            .and_then(|s| s.get(..e.size as usize))
            .ok_or_else(|| invalid("effect class bounds"))?;
        let Some(bytes) = class_properties(raw, name) else {
            continue;
        };
        let command = if base == "Engine.Emitter" {
            let Ok(v) = shake(bytes, p) else { continue };
            if v["bUseQuake"] != true {
                continue;
            }
            Some(v)
        } else {
            None
        };
        let id = i as i32 + 1;
        let path = p.path(stem, id).map_err(invalid)?;
        sql(insert.execute(params![path, name, id, base]))?;
        if let Some(v) = command {
            sql(db.execute(
                "INSERT OR REPLACE INTO skill_commands VALUES(?,?)",
                params![path, v.to_string()],
            ))?;
        }
    }
    Ok(())
}
fn camera(bytes: &[u8], p: &Package) -> Parse<Value> {
    let mut out = json!({});
    let rest = properties(bytes, p, |key, t| {
        match (key, t.ty) {
            ("EarthQuakeEffectDist", 4) => out[key] = json!(number(t.data)?),
            ("EarthQuakeInfos", 9) => {
                let mut r = Reader::new(t.data);
                let n = r.compact()?;
                if !(0..=32).contains(&n) {
                    return Err("quake count");
                }
                let mut tail = r.take(r.remaining())?;
                let mut infos = vec![];
                for _ in 0..n {
                    let mut info = json!({});
                    tail = properties(tail, p, |key, t| {
                        if t.ty == 4 {
                            info[key] = json!(number(t.data)?)
                        }
                        Ok(())
                    })?;
                    infos.push(info);
                }
                if !tail.is_empty() {
                    return Err("quake tail");
                }
                out[key] = json!(infos);
            }
            _ => {}
        }
        Ok(())
    })?;
    if !rest.is_empty() {
        return Err("camera tail");
    }
    Ok(out)
}
pub(super) fn cameras(path: &Path) -> io::Result<Value> {
    let mut out = json!({});
    if !path.try_exists()? {
        return Ok(out);
    }
    let bytes = read_limited(path, 512 << 20)?;
    let p = package::parse(&bytes).map_err(invalid)?;
    for (i, e) in p.exports.iter().enumerate() {
        if e.class != 0
            || e.base == 0
            || p.path("CameraEffectInfo", e.base).map_err(invalid)? != "Engine.CameraEffectInfo"
        {
            continue;
        }
        let b = bytes
            .get(e.offset as usize..)
            .and_then(|s| s.get(..e.size as usize))
            .ok_or_else(|| invalid("camera bounds"))?;
        // Salvation class trailer, followed by tagged defaults.
        if b.get(85..94) != Some(&[5, 13, 11, 14, 12, 15, 10, 83, 0]) {
            return Err(invalid("CameraEffectInfo class layout"));
        }
        let key = p.path("CameraEffectInfo", i as i32 + 1).map_err(invalid)?;
        out[key] = camera(&b[94..], &p).map_err(invalid)?;
    }
    Ok(out)
}
