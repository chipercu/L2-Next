//! Project layers override a stable client path. Re-indexing client packages
//! cannot cascade into artist edits. Both clip cues and the stage read here.
use super::*;
use rusqlite::OptionalExtension;
use std::collections::BTreeMap;
mod skill;

const TABLES: &str = "CREATE TABLE IF NOT EXISTS project_effects(
 path TEXT PRIMARY KEY COLLATE NOCASE, title TEXT NOT NULL, revision TEXT NOT NULL,
 imported INTEGER NOT NULL, removed INTEGER NOT NULL DEFAULT 0);
 CREATE TABLE IF NOT EXISTS project_sprites(
 path TEXT COLLATE NOCASE REFERENCES project_effects(path) ON DELETE CASCADE,
 pos INTEGER NOT NULL, name TEXT NOT NULL, enabled INTEGER NOT NULL, texture TEXT NOT NULL,
 source TEXT NOT NULL, capacity INTEGER NOT NULL, rate REAL NOT NULL, style INTEGER NOT NULL,
 parameters TEXT NOT NULL, PRIMARY KEY(path,pos)) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS project_emitter_meshes(
 path TEXT COLLATE NOCASE,pos INTEGER NOT NULL, model TEXT NOT NULL, object TEXT NOT NULL,
 PRIMARY KEY(path,pos),FOREIGN KEY(path,pos) REFERENCES project_sprites(path,pos) ON DELETE CASCADE) WITHOUT ROWID;
 CREATE TABLE IF NOT EXISTS project_effect_versions(
 path TEXT PRIMARY KEY COLLATE NOCASE REFERENCES project_effects(path) ON DELETE CASCADE,
 version INTEGER NOT NULL);";
fn has(db: &Connection, name: &str) -> io::Result<bool> {
    sql(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    ))
}
#[derive(Serialize, Deserialize, Clone)]
struct Layer {
    #[serde(skip_deserializing, skip_serializing_if = "Value::is_null")]
    animation: Value,
    #[serde(skip_deserializing)]
    sections: Vec<Section>,
    name: String,
    enabled: bool,
    texture: String,
    // None is a sprite, Some("") is a mesh with an unresolved client path.
    #[serde(default)]
    mesh: Option<String>,
    #[serde(default, rename = "meshSource")]
    mesh_source: String,
    source: String,
    count: u32,
    rate: f32,
    style: i32,
    params: Value,
}
impl Layer {
    fn validate(&self, db: &Connection) -> io::Result<()> {
        let bad = || invalid(format!("Некорректные параметры эмиттера {}", self.name));
        if self.name.trim().is_empty()
            || self.name.len() > 160
            || self.source.len() > 1024
            || !(1..=100000).contains(&self.count)
            || !self.rate.is_finite()
            || !(0.0..=1e9).contains(&self.rate)
            || self.enabled && self.rate == 0.
            || !(0..=255).contains(&self.style)
        {
            return Err(bad());
        }
        if !self.texture.is_empty()
            && (!self.texture.starts_with("tex-")
                || !sql(db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM assets WHERE kind='texture' AND id=?)",
                    [&self.texture],
                    |r| r.get::<_, bool>(0),
                ))?)
        {
            return Err(invalid("Текстура отсутствует в проекте"));
        }
        if let Some(id) = &self.mesh {
            if self.mesh_source.len() > 1024
                || if id.is_empty() {
                    self.mesh_source.is_empty()
                } else {
                    !sql(db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM assets WHERE kind='model' AND id=?)",
                        [id],
                        |r| r.get::<_, bool>(0),
                    ))?
                }
            {
                return Err(invalid("Выберите статическую модель из проекта"));
            }
        } else if self.enabled
            && self.texture.is_empty()
            && self.source.is_empty()
            && self.params["Strip"] != "spark"
        {
            return Err(invalid("Выберите текстуру для эмиттера"));
        }
        let p = &self.params;
        let number = |x: &Value| x.as_f64().is_some_and(|n| n.is_finite() && n.abs() <= 1e9);
        let vector = |v: &Value, n| {
            v.as_array()
                .is_some_and(|a| a.len() == n && a.iter().all(&number))
        };
        let ranges = |v: &Value| {
            v.as_array()
                .is_some_and(|a| a.len() == 3 && a.iter().all(|x| vector(x, 2)))
        };
        if !vector(&p["LifetimeRange"], 2)
            || p["LifetimeRange"][0].as_f64().unwrap_or_default() <= 0.
            || p["LifetimeRange"][1].as_f64().unwrap_or_default() <= 0.
            || !p["Opacity"]
                .as_f64()
                .is_some_and(|n| (0.0..=if p["Strip"] == "ribbon" { 2. } else { 1. }).contains(&n))
            || !ranges(&p["StartSizeRange"])
            || !ranges(&p["ColorMultiplierRange"])
        {
            return Err(bad());
        }
        for (k, v) in p.as_object().ok_or_else(bad)? {
            let valid = match k.as_str() {
                "StartSizeRange"
                | "ColorMultiplierRange"
                | "StartVelocityRange"
                | "VelocityLossRange"
                | "StartLocationRange"
                | "StartLocationPolarRange"
                | "SpinsPerSecondRange"
                | "RevolutionsPerSecondRange"
                | "StartSpinRange" => ranges(v),
                "Strip" => matches!(v.as_str(), Some("ribbon" | "spark" | "beam" | "trail")),
                "NumPoints" => v.as_u64().is_some_and(|n| (2..=128).contains(&n)),
                "SampleRate" => v.as_f64().is_some_and(|n| (0.0001..=10.).contains(&n)),
                "RibbonWidth" => v.as_f64().is_some_and(|n| (0.001..=10000.).contains(&n)),
                "ParticlesPerSecond" => v.as_f64().is_some_and(|x| (0.0..=1e9).contains(&x)),
                "EmitterRotationRate"
                | "ProjectionNormal"
                | "AxisNormal"
                | "StartBoneOffset"
                | "EndBoneOffset" => vector(v, 3),
                "AccDrop"
                | "GetPointAxisFrom"
                | "TrailLocation"
                | "TrailShadeType"
                | "DetermineEndPointBy" => v.as_u64().is_some_and(|n| n <= 255),
                "DecayRate"
                | "MinSampleDist"
                | "MinSampleDot"
                | "PointOriginOffset"
                | "RibbonTextureUScale"
                | "RibbonTextureVScale"
                | "ScaleRatio"
                | "VelocityMinThreshold"
                | "VelocityMaxThreshold"
                | "LFScaleRepeats"
                | "HFScaleRepeats"
                | "BeamTextureUScale"
                | "BeamTextureVScale"
                | "PointLifeTime"
                | "DistanceThreshold" => number(v),
                "DynamicHFNoiseRange" | "HighFrequencyNoiseRange" | "LowFrequencyNoiseRange" => {
                    ranges(v)
                }
                "BeamEndPoints" => v.as_array().is_some_and(|a| {
                    a.len() <= 128
                        && a.iter()
                            .all(|e| ranges(&e["offset"]) && number(&e["weight"]))
                }),
                "BranchProbability"
                | "BranchHFPointsRange"
                | "BranchSpawnAmountRange"
                | "DynamicHFNoisePointsRange"
                | "DynamicTimeBetweenNoiseRange"
                | "LineSegmentsRange"
                | "TimeBeforeVisibleRange"
                | "TimeBetweenSegmentsRange"
                | "BeamDistanceRange"
                | "SphereRadiusRange"
                | "InitialDelayRange"
                | "LifetimeRange" => vector(v, 2),
                "CustomMaterials" => v.as_array().is_some_and(|a| {
                    a.len() <= 256
                        && a.iter()
                            .all(|s| s.as_str().is_some_and(|s| s.len() <= 1024))
                }),
                "Acceleration" | "StartLocationOffset" => vector(v, 3),
                "FadeInFactor" | "FadeOutFactor" => {
                    vector(v, 4)
                        && v.as_array()
                            .unwrap()
                            .iter()
                            .all(|x| (0.0..=8.0).contains(&x.as_f64().unwrap()))
                }
                "EmitterLight" => {
                    vector(v, 3)
                        && v[0].as_f64().is_some_and(|x| (0.01..=10000.).contains(&x))
                        && v[1].as_f64().is_some_and(|x| (0.001..=600.).contains(&x))
                        && v[2].as_f64().is_some_and(|x| (0.0..=8.).contains(&x))
                }
                "SoftDistanceCm" => v.as_f64().is_some_and(|x| (0.0..=100.).contains(&x)),
                "ScaleGlow" => v.as_f64().is_some_and(|x| (0.0..=16.).contains(&x)),
                "AlphaRef" => v.as_u64().is_some_and(|x| x <= 255),
                "ControlPoints" => v
                    .as_array()
                    .is_some_and(|keys| keys.len() <= 64 && keys.iter().all(|x| vector(x, 8))),
                "LFScaleFactors" | "HFScaleFactors" | "SizeScale" | "ColorScale" => v
                    .as_array()
                    .is_some_and(|keys| keys.len() <= 64 && keys.iter().all(|x| vector(x, 4))),
                "PointsDropRate"
                | "MinPoints"
                | "CntrPoints"
                | "HighFrequencyPoints"
                | "RotatingSheets"
                | "RenderingDensity"
                | "BranchEmitter"
                | "BranchEmitterRef"
                | "AttachEmitterIndexRef"
                | "MaxTrailTwistAngle"
                | "LowFrequencyPoints"
                | "MaxPointsPerTrail"
                | "AddLocationFromOtherEmitter"
                | "AddVelocityFromOtherEmitter"
                | "EmitterRef"
                | "AddLocationFromOtherEmitterRef"
                | "AddVelocityFromOtherEmitterRef"
                | "TextureUSubdivisions"
                | "TextureVSubdivisions"
                | "SubdivisionStart"
                | "SubdivisionEnd" => v.as_i64().is_some_and(|x| i32::try_from(x).is_ok()),
                "RandomSubdivisionStep" => v.as_u64().is_some_and(|n| (1..=16384).contains(&n)),
                "CoordinateSystem" => v.as_u64().is_some_and(|n| n <= 7),
                "UseDirectionAs" | "StartLocationShape" | "GetVelocityDirectionFrom" => {
                    v.as_u64().is_some_and(|x| x <= 255)
                }
                "InitialDelay" | "Opacity" | "FadeInEndTime" | "FadeOutStartTime"
                | "ColorScaleRepeats" | "SizeScaleRepeats" => number(v),
                _ => v.is_boolean(),
            };
            if !valid {
                return Err(bad());
            }
        }
        Ok(())
    }
}
// Derived from current assignments on open. Never accept cached asset ids
// from a saved layer as the source of a model's material bindings.
#[derive(Clone, Serialize)]
struct Section {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    graphs: Vec<Value>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    sequences: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Value::is_null")]
    animation: Value,
    slot: i64,
    texture: String,
    name: String,
    mode: Option<String>,
    cutoff: Option<u8>,
    missing: Option<String>,
}

