//! Client-only skill catalogue. The effect token is a name reference, not a skill ID.
use super::*;
mod charges;
pub(super) mod labels;
pub(super) mod npc;
use std::collections::BTreeMap;

const TABLES:&str="CREATE TABLE IF NOT EXISTS skill_dat_source(id INTEGER PRIMARY KEY CHECK(id=1), digest TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS skill_variants(
 row_no INTEGER PRIMARY KEY,skill_id INTEGER NOT NULL,level INTEGER NOT NULL,sublevel INTEGER NOT NULL,
 effect TEXT COLLATE NOCASE NOT NULL,range_cm INTEGER NOT NULL,cast_time REAL NOT NULL,recovery REAL NOT NULL,cast_style INTEGER NOT NULL);
 CREATE INDEX IF NOT EXISTS skill_variant_path ON skill_variants(effect,skill_id,level);
 CREATE TABLE IF NOT EXISTS skill_choices(
 row_no INTEGER REFERENCES skill_variants ON DELETE CASCADE,choice INTEGER,code TEXT COLLATE NOCASE NOT NULL,
 PRIMARY KEY(row_no,choice)) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS animation_combos(code TEXT COLLATE NOCASE PRIMARY KEY,first TEXT,second TEXT,third TEXT,loop_slot INTEGER);
 CREATE TABLE IF NOT EXISTS pawn_animations(profile TEXT COLLATE NOCASE,slot INTEGER,weapon INTEGER,clip TEXT,
 PRIMARY KEY(profile,slot,weapon,clip)) WITHOUT ROWID;";

struct Data<'a>(&'a [u8]);
impl<'a> Data<'a> {
    fn take(&mut self, len: usize) -> io::Result<&'a [u8]> {
        let (v, b) = self
            .0
            .split_at_checked(len)
            .ok_or_else(|| invalid("Truncated skill DAT"))?;
        self.0 = b;
        Ok(v)
    }
    fn int(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn name<'b>(&mut self, names: &'b [String]) -> io::Result<&'b str> {
        names
            .get(self.int()? as usize)
            .map(String::as_str)
            .ok_or_else(|| invalid("Bad skill name index"))
    }
    fn len(&mut self) -> io::Result<usize> {
        let mut r = Reader::new(self.0);
        let n = r.compact().map_err(invalid)?;
        if !(0..=100000).contains(&n) {
            return Err(invalid("Bad combo size"));
        }
        self.take(self.0.len() - r.remaining())?;
        Ok(n as usize)
    }
    fn alias(&mut self) -> io::Result<String> {
        let n = self.len()?;
        let bytes = self.take(n)?;
        if !bytes.is_ascii() {
            return Err(invalid("Invalid combo alias"));
        }
        Ok(std::str::from_utf8(bytes)
            .unwrap()
            .trim_end_matches('\0')
            .to_owned())
    }
    fn end(self) -> io::Result<()> {
        if self.0 == b"\x0cSafePackage\0" {
            Ok(())
        } else {
            Err(invalid("Unexpected skill table trailer"))
        }
    }
}

