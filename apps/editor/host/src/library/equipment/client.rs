//! Tables read directly from the installed client. The editable wardrobe has
//! separate rows because DAT does not provide all of its slot metadata.
use super::*;
use registry::sql;
use rusqlite::{Connection, params, types::Value};
fn hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

fn value(bytes: &[u8]) -> Value {
    match std::str::from_utf8(bytes) {
        Ok(s) => Value::Text(s.to_owned()),
        Err(_) => Value::Blob(bytes.to_vec()),
    }
}
fn ini(db: &Connection, name: &str, bytes: &[u8]) -> io::Result<()> {
    let encoding = if std::str::from_utf8(bytes).is_ok() {
        "utf-8"
    } else {
        "legacy"
    };
    let digest = hash(bytes);
    if sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM config_files WHERE name=? AND digest=?)",
        params![name, digest],
        |r| r.get::<_, bool>(0),
    ))? {
        return Ok(());
    }
    sql(db.execute(
        "INSERT OR REPLACE INTO config_files VALUES(?,?,?)",
        params![name, encoding, digest],
    ))?;
    let mut save = sql(db.prepare("INSERT INTO config_values VALUES(?,?,?,?,?)"))?;
    let mut section = Value::Text(String::new());
    for (n, line) in bytes
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(bytes)
        .split(|c| *c == b'\n')
        .enumerate()
    {
        let raw = line.trim_ascii();
        if raw.is_empty()
            || raw.starts_with(b";")
            || raw.starts_with(b"#")
            || raw.starts_with(b"//")
        {
            continue;
        }
        if let Some(rest) = raw.strip_prefix(b"[")
            && let Some(pos) = rest.iter().position(|b| *b == b']')
        {
            section = value(rest[..pos].trim_ascii());
            continue;
        }
        let Some(pos) = raw.iter().position(|b| *b == b'=') else {
            return Err(invalid(format!(
                "{name} line {}: expected section or key=value",
                n + 1
            )));
        };
        sql(save.execute(params![
            name,
            n as i64 + 1,
            section,
            value(raw[..pos].trim_ascii()),
            value(raw[pos + 1..].trim_ascii())
        ]))?;
    }
    Ok(())
}
fn dictionaries(db: &Connection, data: &dat::Tables) -> io::Result<()> {
    sql(db.execute_batch(
        "DELETE FROM client_names; DELETE FROM item_names; DELETE FROM client_equipment;",
    ))?;
    let mut names = sql(db.prepare("INSERT INTO client_names VALUES(?,?)"))?;
    for (n, name) in data.dictionary.iter().enumerate() {
        sql(names.execute(params![n as i64, name]))?;
    }
    let mut items = sql(db.prepare("INSERT INTO item_names VALUES(?,?)"))?;
    for (id, name) in &data.names {
        sql(items.execute(params![id, name]))?;
    }
    let mut gear = sql(db.prepare("INSERT INTO client_equipment VALUES(?,?,?,?,?)"))?;
    let mut refs = sql(db.prepare("INSERT INTO client_equipment_refs VALUES(?,?,?,?,?,?)"))?;
    for (id, item) in &data.gear {
        sql(gear.execute(params![
            id,
            item.icon,
            item.hand.map(|h| h as i64),
            item.hide,
            item.meshes.len() as i64
        ]))?;
        for (profile, tags) in item.sockets.iter().enumerate() {
            for (pos, code) in tags.iter().enumerate() {
                if matches!(code, b"rr" | b"ar" | b"hr" | b"sr") {
                    let tag = std::str::from_utf8(code).unwrap();
                    sql(refs.execute(params![
                        id,
                        "extraSocket",
                        profile as i64,
                        pos as i64,
                        tag,
                        Option::<i64>::None
                    ]))?;
                }
            }
        }
        for (kind, values) in [
            ("mesh", &item.meshes),
            ("texture", &item.looks),
            ("extra", &item.extra),
            ("extraTexture", &item.extra_tex),
        ] {
            for (v, list) in values.iter().enumerate() {
                for (n, name) in list.iter().enumerate() {
                    let count = if kind == "mesh" {
                        item.counts.get(n)
                    } else {
                        None
                    };
                    sql(refs.execute(params![id, kind, v as i64, n as i64, name, count]))?;
                }
            }
        }
    }
    Ok(())
}
pub fn import_client_data(root: &Path, client: &Path) -> io::Result<()> {
    let dir = client.join("System-ru");
    let mut sources = BTreeMap::new();
    for file in [
        "L2GameDataName.dat",
        "ItemName-ru.dat",
        "Armorgrp.dat",
        "Weapongrp.dat",
        "Hairaccessorylocgrp.dat",
        "Chargrp.dat",
        "CharCreategrp.dat",
        "LineageWarrior.u",
    ] {
        sources.insert(file, hash(&read_limited(&dir.join(file), 128 << 20)?));
    }
    let mut configs = BTreeMap::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ini"))
        {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("Invalid INI name"))?;
            configs.insert(name, read_limited(&entry.path(), 8 << 20)?);
        }
    }
    registry::update(root, |db| {
        // Re-read an existing Salvation catalog once if its Armorgrp import
        // predates socket decoding, even when the source bytes are unchanged.
        let mut changed = !sql(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM client_equipment_refs WHERE kind='extraSocket')",
            [],
            |r| r.get::<_, bool>(0),
        ))?;
        for (name, digest) in &sources {
            changed |= !sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM client_sources WHERE file=? AND digest=?)",
                params![name, digest],
                |r| r.get::<_, bool>(0),
            ))?;
        }
        if changed {
            let data = dat::load(&dir)?;
            dictionaries(db, &data)?;
            let chars = read_limited(&dir.join("Chargrp.dat"), 8 << 20)?;
            hair::import(db, &chars, &data.dictionary)?;
            outfits::import(
                db,
                &chars,
                &read_limited(&dir.join("CharCreategrp.dat"), 1 << 20)?,
                &data.dictionary,
            )?;
            store::write_hair(db, &data.locations)?;
            sql(store::write_character(
                db,
                &warrior::load(client, data.weapons)?,
            ))?;
            for (name, digest) in &sources {
                if &hash(&read_limited(&dir.join(name), 128 << 20)?) != digest {
                    return Err(invalid("Client changed during import"));
                }
                sql(db.execute(
                    "INSERT OR REPLACE INTO client_sources VALUES(?,?)",
                    params![name, digest],
                ))?;
            }
        }
        for (name, bytes) in &configs {
            ini(db, name, bytes)?;
        }
        let mut prior = sql(db.prepare("SELECT name FROM config_files"))?;
        let known = sql(prior.query_map([], |r| r.get::<_, String>(0)))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(io::Error::other)?;
        for file in known {
            if !configs.contains_key(&file) {
                sql(db.execute("DELETE FROM config_files WHERE name=?", [file]))?;
            }
        }
        Ok(())
    })
}
#[test]
fn ini_repeated_keys_and_raw_bytes() -> io::Result<()> {
    let db = sql(Connection::open_in_memory())?;
    sql(db.execute_batch("PRAGMA foreign_keys=ON;"))?;
    sql(db.execute_batch(include_str!("../registry/schema.sql")))?;
    ini(
        &db,
        "a.ini",
        b"; note\r\n[View]\nScale=0\nScale=1=2\nName=\xff\n",
    )?;
    let values = sql(db.prepare("SELECT value FROM config_values ORDER BY line"))?
        .query_map([], |r| r.get::<_, Value>(0))
        .map_err(io::Error::other)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(io::Error::other)?;
    assert_eq!(
        values,
        [
            Value::Text("0".into()),
            Value::Text("1=2".into()),
            Value::Blob(vec![255])
        ]
    );
    ini(&db, "a.ini", b"[View]\nScale=2")?;
    assert_eq!(
        sql(db.query_row("SELECT count(*) FROM config_values", [], |r| r
            .get::<_, u32>(0)))?,
        1
    );
    Ok(())
}
