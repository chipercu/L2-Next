//! Client particle parameters including beams and trails. Preview reads the project only.
use super::*;
#[cfg(test)]
mod audit;
mod commands;
mod projectiles;
mod skill;
use package::actor::Tag;
type Parse<T> = Result<T, &'static str>;
fn number(bytes: &[u8]) -> Parse<f32> {
    let v = f32::from_le_bytes(bytes.try_into().map_err(|_| "FX number")?);
    v.is_finite().then_some(v).ok_or("FX nonfinite")
}
fn properties<'a, 'b>(
    data: &'a [u8],
    p: &'b Package,
    visit: impl FnMut(&str, Tag<'a, 'b>) -> Parse<()>,
) -> Parse<&'a [u8]> {
    let extent = package::Export {
        object: package::Object { name: 0, outer: 0 },
        offset: 0,
        size: data.len().try_into().map_err(|_| "FX struct size")?,
        flags: 0,
        class: 0,
        base: 0,
    };
    actor::properties(data, p, &extent, visit)
}
fn range(data: &[u8], p: &Package, mut v: [f32; 2]) -> Parse<[f32; 2]> {
    let rest = properties(data, p, |k, t| {
        match k {
            "Min" => v[0] = number(t.data)?,
            "Max" => v[1] = number(t.data)?,
            _ => return Err("FX range"),
        };
        Ok(())
    })?;
    if !rest.is_empty() {
        return Err("FX range tail");
    }
    Ok(v)
}
fn vector(t: &Tag, p: &Package, default: f32) -> Parse<[[f32; 2]; 3]> {
    let mut v = [[default; 2]; 3];
    let rest = properties(t.data, p, |k, t| {
        let i = match k {
            "X" => 0,
            "Y" => 1,
            "Z" => 2,
            _ => return Err("FX vector"),
        };
        v[i] = range(t.data, p, v[i])?;
        Ok(())
    })?;
    if !rest.is_empty() {
        return Err("FX vector tail");
    }
    Ok(v)
}
fn curve(data: &[u8], p: &Package, color: bool) -> Parse<Value> {
    let mut r = Reader::new(data);
    let n = r.compact()?;
    if !(0..=64).contains(&n) {
        return Err("FX keys");
    }
    let mut data = r.take(r.remaining())?;
    let mut keys = vec![];
    for _ in 0..n {
        let mut key = [0., 1., 1., 1.];
        data = properties(data, p, |k, t| {
            match k {
                "RelativeTime" => key[0] = number(t.data)?,
                "RelativeSize" => key[1..].fill(number(t.data)?),
                "Color" if color && t.data.len() == 4 => {
                    for i in 0..3 {
                        key[i + 1] = t.data[2 - i] as f32 / 255.;
                    }
                }
                _ => return Err("FX curve value"),
            }
            Ok(())
        })?;
        keys.push(key);
    }
    if !data.is_empty() {
        return Err("FX keys tail");
    }
    Ok(json!(keys))
}
fn apply(data: &[u8], p: &Package, stem: &str, v: &mut Value) -> Parse<()> {
    properties(data, p, |k, t| {
        let val = match (k, t.ty) {
            ("CoordinateSystem", 1) if t.data.len() == 1 && t.data[0] <= 7 => json!(t.data[0]),
            ("CoordinateSystem", _) => return Err("Invalid particle coordinate system"),
            ("FadeInFactor" | "FadeOutFactor", 10) => {
                let mut value = [1.; 4];
                let tail = properties(t.data, p, |axis, t| {
                    let i = match axis {
                        "X" => 0,
                        "Y" => 1,
                        "Z" => 2,
                        "W" => 3,
                        _ => return Err("FX fade axis"),
                    };
                    value[i] = number(t.data)?;
                    Ok(())
                })?;
                if !tail.is_empty() {
                    return Err("FX fade tail");
                }
                if value == [1.; 4] {
                    return Ok(());
                }
                json!(value)
            }
            ("CustomMaterials", 9) => {
                let mut r = Reader::new(t.data);
                let n = r.compact()?;
                if !(0..=256).contains(&n) {
                    return Err("FX materials");
                }
                let mut paths = Vec::new();
                for _ in 0..n {
                    let id = r.compact()?;
                    paths.push(if id == 0 {
                        String::new()
                    } else {
                        p.path(stem, id)?
                    });
                }
                if r.remaining() != 0 {
                    return Err("FX materials tail");
                }
                json!(paths)
            }
            ("ControlPoints" | "LFScaleFactors" | "HFScaleFactors", 9) => {
                let mut r = Reader::new(t.data);
                let count = r.compact()?;
                if !(0..=64).contains(&count) {
                    return Err("Beam keys");
                }
                let mut rest = r.take(r.remaining())?;
                let mut keys = Vec::new();
                for _ in 0..count {
                    let mut a = [0.; 8];
                    rest = properties(rest, p, |name, t| {
                        match (name, t.ty) {
                            ("locationratio" | "RelativeLength", 4) => a[0] = number(t.data)?,
                            ("Frequency", 4) => a[7] = number(t.data)?,
                            ("pivotLocation" | "oscillationRange" | "FrequencyScale", 10)
                                if t.data.len() == 12 =>
                            {
                                let i = if name == "oscillationRange" { 4 } else { 1 };
                                for (dst, src) in a[i..i + 3].iter_mut().zip(t.data.chunks_exact(4))
                                {
                                    *dst = number(src)?
                                }
                            }
                            _ => (),
                        }
                        Ok(())
                    })?;
                    keys.push(if k == "ControlPoints" {
                        json!(a)
                    } else {
                        json!(a[..4])
                    });
                }
                if !rest.is_empty() {
                    return Err("Beam keys tail");
                }
                json!(keys)
            }
            ("BeamEndPoints", 9) => {
                let mut r = Reader::new(t.data);
                let count = r.compact()?;
                if !(0..=128).contains(&count) {
                    return Err("Beam endpoints");
                }
                let mut rest = r.take(r.remaining())?;
                let mut points = vec![];
                for _ in 0..count {
                    let mut offset = [[0.; 2]; 3];
                    let mut weight = 1.;
                    rest = properties(rest, p, |name, t| {
                        if name.eq_ignore_ascii_case("offset") && t.ty == 10 {
                            offset = vector(&t, p, 0.)?
                        }
                        if name == "Weight" && t.ty == 4 {
                            weight = number(t.data)?
                        }
                        Ok(())
                    })?;
                    points.push(json!({"offset":offset,"weight":weight}));
                }
                if !rest.is_empty() {
                    return Err("Beam endpoints tail");
                }
                json!(points)
            }
            (
                "BranchProbability"
                | "BranchHFPointsRange"
                | "BranchSpawnAmountRange"
                | "DynamicHFNoisePointsRange"
                | "DynamicTimeBetweenNoiseRange"
                | "LineSegmentsRange"
                | "TimeBeforeVisibleRange"
                | "TimeBetweenSegmentsRange"
                | "BeamDistanceRange"
                | "InitialDelayRange"
                | "SphereRadiusRange"
                | "LifetimeRange",
                10,
            ) => {
                json!(range(t.data, p, [0.; 2])?)
            }
            (
                "DynamicHFNoiseRange"
                | "HighFrequencyNoiseRange"
                | "LowFrequencyNoiseRange"
                | "StartSizeRange"
                | "RevolutionsPerSecondRange"
                | "StartLocationRange"
                | "StartLocationPolarRange"
                | "StartVelocityRange"
                | "VelocityLossRange"
                | "ColorMultiplierRange"
                | "StartSpinRange"
                | "SpinsPerSecondRange",
                10,
            ) => json!(vector(
                &t,
                p,
                if k == "ColorMultiplierRange" { 1. } else { 0. }
            )?),
            (
                "ProjectionNormal"
                | "AxisNormal"
                | "StartBoneOffset"
                | "EndBoneOffset"
                | "StartLocationOffset"
                | "Acceleration",
                10,
            ) if t.data.len() == 12 => json!([
                number(&t.data[..4])?,
                number(&t.data[4..8])?,
                number(&t.data[8..])?
            ]),
            ("SizeScale" | "ColorScale", 9) => curve(t.data, p, k == "ColorScale")?,
            (
                "AddLocationFromOtherEmitter"
                | "AddVelocityFromOtherEmitter"
                | "RotatingSheets"
                | "RenderingDensity"
                | "BranchEmitter"
                | "AttachEmitterIndex"
                | "MaxTrailTwistAngle"
                | "AlphaRef"
                | "LowFrequencyPoints"
                | "HighFrequencyPoints"
                | "NumPoints"
                | "PointsDropRate"
                | "MinPoints"
                | "CntrPoints"
                | "MaxPointsPerTrail"
                | "MaxParticles"
                | "TextureUSubdivisions"
                | "TextureVSubdivisions"
                | "SubdivisionStart"
                | "SubdivisionEnd",
                2,
            ) => json!(i32::from_le_bytes(
                t.data.try_into().map_err(|_| "FX integer")?
            )),
            (
                "VelocityMinThreshold"
                | "VelocityMaxThreshold"
                | "LFScaleRepeats"
                | "HFScaleRepeats"
                | "BeamTextureUScale"
                | "BeamTextureVScale"
                | "SampleRate"
                | "DecayRate"
                | "RibbonWidth"
                | "MinSampleDist"
                | "MinSampleDot"
                | "PointOriginOffset"
                | "RibbonTextureUScale"
                | "RibbonTextureVScale"
                | "ScaleRatio"
                | "PointLifeTime"
                | "DistanceThreshold"
                | "Opacity"
                | "ParticlesPerSecond"
                | "InitialParticlesPerSecond"
                | "FadeInEndTime"
                | "FadeOutStartTime"
                | "SizeScaleRepeats"
                | "ColorScaleRepeats"
                | "InitialDelay",
                4,
            ) => json!(number(t.data)?),
            (
                "DetermineEndPointBy"
                | "GetPointAxisFrom"
                | "AccDrop"
                | "TrailLocation"
                | "TrailShadeType"
                | "DrawStyle"
                | "StartLocationShape"
                | "GetVelocityDirectionFrom"
                | "UseDirectionAs",
                1,
            ) => json!(t.data.first().ok_or("FX byte")?),
            (
                "Disabled"
                | "UseBranching"
                | "LinkupLifetime"
                | "UseCrossedSheets"
                | "NoiseDeterminesEndPoint"
                | "bApllyLFNoiseSmootly"
                | "bApllyBezierCurve"
                | "UseLowFrequencyScale"
                | "UseHighFrequencyScale"
                | "bUseBones"
                | "bSamplePoints"
                | "bDecayPoints"
                | "bUseInterpolation"
                | "bLengthBasedTextureU"
                | "bDecayPointsWhenStopped"
                | "bSyncDecayWhenKilled"
                | "RenderTwoSided"
                | "UseMeshBlendMode"
                | "AutomaticInitialSpawning"
                | "UniformSize"
                | "UseColorScale"
                | "UseSizeScale"
                | "UseRandomSubdivision"
                | "BlendBetweenSubdivisions"
                | "FadeIn"
                | "FadeOut"
                | "SpinParticles"
                | "AlphaTest"
                | "UseParticleColor"
                | "UseRevolution"
                | "ForcedLifeTime"
                | "RespawnDeadParticles",
                3,
            ) => json!(t.flag),
            _ => return Ok(()),
        };
        v[k] = val;
        Ok(())
    })?;
    Ok(())
}

