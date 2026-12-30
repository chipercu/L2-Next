//! Projectile class defaults from the Salvation client.
use super::*;

fn speed(bytes: &[u8], p: &Package) -> Parse<[Option<f32>; 2]> {
    let mut result = [None, None];
    let tail = properties(bytes, p, |k, t| {
        let index = match k {
            "Speed" => 0,
            "AccSpeed" => 1,
            _ => return Ok(()),
        };
        if t.ty != 4 {
            return Err("Projectile speed type");
        }
        result[index] = Some(number(t.data)?);
        Ok(())
    })?;
    if !tail.is_empty() {
        return Err("Projectile property tail");
    }
    Ok(result)
}
const DEFAULT: f32 = 10.;
pub(super) fn verify_defaults(data: &[u8], p: &Package) -> io::Result<()> {
    let class = p
        .exports
        .iter()
        .find(|e| e.class == 0 && p.names[e.object.name] == "NProjectile" && e.size == 146)
        .ok_or_else(|| invalid("NProjectile layout"))?;
    let start = class.offset as usize;
    let bytes = data
        .get(start + 90..start + 146)
        .ok_or_else(|| invalid("NProjectile bounds"))?;
    let values = speed(bytes, p).map_err(invalid)?;
    if values != [Some(DEFAULT); 2] {
        return Err(invalid(format!("NProjectile defaults {values:?}")));
    }
    Ok(())
}

pub(super) fn index(db: &Connection, data: &[u8], p: &Package, name: &str) -> io::Result<()> {
    let mut q = sql(db.prepare(
        "SELECT path,reference FROM effects WHERE package=? AND base='Engine.NSkillProjectile'",
    ))?;
    let mut rows = sql(q.query([name]))?;
    let mut insert = sql(db.prepare("INSERT OR REPLACE INTO projectile_parameters VALUES(?,?,?)"))?;
    while let Some(row) = sql(rows.next())? {
        let path: String = sql(row.get(0))?;
        let reference: i32 = sql(row.get(1))?;
        let e = p
            .exports
            .get((reference as usize).wrapping_sub(1))
            .ok_or_else(|| invalid("Projectile reference"))?;
        let b = data
            .get(e.offset as usize..)
            .and_then(|s| s.get(..e.size as usize))
            .ok_or_else(|| invalid("Projectile bounds"))?;
        let props = class_properties(b, name)
            .ok_or_else(|| invalid(format!("Projectile class layout: {path}")))?;
        let [v, a] = speed(props, p).map_err(|why| invalid(format!("{path}: {why}")))?;
        sql(insert.execute(params![path, v.unwrap_or(DEFAULT), a.unwrap_or(DEFAULT)]))?;
    }
    Ok(())
}
