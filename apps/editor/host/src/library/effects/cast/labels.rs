//! SkillName-ru shares strings across levels. Resolve references before formatting
//! parameters so an upgraded level keeps its own values.
use super::*;
use rusqlite::OptionalExtension;
use std::collections::HashMap;
pub(super) const TABLES:&str="
 CREATE TABLE IF NOT EXISTS skill_strings(id INTEGER PRIMARY KEY,value TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS skill_display(
 row_no INTEGER PRIMARY KEY REFERENCES skill_variants ON DELETE CASCADE,
 icon TEXT NOT NULL,title INTEGER,body INTEGER,args INTEGER,caption INTEGER,caption_args INTEGER,extra INTEGER,extra_args INTEGER);
 CREATE TABLE IF NOT EXISTS skill_catalog(
 effect TEXT COLLATE NOCASE,skill_id INTEGER,title TEXT,search TEXT,icon TEXT,
 PRIMARY KEY(effect,skill_id,title)) WITHOUT ROWID;";

impl Data<'_> {
    fn string(&mut self) -> io::Result<String> {
        let mut r = Reader::new(self.0);
        let n = r.compact().map_err(invalid)?;
        self.take(self.0.len() - r.remaining())?;
        if n.unsigned_abs() > 1 << 20 {
            return Err(invalid("Skill string too long"));
        }
        let raw = self.take(n.unsigned_abs() as usize * if n < 0 { 2 } else { 1 })?;
        if n < 0 {
            let utf16 = raw
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]));
            char::decode_utf16(utf16.take_while(|&c| c != 0))
                .collect::<Result<String, _>>()
                .map_err(|_| invalid("Invalid UTF16 in SkillName"))
        } else {
            Ok(std::str::from_utf8(raw)
                .map_err(|_| invalid("Invalid text in SkillName"))?
                .trim_end_matches('\0')
                .to_owned())
        }
    }
}
type Key = (u32, u32);
type Text = [u32; 7];
pub(super) struct Labels(HashMap<Key, (Key, Text)>);
impl Labels {
    pub(super) fn load(db: &Connection, mut b: Data) -> io::Result<Self> {
        let count = b.len()?;
        let mut empty = vec![false; count];
        let mut insert = sql(db.prepare("INSERT INTO skill_strings VALUES(?,?)"))?;
        for _ in 0..count {
            let value = b.string()?;
            let k = b.int()?;
            *empty
                .get_mut(k as usize)
                .ok_or_else(|| invalid("Invalid SkillName dictionary"))? = value.is_empty();
            sql(insert.execute(params![k, value]))?;
        }
        let n = b.int()? as usize;
        if n > 500000 {
            return Err(invalid("Invalid SkillName count"));
        }
        let mut records = HashMap::with_capacity(n);
        for _ in 0..n {
            let key = (b.int()?, b.int()?);
            let parent = (b.int()?, b.int()?);
            let mut fields = [0; 7];
            for k in &mut fields {
                *k = b.int()?;
                if *k as usize >= count {
                    return Err(invalid("Invalid SkillName string index"));
                }
            }
            if records.insert(key, (parent, fields)).is_some() {
                return Err(invalid("Duplicate skill level"));
            }
        }
        b.end()?;
        // Follow only the explicit parent chain of the same skill. Some referenced
        // base levels are absent from this client. Never guess from a nearby ID.
        let mut labels = Self(records);
        let keys: Vec<_> = labels.0.keys().copied().collect();
        for key in keys {
            let (mut parent, mut fields) = labels.0[&key];
            let mut hops = 0;
            while parent.0 == key.0 && parent.1 != u32::MAX {
                let Some(&(next, prev)) = labels.0.get(&parent) else {
                    break;
                };
                hops += 1;
                if hops > 1024 {
                    return Err(invalid("Cyclic SkillName inheritance"));
                }
                for i in [0, 1, 3, 5] {
                    if empty[fields[i] as usize] {
                        fields[i] = prev[i];
                    }
                }
                parent = next;
            }
            labels.0.get_mut(&key).unwrap().1 = fields;
        }
        Ok(labels)
    }
    pub(super) fn get(&self, id: u16, level: u8, sub: u16) -> [Option<u32>; 7] {
        self.0
            .get(&(id.into(), u32::from(level) | (u32::from(sub) << 16)))
            .map_or([None; 7], |(_, f)| f.map(Some))
    }
}