pub(super) fn defaults(client: &Path) -> io::Result<[Value; 8]> {
    let data = read_limited(&client.join("System-ru/Engine.u"), 512 << 20)?;
    let p = package::parse(&data).map_err(invalid)?;
    if p.version != 0x0028_0084 {
        return Err(invalid("Unsupported Engine.u version"));
    }
    projectiles::verify_defaults(&data, &p)?;
    let mut base = json!({});
    let mut result = [
        Value::Null,
        Value::Null,
        Value::Null,
        skill::defaults(&data, &p)?,
        Value::Null,
        Value::Null,
        Value::Null,
        Value::Null,
    ];
    // Validated class tails for this Engine.u layout. Do not scan bytecode
    // for plausible tags in another version.
    for (name, parent, len, offset) in [
        ("ParticleEmitter", "Core.Object", 763, 72),
        ("SpriteEmitter", "Engine.ParticleEmitter", 125, 87),
        ("MeshEmitter", "Engine.ParticleEmitter", 160, 94),
        ("VertMeshEmitter", "Engine.ParticleEmitter", 164, 94),
        ("BeamEmitter", "Engine.ParticleEmitter", 137, 94),
        ("TrailEmitter", "Engine.ParticleEmitter", 122, 93),
        ("RibbonEmitter", "Engine.ParticleEmitter", 275, 93),
        ("SparkEmitter", "Engine.ParticleEmitter", 113, 94),
    ] {
        let e = p
            .exports
            .iter()
            .find(|e| e.class == 0 && p.names[e.object.name] == name)
            .ok_or_else(|| invalid("Missing emitter class"))?;
        if e.size != len || p.path("Engine", e.base).map_err(invalid)? != parent {
            return Err(invalid("Unsupported emitter class layout"));
        }
        let bytes = data
            .get(e.offset as usize + offset..e.offset as usize + len as usize)
            .ok_or_else(|| invalid("Invalid class bounds"))?;
        let mut v = base.clone();
        apply(bytes, &p, "Engine", &mut v).map_err(invalid)?;
        match name {
            "ParticleEmitter" => base = v,
            "SpriteEmitter" => result[0] = v,
            "MeshEmitter" => result[1] = v,
            "VertMeshEmitter" => result[2] = v,
            "BeamEmitter" => {
                v["Strip"] = json!("beam");
                result[4] = v
            }
            "RibbonEmitter" => {
                v["Strip"] = json!("ribbon");
                result[6] = v
            }
            "SparkEmitter" => {
                v["Strip"] = json!("spark");
                result[7] = v
            }
            _ => {
                v["Strip"] = json!("trail");
                result[5] = v
            }
        }
    }
    if result[1]["StartSizeRange"] != json!([[1., 1.], [1., 1.], [1., 1.]])
        || result[1]["UseMeshBlendMode"] != true
    {
        return Err(invalid(format!("Unexpected mesh defaults {}", result[1])));
    }
    let v = &result[0];
    if v["ProjectionNormal"] != json!([0., 0., 1.])
        || v["CoordinateSystem"] != 1
        || v["MaxParticles"] != 10
        || v["LifetimeRange"] != json!([4., 4.])
        || v["Opacity"] != json!(1.)
        || v["DrawStyle"] != 3
    {
        return Err(invalid("Unexpected particle defaults"));
    }
    Ok(result)
}

