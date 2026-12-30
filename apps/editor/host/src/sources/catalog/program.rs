//! Resolve only verified catalog edges. Keep each texture's UV chain independent.
use super::*;
pub(super) fn cube_faces(value: &Value, ids: &HashMap<String, usize>) -> Option<[usize; 6]> {
    let faces = value.as_array()?;
    if faces.len() != 6 {
        return None;
    }
    let mut out = [0; 6];
    for (dst, v) in out.iter_mut().zip(faces) {
        *dst = *ids.get(v.as_str()?)?;
    }
    Some(out)
}
pub(super) fn attributes(
    path: &Path,
    ids: &HashMap<String, usize>,
    profiles: &mut HashMap<usize, Profile>,
) -> io::Result<()> {
    let Some(root) = path.parent().and_then(Path::parent) else {
        return Ok(());
    };
    let Some(rev) = path.file_stem().and_then(|s| s.to_str()) else {
        return Ok(());
    };
    let file = root.join("attributes").join(format!("{rev}.json"));
    if !file.try_exists()? {
        return Ok(());
    }
    let file = file.canonicalize()?;
    if !file.starts_with(root.canonicalize()?) || file.metadata()?.len() > 16 << 20 {
        return Err(err("Invalid material attributes"));
    }
    let data: Value = serde_json::from_slice(&fs::read(file)?)?;
    if data["schema"] != 1 || data["revision"] != rev {
        return Err(err("Material attributes revision mismatch"));
    }
    if let Some(entries) = data["procedural"].as_object() {
        for (id, entry) in entries {
            let Some(p) = ids.get(id).and_then(|i| profiles.get_mut(i)) else {
                continue;
            };
            if let Some(source) = entry["source"].as_str() {
                p.wet_source = ids.get(source).copied();
            }
            if let Some(ramp) = entry["ramp"]
                .as_str()
                .filter(|s| s.len() == 2048 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                && let Some(params) = entry["params"].as_object()
                && params
                    .values()
                    .all(|v| v.as_u64().is_some_and(|n| n <= 255))
            {
                p.ramp = Some(ramp.to_owned());
                for (name, value) in params {
                    p.tags[if name == "FX_Heat" {
                        "Heat"
                    } else {
                        name.as_str()
                    }] = value.clone();
                }
            }
        }
    }
    if let Some(cubes) = data["cubes"].as_object() {
        for (id, faces) in cubes {
            if let Some(profile) = ids.get(id).and_then(|i| profiles.get_mut(i)) {
                profile.faces = cube_faces(faces, ids);
            }
        }
    }
    if let Some(map) = data["sequences"].as_object() {
        for (id, steps) in map {
            let Some(p) = ids.get(id).and_then(|i| profiles.get_mut(i)) else {
                continue;
            };
            if let Some(list) = steps.as_array().filter(|v| (2..=8).contains(&v.len())) {
                p.steps = list
                    .iter()
                    .map(|s| {
                        Some((
                            *ids.get(s["targetId"].as_str()?)?,
                            s["seconds"].as_f64()? as f32,
                            match s["action"].as_u64()? {
                                0 => false,
                                1 => true,
                                _ => return None,
                            },
                        ))
                    })
                    .collect::<Option<_>>()
                    .unwrap_or_default();
            }
        }
    }
    Ok(())
}

fn target(r: &Row, name: &str) -> io::Result<usize> {
    let mut edges = r.links.iter().filter(|l| l.field == name);
    if let Some(e) = edges.next()
        && edges.next().is_none()
        && matches!(e.status.as_str(), "local" | "external")
        && let [id] = e.targets.as_slice()
    {
        return Ok(*id);
    }
    Err(err(&format!("Unresolved {name} · {}", r.path)))
}
#[derive(Default)]
pub(super) struct Plan {
    pub bindings: std::collections::BTreeMap<usize, String>,
    pub graphs: Vec<Graph>,
    pub palettes: Vec<(String, String, Vec<u8>)>,
    pub targets: BTreeSet<usize>,
    pub packages: BTreeSet<usize>,
    done: BTreeSet<usize>,
    stack: BTreeSet<usize>,
}
pub(super) fn compile(
    cat: &Catalog,
    meta: &Metadata,
    id: usize,
    schema: &Value,
) -> io::Result<Plan> {
    let mut plan = Plan::default();
    if let Some(row) = cat.rows.get(id).filter(|r| r.class == "Engine.StaticMesh") {
        if !row.issue.is_empty() {
            return Err(err(&row.issue));
        }
        for link in &row.links {
            let Some(slot) = link.field.strip_prefix("Slot ") else {
                continue;
            };
            if matches!(link.reference, None | Some(0)) {
                continue;
            }
            let slot = slot
                .parse::<usize>()
                .map_err(|_| err("Invalid mesh slot"))?;
            let child = target(row, &link.field)?;
            let key = plan.visit(cat, meta, child, schema)?;
            plan.bindings.insert(slot, key);
        }
    } else {
        plan.visit(cat, meta, id, schema)?;
    }
    Ok(plan)
}
impl Plan {
    fn visit(
        &mut self,
        cat: &Catalog,
        meta: &Metadata,
        id: usize,
        schema: &Value,
    ) -> io::Result<String> {
        let r = cat
            .rows
            .get(id)
            .filter(|r| r.reference > 0)
            .ok_or_else(|| err("Unknown material"))?;
        let pkg = &cat.packages[r.package];
        self.packages.insert(r.package);
        let src = source(pkg, r);
        if r.class == "Engine.Texture" {
            self.targets.insert(id);
            return Ok(material::key("tex", &src));
        }
        let key = material::key("mat", &src);
        if self.done.contains(&id) {
            return Ok(key);
        }
        if !self.stack.insert(id) || self.stack.len() > 32 {
            return Err(err("Circular or too deep material reference"));
        }
        let defs = &schema[&r.class];
        if !defs.is_object() {
            return Err(err(&format!("Unsupported material - {}", r.class)));
        }
        if !r.issue.is_empty() && pkg.direct {
            return Err(err(&r.issue));
        }
        let profile = meta
            .profiles
            .get(&id)
            .ok_or_else(|| err(&format!("Missing material metadata - {}", r.path)))?;
        let mut fields = material::import_fields(&r.class, Some(&profile.tags));
        let mut children = Vec::new();
        if r.class == "Fire.FireTexture" {
            let ramp = profile
                .ramp
                .as_deref()
                .ok_or_else(|| err("Missing fire palette"))?;
            let pixels = decode_ramp(ramp).ok_or_else(|| err("Invalid fire palette"))?;
            let png = material::png(256, 1, &pixels)?;
            let palette = format!("{src}#Palette");
            fields.insert("Material".into(), json!(material::key("tex", &palette)));
            self.palettes.push((palette, r.path.clone(), png));
        }
        if !pkg.direct
            && r.class == "Fire.WetTexture"
            && let Some(j) = profile.wet_source
        {
            if !cat
                .rows
                .get(j)
                .is_some_and(|v| v.reference > 0 && v.class == "Engine.Texture")
            {
                return Err(err("Invalid water source"));
            }
            if r.links.iter().any(|l| l.field == "SourceTexture") {
                if target(r, "SourceTexture")? != j {
                    return Err(err("Conflicting water source"));
                }
            } else {
                children.push(("SourceTexture".into(), j));
            }
        }
        if r.class == "Engine.MaterialSequence" {
            if profile.steps.is_empty() {
                return Err(err("Missing verified sequence attributes"));
            }
            for (n, &(child, seconds, fade)) in profile.steps.iter().enumerate() {
                if !seconds.is_finite() || seconds <= 0. {
                    return Err(err("Invalid sequence duration"));
                }
                children.push((format!("Material{n}"), child));
                fields.insert(format!("Seconds{n}"), json!(seconds));
                fields.insert(format!("Fade{n}"), json!(fade));
            }
        }
        if r.class == "Engine.Cubemap"
            && !pkg.direct
            && let Some(faces) = profile.faces
        {
            for (n, child) in faces.into_iter().enumerate() {
                let name = format!("Face{n}");
                if !cat
                    .rows
                    .get(child)
                    .is_some_and(|v| v.reference > 0 && v.class == "Engine.Texture")
                {
                    return Err(err(&format!("Invalid texture - {}.{name}", r.path)));
                }
                if r.links.iter().any(|l| l.field == name) {
                    if target(r, &name)? != child {
                        return Err(err("Conflicting cubemap face"));
                    }
                } else {
                    children.push((name, child));
                }
            }
        }
        for link in &r.links {
            let name = &link.field;
            if pkg.direct && matches!(name.as_str(), "Class" | "Outer" | "Base") {
                continue;
            }
            let child = target(r, name)?;
            if defs[name] != "" {
                if r.class == "Engine.MaterialSequence"
                    && profile.steps.iter().any(|s| s.0 == child)
                {
                    continue;
                }
                return Err(err(&format!("Unsupported input - {}.{name}", r.path)));
            }
            children.push((name.clone(), child));
        }
        for (name, child) in children {
            let value = self.visit(cat, meta, child, schema)?;
            fields.insert(name, json!(value));
        }
        let required: &[&str] = match r.class.as_str() {
            "Engine.Shader" => &["Diffuse"],
            "Engine.Combiner" => &["Material1", "Material2"],
            "Engine.TexPanner"
            | "Engine.TexPannerTriggered"
            | "Engine.TexEnvMap"
            | "Engine.FinalBlend"
            | "Engine.TexScaler"
            | "Engine.TexRotator"
            | "Engine.TexOscillator"
            | "Engine.TexOscillatorTriggered"
            | "Engine.TexCoordSource" => &["Material"],
            "Fire.WetTexture" => &["SourceTexture"],
            "Engine.Cubemap" => &["Face0", "Face1", "Face2", "Face3", "Face4", "Face5"],
            _ => &[],
        };
        for name in required {
            if !fields.contains_key(*name) {
                return Err(err(&format!("Missing {}.{name}", r.path)));
            }
        }
        if r.class == "Engine.Combiner" {
            fields.entry("CombineOperation").or_insert(json!(0));
            if (fields["CombineOperation"].as_u64().unwrap_or(0) >= 5
                || fields.get("AlphaOperation") == Some(&json!(0)))
                && !fields.contains_key("Mask")
            {
                return Err(err("Missing mask"));
            }
        }
        let opacity = fields.contains_key("Opacity")
            || profile.frame.is_some_and(|v| v != 0)
            || profile.mode.as_deref() == Some("alpha");
        let mask = profile.kind == "mask" || profile.tags["AlphaTest"] == true;
        let p = Some(profile);
        let threshold = p.and_then(|m| {
            m.alpha_ref
                .or_else(|| m.tags["AlphaRef"].as_u64()?.try_into().ok())
        });
        let mode = match p
            .and_then(|m| {
                m.output_blending
                    .or_else(|| m.tags["OutputBlending"].as_i64()?.try_into().ok())
            })
            .unwrap_or(0)
        {
            _ if mask => "mask",
            0 if opacity => "blend",
            0 => "opaque",
            1 => "mask",
            2..=6 => "blend",
            _ => return Err(err("Unsupported blending")),
        };

        let uv = profile.tags["SourceChannel"].as_u64().unwrap_or(0);
        if uv > 1 {
            return Err(err("Unsupported UV channel"));
        }
        self.graphs.push(Graph {
            version: 1,
            fields,
            source: src,
            file: pkg.file.clone(),
            package_hash: pkg.hash.clone(),
            reference: r.reference,
            object: r.path.clone(),
            class: r.class.clone(),
            texture: String::new(),
            input: String::new(),
            mode: mode.into(),
            two_sided: profile.two_sided.or(profile.double_sided).unwrap_or(true),
            uv: uv as u8,
            opacity,
            alpha_ref: threshold,
            program: None,
        });
        self.stack.remove(&id);
        self.done.insert(id);
        Ok(key)
    }
}

#[test]
fn cube_attributes_require_six_resolved_faces() {
    let ids = HashMap::from([("x".into(), 1), ("y".into(), 2)]);
    assert_eq!(
        cube_faces(&json!(["x", "y", "x", "y", "y", "x"]), &ids),
        Some([1, 2, 1, 2, 2, 1])
    );
    for v in [
        json!(["x", "x", "x", "x", "x"]),
        json!(["x", "x", "x", "x", "x", "z"]),
        json!(["x", "x", "x", "x", "x", "x", "x"]),
    ] {
        assert_eq!(cube_faces(&v, &ids), None);
    }
}

fn decode_ramp(s: &str) -> Option<Vec<u8>> {
    if s.len() != 2048 || !s.is_ascii() {
        return None;
    }
    (0..2048)
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
#[test]
fn fire_palette_preserves_channels() {
    assert_eq!(
        decode_ramp(&"10aB00FF".repeat(256)).unwrap(),
        [16, 171, 0, 255].repeat(256)
    );
    assert!(decode_ramp("abcd").is_none());
    assert!(decode_ramp(&"ZZ".repeat(1024)).is_none());
}