fn skills(
    db: &Connection,
    mut b: Data,
    names: &[String],
    labels: &labels::Labels,
) -> io::Result<()> {
    let mut variants = sql(db.prepare("INSERT INTO skill_variants VALUES(?,?,?,?,?,?,?,?,?)"))?;
    let mut display = sql(db.prepare("INSERT INTO skill_display VALUES(?,?,?,?,?,?,?,?,?)"))?;
    let mut choices = sql(db.prepare("INSERT INTO skill_choices VALUES(?,?,?)"))?;
    for row in 0..b.int()? {
        let h = b.take(35)?;
        let id = u16::from_le_bytes([h[0], h[1]]);
        let level = h[2];
        let sub = u16::from_le_bytes([h[3], h[4]]);
        let range = i32::from_le_bytes(h[10..14].try_into().unwrap());
        let cast_style = h[14];
        let cast = f32::from_le_bytes(h[15..19].try_into().unwrap());
        let recovery = f32::from_le_bytes(h[19..23].try_into().unwrap());
        let count = b.int()?;
        if !(1..=3).contains(&count)
            || !cast.is_finite()
            || !recovery.is_finite()
            || cast < 0.
            || recovery < 0.
        {
            return Err(invalid("Unsupported Skillgrp row"));
        }
        let mut codes = vec![];
        for _ in 0..count {
            codes.push(b.name(names)?)
        }
        let token = b.name(names)?;
        let effect = format!("LineageSkillEffect.l2_{token}_skill");
        let icon = b.name(names)?;
        b.take(15)?;
        sql(variants.execute(params![
            row, id, level, sub, effect, range, cast, recovery, cast_style
        ]))?;
        let [a, b1, c, d, e, f, g] = labels.get(id, level, sub);
        sql(display.execute(params![row, icon, a, b1, c, d, e, f, g]))?;
        for (idx, code) in codes.iter().enumerate() {
            sql(choices.execute(params![row, idx as i32, code]))?;
        }
    }
    b.end()
}
fn combos(db: &Connection, mut b: Data, names: &[String]) -> io::Result<()> {
    let mut stmt = sql(db.prepare("INSERT INTO animation_combos VALUES(?,?,?,?,?)"))?;
    for _ in 0..b.int()? {
        let code = b.name(names)?;
        let clips = [b.alias()?, b.alias()?, b.alias()?];
        let slot = b.int()? as i32;
        if !(-1..=2).contains(&slot) {
            return Err(invalid("Invalid combo slot"));
        }
        sql(stmt.execute(params![code, clips[0], clips[1], clips[2], slot]))?;
    }
    b.end()
}
fn pawns(db: &Connection, mut b: Data, names: &[String]) -> io::Result<()> {
    let mut stmt = sql(db.prepare("INSERT OR IGNORE INTO pawn_animations VALUES(?,?,?,?)"))?;
    for _ in 0..b.int()? {
        let profile = b.name(names)?;
        for _ in 0..b.int()? {
            let slot = b.int()?;
            let hand = b.int()?;
            let clip = b.name(names)?;
            sql(stmt.execute(params![profile, slot, hand, clip]))?;
        }
        for _ in 0..3 {
            let count = b.len()?;
            b.take(count * 12)?;
        }
    }
    b.end()
}
pub(super) fn index(db: &Connection, dir: &Path) -> io::Result<()> {
    sql(db.execute_batch(TABLES))?;
    sql(db.execute_batch(labels::TABLES))?;
    charges::index(db, dir)?;
    if !sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('skill_variants') WHERE name='cast_style')",
        [],
        |r| r.get::<_, bool>(0),
    ))? {
        // The old catalogue discarded this byte. Rebuild even when the DAT files are unchanged.
        sql(db.execute_batch(
            "DELETE FROM skill_dat_source;
            ALTER TABLE skill_variants ADD COLUMN cast_style INTEGER NOT NULL DEFAULT 0;",
        ))?;
    }
    let mut hash = blake3::Hasher::new();
    let mut load = |file: &str| -> io::Result<Vec<u8>> {
        let bytes = read_limited(&dir.join(file), 64 << 20)?;
        hash.update(&(bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
        Ok(bytes)
    };
    let dict = load("L2GameDataName.dat")?;
    npc::index(db, dir, &dict)?;
    let a = load("Skillgrp.dat")?;
    let ru = load("SkillName-ru.dat")?;
    let b = load("AnimationCombo.dat")?;
    let c = load("PawnAnimData.dat")?;
    let digest = hash.finalize().to_hex().to_string();
    if sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM skill_dat_source WHERE digest=?)",
        [&digest],
        |r| r.get::<_, bool>(0),
    ))? {
        return Ok(());
    }
    let names = crate::library::equipment::dat::dictionary(&dict)?;
    sql(db.execute_batch("DELETE FROM skill_catalog;DELETE FROM skill_display;DELETE FROM skill_strings;DELETE FROM skill_choices;DELETE FROM skill_variants;DELETE FROM animation_combos;DELETE FROM pawn_animations;"))?;
    let labels = labels::Labels::load(db, Data(&ru))?;
    skills(db, Data(&a), &names, &labels)?;
    labels::catalog(db)?;
    combos(db, Data(&b), &names)?;
    pawns(db, Data(&c), &names)?;
    sql(db.execute(
        "INSERT OR REPLACE INTO skill_dat_source VALUES(1,?)",
        [digest],
    ))?;
    Ok(())
}

