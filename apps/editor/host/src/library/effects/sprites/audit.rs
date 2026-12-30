//! Collect explicit client properties independently of the editor's emitter filter.
use super::*;
use std::collections::BTreeMap;

fn tags(bytes: &[u8], p: &Package, stem: &str) -> Parse<Value> {
    let mut out = json!({});
    let rest = properties(bytes, p, |key, t| {
        let mut reader = Reader::new(t.data);
        let v = match t.ty {
            1 if t.data.len() == 1 => json!(t.data[0]),
            2 if t.data.len() == 4 => json!(reader.word()? as i32),
            3 => json!(t.flag),
            4 if t.data.len() == 4 => json!(number(t.data)?),
            5 => {
                let id = reader.compact()?;
                if id == 0 {
                    Value::Null
                } else {
                    json!(p.path(stem, id)?)
                }
            }
            6 => json!(p.names.get(reader.compact()? as usize).ok_or("name")?),
            9 if key.ends_with("Action") => {
                let n = reader.compact()?;
                if !(0..=128).contains(&n) {
                    return Err("action count");
                }
                let mut links = vec![];
                for _ in 0..n {
                    links.push(reader.compact()?);
                }
                if reader.remaining() != 0 {
                    return Err("action tail");
                }
                json!(links)
            }
            _ => json!({"type":t.ty,"bytes":t.data.len()}),
        };
        out[key] = v;
        Ok(())
    })?;
    if !rest.is_empty() {
        return Err("property tail");
    }
    Ok(out)
}

