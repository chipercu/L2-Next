//! Salvation Npcgrp stores names, not stable project IDs. Resolve them against
//! the current library when opening a skill so a later mesh import is visible.
use super::*;
use rusqlite::OptionalExtension;

const TABLES:&str="CREATE TABLE IF NOT EXISTS npc_source(id INTEGER PRIMARY KEY CHECK(id=1),digest TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS npc_groups(
 row_no INTEGER PRIMARY KEY,npc_id INTEGER NOT NULL,class TEXT NOT NULL,mesh TEXT NOT NULL,
 speed REAL NOT NULL,draw_scale REAL NOT NULL,radius REAL NOT NULL,radius2 REAL NOT NULL,
 half_height REAL NOT NULL,half_height2 REAL NOT NULL);
CREATE INDEX IF NOT EXISTS npc_by_id ON npc_groups(npc_id);
CREATE TABLE IF NOT EXISTS npc_surfaces(
 row_no INTEGER REFERENCES npc_groups ON DELETE CASCADE,variant INTEGER,slot INTEGER,object TEXT NOT NULL,
 PRIMARY KEY(row_no,variant,slot)) WITHOUT ROWID;";

fn real(b: &mut Data) -> io::Result<f32> {
    let v = f32::from_bits(b.int()?);
    if v.is_finite() {
        Ok(v)
    } else {
        Err(invalid("Invalid Npcgrp float"))
    }
}
fn parse(db: &Connection, mut b: Data, names: &[String]) -> io::Result<()> {
    let mut group = sql(db.prepare("INSERT INTO npc_groups VALUES(?,?,?,?,?,?,?,?,?,?)"))?;
    let mut surface = sql(db.prepare("INSERT INTO npc_surfaces VALUES(?,?,?,?)"))?;
    for row in 0..b.int()? {
        let id = u16::from_le_bytes(b.take(2)?.try_into().unwrap());
        let class = b.name(names)?;
        let mesh = b.name(names)?;
        let mut surfaces = vec![];
        for variant in 0..2 {
            let n = if variant == 0 {
                b.len()?
            } else {
                b.int()? as usize
            };
            if n > b.0.len() / 4 {
                return Err(invalid("Truncated Npcgrp surfaces"));
            }
            for slot in 0..n {
                surfaces.push((variant, slot, b.name(names)?));
            }
        }
        let properties = b.len()?;
        b.take(properties * 2)?;
        let speed = real(&mut b)?;
        // Three sound lists, decoration effects and quest flags use compact counts.
        for stride in [4, 4, 4, 8, 3] {
            let n = b.len()?;
            b.take(n * stride)?;
        }
        b.take(9)?; // attack effect and flags
        let dialog = b.int()? as usize;
        b.take(
            dialog
                .checked_mul(4)
                .ok_or_else(|| invalid("Invalid NPC dialog count"))?,
        )?;
        b.take(4)?;
        let scale = real(&mut b)?;
        b.take(13)?; // zoom, icon and IDs
        let (radius, radius2, half, half2) =
            (real(&mut b)?, real(&mut b)?, real(&mut b)?, real(&mut b)?);
        b.take(30)?; // equipment, HP, MP and type
        sql(group.execute(params![
            row, id, class, mesh, speed, scale, radius, radius2, half, half2
        ]))?;
        for (variant, slot, object) in surfaces {
            sql(surface.execute(params![row, variant, slot as i64, object]))?;
        }
    }
    b.end()
}
pub(super) fn index(db: &Connection, dir: &Path, dict: &[u8]) -> io::Result<()> {
    sql(db.execute_batch(TABLES))?;
    let file = dir.join("Npcgrp.dat");
    let clear = "DELETE FROM npc_surfaces;DELETE FROM npc_groups;DELETE FROM npc_source;";
    if !file.try_exists()? {
        return sql(db.execute_batch(clear));
    }
    let data = read_limited(&file, 64 << 20)?;
    let mut h = blake3::Hasher::new();
    h.update(blake3::hash(dict).as_bytes()).update(&data);
    let digest = h.finalize().to_hex().to_string();
    if sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM npc_source WHERE digest=?)",
        [&digest],
        |r| r.get::<_, bool>(0),
    ))? {
        return Ok(());
    }
    let names = crate::library::equipment::dat::dictionary(dict)?;
    sql(db.execute_batch(clear))?;
    parse(db, Data(&data), &names)?;
    sql(db.execute("INSERT INTO npc_source VALUES(1,?)", [digest]))?;
    Ok(())
}
fn surface_id(db: &Connection, object: &str) -> io::Result<Option<String>> {
    let Some((package, name)) = object.split_once('.') else {
        return Ok(None);
    };
    let mut stmt = sql(db.prepare_cached(
        "SELECT id,substr(source,instr(source,':')+1) FROM assets
  WHERE name=? COLLATE NOCASE AND kind IN ('material','texture')",
    ))?;
    let mut rows = sql(stmt.query([name.rsplit('.').next().unwrap()]))?;
    let mut matches = vec![];
    while let Some(r) = sql(rows.next())? {
        let path: String = sql(r.get(1))?;
        let exact = path.eq_ignore_ascii_case(object);
        if exact
            || (!name.contains('.')
                && path
                    .split_once('.')
                    .is_some_and(|(p, _)| p.eq_ignore_ascii_case(package)))
        {
            matches.push((exact, sql(r.get::<_, String>(0))?));
        }
    }
    if matches.iter().any(|m| m.0) {
        matches.retain(|m| m.0);
    }
    Ok((matches.len() == 1).then(|| matches.pop().unwrap().1))
}
pub(in super::super) fn resolve(db: &Connection, p: &Value) -> io::Result<Value> {
    let Some(id) = p["EffectPawnClassID"].as_i64().filter(|n| *n > 0) else {
        return Ok(Value::Null);
    };
    let mut stmt=sql(db.prepare_cached("SELECT row_no,class,mesh,half_height,radius,draw_scale FROM npc_groups WHERE npc_id=? ORDER BY row_no LIMIT 1"))?;
    let Some((row, class, mesh, half, radius, scale)) = sql(stmt
        .query_row([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, f32>(3)?,
                r.get::<_, f32>(4)?,
                r.get::<_, f32>(5)?,
            ))
        })
        .optional())?
    else {
        return Ok(Value::Null);
    };
    let model=sql(db.query_row("SELECT id FROM assets WHERE kind='skeletal' AND substr(source,instr(source,':')+1) COLLATE NOCASE=?",[&mesh],|r|r.get::<_,String>(0)).optional())?;
    let mut surfaces = vec![];
    let mut q = sql(db.prepare_cached(
        "SELECT object FROM npc_surfaces WHERE row_no=? AND variant=0 ORDER BY slot",
    ))?;
    let mut items = sql(q.query([row]))?;
    while let Some(r) = sql(items.next())? {
        surfaces.push(surface_id(db, &sql(r.get::<_, String>(0))?)?);
    }
    Ok(
        json!({"id":id,"class":class,"mesh":mesh,"model":model,"surfaces":surfaces,"half":half,"radius":radius,"drawScale":scale}),
    )
}

#[test]
fn missing_group_requires_unique_material_in_package() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE assets(id,name,kind,source);
 INSERT INTO assets VALUES('a','skin','texture','x:Pkg.Blue.skin'),('b','skin','texture','x:Other.skin');").unwrap();
    assert_eq!(surface_id(&db, "pkg.Skin").unwrap().as_deref(), Some("a"));
    assert_eq!(surface_id(&db, "pkg.Red.Skin").unwrap(), None);
    db.execute(
        "INSERT INTO assets VALUES('c','skin','material','x:Pkg.Red.skin')",
        [],
    )
    .unwrap();
    assert_eq!(surface_id(&db, "Pkg.skin").unwrap(), None);
    assert_eq!(
        surface_id(&db, "Pkg.Red.skin").unwrap().as_deref(),
        Some("c")
    );
}
