//! Salvation character defaults. Project choices are independent from refreshed DAT rows.
use super::*;
use registry::sql;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

const TABLES:&str = "
CREATE TABLE IF NOT EXISTS client_body_parts(
 profile INTEGER,slot TEXT,mesh TEXT NOT NULL,surface TEXT NOT NULL,
 PRIMARY KEY(profile,slot)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS client_creation_gear(
 row_id INTEGER PRIMARY KEY,chest INTEGER,legs INTEGER,hands INTEGER,feet INTEGER,weapon INTEGER,shield INTEGER);
CREATE TABLE IF NOT EXISTS character_outfits(
 profile INTEGER,kind TEXT,revision INTEGER NOT NULL,custom INTEGER NOT NULL,
 PRIMARY KEY(profile,kind)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS character_outfit_slots(
 profile INTEGER,kind TEXT,slot TEXT,code TEXT NOT NULL,
 PRIMARY KEY(profile,kind,slot), FOREIGN KEY(profile,kind) REFERENCES character_outfits ON DELETE CASCADE) WITHOUT ROWID;";
const SLOTS: [&str; 6] = ["chest", "legs", "hands", "feet", "weapon", "shield"];

// Order in CharCreategrp differs from Chargrp. Elves have two class pairs.
// Salvation has no independent Ertheia pair. Mark its borrowed rows in the UI.
fn rows(profile: u32) -> &'static [u32] {
    match profile {
        0 => &[0],
        1 => &[1],
        2 => &[8, 10],
        3 => &[9, 11],
        4 => &[16],
        5 => &[17],
        6 => &[4, 6],
        7 => &[5, 7],
        8 => &[2],
        9 => &[3],
        10 => &[12],
        11 => &[13],
        12 => &[14],
        13 => &[15],
        14 => &[18],
        15 => &[19],
        17 => &[12, 2],
        _ => &[],
    }
}

pub(super) fn import(
    db: &Connection,
    body: &[u8],
    create: &[u8],
    names: &[String],
) -> io::Result<()> {
    if create.len() != 20 * 36 + 13
        || !create.ends_with(b"\x0cSafePackage\0")
        || body.len() != 85797
    {
        return Err(invalid("Неизвестный формат комплектов Salvation"));
    }
    sql(db.execute_batch(TABLES))?;
    sql(db.execute_batch("DELETE FROM client_creation_gear; DELETE FROM client_body_parts;"))?;
    let word = |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    for (i, row) in create[..720].chunks_exact(36).enumerate() {
        // Three scene coordinates followed by six item IDs.
        let ids: [u32; 6] = std::array::from_fn(|j| word(row, 12 + j * 4));
        if ids[0] == 0 || ids.iter().any(|&v| v > 1_000_000) {
            return Err(invalid("CharCreategrp · предмет"));
        }
        sql(db.execute(
            "INSERT INTO client_creation_gear VALUES(?,?,?,?,?,?,?)",
            params![i as i64, ids[0], ids[1], ids[2], ids[3], ids[4], ids[5]],
        ))?;
    }
    for (k, (name, start)) in hair::TABLES.into_iter().enumerate() {
        if rows(k as u32).is_empty() {
            continue;
        }
        // Each body slot has the base garment and its Underwear1 alternative.
        // Kamael tops contain extra wing and waist panel references.
        let first = start + if matches!(k, 4 | 17) { 3792 } else { 3776 };
        let mut at = first;
        for slot in ["hands", "chest", "legs", "feet"] {
            // Four counted arrays and two strings of socket letters.
            // The first (starter clothing) row may have a trim surface.
            let skip_arrays = |mut at: usize| -> io::Result<usize> {
                for _ in 0..4 {
                    let count = word(body, at) as usize;
                    if count > 4 {
                        return Err(invalid("Chargrp · размер списка"));
                    }
                    at += 4 + count * 4;
                }
                Ok(at)
            };
            at = skip_arrays(at)?;
            for _ in 0..2 {
                at += 1 + body[at] as usize;
            }
            let field = |off| {
                names
                    .get(word(body, at + off) as usize)
                    .ok_or_else(|| invalid("Chargrp · имя комплекта"))
            };
            let (mesh, surface) = (field(4usize)?, field(12usize)?);
            let key = name.to_ascii_lowercase();
            if word(body, at) != 1
                || word(body, at + 8) != 1
                || !mesh.to_ascii_lowercase().contains(&key)
                || !surface
                    .to_ascii_lowercase()
                    .contains(&format!("{key}_underwear1_"))
            {
                return Err(invalid(format!("Chargrp · {name} · {slot}")));
            }
            at = skip_arrays(at)?;
            sql(db.execute(
                "INSERT INTO client_body_parts VALUES(?,?,?,?)",
                params![k as i64, slot, mesh, surface],
            ))?;
        }
    }
    Ok(())
}

fn selection(db: &Connection, profile: u32, kind: &str) -> io::Result<(i64, Option<Value>)> {
    let Some((rev, custom)) = sql(db
        .query_row(
            "SELECT revision,custom FROM character_outfits WHERE profile=? AND kind=?",
            params![profile, kind],
            |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)),
        )
        .optional())?
    else {
        return Ok((0, None));
    };
    if !custom {
        return Ok((rev, None));
    }
    let mut picked = json!({});
    let mut stmt =
        sql(db.prepare("SELECT slot,code FROM character_outfit_slots WHERE profile=? AND kind=?"))?;
    let mut list = sql(stmt.query(params![profile, kind]))?;
    while let Some(r) = sql(list.next())? {
        picked[sql(r.get::<_, String>(0))?] = json!(sql(r.get::<_, String>(1))?);
    }
    Ok((rev, Some(picked)))
}