// The Salvation class defaults carry the actual Emitters order, including
// nulls and unsupported emitters. Never use the order of the filtered scene.
#[derive(Default)]
struct Owner {
    rotating: bool,
    rate: [i32; 3],
    refs: Vec<i32>,
    lit: bool,
    no_dynamic: bool,
    glow: Option<f32>,
    light: bool,
    kind: u8,
    brightness: u8,
    radius: f32,
    duration: f32,
}
// Native derived properties (e.g. Speed and projector settings) can precede Emitters.
fn class_properties<'a>(b: &'a [u8], name: &str) -> Option<&'a [u8]> {
    // Compact indices in the class header vary. Match the complete package-specific trailer.
    let marker = if name.eq_ignore_ascii_case("LineageEffect_Br.u") {
        [3, 50, 48, 49, 138, 47, 0]
    } else if name.eq_ignore_ascii_case("LineageEffect2.u") {
        [3, 58, 57, 55, 137, 56, 0]
    } else {
        [3, 56, 57, 58, 136, 55, 0]
    };
    let offset = (82..=96).find(|i| b.get(*i..*i + 7) == Some(&marker[..]))?;
    b.get(offset + 7..)
}
fn owner_defaults(data: &[u8], p: &Package, owner: i32, name: &str) -> Option<Owner> {
    if p.version != 0x0028_0084 || owner <= 0 {
        return None;
    }
    let class = p.exports.get(owner as usize - 1)?;
    if class.class != 0 {
        return None;
    }
    let body = data
        .get(class.offset as usize..)?
        .get(..class.size as usize)?;
    let bytes = class_properties(body, name)?;
    let mut out = Owner::default();
    let tail = properties(bytes, p, |k, t| {
        match (k, t.ty) {
            ("bRotEmitter", 3) => out.rotating = t.flag,
            ("RotPerSecond", 10) if t.data.len() == 12 => {
                let mut r = Reader::new(t.data);
                out.rate = [r.word()? as i32, r.word()? as i32, r.word()? as i32];
            }
            ("RotPerSecond" | "bRotEmitter", _) => return Err("invalid emitter rotation"),
            ("bUnlit", 3) => out.lit = !t.flag,
            ("bUseDynamicLights", 3) => out.no_dynamic = !t.flag,
            ("ScaleGlow", 4) => out.glow = Some(number(t.data)?),
            ("bUseLight", 3) => out.light = t.flag,
            ("LightType", 1) => out.kind = *t.data.first().ok_or("FX light type")?,
            ("LightBrightness", 1) => out.brightness = *t.data.first().ok_or("FX brightness")?,
            ("LightRadius", 4) => out.radius = number(t.data)?,
            ("EL_LifeSpan", 4) => out.duration = number(t.data)?,
            _ => {}
        }
        if k == "Emitters" && t.ty == 9 {
            let mut r = Reader::new(t.data);
            let n = r.compact()?;
            if !(1..=4096).contains(&n) {
                return Err("FX emitter count");
            }
            let mut ids = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let id = r.compact()?;
                if id != 0
                    && !p
                        .exports
                        .get((id as usize).wrapping_sub(1))
                        .is_some_and(|e| e.object.outer == owner)
                {
                    // Foreign exports keep their slot but cannot be resolved as local layers.
                    ids.push(0);
                    continue;
                }
                ids.push(id);
            }
            if r.remaining() != 0 {
                return Err("FX emitter list");
            }
            out.refs = ids;
        }
        Ok(())
    })
    .ok()?;
    if !tail.is_empty() && tail != [0] {
        return None;
    }
    (!out.refs.is_empty()).then_some(out)
}

