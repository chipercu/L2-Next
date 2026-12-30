//! Resolve indirect launches against project overrides at open time.
//! The four Salvation packages contain one hop only. Never recurse through inputs.
use super::*;
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS project_skill_launches(
 path TEXT COLLATE NOCASE REFERENCES project_effects(path) ON DELETE CASCADE,
 pos INTEGER NOT NULL, origin TEXT NOT NULL COLLATE NOCASE, reference INTEGER NOT NULL,
 enabled INTEGER NOT NULL, delay REAL NOT NULL, scale REAL NOT NULL,
 x REAL NOT NULL,y REAL NOT NULL,z REAL NOT NULL, PRIMARY KEY(path,pos)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS project_skill_role_swaps(
 path TEXT COLLATE NOCASE PRIMARY KEY REFERENCES project_effects(path) ON DELETE CASCADE) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS project_skill_visuals(
 path TEXT COLLATE NOCASE, pos INTEGER, pitch REAL, yaw REAL, roll REAL,
 lit INTEGER, red REAL, green REAL, blue REAL, strength REAL, radius REAL, duration REAL, shape INTEGER,
 PRIMARY KEY(path,pos), FOREIGN KEY(path,pos) REFERENCES project_skill_launches(path,pos) ON DELETE CASCADE) WITHOUT ROWID;";

#[derive(Deserialize)]
struct Setting {
    origin: String,
    reference: i64,
    enabled: bool,
    delay: f32,
    scale: f32,
    offset: [f32; 3],
    rotation: Option<[f32; 3]>,
    #[serde(rename = "lightOverride")]
    light: Option<Light>,
}
#[derive(Deserialize)]
struct Light {
    enabled: bool,
    rgba: [f32; 4],
    duration: f32,
    radius: f32,
    effect: u8,
}
impl Light {
    fn valid(&self) -> bool {
        self.rgba.iter().all(|c| (0.0..=8.0).contains(c))
            && (0.01..=10000.).contains(&self.radius)
            && (0.0..=600.).contains(&self.duration)
            && matches!(self.effect, 12 | 17)
    }
}
fn scale_factor(raw: Option<f32>) -> f32 {
    // The observed range of ordinary signed multipliers ends at 20.
    // Larger outliers (200..25000) stay available for explicit selection.
    raw.map(f32::abs)
        .filter(|n| (0.001..=20.).contains(n))
        .unwrap_or(1.)
}
pub(super) fn save(db: &Connection, path: &str, doc: &Value, count: usize) -> io::Result<()> {
    let Some(values) = doc.get("links") else {
        return Ok(());
    };
    let settings: Vec<Setting> = serde_json::from_value(values.clone())?;
    if settings.len() + count > 128 {
        return Err(invalid("Не более 128 эмиттеров"));
    }
    sql(db.execute("DELETE FROM project_skill_role_swaps WHERE path=?", [path]))?;
    if doc["swapRoles"] == true && !settings.is_empty() {
        sql(db.execute(
            "INSERT INTO project_skill_role_swaps(path) VALUES(?)",
            [path],
        ))?;
    }
    sql(db.execute("DELETE FROM project_skill_launches WHERE path=?", [path]))?;
    for (i, s) in settings.into_iter().enumerate() {
        if !(0.0..=600.).contains(&s.delay)
            || !(0.001..=25000.).contains(&s.scale)
            || s.rotation
                .is_some_and(|angles| angles.iter().any(|n| !(-360.0..=360.).contains(n)))
            || s.light.as_ref().is_some_and(|l| !l.valid())
            || s.offset.iter().any(|v| !v.is_finite() || v.abs() > 1e6)
        {
            return Err(invalid("Проверьте параметры дочернего эффекта"));
        }
        let [x, y, z] = s.offset;
        let inserted=sql(db.execute("INSERT INTO project_skill_launches SELECT ?,?,effect,reference,?,?,?,?,?,? FROM emitters
 WHERE effect=? AND reference=? AND kind='L2EffectEmitter'",
 params![path,i as i64,s.enabled,s.delay,s.scale,x,y,z,s.origin,s.reference]))?;
        if inserted != 1 {
            return Err(invalid("Исходный запуск умения не найден"));
        }
        if s.rotation.is_some() || s.light.is_some() {
            let rot = |j: usize| s.rotation.map(|a| a[j]);
            let l = s.light.as_ref();
            let channel = |j: usize| l.map(|v| v.rgba[j]);
            sql(db.execute(
                "INSERT INTO project_skill_visuals VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    path,
                    i as i64,
                    rot(0),
                    rot(1),
                    rot(2),
                    l.map(|v| v.enabled),
                    channel(0),
                    channel(1),
                    channel(2),
                    channel(3),
                    l.map(|v| v.radius),
                    l.map(|v| v.duration),
                    l.map(|v| v.effect)
                ],
            ))?;
        }
    }
    Ok(())
}

