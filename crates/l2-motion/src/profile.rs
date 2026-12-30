//! Salvation Armorgrp columns verified against the body mesh references.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Debug)]
pub struct BodyProfile {
    pub column: usize,
    pub body: String,
    pub face: usize,
    pub hair: Vec<usize>,
    pub chest: Vec<usize>,
    pub legs: Vec<usize>,
    pub hands: Vec<usize>,
    pub feet: Vec<usize>,
}

pub fn profile(path: &str, slots: &[usize], refs: &BTreeMap<usize, String>) -> Option<BodyProfile> {
    let mut parts = path.split('/');
    if parts.next()? != "skeletal-meshes" {
        return None;
    }
    let race = parts.next()?;
    let pair = [
        "Fighter", "DarkElf", "Dwarf", "Elf", "Magic", "Orc", "Shaman", "Kamael", "Ertheia",
    ]
    .iter()
    .position(|r| r.eq_ignore_ascii_case(race))?;
    let name = parts.next()?.to_ascii_lowercase().replace('_', "");
    let female = ["m", "f"].iter().position(|sex| {
        let body = format!("{}{}", sex, race.to_ascii_lowercase());
        name == format!("00{body}all.glb")
            || name == format!("0{body}full.glb")
            || name == format!("{body}full.glb")
    })?;
    if pair == 8 && female == 0 {
        return None;
    }
    let mut p = BodyProfile {
        body: format!("{}{race}", ["M", "F"][female]),
        column: pair * 2 + female,
        face: usize::MAX,
        hair: vec![],
        chest: vec![],
        legs: vec![],
        hands: vec![],
        feet: vec![],
    };
    let mut front = None;
    let mut back = None;
    for (i, slot) in slots.iter().enumerate() {
        let Some(s) = refs.get(slot) else { continue };
        let lower = s.to_ascii_lowercase();
        let leaf = lower.rsplit('.').next()?;
        let fields: Vec<_> = leaf.split('_').collect();
        if fields.contains(&"ah") {
            front = Some(i);
            continue;
        }
        if fields.contains(&"bh") {
            back = Some(i);
            continue;
        }
        let key = leaf
            .strip_suffix("_sh")
            .unwrap_or(leaf)
            .rsplit('_')
            .next()?;
        match key {
            "u" | "ut" => p.chest.push(i),
            "l" => p.legs.push(i),
            "g" => p.hands.push(i),
            "b" => p.feet.push(i),
            "f" => p.face = i,
            _ => {}
        }
    }
    p.hair.extend(front);
    p.hair.extend(back);
    (p.face != usize::MAX
        && !p.hair.is_empty()
        && [&p.chest, &p.legs, &p.hands, &p.feet]
            .iter()
            .all(|v| !v.is_empty()))
    .then_some(p)
}
#[test]
fn reordered_body() {
    let refs = ["_bh", "_g", "_f", "_b_sh", "_l", "_u", "_ut"]
        .into_iter()
        .enumerate()
        .map(|(i, s)| (i, s.to_owned()))
        .collect();
    let p = profile(
        "skeletal-meshes/Orc/_F_ORC_FULL.glb",
        &[0, 1, 2, 3, 4, 5, 6],
        &refs,
    )
    .unwrap();
    assert_eq!(
        (p.column, p.face, p.chest, p.hair),
        (11, 2, vec![5, 6], vec![0])
    );
    assert!(profile("skeletal-meshes/Orc/FOrc_m000.glb", &[], &refs).is_none());
}
