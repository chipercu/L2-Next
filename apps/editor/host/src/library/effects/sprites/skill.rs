//! L2EffectEmitter is a skill launch, not a ParticleEmitter subclass.
use super::*;

const ATTACH: [&str; 14] = [
    "AM_None",
    "AM_Location",
    "AM_RH",
    "AM_LH",
    "AM_RA",
    "AM_LA",
    "AM_Wing",
    "AM_BoneSpecified",
    "AM_AliasSpecified",
    "AM_Trail",
    "AM_BoneLocation",
    "AM_AliasLocation",
    "AM_Agathion",
    "AM_DependOnMagicInfoInClient",
];

fn controls(data: &[u8]) -> Parse<Vec<[f32; 3]>> {
    let mut reader = Reader::new(data);
    let n = reader.compact()?;
    if !(1..=3).contains(&n) || reader.remaining() != n as usize * 12 {
        return Err("Projectile control points");
    }
    let mut out = Vec::new();
    for _ in 0..n {
        out.push([
            number(reader.take(4)?)?,
            number(reader.take(4)?)?,
            number(reader.take(4)?)?,
        ]);
    }
    Ok(out)
}
#[test]
fn bounded_control_points() {
    let mut bytes = vec![1];
    for n in [-1.5f32, 0., 3.] {
        bytes.extend(n.to_le_bytes());
    }
    assert_eq!(controls(&bytes).unwrap(), [[-1.5, 0., 3.]]);
    assert!(controls(&bytes[..12]).is_err());
    bytes[0] = 4;
    assert!(controls(&bytes).is_err());
}
// LightColor is a tagged UE Plane (X,Y,Z,W), not packed BGRA.
fn pawn_light(data: &[u8], p: &Package) -> Parse<Value> {
    let mut v = json!({"pawnType":0,"kind":0,"effect":0,"coord":0,"duration":0.0,"radius":0.0,"rgba":[0.,0.,0.,0.]});
    let end = properties(data, p, |key, t| {
        match (key, t.ty) {
            ("LightColor", 10) => {
                let mut rgba = [0.; 4];
                let rest = properties(t.data, p, |axis, c| {
                    let index = match axis {
                        "X" => 0,
                        "Y" => 1,
                        "Z" => 2,
                        "W" => 3,
                        _ => return Err("Light channel"),
                    };
                    if c.ty != 4 {
                        return Err("Light color type");
                    }
                    rgba[index] = number(c.data)?;
                    Ok(())
                })?;
                if !rest.is_empty() {
                    return Err("Light color tail");
                }
                v["rgba"] = json!(rgba);
            }
            ("LightRadius" | "LightLifeTime", 4) => {
                let n = number(t.data)?;
                if n < 0. {
                    return Err("Negative light field");
                }
                v[if key == "LightRadius" {
                    "radius"
                } else {
                    "duration"
                }] = json!(n)
            }
            (_, 1) if t.data.len() == 1 => {
                let field = match key {
                    "PawnLightType" => "pawnType",
                    "LightType" => "kind",
                    "LightEffectType" => "effect",
                    "LightCoordSystem" => "coord",
                    _ => return Err("Light enum"),
                };
                v[field] = json!(t.data[0]);
            }
            _ => return Err("Light parameter"),
        }
        Ok(())
    })?;
    if !end.is_empty() {
        return Err("Light parameter tail");
    }
    Ok(v)
}
fn apply(data: &[u8], p: &Package, v: &mut Value) -> Parse<()> {
    properties(data, p, |key, t| {
        match (key, t.ty) {
            ("AttachOn", 1) if t.data.len() == 1 => {
                v[key] = json!(
                    ATTACH
                        .get(t.data[0] as usize)
                        .ok_or("Invalid skill attachment")?
                )
            }
            ("EffectPawnClassID", 2) => v[key] = json!(Reader::new(t.data).word()? as i32),
            ("EtcEffect" | "EtcEffectInfo", 1) if t.data.len() == 1 => v[key] = json!(t.data[0]),
            ("SequenceName" | "BR_Tag", 6) => {
                v[key] = json!(
                    p.names
                        .get(Reader::new(t.data).compact()? as usize)
                        .ok_or("command name")?
                )
            }
            ("SpawnDelay" | "BR_ForceLifeTime" | "AnimStartFrame" | "AnimEndFrame", 4) => {
                v[key] = json!(number(t.data)?)
            }
            ("offset", 10) if t.data.len() == 12 => {
                v[key] = json!([
                    number(&t.data[..4])?,
                    number(&t.data[4..8])?,
                    number(&t.data[8..])?
                ])
            }
            ("RelativeRotation", 10) if t.data.len() == 12 => {
                let mut r = Reader::new(t.data);
                v[key] = json!([r.word()? as i32, r.word()? as i32, r.word()? as i32]);
            }
            ("AttachOn" | "SpawnDelay" | "offset" | "RelativeRotation", _) => {
                return Err("Invalid skill parameter");
            }
            ("ControlPointOffset", 9) => v[key] = json!(controls(t.data)?),
            ("PawnLightParam", 10) => v["light"] = pawn_light(t.data, p)?,
            (_, 3) => v[key] = json!(t.flag),
            _ => {}
        }
        Ok(())
    })?;
    Ok(())
}

pub(super) fn defaults(data: &[u8], p: &Package) -> io::Result<Value> {
    let e = p
        .exports
        .iter()
        .find(|e| e.class == 0 && p.names[e.object.name] == "L2EffectEmitter")
        .ok_or_else(|| invalid("Missing L2EffectEmitter"))?;
    if e.size != 118 || p.path("Engine", e.base).map_err(invalid)? != "Core.Object" {
        return Err(invalid("Unsupported L2EffectEmitter layout"));
    }
    let mut v = json!({"AttachOn":ATTACH[0],"SpawnDelay":0.0,"offset":[0.,0.,0.]});
    let start = e.offset as usize;
    apply(
        data.get(start + 94..start + 118)
            .ok_or_else(|| invalid("Skill defaults"))?,
        p,
        &mut v,
    )
    .map_err(invalid)?;
    if v["bSpawnOnTarget"] != true || v["bRelativeToCylinder"] != true {
        return Err(invalid(format!("Unexpected skill defaults {v}")));
    }
    Ok(v)
}

pub(super) fn index(
    db: &Connection,
    data: &[u8],
    p: &Package,
    name: &str,
    defaults: &Value,
) -> io::Result<()> {
    let mut query=sql(db.prepare("SELECT e.effect,e.reference FROM emitters e JOIN effects f ON e.effect=f.path WHERE f.package=? AND e.kind='L2EffectEmitter' AND e.issue IS NULL"))?;
    let mut insert=sql(db.prepare("INSERT OR REPLACE INTO skill_emitter_parameters(effect,reference,parameters) VALUES(?,?,?)"))?;
    let mut rows = sql(query.query([name]))?;
    while let Some(r) = sql(rows.next())? {
        let id: i32 = sql(r.get(1))?;
        let e = p
            .exports
            .get((id as usize).wrapping_sub(1))
            .ok_or_else(|| invalid("Invalid skill reference"))?;
        let start = e.offset as usize;
        let mut v = defaults.clone();
        apply(
            data.get(start..start + e.size as usize)
                .ok_or_else(|| invalid("Invalid skill extent"))?,
            p,
            &mut v,
        )
        .map_err(invalid)?;
        sql(insert.execute(params![sql(r.get::<_, String>(0))?, id, v.to_string()]))?;
    }
    Ok(())
}
