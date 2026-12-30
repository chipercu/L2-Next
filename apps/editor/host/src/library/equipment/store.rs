//! Typed Salvation equipment, placement and simulation tables.
use super::*;
use registry::{Sql, sql};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use warrior::{CharacterData, Dimensions, Mount};

pub(crate) fn write_items(db: &Connection, items: &[Value]) -> io::Result<()> {
    sql(db.execute("DELETE FROM items", []))?;
    let mut insert = sql(db.prepare("INSERT INTO items VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"))?;
    let mut refs = sql(db.prepare("INSERT INTO equipment_variants VALUES(?,?,?,?,?)"))?;
    let mut counts = sql(db.prepare("INSERT INTO item_counts VALUES(?,?,?)"))?;
    for x in items {
        let id = x["id"].as_i64().ok_or_else(|| invalid("Item ID"))?;
        let slots = |k: &str| x[k].as_array().map(|v| v.len() as i64);
        sql(insert.execute(params![
            id,
            x["name"].as_str(),
            x["slot"].as_str(),
            x["icon"].as_str(),
            x["image"].as_str(),
            x["origin"].as_str(),
            x["armorType"].as_str(),
            x["hand"].as_i64(),
            x["hideMask"].as_i64(),
            slots("meshes"),
            slots("looks"),
            x["counts"].is_array()
        ]))?;
        for kind in ["meshes", "looks"] {
            for (variant, group) in x[kind].as_array().into_iter().flatten().enumerate() {
                for (n, name) in group
                    .as_array()
                    .ok_or_else(|| invalid("Invalid appearance"))?
                    .iter()
                    .enumerate()
                {
                    sql(refs.execute(params![id, kind, variant as i64, n as i64, name.as_str()]))?;
                }
            }
        }
        for (n, count) in x["counts"].as_array().into_iter().flatten().enumerate() {
            sql(counts.execute(params![id, n as i64, count.as_i64()]))?;
        }
    }
    Ok(())
}
pub(crate) fn items(db: &Connection, profile: Option<u32>) -> io::Result<Vec<Value>> {
    if profile.is_some_and(|x| x >= 19) {
        return Err(invalid("Invalid profile"));
    }
    let mut out = BTreeMap::<u32, Value>::new();
    let mut stmt=sql(db.prepare("SELECT * FROM items WHERE ?1 IS NULL OR EXISTS(SELECT 1 FROM equipment_variants WHERE item=items.id AND variant=CASE WHEN hand IS NULL THEN ?1 ELSE 0 END) ORDER BY id"))?;
    let mut rows = sql(stmt.query([profile]))?;
    while let Some(r) = sql(rows.next())? {
        let id: u32 = sql(r.get(0))?;
        let s = |n: usize| sql(r.get::<_, Option<String>>(n));
        let slots = |i| -> io::Result<Value> {
            let size: Option<u32> = sql(r.get(i))?;
            Ok(match size {
                Some(n) if n <= 19 => {
                    Value::Array(vec![
                        json!([]);
                        if profile.is_some() { 1 } else { n as usize }
                    ])
                }
                None => Value::Null,
                _ => return Err(invalid("Invalid appearance count")),
            })
        };
        let counts = if sql(r.get::<_, bool>(11))? {
            json!([])
        } else {
            Value::Null
        };
        out.insert(id,json!({"id":id,"name":s(1)?,"slot":s(2)?,"icon":s(3)?,"image":s(4)?,"origin":s(5)?,"armorType":s(6)?,"hand":sql(r.get::<_,Option<u32>>(7))?,"hideMask":sql(r.get::<_,Option<u32>>(8))?,"meshes":slots(9usize)?,"looks":slots(10usize)?,"counts":counts}));
    }
    let mut stmt=sql(db.prepare("SELECT item,v.kind,variant,ref FROM equipment_variants v JOIN items i ON v.item=i.id WHERE ?1 IS NULL OR (variant IN (0,?1) AND variant=CASE WHEN i.hand IS NULL THEN ?1 ELSE 0 END) ORDER BY item,v.kind,variant,pos"))?;
    let mut rows = sql(stmt.query([profile]))?;
    while let Some(r) = sql(rows.next())? {
        let id: u32 = sql(r.get(0))?;
        let kind: String = sql(r.get(1))?;
        let n = if profile.is_some() {
            0
        } else {
            sql(r.get::<_, u32>(2))? as usize
        };
        out.get_mut(&id)
            .and_then(|v| v.get_mut(&kind))
            .and_then(|a| a.get_mut(n))
            .and_then(Value::as_array_mut)
            .ok_or_else(|| invalid("Invalid appearance reference"))?
            .push(Value::String(sql(r.get(3))?));
    }
    let mut stmt = sql(db.prepare("SELECT item,n FROM item_counts ORDER BY item,pos"))?;
    let mut rows = sql(stmt.query([]))?;
    while let Some(r) = sql(rows.next())? {
        if let Some(x) = out.get_mut(&sql(r.get::<_, u32>(0))?) {
            x["counts"]
                .as_array_mut()
                .ok_or_else(|| invalid("Invalid counts"))?
                .push(json!(sql(r.get::<_, u32>(1))?));
        }
    }
    if let Some(index) = profile {
        let mut stmt=sql(db.prepare(
            "SELECT a.item,a.ref,t.ref,s.ref FROM items i
             JOIN client_equipment_refs s ON s.item=i.id AND s.variant=? AND s.kind='extraSocket'
             JOIN client_equipment_refs a ON a.item=s.item AND a.variant=s.variant AND a.kind='extra' AND a.pos=s.pos
             JOIN client_equipment_refs t ON t.item=s.item AND t.variant=s.variant AND t.kind='extraTexture' AND t.pos=s.pos
             WHERE i.slot IN ('chest','onepiece','fullarmor') AND a.ref != 'None' COLLATE NOCASE
             ORDER BY a.item,a.pos"
        ))?;
        let mut rows = sql(stmt.query([index]))?;
        while let Some(row) = sql(rows.next())? {
            if let Some(x) = out.get_mut(&sql(row.get::<_, u32>(0))?) {
                let field = &mut x["shoulders"];
                if field.is_null() {
                    *field = json!([]);
                }
                let get = |n: usize| sql(row.get::<_, String>(n));
                field
                    .as_array_mut()
                    .unwrap()
                    .push(json!([get(1)?, get(2)?, get(3)?]));
            }
        }
    }
    if let Some(index @ (14 | 15)) = profile {
        let mut stmt=sql(db.prepare("SELECT a.item,a.ref,t.ref FROM client_equipment_refs a JOIN client_equipment_refs t ON t.item=a.item AND t.variant=a.variant AND t.pos=a.pos AND t.kind='extraTexture' WHERE a.kind='extra' AND a.variant=? AND lower(a.ref) GLOB 'kamael.[fm]kamael_m[0-9][0-9][0-9]_l_ad00'"))?;
        let mut rows = sql(stmt.query([index]))?;
        while let Some(row) = sql(rows.next())? {
            if let Some(x) = out.get_mut(&sql(row.get::<_, u32>(0))?) {
                x["skirt"] = json!([sql(row.get::<_, String>(1))?, sql(row.get::<_, String>(2))?]);
            }
        }
    }
    Ok(out.into_values().collect())
}
pub(crate) fn write_character(db: &Connection, data: &CharacterData) -> Sql<()> {
    db.execute_batch(
        "DELETE FROM character_profiles;DELETE FROM weapons;DELETE FROM weapon_mounts;",
    )?;
    for (id, v) in &data.profiles {
        db.execute(
            "INSERT INTO character_profiles VALUES(?,?,?,?)",
            params![id, v.name, v.radius, v.half],
        )?;
    }
    let mut weapon = db.prepare("INSERT INTO weapons VALUES(?,?,?)")?;
    for (id, (kind, scale)) in &data.weapons {
        weapon.execute(params![id, kind, scale])?;
    }
    for (side, list) in [("right", &data.right), ("left", &data.left)] {
        for (grip, m) in list {
            let [x, y, z] = m.offset;
            let [p, a, r] = m.rotation;
            db.execute(
                "INSERT INTO weapon_mounts VALUES(?,?,?,?,?,?,?,?,?)",
                params![side, grip, m.bone, x, y, z, p, a, r],
            )?;
        }
    }
    Ok(())
}
pub(crate) fn character(db: &Connection) -> Sql<Option<CharacterData>> {
    let profiles: BTreeMap<_, _> = db
        .prepare("SELECT * FROM character_profiles")?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                Dimensions {
                    name: r.get(1)?,
                    radius: r.get(2)?,
                    half: r.get(3)?,
                },
            ))
        })?
        .collect::<Sql<_>>()?;
    if profiles.is_empty() {
        return Ok(None);
    }
    let weapons = db
        .prepare("SELECT * FROM weapons")?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<Sql<_>>()?;
    let mounts = |side: &str| -> Sql<BTreeMap<u8, Mount>> {
        db.prepare("SELECT * FROM weapon_mounts WHERE side=?")?
            .query_map([side], |r| {
                Ok((
                    r.get(1)?,
                    Mount {
                        bone: r.get(2)?,
                        offset: [r.get(3)?, r.get(4)?, r.get(5)?],
                        rotation: [r.get(6)?, r.get(7)?, r.get(8)?],
                    },
                ))
            })?
            .collect()
    };
    Ok(Some(CharacterData {
        profiles,
        weapons,
        left: mounts("left")?,
        right: mounts("right")?,
    }))
}
pub(crate) fn write_hair(db: &Connection, table: &BTreeMap<String, Value>) -> io::Result<()> {
    sql(db.execute("DELETE FROM hair_locations", []))?;
    let mut stmt = sql(db.prepare("INSERT INTO hair_locations VALUES(?,?,?,?,?,?,?,?)"))?;
    for (model, v) in table {
        let transforms: Vec<([f64; 3], [u32; 3])> = serde_json::from_value(v.clone())?;
        for (i, ([x, y, z], [a, b, c])) in transforms.into_iter().enumerate() {
            sql(stmt.execute(params![model, i as i64, x, y, z, a, b, c]))?;
        }
    }
    Ok(())
}
pub(crate) fn hair(
    root: &Path,
    model: &str,
    style: usize,
) -> io::Result<Option<([f32; 3], [f32; 3])>> {
    if !root.join(MANIFEST).exists() {
        return Ok(None);
    }
    sql(registry::open(root)?
        .query_row(
            "SELECT x,y,z,pitch,yaw,roll FROM hair_locations WHERE model=? AND style=?",
            params![model, style as i64],
            |r| {
                Ok((
                    [r.get(0)?, r.get(1)?, r.get(2)?],
                    [r.get(3)?, r.get(4)?, r.get(5)?],
                ))
            },
        )
        .optional())
}
pub(crate) fn write_cloth(
    db: &Connection,
    cloth: &BTreeMap<String, cloth::Cloth>,
) -> io::Result<()> {
    sql(db.execute("DELETE FROM cloth", []))?;
    let mut stmt = sql(db.prepare("INSERT INTO cloth VALUES(?,?)"))?;
    for (name, c) in cloth {
        sql(stmt.execute(params![
            name,
            zstd::bulk::compress(&serde_json::to_vec(c)?, 1)?
        ]))?;
    }
    Ok(())
}
pub(crate) fn fabric(db: &Connection, name: &str) -> io::Result<cloth::Cloth> {
    let data: Vec<u8> = sql(db
        .query_row("SELECT body FROM cloth WHERE name=?", [name], |r| r.get(0))
        .optional())?
    .ok_or_else(|| invalid("Нет ткани UIX"))?;
    Ok(serde_json::from_slice(&zstd::bulk::decompress(
        &data,
        16 << 20,
    )?)?)
}
