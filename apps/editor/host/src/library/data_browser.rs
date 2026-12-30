//! A fixed list of read-only projections. Input only supplies bound values.
use super::*;
use registry::sql;
use rusqlite::{functions::FunctionFlags, types::ValueRef};
use serde_json::{Value, json};
const DEFAULT_LIMIT: i64 = 64;

// Resolve all SQL identifiers against the projection, even when the query is empty.
fn column<'a>(names: &[&'a str], value: &Value) -> io::Result<&'a str> {
    match value.as_str().unwrap_or("") {
        "" => Ok(""),
        name => names
            .iter()
            .copied()
            .find(|&c| c == name)
            .ok_or_else(|| invalid("Unknown column")),
    }
}
pub(crate) fn rows(root: &Path, q: &Value) -> io::Result<Vec<u8>> {
    let key = q["table"]
        .as_str()
        .ok_or_else(|| invalid("Missing table"))?;
    let (table, columns, order) = match key {
        "assets" => (
            "assets",
            "name,kind,id,path,source,modified,bytes",
            "name COLLATE NOCASE,id",
        ),
        "dependencies" => ("dependencies", "id,target,kind", "id,kind,target"),
        "mesh_slots" => (
            "mesh_slots",
            "id,slot,file,object,reference,resolved",
            "id,pos",
        ),
        "item_names" => ("item_names", "id,name", "id"),
        "client_equipment" => ("client_equipment", "id,icon,hand,hide_mask,profiles", "id"),
        "client_equipment_refs" => (
            "client_equipment_refs",
            "item,kind,variant,pos,ref,count",
            "item,kind,variant,pos",
        ),
        "config_values" => ("config_values", "file,section,key,value,line", "file,line"),
        "character_profiles" => ("character_profiles", "id,name,radius,half_height", "id"),
        "weapons" => ("weapons", "id,grip,scale", "id"),
        "hair_locations" => (
            "hair_locations",
            "model,style,x,y,z,pitch,yaw,roll",
            "model,style",
        ),
        "weapon_mounts" => (
            "weapon_mounts",
            "side,grip,bone,x,y,z,pitch,yaw,roll",
            "side,grip",
        ),
        "effects" => ("effects", "path,package,reference,base", "path"),
        "emitters" => (
            "emitters",
            "effect,name,kind,texture,mesh,child,simple,bone,max_particles,rate,opacity,fade_in,fade_out,scale,issue",
            "effect,reference",
        ),
        "effect_assets" => (
            "effect_assets",
            "effect,reference,object,kind,id",
            "effect,reference,kind,id",
        ),
        "clip_notifications" => (
            "clip_notifications",
            "animation,kind,time,effect,bone,package,tag,attach,x,y,z,pitch,yaw,roll,draw_scale,effect_scale,clip,reference",
            "animation,clip,pos",
        ),
        _ => return Err(invalid("Unknown data view")),
    };
    let names: Vec<_> = columns.split(',').collect();
    let field = column(&names, &q["field"])?;
    let sort = column(&names, &q["sort"])?;
    let limit = match q["limit"].as_i64() {
        Some(n @ (32 | 64 | 128)) => n,
        _ => DEFAULT_LIMIT,
    };
    let offset = q["offset"]
        .as_u64()
        .unwrap_or_default()
        .min(i32::MAX as u64) as i64;
    let text = q["query"].as_str().unwrap_or("").trim().to_lowercase();
    let link = q["link"].as_str().unwrap_or("");
    if text.len() > 1024 || link.len() > 1024 {
        return Err(invalid("Search term too long"));
    }
    if !root.join(MANIFEST).try_exists()? {
        return Ok(serde_json::to_vec(
            &json!({"columns":names,"rows":[],"total":0,"offset":0}),
        )?);
    }
    let mut db = registry::open(root)?;
    if !text.is_ascii() {
        // SQLite lower() only folds ASCII. Handle mixed-case Cyrillic item names too.
        sql(db.create_scalar_function(
            "fold_text",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(ctx.get::<String>(0)?.to_lowercase()),
        ))?;
    }
    let tx = sql(db.transaction())?;
    let mut conds = Vec::new();
    let mut binds = Vec::<&str>::new();
    if !link.is_empty() {
        conds.push(
            match key {
                "emitters" | "effect_assets" | "clip_notifications" => "effect=?1 COLLATE NOCASE",
                "dependencies" => "(id=?1 OR target=?1)",
                "client_equipment_refs" => "item=?1",
                "assets" | "mesh_slots" | "item_names" | "client_equipment" | "weapons" => "id=?1",
                _ => return Err(invalid("Invalid link target")),
            }
            .to_string(),
        );
        binds.push(link);
    }
    if !text.is_empty() {
        let search = if field.is_empty() {
            names
                .iter()
                .map(|c| format!("coalesce({c},'')"))
                .collect::<Vec<_>>()
                .join("||' '||")
        } else {
            format!("CAST({field} AS TEXT)")
        };
        let fold = if text.is_ascii() {
            "lower"
        } else {
            "fold_text"
        };
        binds.push(&text);
        conds.push(format!(
            "instr({fold}(coalesce({search},'')),?{})>0",
            binds.len()
        ));
    }
    let filter = if conds.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conds.join(" AND "))
    };
    let order = if sort.is_empty() {
        order.to_owned()
    } else {
        let dir = if q["desc"] == true { "DESC" } else { "ASC" };
        format!("{sort} COLLATE NOCASE {dir},{order}")
    };
    let total: i64 = sql(tx.query_row(
        &format!("SELECT count(*) FROM {table}{filter}"),
        rusqlite::params_from_iter(binds.iter()),
        |r| r.get(0),
    ))?;
    let offset = offset.min((total - 1).max(0) / limit * limit);
    // Only validated identifiers and bounded integers are interpolated.
    let mut stmt = sql(tx.prepare(&format!(
        "SELECT {columns} FROM {table}{filter} ORDER BY {order} LIMIT {limit} OFFSET {offset}"
    )))?;
    let mut cursor = sql(stmt.query(rusqlite::params_from_iter(binds.iter())))?;
    let mut rows = vec![];
    while let Some(r) = sql(cursor.next())? {
        let mut cells = vec![];
        for j in 0..names.len() {
            cells.push(match sql(r.get_ref(j))? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(i) => json!(i),
                ValueRef::Real(v) => json!(v),
                ValueRef::Text(v) => json!(String::from_utf8_lossy(v)),
                ValueRef::Blob(v) => json!(format!("{} bytes", v.len())),
            });
        }
        rows.push(cells)
    }
    Ok(serde_json::to_vec(
        &json!({"columns":names,"rows":rows,"total":total,"offset":offset}),
    )?)
}
#[test]
fn rejects_sql_input_and_keeps_duplicate_ini_keys() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!("l2-data-{}", std::process::id()));
    fs::create_dir(&root)?;
    let root = root.canonicalize()?;
    assert!(rows(&root, &json!({"table":"assets; DROP TABLE project"})).is_err());
    registry::update(&root, |db| {
        sql(db.execute_batch("INSERT INTO config_files VALUES('test','utf8','');INSERT INTO config_values VALUES ('test',1,'A','Key','x'),('test',2,'A','Key','y');"))
    })?;
    let view: Value = serde_json::from_slice(&rows(
        &root,
        &json!({"table":"config_values","query":"key"}),
    )?)?;
    assert_eq!(view["rows"].as_array().unwrap().len(), 2);
    for key in ["field", "sort"] {
        assert!(
            rows(
                &root,
                &json!({"table":"item_names",(key):"id; DROP TABLE project"})
            )
            .is_err()
        );
    }
    registry::update(&root, |db| {
        sql(db.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<141) INSERT INTO item_names SELECT i,'Короткий Меч' FROM n;"))
    })?;
    let get = |q: Value| -> io::Result<Value> { Ok(serde_json::from_slice(&rows(&root, &q)?)?) };
    let sorted = get(
        json!({"table":"item_names","field":"name","query":"мЕч","sort":"id","desc":true,"offset":32,"limit":32}),
    )?;
    assert_eq!(sorted["total"], 141);
    assert_eq!(sorted["rows"][0][0], 109);
    assert_eq!(sorted["rows"].as_array().unwrap().len(), 32);
    assert_eq!(
        get(json!({"table":"item_names","offset":99999}))?["offset"],
        128
    );
    assert_eq!(
        get(json!({"table":"item_names","link":"7","query":"меч"}))?["total"],
        1
    );
    for table in [
        "assets",
        "dependencies",
        "mesh_slots",
        "effects",
        "emitters",
        "effect_assets",
        "clip_notifications",
        "item_names",
        "client_equipment",
        "client_equipment_refs",
        "character_profiles",
        "weapons",
        "weapon_mounts",
        "hair_locations",
        "config_values",
    ] {
        let first = get(json!({"table":table}))?;
        for name in first["columns"].as_array().unwrap() {
            get(json!({"table":table,"query":"x","sort":name,"field":name}))?;
        }
    }
    fs::remove_dir_all(root)
}
