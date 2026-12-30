//! Client-only Salvation body dimensions and weapon placements.
use super::*;
use l2_import::package::{self, Reader, actor::warrior_defaults};

#[derive(Serialize, Deserialize)]
pub(crate) struct Dimensions {
    pub name: String,
    pub radius: f32,
    pub half: f32,
}
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Mount {
    pub bone: String,
    pub offset: [f32; 3],
    pub rotation: [i32; 3],
}
#[derive(Serialize, Deserialize)]
pub(crate) struct CharacterData {
    pub profiles: BTreeMap<u32, Dimensions>,
    pub right: BTreeMap<u8, Mount>,
    pub left: BTreeMap<u8, Mount>,
    pub weapons: BTreeMap<u32, (u8, f32)>,
}
fn parse(bytes: &[u8], weapons: BTreeMap<u32, (u8, f32)>) -> Result<CharacterData, &'static str> {
    let pkg = package::parse(bytes)?;
    let mut data = CharacterData {
        profiles: BTreeMap::new(),
        right: BTreeMap::new(),
        left: BTreeMap::new(),
        weapons,
    };
    for e in pkg.exports.iter().filter(|e| e.class == 0) {
        let name = &pkg.names[e.object.name];
        if name == "LineagePawnSheathingMgr" {
            warrior_defaults(bytes, &pkg, e, |key, t| {
                let (map, key) = if let Some(k) = key.strip_prefix("RightAttach") {
                    (&mut data.right, k)
                } else if let Some(k) = key.strip_prefix("LeftAttach") {
                    (&mut data.left, k)
                } else {
                    return Ok(());
                };
                let mount = map.entry(t.index.unwrap_or(0)).or_default();
                match (key, t.ty, t.data.len()) {
                    ("BoneName", 6, _) => {
                        let mut r = Reader::new(t.data);
                        let id = r.compact()?;
                        if r.remaining() != 0 {
                            return Err("invalid attachment name");
                        }
                        mount.bone = pkg
                            .names
                            .get(id as usize)
                            .ok_or("missing attachment name")?
                            .to_ascii_lowercase();
                    }
                    ("Offset", 10, 12) => {
                        mount.offset = std::array::from_fn(|i| {
                            f32::from_le_bytes(t.data[4 * i..4 * i + 4].try_into().unwrap())
                        })
                    }
                    ("Rotation", 10, 12) => {
                        mount.rotation = std::array::from_fn(|i| {
                            i32::from_le_bytes(t.data[4 * i..4 * i + 4].try_into().unwrap())
                        })
                    }
                    _ => return Err("invalid sheathing property"),
                }
                Ok(())
            })?;
            continue;
        }
        if !name.starts_with(['M', 'F']) || e.base == 0 || pkg.path("", e.base)? != "LineagePawn" {
            continue;
        }
        let mut id = None;
        let mut d = Dimensions {
            name: name.clone(),
            radius: 0.,
            half: 0.,
        };
        warrior_defaults(bytes, &pkg, e, |k, t| {
            let word = || t.data.try_into().map_err(|_| "invalid pawn field");
            match (k, t.ty) {
                ("CharClassID", 2) => id = Some(u32::from_le_bytes(word()?)),
                ("CollisionRadius", 4) => d.radius = f32::from_le_bytes(word()?),
                ("CollisionHeight", 4) => d.half = f32::from_le_bytes(word()?),
                _ => {}
            }
            Ok(())
        })?;
        // MFighter inherits the zero-valued class ID.
        let id = id
            .or_else(|| (name == "MFighter").then_some(0))
            .ok_or("missing CharClassID")?;
        if !(d.half.is_finite() && d.half >= d.radius && d.radius > 0.)
            || id >= 18
            || data.profiles.insert(id, d).is_some()
        {
            return Err("invalid warrior dimensions");
        }
    }
    if data.profiles.len() != 18
        || [&data.left, &data.right].iter().any(|side| {
            [1, 3].iter().any(|n| {
                side.get(n)
                    .is_none_or(|m| !safe(&m.bone) || !m.offset.iter().all(|v| v.is_finite()))
            })
        })
    {
        return Err("incomplete warrior defaults");
    }
    Ok(data)
}

pub(super) fn load(client: &Path, weapons: BTreeMap<u32, (u8, f32)>) -> io::Result<CharacterData> {
    let bytes = read_limited(&client.join("System-ru/LineageWarrior.u"), 64 << 20)?;
    parse(&bytes, weapons).map_err(invalid)
}
pub fn import_character_data(root: &Path, client: &Path) -> io::Result<()> {
    let data = load(client, dat::load(&client.join("System-ru"))?.weapons)?;
    registry::update(root, |db| registry::sql(store::write_character(db, &data)))
}
pub(crate) fn character_data(root: &Path) -> io::Result<Vec<u8>> {
    if !root.join(MANIFEST).exists() {
        return Ok(b"null".to_vec());
    }
    let db = registry::open(root)?;
    registry::sql(db.execute_batch("BEGIN"))?;
    Ok(serde_json::to_vec(&registry::sql(store::character(&db))?)?)
}
#[test]
#[ignore = "requires imported Salvation metadata"]
fn salvation_dimensions() -> io::Result<()> {
    let root = crate::content_root(Path::new("../../.."))?;
    let data: CharacterData = serde_json::from_slice(&character_data(&root)?)?;
    assert_eq!(data.profiles.len(), 18);
    assert_eq!(data.profiles[&10].half, 28.);
    assert_eq!(data.profiles[&3].radius, 7.);
    assert_eq!(data.profiles[&17].name, "FErtheia");
    assert_eq!(data.right[&1].bone, "sheath_l_bone");
    assert_eq!(data.left[&3].rotation, [-5000, 0, -16384]);
    assert_eq!(data.weapons[&253], (7, 0.7));
    Ok(())
}