pub(super) fn catalog(db: &Connection) -> io::Result<()> {
    let mut fetch=sql(db.prepare("SELECT v.effect,v.skill_id,coalesce(t.value,''),d.icon FROM skill_variants v JOIN skill_display d USING(row_no) LEFT JOIN skill_strings t ON t.id=d.title GROUP BY v.effect,v.skill_id,d.title ORDER BY min(v.row_no)"))?;
    let mut insert = sql(db.prepare("INSERT OR IGNORE INTO skill_catalog VALUES(?,?,?,?,?)"))?;
    let mut rows = sql(fetch.query([]))?;
    while let Some(r) = sql(rows.next())? {
        let title: String = sql(r.get(2))?;
        sql(insert.execute(params![
            sql(r.get::<_, String>(0))?,
            sql(r.get::<_, u32>(1))?,
            title,
            title.to_lowercase(),
            sql(r.get::<_, String>(3))?
        ]))?;
    }
    Ok(())
}
// Resolve against current imports. A package can contain the same name in
// several groups. Prefer an exact path, then the skill group, then a unique match.
fn icon(db: &Connection, key: &str) -> io::Result<Option<String>> {
    let Some((package, _)) = key.split_once('.') else {
        return Ok(None);
    };
    let name = key.rsplit('.').next().unwrap_or("");
    let mut q=sql(db.prepare_cached("SELECT id,substr(source,instr(source,':')+1) FROM assets INDEXED BY assets_name WHERE name=? COLLATE NOCASE AND kind='texture'"))?;
    let mut rows = sql(q.query([name]))?;
    let mut best = 0;
    let mut found = None;
    while let Some(r) = sql(rows.next())? {
        let path: String = sql(r.get(1))?;
        let mut parts = path.split('.');
        if !parts
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(package))
        {
            continue;
        }
        let score = if path.eq_ignore_ascii_case(key) {
            3
        } else if parts
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("skill_i"))
        {
            2
        } else {
            1
        };
        if score > best {
            best = score;
            found = Some(sql(r.get(0))?)
        } else if score == best {
            found = None
        }
    }
    Ok(found)
}
pub(in crate::library::effects) fn decorate(
    db: &Connection,
    items: &mut [Value],
    term: &str,
) -> io::Result<()> {
    let mut q=sql(db.prepare("SELECT skill_id,title,icon FROM skill_catalog
 WHERE effect=coalesce((SELECT origin FROM project_skill_launches WHERE path=?1 ORDER BY pos LIMIT 1),?1)
 ORDER BY (skill_id=?2) DESC, (instr(search,?3)>0) DESC, (effect='LineageSkillEffect.l2_'||skill_id||'_skill') DESC,skill_id LIMIT 1"))?;
    let numeric = term.trim_start_matches('#').parse::<u32>().ok();
    for item in items {
        let r = sql(q
            .query_row(params![item["path"].as_str(), numeric, term], |r| {
                Ok((
                    r.get::<_, u32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .optional())?;
        if let Some((id, title, key)) = r {
            item["skill"] = json!({"id":id,"name":title,"icon":icon(db,&key)?});
        }
    }
    Ok(())
}
fn format_text(body: &str, args: &str) -> String {
    let args: Vec<_> = args.split(';').collect();
    let mut out = String::new();
    let mut tail = body;
    while let Some((prefix, rest)) = tail.split_once("$s") {
        out.push_str(prefix);
        let len = rest.bytes().take_while(u8::is_ascii_digit).count();
        let arg = rest[..len]
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| args.get(i))
            .filter(|s| !s.is_empty());
        if let Some(a) = arg {
            out.push_str(a)
        } else {
            out.push_str("$s");
            out.push_str(&rest[..len]);
        }
        tail = &rest[len..];
    }
    out.push_str(tail);
    out.replace("%%", "%").replace("\\n", "\n")
}
pub(in crate::library::effects) fn info(db: &Connection, row: u32) -> io::Result<Value> {
    let (id,level,sub,key,fields)=sql(db.query_row("SELECT v.skill_id,v.level,v.sublevel,d.icon,d.title,d.body,d.args,d.caption,d.caption_args,d.extra,d.extra_args FROM skill_display d JOIN skill_variants v USING(row_no) WHERE row_no=?",[row],|r|{
  Ok((r.get::<_,u32>(0)?,r.get::<_,u32>(1)?,r.get::<_,u32>(2)?,r.get::<_,String>(3)?,(4..11).map(|i|r.get::<_,Option<u32>>(i)).collect::<rusqlite::Result<Vec<_>>>()?))
 }))?;
    let mut q = sql(db.prepare("SELECT value FROM skill_strings WHERE id=?"))?;
    let mut values = Vec::new();
    for k in fields {
        values.push(if let Some(k) = k {
            sql(q.query_row([k], |r| r.get::<_, String>(0)))?
        } else {
            String::new()
        })
    }
    Ok(
        json!({"id":id,"level":level,"sublevel":sub,"name":values[0],"description":format_text(&values[1],&values[2]),"caption":format_text(&values[3],&values[4]),"extra":format_text(&values[5],&values[6]),"icon":icon(db,&key)?,"source":key}),
    )
}
#[test]
fn indexed_arguments_are_not_replaced_as_prefixes() {
    assert_eq!(
        format_text("$s10 $s1 $s2 $s11", "5%%;20;a;b;c;d;e;f;g;10"),
        "10 5% 20 $s11"
    );
}
