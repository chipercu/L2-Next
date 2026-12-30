//! Chargrp.dat from Salvation. Ten headwear groups, fifteen hairstyles and
//! two (mesh, surface) pairs per style. Each profile has a variable tail.
use super::*;
use registry::sql;
use rusqlite::{Connection, params};

pub(super) const TABLES: [(&str, usize); 18] = [
    ("MFighter", 0),
    ("FFighter", 4527),
    ("MDarkElf", 9062),
    ("FDarkElf", 13589),
    ("MDwarf", 18140),
    ("FDwarf", 22681),
    ("MElf", 27206),
    ("FElf", 31729),
    ("MMagic", 36276),
    ("FMagic", 40801),
    ("MOrc", 45326),
    ("FOrc", 49849),
    ("MShaman", 54372),
    ("FShaman", 58898),
    ("MKamael", 63424),
    ("FKamael", 67982),
    ("MErtheia", 72564),
    ("FErtheia", 77091),
];

pub(super) fn import(db: &Connection, src: &[u8], names: &[String]) -> io::Result<()> {
    // Offsets are specific to the Russian Salvation client. Validate both
    // the profile name following each table and the default hair reference.
    if src.len() != 85797 || !src.ends_with(b"SafePackage\0") {
        return Err(invalid("Неизвестная версия Chargrp.dat"));
    }
    sql(db.execute_batch("CREATE TABLE IF NOT EXISTS client_hair(profile INTEGER,variant INTEGER,style INTEGER,part INTEGER,mesh TEXT NOT NULL,surface TEXT NOT NULL,PRIMARY KEY(profile,variant,style,part)) WITHOUT ROWID; DELETE FROM client_hair;"))?;
    let mut insert = sql(db.prepare("INSERT INTO client_hair VALUES(?,?,?,?,?,?)"))?;
    for (profile, (body, start)) in TABLES.into_iter().enumerate() {
        let tag = format!("{body}\0");
        if !src[start + 4498..start + 4550]
            .windows(tag.len())
            .any(|s| s == tag.as_bytes())
        {
            return Err(invalid(format!("Chargrp.dat · профиль {body}")));
        }
        let field = |p: usize| {
            names
                .get(u32::from_le_bytes(src[p..p + 4].try_into().unwrap()) as usize)
                .ok_or_else(|| invalid("Индекс Chargrp.dat"))
        };
        if !field(start + 8)?
            .to_ascii_lowercase()
            .contains(&format!(".{}_", body.to_ascii_lowercase()))
        {
            return Err(invalid(format!("Chargrp.dat · причёска {body}")));
        }
        for i in 0..300 {
            let at = start + i * 8;
            let (mesh, surface) = (field(at)?, field(at + 4)?);
            if mesh == "None" || surface == "None" {
                continue;
            }
            sql(insert.execute(params![
                profile as u32,
                (i / 30) as u32,
                ((i % 30) / 2) as u32,
                (i % 2) as u32,
                mesh,
                surface
            ]))?;
        }
    }
    Ok(())
}

pub(super) fn styles(db: &Connection, profile: u32) -> io::Result<serde_json::Value> {
    let mut rows = serde_json::Map::new();
    if !sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='client_hair')",
        [],
        |r| r.get::<_, bool>(0),
    ))? {
        return Ok(rows.into());
    }
    let mut stmt=sql(db.prepare("SELECT variant,style,mesh,surface FROM client_hair WHERE profile=? ORDER BY variant,style,part"))?;
    let mut data = sql(stmt.query([profile]))?;
    while let Some(r) = sql(data.next())? {
        let key = format!("{}:{}", sql(r.get::<_, u32>(0))?, sql(r.get::<_, u32>(1))?);
        rows.entry(key)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(json!([
                sql(r.get::<_, String>(2))?,
                sql(r.get::<_, String>(3))?
            ]));
    }
    Ok(rows.into())
}

#[test]
#[ignore = "requires the Salvation client"]
fn salvation_hair_and_skirts() -> io::Result<()> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Eternity Salvation/System-ru");
    let data = dat::load(&path)?;
    let db = Connection::open_in_memory().map_err(io::Error::other)?;
    import(
        &db,
        &read_limited(&path.join("Chargrp.dat"), 8 << 20)?,
        &data.dictionary,
    )?;
    let fk = styles(&db, 15)?;
    assert_eq!(fk["2:0"][0][0], "Kamael.FKamael_m009_m00_bh");
    assert_eq!(fk["3:0"][0][0], "Kamael.FKamael_m008_m00_bh");
    assert_eq!(fk["3:0"][0][1], fk["2:0"][0][1]);
    assert_eq!(
        data.gear[&21].extra[15][1].to_lowercase(),
        "kamael.fkamael_m001_l_ad00"
    );
    assert!(
        data.gear[&21].extra_tex[14][1]
            .to_lowercase()
            .ends_with("_ut")
    );
    Ok(())
}
