//! Weapon charging rules (soulshot.int). The client indexes weapon types by
//! WeaponGrp hand and grades by the EtcEffectParam enum in Engine.u.
use super::*;

const WEAPONS: [&str; 15] = [
    "HAND",
    "1HS",
    "2HS",
    "DUAL",
    "POLE",
    "BOW",
    "THROW",
    "DUALFIST",
    "CROSSBOW",
    "RAPIER",
    "DUALDAGGER",
    "TWOHANDCROSSBOW",
    "DAGGER",
    "DUALBLUNT",
    "STAFF",
];
const GRADES: [&str; 7] = ["NONE", "D", "C", "B", "A", "S", "R"];
const TABLES:&str="CREATE TABLE IF NOT EXISTS charge_hands(
 hand INTEGER PRIMARY KEY,weapon TEXT NOT NULL,lh INTEGER NOT NULL,rh INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS charge_effects(
 kind INTEGER,grade INTEGER,form INTEGER,path TEXT COLLATE NOCASE NOT NULL,simple TEXT COLLATE NOCASE,
 PRIMARY KEY(kind,grade,form)) WITHOUT ROWID;
 DELETE FROM charge_hands; DELETE FROM charge_effects;";

#[derive(Default)]
struct Rules<'a> {
    hands: BTreeMap<usize, [Option<i8>; 2]>,
    effects: BTreeMap<(u8, usize, i8), &'a str>,
}
fn parse(bytes: &[u8]) -> io::Result<Rules<'_>> {
    let mut rules = Rules::default();
    let mut section = String::new();
    // Korean comments use the client's code page. Keys and references are ASCII.
    for raw in bytes.split(|b| *b == b'\n') {
        let data = raw.split(|b| *b == b';').next().unwrap_or_default();
        let line = std::str::from_utf8(data)
            .map_err(|_| invalid("soulshot.int encoding"))?
            .trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            section = name.trim().to_ascii_uppercase();
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| invalid("soulshot.int entry"))?;
        let key = key.trim().to_ascii_uppercase();
        let value = value.trim();
        if let Some(id) = WEAPONS.iter().position(|n| *n == section) {
            let side = match key.as_str() {
                "LH" => 0,
                "RH" => 1,
                _ => continue,
            };
            let v = match value {
                "0" => 0,
                "1" => 1,
                "-1" => -1,
                _ => return Err(invalid("soulshot.int hand")),
            };
            if rules.hands.entry(id).or_default()[side]
                .replace(v)
                .is_some()
            {
                return Err(invalid("Duplicate charge hand"));
            }
        } else if let Some(grade) = GRADES.iter().position(|n| *n == section) {
            let (kind, form) = match key.as_str() {
                "ONSTICKS" => (2, 1),
                "ONBOOKS" => (2, -1),
                "SPIRITONSTICKS" => (3, 1),
                "SPIRITONBOOKS" => (3, -1),
                // Atk, AtkCr and AtkDarkCr belong to a subsequent weapon hit.
                _ => continue,
            };
            if value.len() > 200
                || !value.contains('.')
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
            {
                return Err(invalid("soulshot.int class"));
            }
            if rules
                .effects
                .insert((kind, grade + 4, form), value)
                .is_some()
            {
                return Err(invalid("Duplicate charge class"));
            }
        }
    }
    Ok(rules)
}
pub(super) fn index(db: &Connection, dir: &Path) -> io::Result<()> {
    sql(db.execute_batch(TABLES))?;
    let path = dir.join("soulshot.int");
    if !path.try_exists()? {
        return Ok(());
    }
    let bytes = read_limited(&path, 1 << 20)?;
    let rules = parse(&bytes)?;
    for (id, hands) in rules.hands {
        let [Some(lh), Some(rh)] = hands else {
            return Err(invalid("Incomplete charge hand pair"));
        };
        sql(db.execute(
            "INSERT INTO charge_hands VALUES(?,?,?,?)",
            params![id as i64, WEAPONS[id], lh, rh],
        ))?;
    }
    let mut stmt=sql(db.prepare("INSERT INTO charge_effects VALUES(?1,?2,?3,?4,(SELECT path FROM effects WHERE path=?4||'_simple'))"))?;
    for ((kind, grade, form), class) in rules.effects {
        sql(stmt.execute(params![kind, grade as i64, form, class]))?;
    }
    Ok(())
}

#[test]
fn charge_rules_keep_both_sides_and_ignore_hit_effects() {
    let rules=parse(b"; \xc1\xff\r\n[D]\nOnSticks=Fx.Sword\nSpiritOnBooks=Fx.Fist\nAtk=Fx.Hit\n[dual]\nLH=1\nRH=-1 ; short").unwrap();
    assert_eq!(rules.hands[&3], [Some(1), Some(-1)]);
    assert_eq!(rules.effects.len(), 2);
    assert_eq!(rules.effects[&(2, 5, 1)], "Fx.Sword");
    assert_eq!(rules.effects[&(3, 5, -1)], "Fx.Fist");
    assert!(parse(b"[BOW]\nRH=3").is_err());
    assert!(parse(b"[R]\nOnSticks=A.B\nOnSticks=C.D").is_err());
}