fn load_command(db: &Connection, doc: &mut Value, key: &str) -> io::Result<()> {
    let mut stmt = sql(db.prepare_cached("SELECT parameters FROM skill_commands WHERE effect=?"))?;
    if let Some(row) = sql(stmt.query([key]))?.next().map_err(io::Error::other)? {
        doc["commands"][key] = serde_json::from_str(&sql(row.get::<_, String>(0))?)?;
    }
    Ok(())
}
// Child definitions are shared even if a skill launches the same effect several times.
pub(super) fn attach(db: &Connection, doc: &mut Value) -> io::Result<()> {
    let mut links = vec![];
    let mut definitions = BTreeMap::new();
    let mut charge_hands = Vec::new();
    let mut projectiles = BTreeMap::new();
    if has(db, "skill_phase_entries")? {
        let path = text(doc, "path");
        let mut flight =
            sql(db.prepare("SELECT speed,acceleration FROM projectile_parameters WHERE effect=?"))?;
        let mut stmt = sql(db.prepare(
            "SELECT e.effect,e.reference,e.name,e.child,e.simple,e.bone,e.scale,p.parameters,
 o.enabled,o.delay,o.scale,o.x,o.y,o.z, v.pitch,v.yaw,v.roll,v.lit,v.red,v.green,v.blue,v.strength,v.radius,v.duration,v.shape
 FROM (SELECT effect AS origin,reference,pos FROM skill_phase_entries
 WHERE relation='local' AND effect=?1 AND NOT EXISTS(SELECT 1 FROM project_skill_launches WHERE path=?1)
 UNION ALL SELECT origin,reference,pos FROM project_skill_launches WHERE path=?1) l
 JOIN emitters e ON e.effect=l.origin AND e.reference=l.reference
 JOIN skill_emitter_parameters p ON p.effect=e.effect AND p.reference=e.reference
 LEFT JOIN project_skill_launches o ON o.path=?1 AND o.pos=l.pos
 LEFT JOIN project_skill_visuals v ON v.path=o.path AND v.pos=o.pos
 ORDER BY l.pos LIMIT 129",
        ))?;
        let mut rows = sql(stmt.query([path]))?;
        while let Some(r) = sql(rows.next())? {
            if links.len() >= 128 {
                return Err(invalid("Слишком много дочерних эффектов"));
            }
            let child = sql(r.get::<_, Option<String>>(3))?.unwrap_or_default();
            let simple: Option<String> = sql(r.get(4))?;
            let p: Value = serde_json::from_str(&sql(r.get::<_, String>(7))?)?;
            let mut forms = Vec::new();
            let mut charge_paths = Vec::new();
            if matches!(p["EtcEffect"].as_i64(), Some(2 | 3))
                && p["EtcEffectInfo"].is_number()
                && has(db, "charge_effects")?
            {
                if charge_hands.is_empty() {
                    let mut hands = sql(
                        db.prepare("SELECT hand,weapon,lh,rh FROM charge_hands ORDER BY hand")
                    )?;
                    let mut h = sql(hands.query([]))?;
                    while let Some(row) = sql(h.next())? {
                        charge_hands.push(json!({"hand":sql(row.get::<_,i32>(0))?,"name":sql(row.get::<_,String>(1))?,"left":sql(row.get::<_,i8>(2))?,"right":sql(row.get::<_,i8>(3))?}));
                    }
                }
                let mut q=sql(db.prepare_cached("SELECT form,path,simple FROM charge_effects WHERE kind=? AND grade=? ORDER BY form DESC"))?;
                let mut choices = sql(q.query(params![
                    p["EtcEffect"].as_i64(),
                    p["EtcEffectInfo"].as_i64()
                ]))?;
                while let Some(row) = sql(choices.next())? {
                    let path = sql(row.get::<_, String>(1))?;
                    let reduced = sql(row.get::<_, Option<String>>(2))?;
                    forms.push(
                        json!({"form":sql(row.get::<_,i8>(0))?,"path":path,"simple":reduced}),
                    );
                    charge_paths.push(path);
                    charge_paths.extend(reduced);
                }
            }
            for key in std::iter::once(&child)
                .chain(simple.iter())
                .chain(charge_paths.iter())
            {
                if !key.is_empty() && !definitions.contains_key(key) {
                    load_command(db, doc, key)?;
                    let exists=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM effects WHERE path=?1) AND NOT EXISTS(SELECT 1 FROM project_effects WHERE path=?1 AND removed)",[key],|r|r.get::<_,bool>(0)))?;
                    let layers = if exists {
                        if let Some(row) = sql(flight.query([key]))?
                            .next()
                            .map_err(|_| invalid("Projectile query"))?
                        {
                            projectiles.insert(key.clone(),json!({"speed":sql(row.get::<_,f32>(0))?,"acceleration":sql(row.get::<_,f32>(1))?}));
                        }
                        Some(layers(db, key, false)?)
                    } else {
                        None
                    };
                    definitions.insert(key.clone(), layers);
                }
            }
            let scale: Option<f32> = sql(r.get(6))?;
            let enabled: Option<bool> = sql(r.get(8))?;
            let offset = if enabled.is_some() {
                json!([
                    sql(r.get::<_, f32>(11))?,
                    sql(r.get::<_, f32>(12))?,
                    sql(r.get::<_, f32>(13))?
                ])
            } else {
                p["offset"].clone()
            };
            let rotation = if let Some(pitch) = sql(r.get::<_, Option<f32>>(14))? {
                json!([pitch, sql(r.get::<_, f32>(15))?, sql(r.get::<_, f32>(16))?])
            } else {
                Value::Null
            };
            let light = if let Some(lit) = sql(r.get::<_, Option<bool>>(17))? {
                let f = |i: usize| sql(r.get::<_, f32>(i));
                json!({"enabled":lit,"rgba":[f(18)?,f(19)?,f(20)?,f(21)?],"radius":f(22)?,"duration":f(23)?,"effect":sql(r.get::<_,u8>(24))?})
            } else {
                Value::Null
            };
            let npc = if p["bEffectPawnIsNpc"] == true && has(db, "npc_groups")? {
                cast::npc::resolve(db, &p)?
            } else {
                Value::Null
            };
            links.push(json!({"npc":npc,"rotation":rotation,"lightOverride":light,"origin":sql(r.get::<_,String>(0))?,"reference":sql(r.get::<_,i64>(1))?,"name":sql(r.get::<_,String>(2))?,
 "charges":forms,"child":child,"simple":simple,"bone":sql(r.get::<_,Option<String>>(5))?,"rawScale":scale,"params":p,
 "enabled":enabled.unwrap_or(true),"delay":sql(r.get::<_,Option<f32>>(9))?.unwrap_or_else(||p["SpawnDelay"].as_f64().unwrap_or_default().max(0.) as f32),
 "scale":sql(r.get::<_,Option<f32>>(10))?.unwrap_or_else(||scale_factor(scale)),"offset":offset}));
        }
        if let Some(others) = doc["others"].as_array_mut() {
            others.retain(|o| {
                o["kind"] != "L2EffectEmitter" || !links.iter().any(|l| l["name"] == o["name"])
            });
        }
    }
    if !links.is_empty() {
        load_command(db, doc, text(&links[0], "origin"))?;
        let swapped = sql(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_skill_role_swaps WHERE path=?)",
            [text(doc, "path")],
            |r| r.get::<_, bool>(0),
        ))?;
        doc["swapRoles"] = json!(swapped);
    }
    doc["chargeHands"] = Value::Array(charge_hands);
    doc["links"] = Value::Array(links);
    doc["projectiles"] = serde_json::to_value(projectiles)?;
    doc["children"] = serde_json::to_value(definitions)?;
    Ok(())
}