pub(super) fn index(db: &Connection, path: &Path, defaults: &[Value; 8]) -> io::Result<()> {
    sql(db.execute_batch("CREATE TABLE IF NOT EXISTS projectile_parameters(
 effect TEXT COLLATE NOCASE PRIMARY KEY REFERENCES effects(path) ON DELETE CASCADE,speed REAL NOT NULL,acceleration REAL NOT NULL) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS skill_phase_entries(
 effect TEXT COLLATE NOCASE REFERENCES effects(path) ON DELETE CASCADE,pos INTEGER,phase TEXT NOT NULL,slot INTEGER NOT NULL,
 reference INTEGER NOT NULL,relation TEXT NOT NULL,PRIMARY KEY(effect,pos),UNIQUE(effect,phase,slot)) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS skill_commands(
 effect TEXT COLLATE NOCASE PRIMARY KEY REFERENCES effects(path) ON DELETE CASCADE, parameters TEXT NOT NULL) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS skill_emitter_parameters(
 effect TEXT COLLATE NOCASE,reference INTEGER,parameters TEXT NOT NULL,PRIMARY KEY(effect,reference),
 FOREIGN KEY(effect,reference) REFERENCES emitters(effect,reference) ON DELETE CASCADE) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS mesh_emitter_parameters(
 effect TEXT COLLATE NOCASE,reference INTEGER,enabled INTEGER NOT NULL,capacity INTEGER,rate REAL,life_min REAL,life_max REAL,style INTEGER,
 parameters TEXT,issue TEXT,PRIMARY KEY(effect,reference),FOREIGN KEY(effect,reference) REFERENCES emitters(effect,reference) ON DELETE CASCADE) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS sprite_packages(
 package TEXT COLLATE NOCASE PRIMARY KEY REFERENCES effect_packages(file) ON DELETE CASCADE,version INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS sprite_parameters(
 effect TEXT COLLATE NOCASE,reference INTEGER,enabled INTEGER NOT NULL,capacity INTEGER,rate REAL,life_min REAL,life_max REAL,style INTEGER,
 parameters TEXT,issue TEXT,PRIMARY KEY(effect,reference),FOREIGN KEY(effect,reference) REFERENCES emitters(effect,reference) ON DELETE CASCADE) WITHOUT ROWID;"))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("FX package"))?;
    let skill_package = name.eq_ignore_ascii_case("LineageSkillEffect.u");
    let version = 18;
    if sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sprite_packages WHERE package=? AND version=?)",
        params![name, version],
        |r| r.get::<_, bool>(0),
    ))? {
        return Ok(());
    }
    let data = read_limited(path, 512 << 20)?;
    let p = package::parse(&data).map_err(invalid)?;
    if skill_package {
        skill::index(db, &data, &p, name, &defaults[3])?;
        index_phases(
            db,
            &data,
            &p,
            name,
            &commands::cameras(&path.with_file_name("CameraEffectInfo.u"))?,
        )?;
    } else {
        commands::index(db, &data, &p, name)?;
        projectiles::index(db, &data, &p, name)?;
    }
    let mut query=sql(db.prepare("SELECT e.effect,e.reference,e.kind FROM effects f JOIN emitters e ON e.effect=f.path WHERE f.package=? AND e.kind IN ('SpriteEmitter','MeshEmitter','VertMeshEmitter','BeamEmitter','TrailEmitter','RibbonEmitter','SparkEmitter') AND e.issue IS NULL"))?;
    let mut insert =
        sql(db.prepare("INSERT OR REPLACE INTO sprite_parameters VALUES(?,?,?,?,?,?,?,?,?,?)"))?;
    let mut meshes = sql(
        db.prepare("INSERT OR REPLACE INTO mesh_emitter_parameters VALUES(?,?,?,?,?,?,?,?,?,?)")
    )?;
    let stem = path
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("FX package stem"))?;
    let mut owners = std::collections::HashMap::new();
    let mut rows = sql(query.query([name]))?;
    while let Some(row) = sql(rows.next())? {
        let key: String = sql(row.get(0))?;
        let id: i32 = sql(row.get(1))?;
        let e = p
            .exports
            .get((id as usize).wrapping_sub(1))
            .ok_or_else(|| invalid("Stale emitter reference"))?;
        let body = data
            .get(e.offset as usize..)
            .and_then(|x| x.get(..e.size as usize))
            .ok_or_else(|| invalid("Invalid emitter extent"))?;
        let kind: String = sql(row.get(2))?;
        let vertex = kind == "VertMeshEmitter";
        let mesh = vertex || kind == "MeshEmitter";
        let mut v = defaults[match kind.as_str() {
            "BeamEmitter" => 4,
            "TrailEmitter" => 5,
            "RibbonEmitter" => 6,
            "SparkEmitter" => 7,
            "VertMeshEmitter" => 2,
            _ => usize::from(mesh),
        }]
        .clone();
        let issue = apply(body, &p, stem, &mut v).err();
        v["EmitterRef"] = json!(id);
        let owner = owners
            .entry(e.object.outer)
            .or_insert_with(|| owner_defaults(&data, &p, e.object.outer, name));
        if let Some(owner) = owner {
            if owner.rotating && owner.rate != [0; 3] {
                // Rotator units are signed rates, not wrapped absolute angles.
                v["EmitterRotationRate"] = json!(owner.rate.map(|x| x as f32 * (360. / 65536.)));
            }
            if mesh && owner.lit {
                v["SceneLighting"] = json!(true)
            }
            if mesh && owner.no_dynamic {
                v["bUseDynamicLights"] = json!(false)
            }
            if let Some(glow) = owner.glow {
                v["ScaleGlow"] = json!(glow)
            }
            if owner.light && owner.kind == 10 && owner.radius > 0. && owner.duration > 0. {
                v["EmitterLight"] =
                    json!([owner.radius, owner.duration, owner.brightness as f32 / 255.]);
            }
        }
        if v["AlphaRef"].is_null() {
            v.as_object_mut().unwrap().remove("AlphaTest");
        }
        if let Some(fields) = v.as_object_mut() {
            for k in [
                "AddLocationFromOtherEmitter",
                "AddVelocityFromOtherEmitter",
                "AttachEmitterIndex",
                "BranchEmitter",
            ] {
                // BranchEmitter is an array slot, never a global export number.
                // Preserve unresolved slots so the inspector can explain a missing branch.
                let index = if k == "BranchEmitter" {
                    fields.get(k).and_then(Value::as_u64)
                } else {
                    fields.remove(k).and_then(|x| x.as_u64())
                };
                if let Some(index) = index
                    && let Some(&target) = owner.as_ref().and_then(|a| a.refs.get(index as usize))
                    && target > 0
                    && target != id
                {
                    fields.insert(format!("{k}Ref"), json!(target));
                }
            }
        }
        if vertex {
            // Package digests may already be cached by a pre-VertexMesh index.
            let fields = props(&data, &p, e, stem).map_err(invalid)?;
            sql(db.execute(
                "UPDATE emitters SET mesh=? WHERE effect=? AND reference=?",
                params![fields.mesh, key, id],
            ))?;
        }
        if let Some(delay) = v["InitialDelayRange"][0].as_f64() {
            v["InitialDelay"] = json!(delay);
        }
        let enabled = issue.is_none()
            && v["Disabled"] != true
            && v["Opacity"].as_f64().is_some_and(|x| x > 0.);
        let max = v["MaxParticles"].take().as_i64();
        let rate = v["InitialParticlesPerSecond"].take().as_f64();
        let life = v["LifetimeRange"].take();
        let style = v["DrawStyle"].take().as_i64();
        if let Some(fields) = v.as_object_mut() {
            fields.retain(|_, v| !v.is_null())
        }
        let stmt = if mesh { &mut meshes } else { &mut insert };
        sql(stmt.execute(params![
            key,
            id,
            enabled,
            max,
            rate,
            life[0].as_f64(),
            life[1].as_f64(),
            style,
            v.to_string(),
            issue
        ]))?;
    }
    sql(db.execute(
        "INSERT OR REPLACE INTO sprite_packages VALUES(?,?)",
        params![name, version],
    ))?;
    Ok(())
}