#[test]
#[ignore = "requires the Salvation client and matching project effect and DAT indexes"]
fn salvation_skill_audit() {
    let client =
        std::path::PathBuf::from(std::env::var_os("L2_CLIENT_ROOT").unwrap()).join("System-ru");
    let mut classes = BTreeMap::new();
    let mut skills = BTreeMap::new();
    let mut launches = BTreeMap::new();
    let mut objects = BTreeMap::new();
    let mut enums = BTreeMap::new();
    let mut digests = BTreeMap::new();
    for stem in [
        "Engine",
        "CameraEffectInfo",
        "LineageEffect",
        "LineageEffect2",
        "LineageEffect_Br",
        "LineageSkillEffect",
    ] {
        let data = read_limited(&client.join(format!("{stem}.u")), 512 << 20).unwrap();
        let p = package::parse(&data).unwrap();
        digests.insert(stem, blake3::hash(&data).to_hex().to_string());
        let mut owners = BTreeSet::new();
        for e in &p.exports {
            if e.class != 0
                && e.object.outer > 0
                && p.path(stem, e.class).unwrap().ends_with("Emitter")
            {
                owners.insert(e.object.outer);
            }
        }
        for (i, e) in p.exports.iter().enumerate() {
            let id = i as i32 + 1;
            let kind = if e.class == 0 { e.base } else { e.class };
            if kind == 0 {
                continue;
            }
            let parent = p.path(stem, kind).unwrap();
            if stem == "Engine" {
                let name = &p.names[e.object.name];
                if parent == "Core.Enum"
                    && matches!(name.as_str(), "EtcEffectType" | "EtcEffectParam")
                {
                    let bytes = &data[e.offset as usize..][..e.size as usize];
                    let mut r = Reader::new(bytes);
                    assert_eq!([r.compact().unwrap(), r.compact().unwrap()], [0, 0]);
                    r.compact().unwrap();
                    let size = r.compact().unwrap();
                    assert!((1..=256).contains(&size));
                    let entries = (0..size)
                        .map(|_| p.names[r.compact().unwrap() as usize].clone())
                        .collect::<Vec<_>>();
                    assert_eq!(r.remaining(), 0);
                    enums.insert(name.clone(), entries);
                }
                continue;
            }
            if e.class == 0 {
                let path = p.path(stem, id).unwrap();
                let mut class = json!({"base":parent,"path":path,"ref":id});
                if !owners.contains(&id)
                    && matches!(
                        parent.as_str(),
                        "Engine.NSkillProjectile" | "Engine.Emitter"
                    )
                {
                    let raw = &data[e.offset as usize..][..e.size as usize];
                    class["defaults"] = class_properties(raw, &format!("{stem}.u"))
                        .and_then(|props| tags(props, &p, stem).ok())
                        .unwrap_or(Value::Null);
                }
                classes.insert(path.to_ascii_lowercase(), class);
            }
            if stem != "LineageSkillEffect" {
                continue;
            }
            objects.insert(id, json!([p.names[e.object.name], parent, e.object.outer]));
            let raw = &data[e.offset as usize..][..e.size as usize];
            if e.class == 0 && parent == "Engine.L2SkillEffect" {
                let start = (88..=92)
                    .find(|&k| raw.get(k - 8..k) == Some(&[3, 8, 12, 10, 135, 9, 1, 11]))
                    .unwrap_or_else(|| panic!("skill {id}"));
                let props = tags(&raw[start..], &p, stem)
                    .unwrap_or_else(|reason| panic!("skill {id}: {reason}"));
                skills.insert(id, props);
            } else if parent == "Engine.L2EffectEmitter" {
                let props =
                    tags(raw, &p, stem).unwrap_or_else(|reason| panic!("launch {id}: {reason}"));
                launches.insert(id, props);
            }
        }
    }
    println!(
        "{} skill classes, {} launch objects",
        skills.len(),
        launches.len()
    );
    assert_eq!(skills.len(), 4686);
    assert_eq!(launches.len(), 12753);
    assert_eq!(enums.len(), 2);
    let mut hash = blake3::Hasher::new();
    for file in [
        "L2GameDataName.dat",
        "Skillgrp.dat",
        "SkillName-ru.dat",
        "AnimationCombo.dat",
        "PawnAnimData.dat",
    ] {
        let data = read_limited(&client.join(file), 64 << 20).unwrap();
        hash.update(&(data.len() as u64).to_le_bytes());
        hash.update(&data);
    }
    digests.insert("skill_dat_source", hash.finalize().to_hex().to_string());
    let db = Connection::open_in_memory().unwrap();
    let project = format!(
        "file:{}/../../../content/project.sqlite?mode=ro",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    );
    db.execute("ATTACH DATABASE ? AS project", [project])
        .unwrap();
    db.execute_batch("BEGIN;CREATE TABLE sources(name TEXT PRIMARY KEY,digest TEXT);")
        .unwrap();
    for (name, digest) in &digests {
        if name.starts_with("Lineage") {
            let current: String = db
                .query_row(
                    "SELECT digest FROM project.effect_packages WHERE file=?",
                    [format!("{name}.u")],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(&current, digest, "stale {name} index");
        } else if *name == "skill_dat_source" {
            let current: String = db
                .query_row("SELECT digest FROM project.skill_dat_source", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(&current, digest, "stale DAT index");
        }
        db.execute("INSERT INTO sources VALUES(?,?)", params![name, digest])
            .unwrap();
    }
    let load = |sql: &str, data: String| {
        db.execute(sql, [data]).unwrap();
    };
    load(
        "CREATE TABLE classes AS SELECT value->>'ref' ref,value->>'path' path,value->>'base' base,value->'defaults' props FROM json_each(?)",
        serde_json::to_string(&classes).unwrap(),
    );
    load(
        "CREATE TABLE skills AS SELECT CAST(key AS INTEGER) ref,value properties FROM json_each(?)",
        serde_json::to_string(&skills).unwrap(),
    );
    load(
        "CREATE TABLE raw_launches AS SELECT CAST(key AS INTEGER) ref,value properties FROM json_each(?)",
        serde_json::to_string(&launches).unwrap(),
    );
    load(
        "CREATE TABLE objects AS SELECT CAST(key AS INTEGER) ref,value->>0 name,value->>2 owner FROM json_each(?)",
        serde_json::to_string(&objects).unwrap(),
    );
    load(
        "CREATE TABLE enums AS SELECT e.key name, i.key code, i.value label FROM json_each(?) e,json_each(e.value) i",
        serde_json::to_string(&enums).unwrap(),
    );
    db.execute_batch("CREATE UNIQUE INDEX class_index ON classes(path COLLATE NOCASE);CREATE UNIQUE INDEX object_index ON objects(ref);").unwrap();
    db.execute_batch(include_str!("audit.sql")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM scenarios WHERE indexed"), 4667);
    assert_eq!(
        count("SELECT count(*) FROM launches WHERE phase IS NOT NULL"),
        12753
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM launches WHERE child IS NOT explicit_properties->>'EffectClass' OR simple IS NOT explicit_properties->>'SimpleEffectClass'"
        ),
        0
    );
    assert_eq!(
        count("SELECT count(*) FROM launches WHERE kind='missing_export'"),
        0
    );
    assert_eq!(count("SELECT count(*) FROM cameras WHERE base IS NULL"), 0);
    assert_eq!(
        count("SELECT count(*) FROM phase_entries WHERE relation='unknown'"),
        0
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM phase_entries e JOIN launches l USING(ref) WHERE e.relation='local' AND l.phase<>e.phase"
        ),
        0
    );
    assert_eq!(
        count("SELECT count(DISTINCT ref) FROM phase_entries WHERE relation='local'"),
        12753
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM launches WHERE spawn_target IS NOT coalesce(explicit_properties->>'bSpawnOnTarget',1) OR relative IS NOT coalesce(explicit_properties->>'bRelativeToCylinder',1)"
        ),
        0
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM launches WHERE special IS NULL AND explicit_properties->>'EtcEffect' IS NOT NULL"
        ),
        0
    );
    assert_eq!(count("SELECT count(*) FROM special_commands"), 193);
    assert_eq!(count("SELECT count(*) FROM phase_exceptions"), 16);
    assert_eq!(count("SELECT count(*) FROM coverage"), 4686);
    assert_eq!(count("SELECT count(*) FROM multi_target_candidates"), 1574);
    assert_eq!(
        count("SELECT count(*) FROM project.skill_phase_entries"),
        12769
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM phase_entries e LEFT JOIN project.skill_phase_entries p ON p.effect=e.skill AND p.phase=e.phase AND p.slot=e.position WHERE p.reference IS NOT e.ref OR p.relation IS NOT e.relation"
        ),
        0
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM launches WHERE child IS NOT NULL AND NOT indexed_child OR simple IS NOT NULL AND NOT indexed_simple"
        ),
        0
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM cameras c JOIN project.skill_commands k ON k.effect=c.skill WHERE json_extract(k.parameters,'$.'||c.field||'.settings.EarthQuakeInfos[0].MaintainTimeInSec')>0"
        ),
        238
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM launches WHERE imported->>'EffectPawnClassID' IS NOT coalesce(pawn_id,-1) OR imported->>'SequenceName' IS NOT pawn_sequence OR imported->>'EtcEffect' IS NOT explicit_properties->>'EtcEffect' OR imported->>'EtcEffectInfo' IS NOT explicit_properties->>'EtcEffectInfo'"
        ),
        0
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM launches l JOIN project.skill_commands k ON k.effect=l.child WHERE l.kind='quake' AND k.parameters->>'ShakeTime'>0"
        ),
        32
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM launches l JOIN project.projectile_parameters p ON p.effect=l.child WHERE l.kind='projectile' AND p.speed=1500 AND p.acceleration=3000"
        ),
        30
    );
    db.execute_batch("COMMIT; DETACH DATABASE project;")
        .unwrap();
    if let Ok(path) = std::env::var("L2_SKILL_AUDIT") {
        // SQLite refuses to overwrite a nonempty destination.
        db.execute("VACUUM INTO ?", [path]).unwrap();
    }
}