// Read only documents reached from the selected emitter. The startup
// library is paged and does not contain the complete material catalog.
fn particle_graphs(db: &Connection, id: &str) -> io::Result<Vec<Value>> {
    let mut queue = vec![id.to_owned()];
    let mut seen = BTreeSet::new();
    let mut graphs = vec![];
    let mut budget = 2 << 20;
    while let Some(key) = queue.pop() {
        if !seen.insert(key.clone()) {
            continue;
        }
        if seen.len() > 96 {
            return Err(invalid("FX material dependency limit"));
        }
        let path: Option<String> = sql(db
            .query_row(
                "SELECT path FROM assets WHERE id=? AND kind='material'",
                [&key],
                |r| r.get(0),
            )
            .optional())?;
        let Some(path) = path else { continue };
        let bytes = registry::document(db, &path, budget)?;
        budget -= bytes.len();
        let graph: Value = serde_json::from_slice(&bytes)?;
        if let Some(fields) = graph["fields"].as_object() {
            for child in fields
                .values()
                .filter_map(Value::as_str)
                .filter(|s| s.starts_with("mat-"))
            {
                queue.push(child.to_owned());
            }
        }
        graphs.push(json!({"id":key,"graph":graph}));
    }
    Ok(graphs)
}
// Some client texture chains specify the rate only on the entry
// texture. Preserve explicit settings and inherit only absent rate fields.
fn frame_times(clip: &l2_material::clip::Clip) -> (Option<f32>, Vec<f64>, bool) {
    if let Ok(fps) = clip.rate() {
        return (Some(fps), vec![], false);
    }
    if clip.timing.iter().any(|v| v.prime_count.unwrap_or(0) > 0) {
        return (None, vec![], false);
    }
    let mut rate = None;
    let mut approximate = false;
    let mut times = Vec::new();
    let mut seconds = 0.;
    let mut varying = false;
    for t in &clip.timing {
        let positive = |v: &f32| v.is_finite() && *v > 0.;
        let next = match (
            t.min_frame_rate.filter(positive),
            t.max_frame_rate.filter(positive),
        ) {
            (Some(a), Some(b)) => {
                approximate |= a != b;
                Some(a * 0.5 + b * 0.5)
            }
            (Some(v), None) | (None, Some(v)) => {
                approximate = true;
                Some(v)
            }
            _ => rate,
        };
        let Some(fps) = next else {
            return (None, vec![], false);
        };
        varying |= rate.is_some() && rate != next;
        seconds += 1. / f64::from(fps);
        times.push(seconds);
        rate = next;
    }
    if varying {
        (Some((times.len() as f64 / seconds) as f32), times, true)
    } else {
        (rate, vec![], approximate)
    }
}
fn animation(db: &Connection, texture: &str) -> io::Result<Value> {
    let Some(hash) = texture.strip_prefix("tex-").filter(|s| s.len() == 32) else {
        return Ok(Value::Null);
    };
    let path: Option<String> = sql(db
        .query_row(
            "SELECT path FROM assets WHERE id=? AND kind='textureAnimation'",
            [format!("ani-{hash}")],
            |r| r.get(0),
        )
        .optional())?;
    let Some(path) = path else {
        return Ok(Value::Null);
    };
    let clip: l2_material::clip::Clip =
        serde_json::from_slice(&registry::document(db, &path, 1 << 20)?)?;
    clip.validate().map_err(invalid)?;
    let (fps, ends, approximate) = frame_times(&clip);
    Ok(
        json!({"frames":clip.frames,"fps":fps,"loopStart":clip.loop_start,"ends":ends,"approximate":approximate}),
    )
}
fn model_sections(db: &Connection, model: &str, params: &Value) -> io::Result<Vec<Section>> {
    if model.is_empty() {
        return Ok(vec![]);
    }
    let custom = params["CustomMaterials"].as_array();
    // GLB primitive order is pos. UE overrides and assignments use the
    // original slot number, which can be sparse or shared by sections.
    let mut stmt=sql(db.prepare_cached("SELECT s.slot,CASE WHEN a.id IS NULL THEN s.resolved ELSE a.target END
      FROM mesh_slots s LEFT JOIN assignments a ON a.id=s.id AND a.slot=s.slot WHERE s.id=? ORDER BY s.pos"))?;
    let mut lookup = sql(db.prepare_cached(
        "SELECT CASE WHEN count(*)=1 THEN min(id) END FROM assets INDEXED BY asset_object
      WHERE substr(source,instr(source,':')+1) COLLATE NOCASE=? AND kind IN ('texture','material')",
    ))?;
    let mut bind=sql(db.prepare_cached("SELECT coalesce(t.id,''),a.name,coalesce(m.mode,u.mode,nullif(d.mode,'opaque')),coalesce(m.alpha_ref,u.alpha_ref,d.alpha_ref)
      FROM assets a LEFT JOIN materials m ON m.id=a.id LEFT JOIN assets t ON t.id=coalesce(m.texture,a.id) AND t.kind='texture'
      LEFT JOIN texture_settings u ON u.id=t.id AND u.custom=1
      LEFT JOIN texture_settings d ON d.id=t.id AND d.custom=0 WHERE a.id=? AND (t.id IS NOT NULL OR m.id IS NOT NULL)"))?;
    let mut rows = sql(stmt.query([model]))?;
    let mut sections = vec![];
    while let Some(row) = sql(rows.next())? {
        let slot: i64 = sql(row.get(0))?;
        let base: Option<String> = sql(row.get(1))?;
        let object = custom
            .and_then(|a| a.get(slot as usize))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let override_id: Option<String> = if let Some(path) = object {
            sql(lookup.query_row([path], |r| r.get(0)))?
        } else {
            None
        };
        let mut section = Section {
            graphs: vec![],
            sequences: BTreeMap::new(),
            animation: Value::Null,
            slot,
            texture: String::new(),
            name: String::new(),
            mode: None,
            cutoff: None,
            missing: object.map(str::to_owned),
        };
        for (id, is_override) in [(override_id, true), (base, false)] {
            if let Some(id) = id
                && let Some((texture, name, mode, cutoff)) = sql(bind
                    .query_row([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .optional())?
            {
                section.texture = texture;
                if id.starts_with("mat-") {
                    section.graphs = particle_graphs(db, &id)?;
                    let mut textures = BTreeSet::new();
                    for node in &section.graphs {
                        let g = &node["graph"];
                        for texture in g["fields"]
                            .as_object()
                            .into_iter()
                            .flat_map(|m| m.values())
                            .chain([&g["texture"]])
                            .chain(
                                g["program"]["layers"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .map(|l| &l["texture"]),
                            )
                            .filter_map(Value::as_str)
                            .filter(|s| s.starts_with("tex-"))
                        {
                            if textures.len() < 64 && textures.insert(texture) {
                                let seq = animation(db, texture)?;
                                if !seq.is_null() {
                                    section.sequences.insert(texture.to_owned(), seq);
                                }
                            }
                        }
                    }
                    if section.texture.is_empty() {
                        section.texture = section
                            .graphs
                            .iter()
                            .find_map(|node| {
                                let g = &node["graph"];
                                [
                                    &g["texture"],
                                    &g["fields"]["Diffuse"],
                                    &g["fields"]["Material"],
                                    &g["program"]["layers"][0]["texture"],
                                ]
                                .into_iter()
                                .filter_map(Value::as_str)
                                .find(|v| v.starts_with("tex-"))
                            })
                            .unwrap_or_default()
                            .to_owned()
                    }
                } else {
                    section.animation = animation(db, &section.texture)?;
                }
                section.name = name;
                section.mode = mode;
                section.cutoff = cutoff;
                if is_override {
                    section.missing = None;
                }
                break;
            }
        }
        sections.push(section)
    }
    Ok(sections)
}
fn common_texture(sections: &[Section]) -> String {
    sections
        .first()
        .filter(|first| sections.iter().all(|s| s.texture == first.texture))
        .map(|s| s.texture.clone())
        .unwrap_or_default()
}
fn originals(db: &Connection, path: &str, mesh: bool) -> io::Result<Vec<Layer>> {
    let (table, field, kind) = if mesh {
        ("mesh_emitter_parameters", "mesh", "model")
    } else {
        ("sprite_parameters", "texture", "texture")
    };
    if !has(db, table)? {
        return Ok(vec![]);
    }
    let mut stmt=sql(db.prepare(&format!("SELECT e.name,coalesce(e.{field},''),s.capacity,s.rate,s.life_min,s.life_max,s.style,s.parameters,
 CASE WHEN count(a.id)=1 THEN min(a.id) ELSE '' END
 FROM emitters e JOIN {table} s ON s.effect=e.effect AND s.reference=e.reference
 LEFT JOIN assets a INDEXED BY asset_object ON substr(a.source,instr(a.source,':')+1) COLLATE NOCASE=+e.{field} AND a.kind='{kind}'
 WHERE e.effect=? AND s.issue IS NULL GROUP BY e.reference ORDER BY e.reference")))?;
    let mut rows = sql(stmt.query([path]))?;
    let mut out = vec![];
    while let Some(r) = sql(rows.next())? {
        let mut p: Value = serde_json::from_str(&sql(r.get::<_, String>(7))?)?;
        let count = sql(r.get::<_, i32>(2))?.max(1) as u32;
        let life = [sql(r.get::<_, f32>(4))?, sql(r.get::<_, f32>(5))?];
        let rate = if p["AutomaticInitialSpawning"] == true {
            count as f32 / life[1].max(0.0001)
        } else {
            sql(r.get::<_, Option<f32>>(3))?.unwrap_or_default()
        };
        p["LifetimeRange"] = json!(life);
        let source: String = sql(r.get(1))?;
        let enabled =
            p["Disabled"] != true && rate > 0. && (!source.is_empty() || p["Strip"] == "spark");
        let id: String = sql(r.get(8))?;
        let sections = if mesh {
            model_sections(db, &id, &p)?
        } else {
            vec![]
        };
        let (mesh, mesh_source, texture, source) = if mesh {
            let texture = common_texture(&sections);
            let label = p["CustomMaterials"]
                .as_array()
                .filter(|a| a.len() == 1)
                .and_then(|a| a[0].as_str())
                .filter(|s| !s.is_empty() && sections.iter().all(|s| s.missing.is_none()))
                .unwrap_or(&texture)
                .to_owned();
            (Some(id), source, texture, label)
        } else {
            (None, String::new(), id, source)
        };
        out.push(Layer {
            animation: if mesh.is_none() {
                animation(db, &texture)?
            } else {
                Value::Null
            },
            sections,
            mesh,
            mesh_source,
            name: sql(r.get(0))?,
            enabled,
            source,
            texture,
            count,
            rate,
            style: sql(r.get(6))?,
            params: p,
        });
    }
    Ok(out)
}
fn layers(db: &Connection, path: &str, include_removed: bool) -> io::Result<Vec<Layer>> {
    if has(db, "project_effects")?
        && let Some(removed) = sql(db
            .query_row(
                "SELECT removed FROM project_effects WHERE path=?",
                [path],
                |r| r.get::<_, bool>(0),
            )
            .optional())?
    {
        if removed && !include_removed {
            return Ok(vec![]);
        }
        let v2 = has(db, "project_effect_versions")?
            && sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_effect_versions WHERE path=? AND version>=2)",
                [path],
                |r| r.get::<_, bool>(0),
            ))?;
        let mut stmt=sql(db.prepare(if v2{
          "SELECT name,enabled,texture,source,capacity,rate,style,parameters,model,object FROM project_sprites s LEFT JOIN project_emitter_meshes m USING(path,pos) WHERE s.path=? ORDER BY s.pos"
        }else{"SELECT name,enabled,texture,source,capacity,rate,style,parameters,NULL,NULL FROM project_sprites WHERE path=? ORDER BY pos"}))?;
        let mut rows = sql(stmt.query([path]))?;
        let mut list = vec![];
        while let Some(r) = sql(rows.next())? {
            let texture: String = sql(r.get(2))?;
            let mesh: Option<String> = sql(r.get(8))?;
            let mut params: Value = serde_json::from_str(&sql(r.get::<_, String>(7))?)?;
            // A partial project edit inherits the indexed coordinate system.
            // Match the original emitter reference, never the edited layer order.
            if params.get("CoordinateSystem").is_none()
                && let Some(reference) = params["EmitterRef"].as_i64()
            {
                let table = if mesh.is_some() {
                    "mesh_emitter_parameters"
                } else {
                    "sprite_parameters"
                };
                if has(db, table)? {
                    let query = format!(
                        "SELECT json_extract(parameters,'$.CoordinateSystem') FROM {table} WHERE effect=? AND reference=?"
                    );
                    if let Some(mode) = sql(db
                        .query_row(&query, params![path, reference], |row| {
                            row.get::<_, Option<u8>>(0)
                        })
                        .optional())?
                    .flatten()
                    {
                        params["CoordinateSystem"] = json!(mode);
                    }
                }
            }
            let sections = model_sections(db, mesh.as_deref().unwrap_or_default(), &params)?;
            list.push(Layer {
                animation: if mesh.is_none() || params["UseSectionMaterials"] == false {
                    animation(db, &texture)?
                } else {
                    Value::Null
                },
                mesh,
                sections,
                mesh_source: sql(r.get::<_, Option<String>>(9))?.unwrap_or_default(),
                name: sql(r.get(0))?,
                enabled: sql(r.get(1))?,
                texture,
                source: sql(r.get(3))?,
                count: sql(r.get(4))?,
                rate: sql(r.get(5))?,
                style: sql(r.get(6))?,
                params,
            });
        }
        // Existing edits predate mesh support. Keep the previously read-only layers.
        if !v2 {
            list.extend(originals(db, path, true)?)
        }
        return Ok(list);
    }
    let mut all = originals(db, path, false)?;
    all.extend(originals(db, path, true)?);
    Ok(all)
}

fn next_stop(
    stops: &[(f32, i32, String, bool)],
    time: f32,
    pos: i32,
    tag: &str,
) -> Option<(f32, bool)> {
    if tag.is_empty() || tag.eq_ignore_ascii_case("none") {
        return None;
    }
    stops
        .iter()
        .find(|(t, i, name, _)| {
            (*t > time || *t == time && *i > pos) && *t <= 1. && name.eq_ignore_ascii_case(tag)
        })
        .map(|(t, _, _, expire)| (*t, *expire))
}
#[test]
fn destroy_tags_match_the_next_event_in_clip_order() {
    let stops = [
        (0.1, 1, "A".into(), false),
        (0.3, 3, "B".into(), false),
        (0.4, 4, "a".into(), true),
        (0.8, 5, "A".into(), false),
    ];
    assert_eq!(next_stop(&stops, 0.1, 2, "A"), Some((0.4, true)));
    assert_eq!(next_stop(&stops, 0.4, 2, "A"), Some((0.4, true)));
    assert_eq!(next_stop(&stops, 0.4, 6, "a"), Some((0.8, false)));
    assert_eq!(next_stop(&stops, 0.81, 8, "a"), None);
    assert_eq!(next_stop(&stops, 0., 0, "None"), None);
}
pub(in crate::library) fn preview(
    db: &Connection,
    key: &str,
    clip: &l2_motion::Sequence,
) -> io::Result<Value> {
    if clip.events.is_empty() {
        return Ok(json!([]));
    }
    let stops = if has(db, "notification_stops")? {
        let mut q=sql(db.prepare("SELECT n.time,n.pos,n.tag,s.expire FROM clip_notifications n JOIN notification_stops s USING(package,reference) WHERE n.clip=? AND n.kind='DestroyEffect' AND n.tag IS NOT NULL AND n.issue IS NULL ORDER BY n.time,n.pos"))?;
        sql(sql(q.query_map([key], |r| {
            Ok((
                r.get::<_, f32>(0)?,
                r.get::<_, i32>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
            ))
        }))?
        .collect::<rusqlite::Result<Vec<_>>>())?
    } else {
        vec![]
    };
    let mut stmt=sql(db.prepare("SELECT time,bone,attach,x,y,z,effect_scale,draw_scale,effect,pos,tag,pitch,yaw,roll FROM clip_notifications
 WHERE clip=? AND kind='Effect' AND issue IS NULL AND effect IS NOT NULL AND time>=0 AND time<1 ORDER BY pos"))?;
    let mut rows = sql(stmt.query([key]))?;
    let mut result = vec![];
    let mut cache = BTreeMap::new();
    while let Some(r) = sql(rows.next())? {
        let Some(bone) = sql(r.get::<_, Option<String>>(1))? else {
            continue;
        };
        let Some(joint) = clip
            .tracks
            .iter()
            .position(|t| t.bone.eq_ignore_ascii_case(&bone))
        else {
            continue;
        };
        let num = |i: usize| sql(r.get::<_, Option<f32>>(i));
        let path: String = sql(r.get(8))?;
        let time = sql(r.get::<_, f32>(0))?;
        let pos = sql(r.get::<_, i32>(9))?;
        let tag = sql(r.get::<_, Option<String>>(10))?;
        let stop = tag.as_deref().and_then(|t| next_stop(&stops, time, pos, t));
        let angle = |i: usize| -> io::Result<f32> {
            Ok((sql(r.get::<_, Option<i32>>(i))?.unwrap_or(0) as i16) as f32 * (360. / 65536.))
        };
        let rotation = [angle(11)?, angle(12)?, angle(13)?];
        if !cache.contains_key(&path) {
            cache.insert(path.clone(), layers(db, &path, false)?);
        }
        for layer in &cache[&path] {
            if !layer.enabled
                || layer.rate <= 0.
                || layer.mesh.as_ref().map_or(
                    layer.texture.is_empty() && layer.params["Strip"] != "spark",
                    String::is_empty,
                )
                || layer.params["Opacity"].as_f64().unwrap_or_default() <= 0.
            {
                continue;
            }
            let mut v = layer.params.clone();
            if v["UseColorScale"] != true {
                v["ColorScale"] = json!([])
            }
            if v["UseSizeScale"] != true {
                v["SizeScale"] = json!([])
            }
            result.push(json!({"time":time,"rotation":rotation,"stop":stop.map(|s|s.0),"expire":stop.is_some_and(|s|s.1),"joint":joint,"bone":bone,"attach":sql(r.get::<_,Option<bool>>(2))?.unwrap_or(false),
    "offset":[num(3)?.unwrap_or_default(),num(4)?.unwrap_or_default(),num(5)?.unwrap_or_default()],
    "scale":num(6)?.or(num(7)?).unwrap_or(1.),"effect":path,"name":layer.name,"count":layer.count.min(128),"rate":layer.rate,
    "animation":layer.animation,"sections":layer.sections,"style":layer.style,"mesh":layer.mesh.as_deref().unwrap_or(""),"params":v,"texture":layer.texture,"event":sql(r.get::<_,i32>(9))?}));
            if result.len() == 128 {
                return Ok(Value::Array(result));
            }
        }
    }
    Ok(Value::Array(result))
}

fn text<'a>(q: &'a Value, key: &str) -> &'a str {
    q[key].as_str().unwrap_or("").trim()
}
fn list(db: &Connection, q: &Value) -> io::Result<Value> {
    let term = text(q, "search").trim().to_lowercase();
    let skills = match text(q, "section") {
        "effects" | "" => false,
        "skills" => true,
        _ => return Err(invalid("Неизвестный раздел каталога")),
    };
    let skip = q["offset"].as_u64().unwrap_or(0).min(1_000_000) as i64;
    let textures = q["action"] == "textures";
    let filter = text(q, "filter");
    // New projects may not have a client sprite index yet.
    let imported = if filter == "playable" && has(db, "sprite_parameters")? {
        "EXISTS(SELECT 1 FROM sprite_parameters s JOIN emitters e
         ON e.effect=s.effect AND e.reference=s.reference
         WHERE s.effect=c.path AND s.enabled=1
         AND (s.rate>0 OR json_extract(s.parameters,'$.AutomaticInitialSpawning'))
         AND (e.kind='SparkEmitter' OR (SELECT count(*) FROM assets a INDEXED BY asset_object
              WHERE substr(a.source,instr(a.source,':')+1) COLLATE NOCASE=+e.texture AND a.kind='texture')=1))"
    } else {
        "0"
    };
    // SQLite's built-in lower() folds ASCII only. Artist titles may be Cyrillic.
    let imported_mesh = if filter == "playable" && has(db, "mesh_emitter_parameters")? {
        "EXISTS(SELECT 1 FROM mesh_emitter_parameters s JOIN emitters e
         ON e.effect=s.effect AND e.reference=s.reference
         WHERE s.effect=c.path AND s.enabled=1 AND e.mesh IS NOT NULL
         AND (s.rate>0 OR json_extract(s.parameters,'$.AutomaticInitialSpawning'))
         AND (SELECT count(*) FROM assets a INDEXED BY asset_object
              WHERE substr(a.source,instr(a.source,':')+1) COLLATE NOCASE=+e.mesh AND a.kind='model')=1)"
    } else {
        "0"
    };
    sql(db.create_scalar_function(
        "effect_lower",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(ctx.get::<String>(0)?.to_lowercase()),
    ))?;
    let models = q["action"] == "meshes";
    let playable=format!("CASE WHEN modified THEN
             EXISTS(SELECT 1 FROM project_sprites s LEFT JOIN project_emitter_meshes m USING(path,pos) LEFT JOIN assets a ON a.id=coalesce(m.model,s.texture)
                    WHERE s.path=c.path AND (a.id IS NOT NULL OR json_extract(s.parameters,'$.Strip')='spark') AND s.enabled=1 AND s.rate>0 AND json_extract(s.parameters,'$.Opacity')>0)
             OR (NOT EXISTS(SELECT 1 FROM project_effect_versions v WHERE v.path=c.path AND version>=2) AND {imported_mesh})
             ELSE ({imported} OR {imported_mesh}) END");
    let nested = if skills && filter == "playable" && has(db, "skill_emitter_parameters")? {
        let child = playable
            .replace("c.path", "launch.child")
            .replace("WHEN modified", "WHEN child_edit.path IS NOT NULL");
        let charges = if has(db, "charge_effects")? {
            let available = playable
                .replace("c.path", "charge.path")
                .replace("WHEN modified", "WHEN charge_edit.path IS NOT NULL");
            format!(
                " OR (k.parameters->>'EtcEffect' IN (2,3) AND EXISTS(SELECT 1 FROM charge_effects charge LEFT JOIN project_effects charge_edit ON charge_edit.path=charge.path WHERE charge.kind=k.parameters->>'EtcEffect' AND charge.grade=k.parameters->>'EtcEffectInfo' AND coalesce(charge_edit.removed,0)=0 AND ({available})))"
            )
        } else {
            String::new()
        };
        format!("EXISTS(SELECT 1 FROM skill_emitter_parameters k JOIN emitters launch ON launch.effect=k.effect AND launch.reference=k.reference
       LEFT JOIN project_effects child_edit ON child_edit.path=launch.child
       WHERE k.effect=c.path AND NOT EXISTS(SELECT 1 FROM project_skill_launches WHERE path=c.path)
       AND ((launch.child IS NOT NULL AND coalesce(child_edit.removed,0)=0 AND ({child})){charges}))
       OR EXISTS(SELECT 1 FROM project_skill_launches l JOIN emitters launch ON launch.effect=l.origin AND launch.reference=l.reference
       JOIN skill_emitter_parameters k ON k.effect=launch.effect AND k.reference=launch.reference LEFT JOIN project_effects child_edit ON child_edit.path=launch.child WHERE l.path=c.path AND l.enabled=1 AND ((coalesce(child_edit.removed,0)=0 AND ({child})){charges}))")
    } else {
        "0".to_string()
    };
    let query = if models {
        "SELECT id,name,path,0,0 FROM assets WHERE kind='model' AND instr(search,?1)>0
         ORDER BY (source LIKE '%:LineageEffectsStaticmeshes.%') DESC,name COLLATE NOCASE,id LIMIT 51 OFFSET ?3".to_owned()
    } else if textures {
        "SELECT id,name,path,0,0 FROM assets WHERE kind='texture' AND instr(search,?1)>0
         ORDER BY (path LIKE 'textures/LineageEffectsTextures/%') DESC,name COLLATE NOCASE,id LIMIT 51 OFFSET ?3".to_owned()
    } else {
        // Copies live in Project, so classify them by their launch definitions.
        // A numeric query uses the client skill mapping, including shared visuals.
        let scope = if skills {
            "(package='LineageSkillEffect.u' COLLATE NOCASE OR EXISTS(SELECT 1 FROM project_skill_launches WHERE path=c.path))"
        } else {
            "package!='LineageSkillEffect.u' COLLATE NOCASE AND NOT EXISTS(SELECT 1 FROM project_skill_launches WHERE path=c.path)"
        };
        let search = if skills
            && term.trim_start_matches('#').parse::<u32>().is_ok()
            && has(db, "skill_variants")?
        {
            "EXISTS(SELECT 1 FROM skill_variants v WHERE v.effect=coalesce((SELECT origin FROM project_skill_launches WHERE path=c.path ORDER BY pos LIMIT 1),c.path) AND v.skill_id=CAST(ltrim(?1,'#') AS INTEGER))"
        } else if skills && !term.is_empty() && has(db, "skill_catalog")? {
            "(instr(effect_lower(path||' '||title),?1)>0 OR EXISTS(SELECT 1 FROM skill_catalog v WHERE v.effect=coalesce((SELECT origin FROM project_skill_launches WHERE path=c.path ORDER BY pos LIMIT 1),c.path) AND instr(v.search,?1)>0))"
        } else {
            "(?1='' OR instr(effect_lower(path||' '||title),?1)>0)"
        };
        format!("WITH catalog(path,title,package,modified,removed) AS (
          SELECT f.path,coalesce(p.title,f.path),f.package,p.path IS NOT NULL,coalesce(p.removed,0)
          FROM effects f LEFT JOIN project_effects p ON p.path=f.path
          UNION ALL SELECT path,title,'Project',1,removed FROM project_effects p WHERE NOT EXISTS(SELECT 1 FROM effects WHERE path=p.path))
          SELECT path,title,package,modified,removed FROM catalog c
          WHERE removed=(?2='trash') AND (?2!='project' OR modified)
          AND ({scope}) AND ({search})
          AND (?2!='playable' OR ({playable}) OR ({nested}))
          ORDER BY modified DESC,title COLLATE NOCASE,path LIMIT 51 OFFSET ?3")
    };
    let mut stmt = sql(db.prepare(&query))?;
    let mut items=sql(stmt.query_map(params![term,filter,skip],|r|Ok(json!({"path":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"package":r.get::<_,String>(2)?,"modified":r.get::<_,bool>(3)?,"removed":r.get::<_,bool>(4)?}))))?.collect::<rusqlite::Result<Vec<_>>>().map_err(io::Error::other)?;
    if skills && !textures && !models && has(db, "skill_catalog")? {
        cast::labels::decorate(db, &mut items, &term)?;
    }
    if textures {
        for row in &mut items {
            row["animation"] = animation(db, text(row, "path"))?;
        }
    }
    if models {
        for row in &mut items {
            let sections = model_sections(db, text(row, "path"), &Value::Null)?;
            row["texture"] = json!(common_texture(&sections));
            row["sections"] = json!(sections);
        }
    }
    Ok(json!({"more":items.len()>50,"items":&items[..items.len().min(50)]}))
}
fn read(db: &Connection, path: &str) -> io::Result<Value> {
    let base = sql(db
        .query_row("SELECT path FROM effects WHERE path=?", [path], |r| {
            r.get::<_, String>(0)
        })
        .optional())?;
    let current = sql(db
        .query_row(
            "SELECT path,title,revision,imported,removed FROM project_effects WHERE path=?",
            [path],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            },
        )
        .optional())?;
    let (path, title, revision, imported, removed) = match (current, &base) {
        (Some(v), _) => v,
        (None, Some(b)) => (b.clone(), b.clone(), String::new(), true, false),
        _ => return Err(invalid("Эффект не найден")),
    };
    let mut others = vec![];
    let mut stmt=sql(db.prepare(if has(db,"mesh_emitter_parameters")?{
        "SELECT name,kind,coalesce(mesh,child,texture,'') FROM emitters e WHERE effect=? AND kind NOT IN ('SpriteEmitter','BeamEmitter','TrailEmitter','SparkEmitter','RibbonEmitter') AND NOT EXISTS(SELECT 1 FROM mesh_emitter_parameters m WHERE m.effect=e.effect AND m.reference=e.reference AND m.issue IS NULL) ORDER BY reference"
    }else{"SELECT name,kind,coalesce(mesh,child,texture,'') FROM emitters WHERE effect=? AND kind!='SpriteEmitter' ORDER BY reference"}))?;
    let mut rows = sql(stmt.query([&path]))?;
    while let Some(r) = sql(rows.next())? {
        others.push(json!({"name":sql(r.get::<_,String>(0))?,"kind":sql(r.get::<_,String>(1))?,"source":sql(r.get::<_,String>(2))?}))
    }
    let refs = sql(db.query_row(
        "SELECT count(*) FROM notifications WHERE effect=?",
        [&path],
        |r| r.get::<_, i64>(0),
    ))?;
    let mut document = json!({"path":path,"title":title,"revision":revision,"imported":imported,"removed":removed,"canReset":base.is_some(),"layers":layers(db,&path,true)?,"others":others,"references":refs});
    skill::attach(db, &mut document)?;
    if let Some(origin) = document["links"][0]["origin"].as_str()
        && has(db, "skill_variants")?
    {
        document["variants"] = cast::variants(db, origin)?;
    }
    Ok(document)
}

fn write(db: &Connection, q: &Value) -> io::Result<Value> {
    let op = text(q, "action");
    let title = text(q, "title");
    let create = op == "create";
    let path = if create {
        format!("Project.{title}")
    } else {
        text(q, "path").to_owned()
    };
    let current = if create {
        if sql(db.query_row("SELECT EXISTS(SELECT 1 FROM project_effects WHERE path=?1 UNION ALL SELECT 1 FROM effects WHERE path=?1)",[&path],|r|r.get::<_,bool>(0)))?{return Err(invalid("Такое имя уже занято"))}
        Value::Null
    } else {
        let v = read(db, &path)?;
        if v["revision"] != q["revision"] {
            return Err(invalid("Эффект изменён. Откройте его заново."));
        }
        v
    };
    if op == "reset" {
        if current["canReset"] != true {
            return Err(invalid("Нет исходного эффекта"));
        }
        sql(db.execute("DELETE FROM project_effects WHERE path=?", [&path]))?;
        return read(db, &path);
    }
    if op == "restore" {
        if current["removed"] != true {
            return Err(invalid("Эффект не удалён"));
        }
        sql(db.execute(
            "UPDATE project_effects SET removed=0, revision=hex(randomblob(16)) WHERE path=?",
            [&path],
        ))?;
        return read(db, &path);
    }
    if current["removed"] == true {
        return Err(invalid("Сначала восстановите эффект"));
    }
    if op == "delete" && current["imported"] == false {
        sql(db.execute("DELETE FROM project_effects WHERE path=?", [&path]))?;
        return Ok(json!({"deleted":true}));
    }
    let imported = current["imported"] == true;
    let (title, layers) = if op == "delete" {
        (
            text(&current, "title"),
            serde_json::from_value::<Vec<Layer>>(current["layers"].clone())?,
        )
    } else {
        if title.is_empty()
            || title.chars().count() > 100
            || title.chars().any(|c| c.is_control() || "/\\:".contains(c))
        {
            return Err(invalid("Проверьте название эффекта"));
        }
        let layers: Vec<Layer> = serde_json::from_value(q["layers"].clone())?;
        if layers.len() > 128 {
            return Err(invalid("Не более 128 эмиттеров"));
        }
        for layer in &layers {
            layer.validate(db)?
        }
        (title, layers)
    };
    sql(db.execute("INSERT INTO project_effects(path,title,revision,imported,removed) VALUES(?,?,hex(randomblob(16)),?,?)
 ON CONFLICT(path) DO UPDATE SET title=excluded.title,revision=excluded.revision,removed=excluded.removed",params![path,title,imported,op=="delete"]))?;
    if op != "delete" {
        skill::save(db, &path, q, layers.len())?;
    }
    sql(db.execute("DELETE FROM project_sprites WHERE path=?", [&path]))?;
    if !imported || has(db, "mesh_emitter_parameters")? || layers.iter().any(|l| l.mesh.is_some()) {
        sql(db.execute(
            "INSERT OR REPLACE INTO project_effect_versions VALUES(?,2)",
            [&path],
        ))?;
    }
    let mut insert = sql(db.prepare("INSERT INTO project_sprites VALUES(?,?,?,?,?,?,?,?,?,?)"))?;
    for (pos, l) in layers.iter().enumerate() {
        sql(insert.execute(params![
            path,
            pos as i64,
            l.name,
            l.enabled,
            l.texture,
            l.source,
            l.count,
            l.rate,
            l.style,
            l.params.to_string()
        ]))?;
        if let Some(model) = &l.mesh {
            sql(db.execute(
                "INSERT INTO project_emitter_meshes VALUES(?,?,?,?)",
                params![path, pos as i64, model, l.mesh_source],
            ))?;
        }
    }
    read(db, &path)
}
// Key by stable client name. The imported profile table is rebuilt on reindex.
fn profile_scales(db: &Connection) -> io::Result<Value> {
    let mut values = json!({});
    if has(db, "project_profile_effect_scales")? {
        let mut stmt = sql(
            db.prepare("SELECT profile, casting, projected FROM project_profile_effect_scales")
        )?;
        let mut rows = sql(stmt.query([]))?;
        while let Some(row) = sql(rows.next())? {
            let name: String = sql(row.get(0))?;
            values[name] =
                json!({"casting":sql(row.get::<_,f64>(1))?, "projected":sql(row.get::<_,f64>(2))?});
        }
    }
    Ok(values)
}
fn save_profile_scales(db: &Connection, q: &Value) -> io::Result<Value> {
    let profile = text(q, "profile");
    if !has(db, "character_profiles")?
        || !sql(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM character_profiles WHERE name=?)",
            [profile],
            |r| r.get::<_, bool>(0),
        ))?
    {
        return Err(invalid("Нет такого профиля персонажа"));
    }
    let factor = |key: &str| {
        q[key]
            .as_f64()
            .filter(|v| (0.001..=20.).contains(v))
            .ok_or_else(|| invalid("Масштаб профиля должен быть от 0,001 до 20"))
    };
    let casting = factor("casting")?;
    let projected = factor("projected")?;
    sql(db.execute_batch("CREATE TABLE IF NOT EXISTS project_profile_effect_scales(
        profile TEXT PRIMARY KEY COLLATE NOCASE, casting REAL NOT NULL CHECK(casting BETWEEN 0.001 AND 20),
        projected REAL NOT NULL CHECK(projected BETWEEN 0.001 AND 20)) WITHOUT ROWID;"))?;
    if casting == 1. && projected == 1. {
        sql(db.execute(
            "DELETE FROM project_profile_effect_scales WHERE profile=?",
            [profile],
        ))?;
    } else {
        sql(db.execute("INSERT INTO project_profile_effect_scales(profile,casting,projected) VALUES(?,?,?)
            ON CONFLICT(profile) DO UPDATE SET casting=excluded.casting,projected=excluded.projected",params![profile,casting,projected]))?;
    }
    profile_scales(db)
}

pub(crate) fn api(root: &Path, q: &Value) -> io::Result<Vec<u8>> {
    let data = match text(q, "action") {
        "profileScales" => profile_scales(&registry::open(root)?)?,
        "saveProfileScales" => registry::update(root, |db| save_profile_scales(db, q))?,
        "skillInfo" => {
            let db = registry::open(root)?;
            let row = q["row"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| invalid("Недопустимый вариант умения"))?;
            cast::labels::info(&db, row)?
        }
        "pawnAnimations" => {
            let db = registry::open(root)?;
            if has(&db, "pawn_animations")? {
                cast::clips(&db, text(q, "profile"))?
            } else {
                json!({"clips":{},"slots":{}})
            }
        }
        "list" | "textures" | "meshes" | "open" => {
            let db = registry::open(root)?;
            sql(db.execute_batch(TABLES))?;
            sql(db.execute_batch(skill::TABLE))?;
            if q["action"] == "open" {
                read(&db, text(q, "path"))?
            } else {
                list(&db, q)?
            }
        }
        "create" | "save" | "reset" | "delete" | "restore" => registry::update(root, |db| {
            sql(db.execute_batch(TABLES))?;
            sql(db.execute_batch(skill::TABLE))?;
            write(db, q)
        })?,
        _ => return Err(invalid("Неизвестная операция с эффектом")),
    };
    Ok(serde_json::to_vec(&data)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_scales_survive_reindex_and_reset_independently() {
        let db = Connection::open_in_memory().unwrap();
        let save = |name: &str, c: f64, p: f64| {
            save_profile_scales(&db, &json!({"profile":name,"casting":c,"projected":p}))
        };
        assert_eq!(profile_scales(&db).unwrap(), json!({}));
        assert!(save("A", 1., 1.).is_err());
        db.execute_batch("CREATE TABLE character_profiles(name TEXT); INSERT INTO character_profiles VALUES ('A'),('B');").unwrap();
        assert!(save("unknown", 1., 1.).is_err());
        assert!(save("A", 0., 1.).is_err());
        assert!(save("B", 1., 20.01).is_err());
        save("A", 1.5, 2.).unwrap();
        save("B", 0.5, 1.).unwrap();
        db.execute_batch(
            "DELETE FROM character_profiles; INSERT INTO character_profiles VALUES ('B'),('A');",
        )
        .unwrap();
        assert_eq!(
            profile_scales(&db).unwrap()["A"],
            json!({"casting":1.5,"projected":2.0})
        );
        assert_eq!(
            save("A", 1., 1.).unwrap(),
            json!({"B":{"casting":0.5,"projected":1.0}})
        );
    }
    #[test]
    fn entry_rate_carries_to_unset_frames_and_explicit_rate_wins() {
        use l2_material::clip::{Clip, Timing};
        let mut c = Clip {
            version: 1,
            frames: (0..2).map(|i| format!("tex-{i:032x}")).collect(),
            fps: None,
            loop_start: None,
            timing: vec![Timing::default(), Timing::default()],
        };
        assert!(frame_times(&c).0.is_none());
        c.timing[0].min_frame_rate = Some(22.);
        c.timing[0].max_frame_rate = Some(22.);
        assert_eq!(frame_times(&c), (Some(22.), vec![], false));
        c.timing[1].min_frame_rate = Some(8.);
        c.timing[1].max_frame_rate = Some(12.);
        assert_eq!(frame_times(&c).1, vec![1. / 22., 1. / 22. + 0.1]);
        c.fps = Some(15.);
        assert_eq!(frame_times(&c), (Some(15.), vec![], false));
    }
    #[test]
    fn layered_particle_reads_indirect_material_without_flat_texture() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../registry/schema.sql"))
            .unwrap();
        db.execute_batch("INSERT INTO assets VALUES('static-1',1,'model','Ice','ice.glb','x:Test.ice','x','models','ice','x',1);
          INSERT INTO mesh_info VALUES('static-1','x',zeroblob(32),3,1,1,0,0);
          INSERT INTO mesh_slots(id,pos,slot,resolved) VALUES('static-1',0,0,NULL);").unwrap();
        for (n, id, graph) in [
            (
                2,
                "mat-root",
                json!({"class":"Engine.Shader","fields":{"Diffuse":"mat-child","Opacity":"tex-mask"}}),
            ),
            (
                3,
                "mat-child",
                json!({"class":"Engine.TexPanner","fields":{"Material":"tex-source"}}),
            ),
        ] {
            let bytes = serde_json::to_vec(&graph).unwrap();
            db.execute("INSERT INTO assets VALUES(?1,?2,'material',?1,?1||'.json','x:Test.'||?1,'x','materials',?1,?3,?4)",params![id,n,blake3::hash(&bytes).to_hex().to_string(),bytes.len() as i64]).unwrap();
            db.execute(
                "INSERT INTO documents VALUES(?,?)",
                params![id, zstd::bulk::compress(&bytes, 1).unwrap()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO materials VALUES(?,'Engine.Shader','','blend',1,0,1,128)",
                [id],
            )
            .unwrap();
        }
        let sections = model_sections(
            &db,
            "static-1",
            &json!({"CustomMaterials":["Test.mat-root"]}),
        )
        .unwrap();
        let s = &sections[0];
        assert!(s.missing.is_none());
        assert_eq!(s.texture, "tex-source");
        assert_eq!(s.graphs.len(), 2);
        assert_eq!(s.graphs[0]["graph"]["fields"]["Opacity"], "tex-mask");
        assert_eq!(s.graphs[1]["id"], "mat-child");
    }
    #[test]
    fn mesh_layer_roundtrip() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../registry/schema.sql"))
            .unwrap();
        db.execute_batch(TABLES).unwrap();
        db.execute_batch(skill::TABLE).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
         INSERT INTO assets VALUES('static-1',1,'model','Ring','ring.glb','x:Test.ring','x','models','ring','x',1);
         INSERT INTO assets VALUES('tex-1',2,'texture','Glow','glow.png','x:Test.glow','x','textures','glow','x',1);
         INSERT INTO mesh_info VALUES('static-1','x',zeroblob(32),3,1,1,0,0);
         INSERT INTO mesh_slots(id,pos,slot,resolved) VALUES('static-1',0,0,'tex-1');").unwrap();
        assert_eq!(
            list(&db, &json!({"action":"meshes"})).unwrap()["items"][0]["texture"],
            "tex-1"
        );
        let mut v = json!({"action":"create","title":"Ring","layers":[{"name":"Ring layer","enabled":true,"texture":"","source":"","count":1,"rate":5,"style":3,"mesh":"tex-1","meshSource":"Test.ring","params":{"LifetimeRange":[1,1],"Opacity":1,"StartSizeRange":[[1,1],[1,1],[1,1]],"ColorMultiplierRange":[[1,1],[1,1],[1,1]]}}]});
        assert!(write(&db, &v).is_err());
        v["layers"][0]["mesh"] = json!("static-1");
        let mut result = write(&db, &v).unwrap();
        assert_eq!(result["layers"][0]["mesh"], "static-1");
        assert_eq!(
            list(&db, &json!({"filter":"playable"})).unwrap()["items"][0]["title"],
            "Ring"
        );
        db.execute_batch("INSERT INTO assets VALUES('tex-2',3,'texture','Spark','spark.png','x:Test.spark','x','textures','spark','x',1);
        INSERT INTO mesh_slots(id,pos,slot,resolved) VALUES('static-1',1,3,'tex-2');
        INSERT INTO texture_settings VALUES('tex-2',0,'mask',75,1);").unwrap();
        let s = model_sections(&db, "static-1", &Value::Null).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].cutoff, Some(75));
        assert!(common_texture(&s).is_empty());
        let s = model_sections(
            &db,
            "static-1",
            &json!({"CustomMaterials":["Test.unknown","","","Test.glow"]}),
        )
        .unwrap();
        assert_eq!(common_texture(&s), "tex-1");
        assert_eq!(s[0].missing.as_deref(), Some("Test.unknown"));
        assert_eq!(s[1].slot, 3);
        result["action"] = json!("save");
        result["layers"][0]["sections"] = json!([{"texture":"tex-stale"}]);
        let mut result = write(&db, &result).unwrap();
        assert_eq!(result["layers"][0]["sections"][1]["texture"], "tex-2");
        result["action"] = json!("save");
        result["layers"] = json!([]);
        let r = write(&db, &result).unwrap();
        assert_eq!(r["layers"], json!([]));
        assert_eq!(
            list(&db, &json!({"filter":"playable"})).unwrap()["items"],
            json!([])
        );
    }
    #[test]
    fn separate_catalogs_before_pagination_and_resolve_shared_ids() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../registry/schema.sql"))
            .unwrap();
        db.execute_batch(TABLES).unwrap();
        db.execute_batch(skill::TABLE).unwrap();
        db.execute_batch("INSERT INTO effect_packages VALUES('LineageSkillEffect.u','x'),('Client.u','y');
            INSERT INTO effects VALUES ('Cast.shared','LineageSkillEffect.u',1,NULL),('Client.fire','Client.u',2,NULL);
            CREATE TABLE skill_variants(effect TEXT COLLATE NOCASE, skill_id INTEGER);
            INSERT INTO skill_variants VALUES ('cast.shared',42),('Cast.shared',43),('Cast.shared',42);
            INSERT INTO project_effects(path,title,revision,imported,removed) VALUES
            ('Project.copy','Копия','a',0,0),('Project.fx','LineageSkillEffect.fake','b',0,0);
            INSERT INTO project_skill_launches VALUES ('Project.copy',0,'Cast.shared',1,0,0,1,0,0,0);").unwrap();
        let paths = |section: &str, filter: &str, search: &str| {
            let data = list(
                &db,
                &json!({"section":section,"filter":filter,"search":search}),
            )
            .unwrap();
            data["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| text(r, "path").to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(paths("effects", "all", ""), ["Project.fx", "Client.fire"]);
        assert_eq!(
            paths("skills", "all", "#42"),
            ["Project.copy", "Cast.shared"]
        );
        assert_eq!(paths("skills", "project", "43"), ["Project.copy"]);
        assert_eq!(paths("skills", "all", "копия"), ["Project.copy"]);
        assert!(paths("effects", "all", "копия").is_empty());
        db.execute("UPDATE project_effects SET removed=1", [])
            .unwrap();
        assert_eq!(paths("skills", "trash", ""), ["Project.copy"]);
        assert_eq!(paths("effects", "trash", ""), ["Project.fx"]);
        for i in 0..52 {
            db.execute(
                "INSERT INTO effects VALUES (?1,'Client.u',?2,NULL)",
                params![format!("A{i:02}"), i + 3],
            )
            .unwrap();
        }
        assert_eq!(paths("skills", "all", ""), ["Cast.shared"]);
        assert_eq!(
            list(&db, &json!({"section":"effects","offset":50})).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn project_crud_and_import_reset() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../registry/schema.sql"))
            .unwrap();
        db.execute_batch(TABLES).unwrap();
        db.execute_batch(skill::TABLE).unwrap();
        db.execute_batch("INSERT INTO effect_packages VALUES('Client.u','x');INSERT INTO effects VALUES('Client.fire','Client.u',1,NULL);").unwrap();
        let mut item = write(&db, &json!({"action":"create","title":"Fire","layers":[]})).unwrap();
        assert!(write(&db, &json!({"action":"create","title":"Fire","layers":[]})).is_err());
        assert_eq!(
            list(&db, &json!({"action":"list"})).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        item["action"] = json!("save");
        item["title"] = json!("Вспышка");
        let mut saved = write(&db, &item).unwrap();
        assert!(write(&db, &item).is_err());
        assert_eq!(
            list(&db, &json!({"search":"вспышка"})).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            list(&db, &json!({"filter":"playable"})).unwrap()["items"],
            json!([])
        );
        saved["action"] = json!("delete");
        write(&db, &saved).unwrap();
        assert!(read(&db, "Project.Fire").is_err());
        let mut orig = read(&db, "Client.fire").unwrap();
        orig["action"] = json!("delete");
        let mut removed = write(&db, &orig).unwrap();
        assert_eq!(removed["removed"], true);
        removed["action"] = json!("restore");
        let mut restored = write(&db, &removed).unwrap();
        restored["action"] = json!("reset");
        assert_eq!(write(&db, &restored).unwrap()["revision"], "");
    }
}

#[test]
#[ignore = "Requires a local Eternity Salvation installation, uses in-memory SQLite only"]
fn salvation_mesh_index() {
    let client = std::env::var_os("L2_CLIENT_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap();
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../registry/schema.sql"))
        .unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(TABLES).unwrap();
    db.execute_batch(skill::TABLE).unwrap();
    let defaults = sprites::defaults(&client).unwrap();
    for file in [
        "LineageEffect.u",
        "LineageEffect2.u",
        "LineageEffect_Br.u",
        "LineageSkillEffect.u",
    ] {
        let file = client.join("System-ru").join(file);
        load_package(&db, &file, false).unwrap();
        sprites::index(&db, &file, &defaults).unwrap();
        sprites::index(&db, &file, &defaults).unwrap();
    }
    cast::index(&db, &client.join("System-ru")).unwrap();
    cast::index(&db, &client.join("System-ru")).unwrap();
    let stats = db
        .query_row(
            "SELECT count(*),count(DISTINCT npc_id) FROM npc_groups",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .unwrap();
    assert_eq!(stats, (15840, 15839));
    let launches=db.query_row("SELECT count(*),count(g.npc_id) FROM skill_emitter_parameters p LEFT JOIN npc_groups g ON g.npc_id=p.parameters->>'EffectPawnClassID' WHERE p.parameters->>'bEffectPawnIsNpc'=1 AND p.parameters->>'EffectPawnClassID'>0",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?))).unwrap();
    assert_eq!(launches, (53, 49));
    for effect in ["LineageEffect.m_u013_a", "LineageEffect.m_u013_a_simple"] {
        for (table, expected) in [("sprite_parameters", 5), ("mesh_emitter_parameters", 1)] {
            let query = format!("SELECT parameters FROM {table} WHERE effect=?");
            let mut stmt = db.prepare(&query).unwrap();
            let layers: Vec<Value> = stmt
                .query_map([effect], |r| r.get::<_, String>(0))
                .unwrap()
                .map(|r| serde_json::from_str(&r.unwrap()).unwrap())
                .collect();
            assert_eq!(layers.len(), expected);
            for p in &layers {
                assert_eq!(p["EmitterRotationRate"], json!([0.0, 180.0, 0.0]));
            }
            if table == "sprite_parameters" {
                assert_eq!(
                    layers
                        .iter()
                        .filter(|v| v["SubdivisionStart"].as_i64().unwrap_or(0) == 0
                            && v["SubdivisionEnd"] == 1)
                        .count(),
                    2
                );
                assert_eq!(
                    layers
                        .iter()
                        .filter(|v| v["SubdivisionStart"] == 2
                            && v["SubdivisionEnd"] == 4
                            && v["UseRandomSubdivision"] == true
                            && v.get("RandomSubdivisionStep").is_none())
                        .count(),
                    2
                );
            }
        }
    }
    // Import keeps the package values intact. UV selection belongs to l2-effects.
    for (name, cols, rows, start, end) in [
        ("SpriteEmitter9", 4, 4, 0, 4),
        ("SpriteEmitter10", 4, 4, 5, 6),
        ("SpriteEmitter11", 5, 5, 0, 23),
        ("SpriteEmitter12", 2, 2, 0, 4),
    ] {
        let raw:String=db.query_row("SELECT parameters FROM sprite_parameters JOIN emitters USING(effect,reference) WHERE effect='LineageEffect.s_u608_ta' AND name=?",[name],|r| r.get(0)).unwrap();
        let p: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(p["TextureUSubdivisions"], cols);
        assert_eq!(p["TextureVSubdivisions"], rows);
        assert_eq!(p["SubdivisionStart"].as_i64().unwrap_or(0), start);
        assert_eq!(p["SubdivisionEnd"], end);
        assert!(p.get("RandomSubdivisionStep").is_none());
    }
    // Different client skill IDs share a launch graph but can have different cast styles.
    for (path, id, style) in [
        ("LineageSkillEffect.l2_1090_skill", 1090, 4),
        ("LineageSkillEffect.l2_1090_skill", 14489, 2),
        ("LineageSkillEffect.l2_1245_skill", 1245, 4),
        ("LineageSkillEffect.l2_939_skill", 939, 19),
    ] {
        let variants = cast::variants(&db, path).unwrap();
        let v = variants
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == id)
            .unwrap();
        assert_eq!(v["castStyle"], style, "{path} #{id}");
    }
    let charge = read(&db, "LineageSkillEffect.l2_9193_skill").unwrap();
    assert_eq!(charge["chargeHands"].as_array().unwrap().len(), 15);
    assert_eq!(charge["chargeHands"][3]["left"], 1);
    assert_eq!(charge["chargeHands"][7]["right"], -1);
    assert_eq!(
        charge["links"][0]["charges"][0]["path"],
        "LineageEffect2.soul_R_stick"
    );
    assert_eq!(charge["children"].as_object().unwrap().len(), 4);
    assert!(charge["links"][0]["child"] == "");
    let total=db.query_row("SELECT count(*) FROM charge_effects c JOIN effects e ON e.path=c.path JOIN effects s ON s.path=c.simple",[],|r|r.get::<_,i64>(0)).unwrap();
    assert_eq!(total, 28);
    let count=db.query_row("SELECT count(*) FROM skill_emitter_parameters k JOIN charge_effects c ON c.kind=k.parameters->>'EtcEffect' AND c.grade=k.parameters->>'EtcEffectInfo' AND c.form=1",[],|r|r.get::<_,i64>(0)).unwrap();
    assert_eq!(count, 15);
    let path = "LineageSkillEffect.l2_16100_skill";
    let mut repeat = read(&db, path).unwrap();
    let slots = repeat["links"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, l)| (l["reference"] == 1).then_some(i))
        .collect::<Vec<_>>();
    assert_eq!(slots.len(), 2);
    repeat["links"][slots[0]]["enabled"] = json!(false);
    repeat["links"][slots[1]]["delay"] = json!(0.75);
    repeat["action"] = json!("save");
    let mut restored = write(&db, &repeat).unwrap();
    assert_eq!(restored["links"][slots[0]]["enabled"], false);
    assert_eq!(restored["links"][slots[1]]["enabled"], true);
    assert_eq!(restored["links"][slots[1]]["delay"], 0.75);
    restored["action"] = json!("reset");
    write(&db, &restored).unwrap();
    assert_eq!(read(&db, path).unwrap()["links"][slots[0]]["enabled"], true);
    let skill_path = "LineageSkillEffect.l2_10030_skill";
    let matches = list(&db, &json!({"section":"skills","search":"10030"})).unwrap();
    assert_eq!(matches["items"][0]["path"], skill_path);
    assert_eq!(
        list(&db, &json!({"section":"effects","search":skill_path})).unwrap()["items"],
        json!([])
    );
    assert_eq!(matches["items"][0]["skill"]["name"], "Аура Вызова");
    let by_name = list(&db, &json!({"section":"skills","search":"аУРа вЫзова"})).unwrap();
    assert!(
        by_name["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["path"] == skill_path)
    );
    let row=db.query_row("select row_no from skill_variants where skill_id=10007 and level=2 and sublevel=0 limit 1",[],|r|r.get::<_,u32>(0)).unwrap();
    let info = cast::labels::info(&db, row).unwrap();
    assert!(info["description"].as_str().unwrap().contains("20%"));
    let aura = read(&db, skill_path).unwrap();
    for name in [
        "LineageEffect.d_aurap_ca",
        "LineageEffect.d_aurap_ca_simple",
    ] {
        let ring = &aura["children"][name]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "SpriteEmitter13")
            .unwrap()["params"];
        for field in [
            "TextureUSubdivisions",
            "TextureVSubdivisions",
            "SubdivisionStart",
            "SubdivisionEnd",
        ] {
            assert_eq!(ring[field], 2);
        }
        assert_eq!(ring["UseDirectionAs"], 4);
    }
    let blended=db.query_row("SELECT count(*) FROM sprite_parameters WHERE json_extract(parameters,'$.BlendBetweenSubdivisions')=1 AND json_extract(parameters,'$.TextureUSubdivisions')*json_extract(parameters,'$.TextureVSubdivisions')>1",[],|r|r.get::<_,i64>(0)).unwrap();
    println!("Blended grids {blended}");
    let fire = read(&db, "LineageSkillEffect.l2_11126_skill").unwrap();
    let projectile = &fire["projectiles"]["LineageEffect.d_wi_mbfire_fl"];
    assert_eq!(projectile["speed"], 1000.);
    assert_eq!(projectile["acceleration"], 3000.);
    assert!(fire["projectiles"]["LineageEffect.d_wi_mbfire_ta"].is_null());
    let curves = fire["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["params"]["ControlPointOffset"].as_array())
        .collect::<Vec<_>>();
    assert_eq!(curves.len(), 2);
    assert_ne!(curves[0], curves[1]);
    let item = read(&db, "LineageSkillEffect.l2_11052_skill").unwrap();
    println!(
        "actions {:?}",
        item["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| &v["params"]["Action"])
            .collect::<Vec<_>>()
    );
    assert_eq!(item["variants"][0]["code"], "CAL14");
    assert_eq!(item["variants"][0]["cast"], 1.5);
    assert_eq!(item["variants"][0]["aliases"][2], "MagicThrow_FAnimname");
    let pawn = cast::clips(&db, "FDarkElf").unwrap();
    assert!(pawn["clips"]["MagicThrow_F_FDarkElf"].is_array());
    assert_eq!(pawn["slots"]["90"]["1"], "CastEnd_FDarkElf");
    let kamael = cast::clips(&db, "FKamael").unwrap();
    assert_eq!(kamael["slots"]["69"]["1"], "CastEnd_FKamael");
    assert_eq!(kamael["slots"]["90"]["1"], "CastEnd_a_FKamael");
    assert_eq!(item["links"][2]["params"]["Action"], "ChannelingAction");
    assert_eq!(item["links"][4]["params"]["Action"], "ShotAction");
    assert_eq!(
        cast::variants(&db, "LineageSkillEffect.l2_10017_skill").unwrap()[0]["id"],
        16468
    );
    let missing=db.query_row("SELECT count(*) FROM skill_emitter_parameters WHERE json_extract(parameters,'$.Action') IS NULL",[],|r|r.get::<_,i64>(0)).unwrap();
    println!("Missing action: {missing}");
    let mut skill = read(&db, "LineageSkillEffect.l2_10007_skill").unwrap();
    assert_eq!(skill["links"].as_array().unwrap().len(), 3);
    assert_eq!(skill["links"][0]["params"]["AttachOn"], "AM_LH");
    assert_eq!(skill["links"][1]["params"]["AttachOn"], "AM_Trail");
    assert!(
        !skill["children"]["LineageEffect.d_kn_shieldshock_ta"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(skill["others"], json!([]));
    let light = read(&db, "LineageSkillEffect.l2_1168_skill").unwrap();
    let p = &light["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["params"]["bPawnLight"] == true)
        .unwrap()["params"]["light"];
    assert_eq!(p["kind"], 1);
    assert!(p["radius"].as_f64().unwrap() > 0.);
    assert_eq!(p["rgba"].as_array().unwrap().len(), 4);
    let neg = read(&db, "LineageSkillEffect.l2_10012_skill").unwrap();
    assert!(
        neg["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| (l["scale"].as_f64().unwrap() - 0.7).abs() < 1e-5)
    );
    assert_eq!(skill["swapRoles"], false);
    skill["swapRoles"] = json!(true);
    skill["links"][0]["rotation"] = json!([-10., 90., 180.]);
    skill["links"][0]["lightOverride"] =
        json!({"enabled":true,"effect":17,"rgba":[1.,0.,0.,1.],"radius":40.,"duration":0.5});
    skill["links"][0]["delay"] = json!(2.25);
    skill["links"][1]["enabled"] = json!(false);
    skill["action"] = json!("save");
    let mut saved = write(&db, &skill).unwrap();
    assert_eq!(saved["swapRoles"], true);
    assert_eq!(saved["links"][0]["rotation"], skill["links"][0]["rotation"]);
    assert_eq!(
        saved["links"][0]["lightOverride"],
        skill["links"][0]["lightOverride"]
    );
    assert_eq!(saved["links"][0]["delay"], 2.25);
    assert_eq!(saved["links"][1]["enabled"], false);
    saved["action"] = json!("create");
    saved["title"] = json!("Copy");
    let copy = write(&db, &saved).unwrap();
    assert_eq!(copy["links"], saved["links"]);
    assert_eq!(copy["swapRoles"], true);
    let copied = list(
        &db,
        &json!({"section":"skills","filter":"project","search":"Project.Copy"}),
    )
    .unwrap();
    assert_eq!(copied["items"][0]["path"], "Project.Copy");
    assert_eq!(
        list(&db, &json!({"section":"effects","search":"Project.Copy"})).unwrap()["items"],
        json!([])
    );
    saved["action"] = json!("reset");
    let reset = write(&db, &saved).unwrap();
    assert_eq!(reset["swapRoles"], false);
    assert_eq!(reset["links"][1]["enabled"], true);
    assert!(
        reset["links"][0]["rotation"].is_null() && reset["links"][0]["lightOverride"].is_null()
    );
    list(
        &db,
        &json!({"section":"skills","filter":"playable","search":"l2_10007_skill"}),
    )
    .unwrap();
    // A child with one resolved sprite makes the parent visible in the preview catalog.
    db.execute("INSERT INTO assets SELECT 'tex-skill-proof',-1,'texture',e.texture,'tex-skill-proof','package:'||e.texture,'x','textures',e.texture,'x',1
      FROM emitters e JOIN sprite_parameters s USING(effect,reference)
      WHERE e.effect='LineageEffect.d_kn_shieldshock_ta' AND s.enabled=1 AND e.texture IS NOT NULL
      AND (s.rate>0 OR json_extract(s.parameters,'$.AutomaticInitialSpawning')) LIMIT 1",[]).unwrap();
    let found = list(
        &db,
        &json!({"section":"skills","filter":"playable","search":"l2_10007_skill"}),
    )
    .unwrap();
    assert_eq!(
        found["items"][0]["path"],
        "LineageSkillEffect.l2_10007_skill"
    );
    db.execute("DELETE FROM assets WHERE id='tex-skill-proof'", [])
        .unwrap();
    for (path, kind) in [
        ("LineageEffect.RibbonSet_sword", "ribbon"),
        ("LineageEffect.s_u834_fl", "spark"),
    ] {
        let layers = layers(&db, path, false).unwrap();
        let layer = layers.iter().find(|l| l.params["Strip"] == kind).unwrap();
        assert!(layer.enabled);
        if kind == "spark" {
            assert!(layer.texture.is_empty());
            assert_eq!(layer.params["LineSegmentsRange"], json!([5., 5.]));
        } else {
            assert_eq!(layer.params["NumPoints"], 80);
            assert_eq!(layer.params["bUseBones"], true);
            assert_eq!(layer.params["RibbonWidth"], 20.);
        }
        layer
            .validate(&db)
            .unwrap_or_else(|err| panic!("{err}: {}", layer.params));
    }
    for key in [
        "LineageEffect.d_all_restraint_chan",
        "LineageEffect.d_all_restraint_chan_simple",
    ] {
        let layers = layers(&db, key, false).unwrap();
        let beam = layers.iter().find(|l| l.params["Strip"] == "beam").unwrap();
        assert_eq!(beam.params["UseBranching"], true);
        assert_eq!(beam.params["BranchEmitter"], 5);
        assert!(beam.params["BranchEmitterRef"].is_null());
        assert_eq!(beam.params["BranchHFPointsRange"], json!([0., 10.]));
        assert_eq!(beam.params["BranchSpawnAmountRange"], json!([1., 1.]));
        beam.validate(&db).unwrap();
    }
    let lit_count=db.query_row("SELECT count(*) FROM mesh_emitter_parameters WHERE json_extract(parameters,'$.SceneLighting')=1",[],|r|r.get::<_,i64>(0)).unwrap();
    assert!(lit_count > 0);
    println!("Lit meshes {lit_count}");
    for (path, key) in [
        ("a_u032_ave_freezing", "SceneLighting"),
        ("e_u608_tiat_deco", "EmitterLight"),
        ("d_wi_windtrail_fl", "FadeOutFactor"),
    ] {
        let layers = layers(&db, &format!("LineageEffect.{path}"), false).unwrap();
        let item = layers
            .iter()
            .find(|l| !l.params[key].is_null())
            .unwrap_or_else(|| panic!("{path} {key}"));
        if key == "EmitterLight" {
            assert_eq!(item.params[key][0], 20.);
            assert_eq!(item.params[key][2], 1.)
        }
        item.validate(&db)
            .unwrap_or_else(|err| panic!("{path}: {err}: {}", item.params));
    }
    for (field, expected) in [
        ("DynamicHFNoiseRange", 66),
        ("UseCrossedSheets", 134),
        ("ControlPoints", 92),
    ] {
        let n=db.query_row("SELECT count(*) FROM sprite_parameters WHERE issue IS NULL AND json_extract(parameters,?) IS NOT NULL",[format!("$.{field}")],|r|r.get::<_,i64>(0)).unwrap();
        assert_eq!(n, expected, "{field}");
    }
    // NProjectile properties can precede Emitters, unlike plain Emitter classes.
    let linked=db.query_row("SELECT count(*) FROM sprite_parameters JOIN emitters USING(effect,reference) WHERE kind='TrailEmitter' AND json_extract(parameters,'$.AttachEmitterIndexRef') IS NOT NULL",[],|row|row.get::<_,i64>(0)).unwrap();
    println!("Bound trails {linked}");
    assert!(linked >= 176, "missing trail dependencies");
    let refs=db.query_row("SELECT count(*) FROM sprite_parameters s JOIN emitters e USING(effect,reference) JOIN emitters src ON src.effect=s.effect AND src.reference=json_extract(s.parameters,'$.AttachEmitterIndexRef') WHERE e.kind='TrailEmitter' AND src.reference!=e.reference AND e.effect LIKE 'LineageEffect2.y_%'",[],|row|row.get::<_,i64>(0)).unwrap();
    assert!(
        refs > 0,
        "missing projectile attachments from LineageEffect2"
    );
    for (kind, total) in [
        ("BeamEmitter", 430),
        ("TrailEmitter", 465),
        ("RibbonEmitter", 6),
        ("SparkEmitter", 4),
    ] {
        let n=db.query_row("SELECT count(*) FROM sprite_parameters JOIN emitters USING(effect,reference) WHERE kind=? AND sprite_parameters.issue IS NULL AND json_extract(parameters,'$.Strip') IS NOT NULL",[kind],|r|r.get::<_,i64>(0)).unwrap();
        assert_eq!(n, total, "{kind}");
    }
    for table in ["sprite_parameters", "mesh_emitter_parameters"] {
        let sql = format!(
            "SELECT count(*) FROM {table} WHERE issue IS NULL AND coalesce(json_extract(parameters,'$.CoordinateSystem'),-1) NOT BETWEEN 0 AND 7"
        );
        assert_eq!(db.query_row(&sql, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    let tree = layers(&db, "LineageEffect.d_heal_tree_deco", false).unwrap();
    assert_eq!(tree.len(), 14);
    let find = |name: &str| tree.iter().find(|l| l.name == name).unwrap();
    let mut hero = read(&db, "LineageEffect.e_u091_hero_a").unwrap();
    let spray = hero["layers"]
        .as_array()
        .unwrap()
        .iter()
        .position(|l| l["params"]["CoordinateSystem"] == 4)
        .unwrap();
    hero["layers"][spray]["params"]
        .as_object_mut()
        .unwrap()
        .remove("CoordinateSystem");
    hero["action"] = json!("save");
    let mut recovered = write(&db, &hero).unwrap();
    assert_eq!(recovered["layers"][spray]["params"]["CoordinateSystem"], 4);
    recovered["action"] = json!("save");
    recovered["layers"][spray]["params"]["CoordinateSystem"] = json!(0);
    assert_eq!(
        write(&db, &recovered).unwrap()["layers"][spray]["params"]["CoordinateSystem"],
        0
    );
    let branches = find("VertMeshEmitter3");
    assert_eq!(branches.mesh_source, "LineageEffectMeshes2.tree_01");
    assert_eq!(branches.params["RespawnDeadParticles"], true);
    assert_eq!(branches.count, 9);
    assert_eq!(branches.params["CoordinateSystem"], 1);
    assert_eq!(
        find("MeshEmitter32").params["AddLocationFromOtherEmitterRef"],
        find("MeshEmitter28").params["EmitterRef"]
    );
    assert_eq!(
        find("MeshEmitter30").source,
        "LineageEffectsTextures.Particles.jm-flat"
    );
    assert_eq!(find("SpriteEmitter28").params["InitialDelay"], 1.);
    assert_eq!(find("SpriteEmitter29").params["UseRevolution"], true);
    let path = "LineageEffect.d_ro_red_ta";
    let counts=db.query_row("SELECT count(*),sum(capacity),sum(enabled) FROM mesh_emitter_parameters WHERE effect=? AND issue IS NULL",[path],|r|Ok((r.get::<_,i32>(0)?,r.get::<_,i32>(1)?,r.get::<_,i32>(2)?))).unwrap();
    assert_eq!(counts, (3, 24, 3));
    let meshes: i64 = db
        .query_row(
            "SELECT count(*) FROM mesh_emitter_parameters WHERE issue IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let issues: i64 = db
        .query_row(
            "SELECT count(*) FROM mesh_emitter_parameters WHERE issue IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    println!("Four packages: {meshes} mesh layers ({issues} parse issues) reference {counts:?}");
    let mut doc = read(&db, path).unwrap();
    assert_eq!(doc["layers"].as_array().unwrap().len(), 7);
    assert_eq!(doc["others"], json!([]));
    let layers = doc["layers"].as_array().unwrap();
    for (index, object) in ["deadblow2", "skill_power04", "pwave00"].iter().enumerate() {
        let layer = layers
            .iter()
            .find(|v| v["meshSource"].as_str().unwrap().ends_with(object))
            .unwrap();
        assert_eq!(layer["mesh"], "");
        let object = layer["meshSource"].as_str().unwrap();
        let id = format!("test-model-{index}");
        db.execute(
            "INSERT INTO assets VALUES(?1,?2,'model',?3,?1,?4,'x','models',?3,'x',1)",
            params![id, index as i64, object, format!("package:{object}")],
        )
        .unwrap();
    }
    doc = read(&db, path).unwrap();
    assert_eq!(
        doc["layers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["mesh"].as_str().is_some_and(|x| !x.is_empty()))
            .count(),
        3
    );
    let filter = json!({"action":"list","filter":"playable","search":path});
    assert_eq!(list(&db, &filter).unwrap()["items"][0]["path"], path);
    doc["action"] = json!("save");
    let mut edited = write(&db, &doc).unwrap();
    assert_eq!(edited["layers"].as_array().unwrap().len(), 7);
    edited["layers"]
        .as_array_mut()
        .unwrap()
        .retain(|l| l["mesh"].is_null());
    edited["action"] = json!("save");
    let sprites_only = write(&db, &edited).unwrap();
    assert_eq!(sprites_only["layers"].as_array().unwrap().len(), 4);
    // A legacy override only contains the four sprites, so the three source
    // meshes should reappear on first load without changing artist settings.
    db.execute("DELETE FROM project_effect_versions WHERE path=?", [path])
        .unwrap();
    assert_eq!(
        read(&db, path).unwrap()["layers"].as_array().unwrap().len(),
        7
    );
}