#[test]
fn sprite_range_and_curve_bounds() {
    let p = Package {
        version: 0,
        flags: 0,
        names: vec!["None".into(), "Max".into(), "Min".into()],
        imports: vec![],
        exports: vec![],
    };
    assert_eq!(
        range(&[2, 36, 0, 0, 128, 63, 1, 36, 0, 0, 0, 64, 0], &p, [0.; 2]).unwrap(),
        [1., 2.]
    );
    assert!(range(&[2, 36, 0], &p, [0.; 2]).is_err());
    assert!(curve(&[65, 1], &p, false).is_err());
}

// Salvation L2SkillEffect class defaults. Compact object indices vary in size.
// Require the class tail marker, a complete property list, and local ownership.
struct PhaseEntry {
    reference: i32,
    phase: String,
    slot: i32,
    relation: &'static str,
}
struct Scenario {
    entries: Vec<PhaseEntry>,
    flight: f32,
    commands: Value,
}
fn skill_phases(data: &[u8], p: &Package, owner: i32, cameras: &Value) -> Parse<Scenario> {
    let e = p.exports.get((owner - 1) as usize).ok_or("skill owner")?;
    let start = e.offset as usize;
    let b = data
        .get(start..start + e.size as usize)
        .ok_or("skill bounds")?;

    for i in 88..=92 {
        if b.get(i - 8..i) != Some(&[3, 8, 12, 10, 135, 9, 1, 11]) {
            continue;
        }
        let mut actions = vec![];
        let mut commands = json!({});
        let mut flight = 0.;
        let rest = properties(&b[i..], p, |key, t| {
            match (key, t.ty) {
                (
                    "CastingAction" | "PreshotAction" | "ShotAction" | "ChannelingAction"
                    | "ExplosionAction" | "UnionTargetAction",
                    9,
                ) => {
                    let mut r = Reader::new(t.data);
                    let count = r.compact()?;
                    if !(0..=128).contains(&count) {
                        return Err("skill action count");
                    }
                    for slot in 0..count {
                        let reference = r.compact()?;
                        let relation = if reference == 0 {
                            "empty"
                        } else if reference > 0
                            && p.exports
                                .get((reference - 1) as usize)
                                .is_some_and(|e| e.object.outer == owner)
                        {
                            "local"
                        } else {
                            "foreign"
                        };
                        actions.push(PhaseEntry {
                            reference,
                            phase: key.into(),
                            slot,
                            relation,
                        });
                    }
                    if r.remaining() != 0 {
                        return Err("skill action tail");
                    }
                }
                ("FlyingTime", 4) => flight = number(t.data)?,
                ("CastingCameraEffectInfoClass" | "ShotCameraEffectInfoClass", 5) => {
                    let id = Reader::new(t.data).compact()?;
                    if id != 0 {
                        let path = p.path("LineageSkillEffect", id)?;
                        commands[key] = json!({"path":path,"settings":cameras[&path]});
                    }
                }
                (_, 3) => commands[key] = json!(t.flag),
                _ => {}
            }
            Ok(())
        })?;
        if rest.is_empty() {
            return Ok(Scenario {
                entries: actions,
                flight,
                commands,
            });
        }
    }
    Err("unknown skill defaults")
}
fn index_phases(
    db: &Connection,
    data: &[u8],
    p: &Package,
    name: &str,
    cameras: &Value,
) -> io::Result<()> {
    let mut stmt = sql(db.prepare(
        "SELECT path,reference FROM effects WHERE package=? AND base='Engine.L2SkillEffect'",
    ))?;
    let mut rows = sql(stmt.query([name]))?;
    let mut write=sql(db.prepare("UPDATE skill_emitter_parameters SET parameters=json_set(parameters,'$.Action',?1,'$.FlyingTime',?2) WHERE effect=?3 AND reference=?4"))?;
    let mut clear = sql(db.prepare("DELETE FROM skill_phase_entries WHERE effect=?"))?;
    let mut insert = sql(db.prepare("INSERT INTO skill_phase_entries VALUES(?,?,?,?,?,?)"))?;
    let mut failures = 0;
    while let Some(r) = sql(rows.next())? {
        let id = sql(r.get::<_, i32>(1))?;
        let path = sql(r.get::<_, String>(0))?;
        sql(clear.execute([&path]))?;
        match skill_phases(data, p, id, cameras) {
            Ok(Scenario {
                entries,
                flight,
                commands,
            }) => {
                sql(db.execute(
                    "INSERT OR REPLACE INTO skill_commands VALUES(?,?)",
                    params![path, commands.to_string()],
                ))?;
                for (pos, entry) in entries.into_iter().enumerate() {
                    sql(insert.execute(params![
                        path,
                        pos as i64,
                        entry.phase,
                        entry.slot,
                        entry.reference,
                        entry.relation
                    ]))?;
                    if entry.relation == "local" {
                        sql(write.execute(params![entry.phase, flight, path, entry.reference]))?;
                    }
                }
            }
            Err(reason) => {
                failures += 1;
                if failures <= 3 {
                    println!("{path} {reason}");
                }
            }
        }
    }
    println!("Unknown skill class defaults: {failures}");
    Ok(())
}