pub(super) fn read_sets(db: &Connection, profile: u32) -> io::Result<Value> {
    if rows(profile).is_empty() || !sql(db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='client_body_parts')",[],|r|r.get::<_,bool>(0)))? {return Ok(Value::Null)}
    let mut body = json!({});
    let mut stmt =
        sql(db.prepare("SELECT slot,mesh,surface FROM client_body_parts WHERE profile=?"))?;
    let mut list = sql(stmt.query([profile]))?;
    while let Some(r) = sql(list.next())? {
        body[sql(r.get::<_, String>(0))?] =
            json!([sql(r.get::<_, String>(1))?, sql(r.get::<_, String>(2))?]);
    }
    if body.as_object().unwrap().len() != 4 {
        return Ok(Value::Null);
    }
    let mut sets = json!({});
    for (i, kind) in ["bare", "create", "mage"]
        .iter()
        .enumerate()
        .take(1 + rows(profile).len())
    {
        let mut initial = json!({});
        if i > 0 {
            let index = rows(profile)[i - 1];
            sql(db.query_row("SELECT chest,legs,hands,feet,weapon,shield FROM client_creation_gear WHERE row_id=?",[index],|r|{
       for (n,slot) in SLOTS.iter().enumerate(){
        let id:u32=r.get(n)?;
        if id!=0 {initial[*slot]=json!(format!("#{id}"));}
       }
       Ok(())
      }))?;
        }
        let (revision, saved) = selection(db, profile, kind)?;
        sets[*kind] = json!({"initial":initial,"saved":saved,"revision":revision});
    }
    Ok(json!({"body":body,"sets":sets,"adapted":profile==17}))
}

fn validate(db: &Connection, picked: &Value) -> io::Result<()> {
    let map = picked
        .as_object()
        .ok_or_else(|| invalid("Нет состава комплекта"))?;
    for (slot, value) in map {
        let code = value
            .as_str()
            .ok_or_else(|| invalid("Некорректная ссылка комплекта"))?;
        if matches!(slot.as_str(), "hair" | "face" | "color") {
            if code.is_empty() || code.len() > 4 || !code.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid("Некорректный код внешности"));
            }
            continue;
        }
        let id = code
            .strip_prefix('#')
            .and_then(|v| v.parse::<u32>().ok())
            .ok_or_else(|| invalid("Некорректный номер предмета"))?;
        let item = sql(db
            .query_row("SELECT slot FROM items WHERE id=?", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional())?;
        let slots: &[&str] = match item.as_deref() {
            Some("chest") => &["chest"],
            Some("legs") => &["legs"],
            Some("feet") => &["feet"],
            Some("gloves") => &["hands"],
            Some("onepiece" | "fullarmor") => &["chest", "legs"],
            Some("lrhand") => &["weapon", "shield"],
            Some("lhand") => &["shield"],
            Some("rhand") => &["weapon"],
            Some("back") => &["cloak"],
            Some("hair") => &["hair1"],
            Some("hair2") => &["hair2"],
            Some("hairall") => &["hair1", "hair2"],
            _ => &[],
        };
        if !slots.contains(&slot.as_str())
            || slots.iter().any(|s| map.get(*s) != Some(value))
            || code != format!("#{id}")
        {
            return Err(invalid("Слот не соответствует предмету"));
        }
    }
    Ok(())
}