pub(super) fn variants(db: &Connection, path: &str) -> io::Result<Value> {
    let mut q=sql(db.prepare("SELECT v.skill_id,min(level),max(level),range_cm,cast_time,recovery,c.code,a.first,a.second,a.third,a.loop_slot,
 min(v.row_no),c.choice,json_group_array(json_array(v.row_no,v.level,v.sublevel) ORDER BY v.level,v.sublevel,v.row_no),v.cast_style FROM skill_variants v JOIN skill_choices c USING(row_no) LEFT JOIN animation_combos a USING(code)
 WHERE v.effect=?1 GROUP BY v.skill_id,range_cm,cast_time,recovery,c.code,c.choice,v.cast_style
 ORDER BY v.skill_id!=?2,min(v.row_no),c.choice"))?;
    let preferred = path
        .split('.')
        .nth(1)
        .and_then(|s| s.split('_').nth(1))
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let mut rows = sql(q.query(params![path, preferred]))?;
    let mut out = vec![];
    while let Some(r) = sql(rows.next())? {
        let mut aliases = vec![];
        for i in 7..=9 {
            if let Some(a) = sql(r.get::<_, Option<String>>(i))?
                && !a.eq_ignore_ascii_case("none")
                && !a.is_empty()
            {
                aliases.push(a)
            }
        }
        let levels: Value = serde_json::from_str(&sql(r.get::<_, String>(13))?)?;
        out.push(json!({"levels":levels,"castStyle":sql(r.get::<_,u8>(14))?,"id":sql(r.get::<_,u32>(0))?,"min":sql(r.get::<_,u32>(1))?,"max":sql(r.get::<_,u32>(2))?,"range":sql(r.get::<_,i32>(3))?,"cast":sql(r.get::<_,f32>(4))?,"recovery":sql(r.get::<_,f32>(5))?,"code":sql(r.get::<_,String>(6))?,"aliases":aliases,"slot":sql(r.get::<_,Option<i32>>(10))?.unwrap_or(-1)}));
    }
    Ok(Value::Array(out))
}
pub(super) fn clips(db: &Connection, profile: &str) -> io::Result<Value> {
    let mut names = BTreeMap::<String, Vec<u32>>::new();
    // Two cast families can use the same clip or different clips per profile.
    // Retain the slot even when the clip and weapon are identical.
    let mut slots = BTreeMap::<u32, BTreeMap<u32, String>>::new();
    let mut q = sql(db.prepare(
        "SELECT clip,weapon,slot FROM pawn_animations WHERE profile=? ORDER BY clip,weapon,slot",
    ))?;
    let mut rows = sql(q.query([profile]))?;
    while let Some(r) = sql(rows.next())? {
        let clip: String = sql(r.get(0))?;
        let weapon: u32 = sql(r.get(1))?;
        let slot: u32 = sql(r.get(2))?;
        if matches!(slot,66..=72|87..=90) {
            slots.entry(slot).or_default().insert(weapon, clip.clone());
        }
        let weapons = names.entry(clip).or_default();
        if weapons.last() != Some(&weapon) {
            weapons.push(weapon);
        }
    }
    Ok(json!({"clips":names,"slots":slots}))
}