#[test]
#[ignore = "Reads actor class defaults in the local Salvation client"]
fn salvation_pawn_scale_fields() {
    let root =
        std::path::PathBuf::from(std::env::var_os("L2_CLIENT_ROOT").unwrap()).join("System-ru");
    let bytes = read_limited(&root.join("Engine.u"), 512 << 20).unwrap();
    let engine = package::parse(&bytes).unwrap();
    let pawn = engine
        .exports
        .iter()
        .find(|e| e.class == 0 && engine.names[e.object.name] == "Pawn")
        .unwrap();
    assert_eq!(pawn.size, 3034);
    let body = &bytes[pawn.offset as usize..(pawn.offset + pawn.size) as usize];
    // Known property boundary within this build's Pawn defaults.
    let mut factors = vec![];
    let rest = properties(&body[2793..], &engine, |name, t| {
        if matches!(name, "CastingEffectScale" | "fProjectedTargetEffectScale") {
            assert_eq!(t.ty, 4);
            factors.push((name.to_owned(), number(t.data)?));
        }
        Ok(())
    })
    .unwrap();
    assert!(rest.is_empty());
    assert_eq!(
        factors,
        vec![
            ("CastingEffectScale".to_owned(), 1.),
            ("fProjectedTargetEffectScale".to_owned(), 1.)
        ]
    );
    // Checked default property blocks for these classes only. A radius is not
    // a replacement for either class-specific multiplier.
    for (package, name, start, field, value, radius, height) in [
        (
            "LineageMonster",
            "giant_leech",
            90,
            "CastingEffectScale",
            0.4,
            70.,
            29.,
        ),
        (
            "LineageMonster",
            "giant_leech_60p",
            90,
            "CastingEffectScale",
            0.4,
            30.,
            16.,
        ),
        (
            "LineageMonster11",
            "lindvior_mage",
            91,
            "fProjectedTargetEffectScale",
            0.5,
            30.,
            50.,
        ),
        (
            "LineageNpc4",
            "beautyshop_manager",
            89,
            "fProjectedTargetEffectScale",
            0.5,
            8.,
            20.,
        ),
    ] {
        let data = read_limited(&root.join(format!("{package}.u")), 512 << 20).unwrap();
        let p = package::parse(&data).unwrap();
        assert_eq!(p.version, 0x0028_0084);
        let e = p
            .exports
            .iter()
            .find(|e| e.class == 0 && p.names[e.object.name] == name)
            .unwrap();
        let mut values = [None; 3];
        let tail = properties(
            &data[e.offset as usize + start..(e.offset + e.size) as usize],
            &p,
            |k, t| {
                if let Some(i) = [field, "CollisionRadius", "CollisionHeight"]
                    .iter()
                    .position(|&s| s == k)
                {
                    assert_eq!(t.ty, 4);
                    values[i] = Some(number(t.data)?);
                }
                Ok(())
            },
        )
        .unwrap();
        assert!(tail.is_empty() || tail == [0]);
        assert_eq!(values, [value, radius, height].map(Some), "{name}");
    }
}
