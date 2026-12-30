//! Salvation: GrandCrusade ItemName, Helios Weapongrp, Armorgrp and Hairaccessorylocgrp.
use super::*;
struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (v, rest) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| invalid("Truncated Salvation DAT"))?;
        self.0 = rest;
        Ok(v)
    }
    fn byte(&mut self) -> io::Result<usize> {
        Ok(self.take(1)?[0] as usize)
    }
    fn int(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn end(self) -> io::Result<()> {
        if self.0 != b"\x0cSafePackage\0" {
            return Err(invalid("Unexpected DAT trailer"));
        }
        Ok(())
    }
    fn text(&mut self) -> io::Result<()> {
        let b = self.byte()?;
        let mut n = b & 63;
        if b & 64 != 0 {
            for shift in [6, 13, 20] {
                let v = self.byte()?;
                n |= (v & 127) << shift;
                if v < 128 {
                    break;
                }
                if shift == 20 {
                    return Err(invalid("Oversized string"));
                }
            }
        }
        self.take(n * if b & 128 != 0 { 2 } else { 1 })?;
        Ok(())
    }
    fn key<'b>(&mut self, d: &'b [String]) -> io::Result<&'b str> {
        d.get(self.int()? as usize)
            .map(String::as_str)
            .ok_or_else(|| invalid("Invalid DAT name index"))
    }
    fn refs(&mut self, d: &[String]) -> io::Result<Vec<String>> {
        let count = self.byte()?;
        let mut names = Vec::with_capacity(count);
        for _ in 0..count {
            names.push(self.key(d)?.to_owned());
        }
        Ok(names)
    }
    fn skip_refs(&mut self, d: &[String]) -> io::Result<()> {
        for _ in 0..self.byte()? {
            self.key(d)?;
        }
        Ok(())
    }
}
pub(super) struct Equipment {
    pub icon: String,
    pub looks: Vec<Vec<String>>,
    pub meshes: Vec<Vec<String>>,
    pub hide: u16,
    pub hand: Option<usize>,
    pub counts: Vec<u8>,
    pub extra: Vec<Vec<String>>,
    pub sockets: Vec<Vec<[u8; 2]>>,
    pub extra_tex: Vec<Vec<String>>,
}
pub(super) struct Tables {
    pub dictionary: Vec<String>,
    pub weapons: BTreeMap<u32, (u8, f32)>,
    pub names: BTreeMap<u32, String>,
    pub gear: BTreeMap<u32, Equipment>,
    pub locations: BTreeMap<String, serde_json::Value>,
}
pub(super) fn load(dir: &Path) -> io::Result<Tables> {
    let data = |file: &str| read_limited(&dir.join(file), 64 << 20);
    let bytes = data("L2GameDataName.dat")?;
    let dict = dictionary(&bytes)?;
    let bytes = data("ItemName-ru.dat")?;
    let mut r = Cursor(&bytes);
    let mut names = BTreeMap::new();
    for _ in 0..r.int()? {
        let id = r.int()?;
        let name = r.key(&dict)?;
        names.insert(id, name.to_owned());
        r.text()?;
        r.text()?;
        r.take(2)?;
        r.text()?;
        r.take(18)?;
    }
    r.end()?;
    let bytes = data("Armorgrp.dat")?;
    let mut r = Cursor(&bytes);
    let mut gear = BTreeMap::new();
    for _ in 0..r.int()? {
        if r.byte()? != 1 {
            return Err(invalid("Unexpected armor tag"));
        }
        let id = r.int()?;
        r.take(4)?;
        for _ in 0..r.byte()? {
            r.int()?;
            r.skip_refs(&dict)?;
        }
        let icon = r.key(&dict)?.to_owned();
        r.take(22)?;
        let quests = r.byte()?;
        r.take(quests * 2 + 14)?;
        let mut a = Equipment {
            icon,
            looks: vec![vec![]; 19],
            meshes: vec![vec![]; 19],
            hide: 0,
            extra: vec![vec![]; 19],
            sockets: vec![vec![]; 19],
            extra_tex: vec![vec![]; 19],
            hand: None,
            counts: vec![],
        };
        for k in 0..19 {
            a.meshes[k] = r.refs(&dict)?;
            a.looks[k] = r.refs(&dict)?;
            // Parallel arrays: mesh IDs, two-byte socket codes, surface IDs.
            // Empty slots are significant (a left-only piece can be second).
            a.extra[k] = r.refs(&dict)?;
            for _ in 0..a.extra[k].len() {
                a.sockets[k].push(r.take(2)?.try_into().unwrap());
            }
            a.extra_tex[k] = r.refs(&dict)?;
            r.int()?;
        }
        r.int()?;
        r.skip_refs(&dict)?;
        r.take(17)?;
        a.hide = u16::from_le_bytes(r.take(2)?.try_into().unwrap());
        r.take(3)?;
        gear.insert(id, a);
    }
    r.end()?;
    let armor_count = gear.len();
    let bytes = data("Weapongrp.dat")?;
    let mut r = Cursor(&bytes);
    let weapons = r.int()?;
    let mut placements = BTreeMap::new();
    for _ in 0..weapons {
        if r.byte()? != 0 {
            return Err(invalid("Unexpected weapon tag"));
        }
        let id = r.int()?;
        r.take(4)?;
        for _ in 0..r.byte()? {
            r.int()?;
            r.skip_refs(&dict)?;
        }
        let icon = r.key(&dict)?.to_owned();
        r.take(22)?;
        let quests = r.byte()?;
        r.take(quests * 2 + 14)?;
        let kind = r.byte()?;
        let hand = Some(kind);
        let meshes: Vec<String> = r.refs(&dict)?;
        let counts = r.take(meshes.len())?.to_vec();
        let looks: Vec<String> = r.refs(&dict)?;
        r.skip_refs(&dict)?;
        // Sound and effect references, weapon stats, scale and reserved bytes.
        r.take(23)?;
        // ertheia_fist_scale follows is_magic_weapon in Salvation.
        let scale = f32::from_le_bytes(r.take(4)?.try_into().unwrap());
        r.take(2)?;
        if matches!(kind, 1 | 3 | 7) {
            if kind == 7 && (!scale.is_finite() || scale <= 0.) {
                return Err(invalid("Invalid Ertheia fist scale"));
            }
            placements.insert(id, (kind as u8, if kind == 7 { scale } else { 1. }));
        }
        let effects = r.byte()?;
        r.take(88 * effects + 6)?;
        r.skip_refs(&dict)?;
        r.take(2)?;
        gear.insert(
            id,
            Equipment {
                icon,
                hand,
                counts,
                hide: 0,
                extra: Default::default(),
                sockets: Default::default(),
                extra_tex: Default::default(),
                meshes: vec![meshes],
                looks: vec![looks],
            },
        );
    }
    r.end()?;
    let bytes = data("Hairaccessorylocgrp.dat")?;
    let mut r = Cursor(&bytes);
    let mut locations = BTreeMap::new();
    for _ in 0..r.int()? {
        let mesh = r.key(&dict)?.to_lowercase();
        let mut transforms = Vec::new();
        for _ in 0..15 {
            let p = [
                f32::from_bits(r.int()?),
                f32::from_bits(r.int()?),
                f32::from_bits(r.int()?),
            ];
            if !p.iter().all(|v| v.is_finite()) {
                return Err(invalid("Invalid hair offset"));
            }
            let angles = [r.int()?, r.int()?, r.int()?];
            transforms.push((p, angles));
        }
        locations.insert(mesh, json!(transforms));
    }
    r.end()?;
    eprintln!(
        "DAT names {}, armor {}, weapons {weapons}, locations {}",
        names.len(),
        armor_count,
        locations.len()
    );
    Ok(Tables {
        dictionary: dict,
        weapons: placements,
        names,
        gear,
        locations,
    })
}
#[test]
fn dat_bounds() {
    assert!(Cursor(&[0x81, 1]).text().is_err());
    assert!(Cursor(&[0x81, 1, 0]).text().is_ok());
    assert!(Cursor(&[1, 0, 0, 0]).key(&[]).is_err());
    assert!(Cursor(&[]).end().is_err());
    let names = vec!["A".to_owned(), "B".to_owned()];
    let data = [2, 1, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(Cursor(&data).refs(&names).unwrap(), ["B", "A"]);
    let mut cursor = Cursor(&data);
    cursor.skip_refs(&names).unwrap();
    assert!(cursor.0.is_empty());
    assert!(Cursor(&data).skip_refs(&names[..1]).is_err());
    assert!(Cursor(&data[..8]).skip_refs(&names).is_err());
}

#[test]
#[ignore = "requires the Salvation client"]
fn salvation_shoulders() -> io::Result<()> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Eternity Salvation/System-ru");
    let data = load(&path)?;
    let armor = &data.gear[&9416];
    let rigid = &data.gear[&621];
    assert_eq!(rigid.meshes[0], ["LineageWeapons.cotton_cloak_m00_mt"]);
    assert_eq!(rigid.extra[0], ["None"]);
    assert_eq!(armor.sockets[0], [*b"hr", *b"sr"]);
    assert_eq!(armor.sockets[3], [*b"rr", *b"ar"]);
    assert_eq!(armor.sockets[15], [*b"rr", *b"w_", *b"l_"]);
    assert_eq!(
        armor.extra[15][0].to_lowercase(),
        "kamael.fkamael_m009_lrr_ad00"
    );
    assert_eq!(
        armor.extra_tex[15][0].to_lowercase(),
        "mkamael.mkamael_m005_lrr_ad00_t101_a"
    );
    assert_eq!(data.gear[&21].sockets[15], [*b"w_", *b"l_"]);
    Ok(())
}

pub(in crate::library) fn dictionary(bytes: &[u8]) -> io::Result<Vec<String>> {
    let mut r = Cursor(bytes);
    let mut dict = Vec::new();
    for _ in 0..r.int()? {
        let n = r.int()? as usize;
        if n % 2 != 0 {
            return Err(invalid("Odd UTF16 length"));
        }
        dict.push(
            String::from_utf16(
                &r.take(n)?
                    .chunks_exact(2)
                    .map(|x| u16::from_le_bytes([x[0], x[1]]))
                    .collect::<Vec<_>>(),
            )
            .map_err(|_| invalid("Invalid UTF16"))?,
        );
    }
    r.end()?;
    Ok(dict)
}