fn write_set(db: &Connection, q: &Value) -> io::Result<Value> {
    let profile = q["profile"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| invalid("Профиль персонажа"))?;
    let kind = q["kind"]
        .as_str()
        .ok_or_else(|| invalid("Комплект персонажа"))?;
    if !matches!(kind, "bare" | "create" | "mage")
        || read_sets(db, profile)?["sets"][kind].is_null()
    {
        return Err(invalid("Комплект недоступен"));
    }
    let (rev, _) = selection(db, profile, kind)?;
    if q["revision"].as_i64() != Some(rev) {
        return Err(invalid(
            "Комплект уже изменён. Откройте примерочную заново.",
        ));
    }
    let picked = q
        .get("selection")
        .ok_or_else(|| invalid("Не указан комплект"))?;
    if !picked.is_null() {
        validate(db, picked)?
    }
    sql(db.execute("INSERT INTO character_outfits VALUES(?,?,?,?) ON CONFLICT(profile,kind) DO UPDATE SET revision=excluded.revision,custom=excluded.custom",params![profile,kind,rev+1,!picked.is_null()]))?;
    sql(db.execute(
        "DELETE FROM character_outfit_slots WHERE profile=? AND kind=?",
        params![profile, kind],
    ))?;
    if let Some(entries) = picked.as_object() {
        for (slot, v) in entries {
            sql(db.execute(
                "INSERT INTO character_outfit_slots VALUES(?,?,?,?)",
                params![profile, kind, slot, v.as_str()],
            ))?;
        }
    }
    Ok(json!({"revision":rev+1}))
}

pub(crate) fn save(root: &Path, q: &Value) -> io::Result<Vec<u8>> {
    let value = registry::update(root, |db| write_set(db, q))?;
    Ok(serde_json::to_vec(&value)?)
}

#[test]
fn project_outfit_is_scoped_and_checks_slots() -> io::Result<()> {
    let db = sql(Connection::open_in_memory())?;
    sql(db.execute_batch(TABLES))?;
    sql(db.execute_batch("CREATE TABLE items(id INTEGER,slot TEXT); INSERT INTO items VALUES(401,'onepiece');INSERT INTO client_creation_gear VALUES(0,401,0,607,2427,135,0),(1,401,0,607,2427,135,0);"))?;
    for p in [0, 1] {
        for s in &SLOTS[..4] {
            sql(db.execute(
                "INSERT INTO client_body_parts VALUES(?,?,?,?)",
                params![p, s, "mesh", "surface"],
            ))?;
        }
    }
    let mut q = json!({"profile":0,"kind":"bare","revision":0,"selection":{"chest":"#401"}});
    assert!(write_set(&db, &q).is_err());
    q["selection"]["legs"] = json!("#401");
    assert_eq!(write_set(&db, &q)?["revision"], 1);
    assert!(write_set(&db, &q).is_err());
    assert_eq!(read_sets(&db, 0)?["sets"]["bare"]["saved"], q["selection"]);
    assert!(read_sets(&db, 1)?["sets"]["bare"]["saved"].is_null());
    assert!(read_sets(&db, 0)?["sets"]["create"]["saved"].is_null());
    q["selection"] = Value::Null;
    q["revision"] = json!(1);
    write_set(&db, &q)?;
    assert!(read_sets(&db, 0)?["sets"]["bare"]["saved"].is_null());
    Ok(())
}

#[test]
#[ignore = "requires Salvation DAT files"]
fn salvation_outfits() -> io::Result<()> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Eternity Salvation/System-ru");
    let db = sql(Connection::open_in_memory())?;
    let data = dat::load(&path)?;
    import(
        &db,
        &fs::read(path.join("Chargrp.dat"))?,
        &fs::read(path.join("CharCreategrp.dat"))?,
        &data.dictionary,
    )?;
    for profile in (0..16).chain([17]) {
        let o = read_sets(&db, profile)?;
        assert_eq!(o["body"].as_object().unwrap().len(), 4);
        assert!(o["sets"]["create"]["initial"]["weapon"].is_string());
    }
    assert_eq!(
        read_sets(&db, 15)?["sets"]["create"]["initial"]["weapon"],
        "#17423"
    );
    assert_eq!(
        read_sets(&db, 3)?["sets"]["mage"]["initial"]["chest"],
        "#442"
    );
    Ok(())
}
