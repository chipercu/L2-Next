use super::*;
pub(crate) fn schema() -> &'static Value {
    static SCHEMA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    SCHEMA.get_or_init(|| {
        serde_json::from_str(include_str!("material-fields.json")).expect("material schema")
    })
}
pub(crate) fn import_fields(class: &str, tags: Option<&Value>) -> serde_json::Map<String, Value> {
    let schema = schema();
    let mut fields = serde_json::Map::new();
    if let Some(tags) = tags.and_then(Value::as_object) {
        for (name, value) in tags {
            let def = &schema[class][name];
            if matches!(
                name.as_str(),
                "PanDirection"
                    | "Rotation"
                    | "OscillationAmplitude"
                    | "OscillationPhase"
                    | "OscillationRate"
            ) && value[1].is_number()
                && def.is_number()
            {
                fields.insert(name.clone(), value[1].clone());
            } else if def.is_boolean() && value.is_boolean() || def.is_number() && value.is_number()
            {
                fields.insert(name.clone(), value.clone());
            } else if def.as_str().is_some_and(|s| s.starts_with('#'))
                && let Some(c) = value.as_array()
                && c.len() == 4
                && c.iter().all(|v| v.as_u64().is_some_and(|n| n <= 255))
            {
                fields.insert(
                    name.clone(),
                    json!(format!(
                        "#{:02x}{:02x}{:02x}",
                        c[2].as_u64().unwrap(),
                        c[1].as_u64().unwrap(),
                        c[0].as_u64().unwrap()
                    )),
                );
                if schema[class]["Alpha"].is_number() {
                    fields.insert("Alpha".into(), c[3].clone());
                }
            }
        }
    }
    fields
}
pub(super) fn validate(docs: &[Document], project: &Project, schema: &Value) -> io::Result<()> {
    let bad = || invalid("Invalid material properties");
    let mut edges = HashMap::new();
    for d in docs {
        let mut refs = Vec::new();
        for (k, v) in &d.graph.fields {
            let def = &schema[&d.graph.class][k];
            let ok = match def {
                Value::Bool(_) => v.is_boolean(),
                Value::Number(_) => {
                    if matches!(k.as_str(), "UClampMode" | "VClampMode" | "EnvMapType") {
                        v.as_u64().is_some_and(|n| n <= 1)
                    } else if matches!(k.as_str(), "Alpha" | "AlphaRef") {
                        v.as_u64().is_some_and(|n| n <= 255)
                    } else {
                        v.as_f64().is_some_and(|n| n.is_finite() && n.abs() <= 1e12)
                    }
                }
                Value::String(c) if c.starts_with('#') => v.as_str().is_some_and(|s| {
                    s.len() == 7
                        && s.starts_with('#')
                        && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
                }),
                Value::String(_) => {
                    let id = v.as_str().ok_or_else(bad)?;
                    if id.is_empty() {
                        continue;
                    }
                    if docs.iter().any(|m| m.id == id) {
                        refs.push(id);
                        true
                    } else {
                        project
                            .assets
                            .iter()
                            .any(|a| a.kind == "texture" && a.id == id)
                    }
                }
                _ => false,
            };
            if !ok {
                return Err(bad());
            }
        }
        edges.insert(d.id.as_str(), refs);
    }
    fn visit<'a>(
        id: &'a str,
        edges: &HashMap<&'a str, Vec<&'a str>>,
        done: &mut BTreeSet<&'a str>,
        stack: &mut BTreeSet<&'a str>,
    ) -> io::Result<()> {
        if done.contains(id) {
            return Ok(());
        }
        if !stack.insert(id) || stack.len() > 64 {
            return Err(invalid("Circular material reference"));
        }
        for child in &edges[id] {
            visit(child, edges, done, stack)?
        }
        stack.remove(id);
        done.insert(id);
        Ok(())
    }
    let mut done = BTreeSet::new();
    for id in edges.keys() {
        visit(id, &edges, &mut done, &mut BTreeSet::new())?
    }
    Ok(())
}
pub(crate) fn manage(root: &Path, library: &mut Library, q: &Value) -> io::Result<Vec<u8>> {
    let old = import::manifest(root)?;
    let mut project: Project = registry::read(
        root,
        old.as_ref().ok_or_else(|| invalid("Project required"))?,
    )?;
    let docs = load(root, &project)?;
    let id;
    if q["op"] == "newMaterial" {
        let class = q["class"].as_str().unwrap_or_default();
        let name = q["name"].as_str().unwrap_or_default().trim();
        let dir = q["folder"].as_str().unwrap_or_default();
        if !(dir == "materials" || dir.starts_with("materials/"))
            || !local(root, dir)?.is_dir()
            || !schema()[class].is_object()
            || name.len() > 100
            || name.contains('.')
            || AssetFormat::Material
                .destination(&format!("New.{name}"))
                .is_err()
        {
            return Err(invalid("Invalid material name"));
        }
        let path = format!("{dir}/{name}.json");
        if root.join(&path).try_exists()?
            || project
                .assets
                .iter()
                .any(|a| a.path.to_lowercase() == path.to_lowercase())
        {
            return Err(invalid("Material already exists"));
        }
        let source = format!("local:{path}");
        id = key("mat", &source);
        let mut g = Graph {
            version: 1,
            source: source.clone(),
            file: String::new(),
            package_hash: String::new(),
            reference: 0,
            object: name.into(),
            class: class.into(),
            texture: String::new(),
            input: String::new(),
            mode: "opaque".into(),
            two_sided: false,
            uv: 0,
            alpha_ref: None,
            opacity: false,
            program: None,
            fields: Default::default(),
        };
        if let Some(t) = q.get("texture") {
            if class != "Engine.Shader" || q["base"].as_str().is_some_and(|s| !s.is_empty()) {
                return Err(invalid("Invalid texture base"));
            }
            let asset = project
                .assets
                .iter()
                .find(|a| a.kind == "texture" && t.as_str() == Some(a.id.as_str()))
                .ok_or_else(|| invalid("Unknown texture"))?;
            g.fields.insert("Diffuse".into(), t.clone());
            g.texture = asset.id.clone();
            g.input = asset.source.clone();
        }
        if let Some(base) = q["base"].as_str().filter(|s| !s.is_empty()) {
            let d = docs
                .iter()
                .find(|d| d.id == base)
                .ok_or_else(|| invalid("Unknown material"))?;
            if q["digest"] != d.digest || d.graph.class != class {
                return Err(invalid("Material changed on disk"));
            }
            g = Graph {
                source: g.source,
                file: g.file,
                object: g.object,
                reference: 0,
                package_hash: String::new(),
                ..d.graph.clone()
            };
        }
        let data = serde_json::to_vec_pretty(&g)?;
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            source,
            path: path.clone(),
            kind: "material".into(),
            imported_blake3: blake3::hash(&data).to_hex().to_string(),
        });
        *library = import::publish(root, old, project, vec![(path, data)])?;
    } else {
        let d = docs
            .iter()
            .find(|d| q["id"] == d.id)
            .ok_or_else(|| invalid("Invalid material graph"))?;
        id = d.id.clone();
        if q["digest"] != d.digest {
            return Err(invalid("Material changed on disk"));
        }
        if project.assignments.values().any(|m| {
            m.values()
                .any(|v| matches!(v,SurfaceRef::Material(value) if value==&id))
        }) || docs
            .iter()
            .any(|m| m.graph.fields.values().any(|v| v == &id))
            || uses(library)?
                .iter()
                .any(|(_, s)| s.matches(&d.graph.file, d.graph.reference, &d.graph.object))
        {
            return Err(invalid("Material is in use"));
        }

        if project
            .assets
            .iter()
            .filter(|a| a.path.to_lowercase() == d.path.to_lowercase())
            .count()
            != 1
        {
            return Err(invalid("Invalid material path"));
        }
        project.assets.retain(|a| a.id != id);
        *library = import::publish(root, old, project, vec![])?;
    }
    Ok(serde_json::to_vec(
        &json!({"id":id,"library":serde_json::from_slice::<Value>(&library.catalog)?}),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classes_and_material_lifecycle() {
        let dir = std::env::temp_dir().join(format!(
            "l2-fields-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        fs::create_dir(root.join("materials")).unwrap();
        registry::fixture(
            &root,
            &mut Project {
                version: 1,
                ..Default::default()
            },
        )
        .unwrap();
        let mut lib = Library::open(&root).unwrap();
        let types = schema();
        assert_eq!(types.as_object().unwrap().len(), 23);
        let mut tested = 0;
        for class in types.as_object().unwrap().keys() {
            let new =
                json!({"op":"newMaterial","class":class,"folder":"materials","name":"Sample"});
            let data: Value =
                serde_json::from_slice(&manage(&root, &mut lib, &new).unwrap()).unwrap();
            assert!(manage(&root, &mut lib, &new).is_err());
            let doc = &data["library"]["materials"][0];
            let mut update = json!({"id":doc["id"],"digest":doc["digest"],"changes":{"texture":"","mode":"opaque","twoSided":false,"fields":types[class]}});
            let dep:Value=serde_json::from_slice(&manage(&root,&mut lib,&json!({"op":"newMaterial","class":"Engine.ConstantColor","folder":"materials","name":"Dependency"})).unwrap()).unwrap();
            for v in update["changes"]["fields"]
                .as_object_mut()
                .unwrap()
                .values_mut()
            {
                tested += 1;
                *v = match v {
                    Value::Bool(b) => json!(!*b),
                    Value::Number(_) => {
                        if v.as_f64() == Some(1.) {
                            json!(2)
                        } else {
                            json!(1)
                        }
                    }
                    Value::String(s) if s.is_empty() => dep["id"].clone(),
                    Value::String(_) => json!("#125ead"),
                    _ => panic!("unexpected property type"),
                };
            }
            if class == "Engine.TexCoordSource" {
                update["changes"]["fields"]["SourceChannel"] = json!(2);
                assert!(save(&root, &mut lib, &update).is_err());
                update["changes"]["fields"]["SourceChannel"] = json!(1);
            }
            save(&root, &mut lib, &update).unwrap();
            let again: Value =
                serde_json::from_slice(&Library::open(&root).unwrap().test_catalog()).unwrap();
            let d = again["materials"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == doc["id"])
                .unwrap();
            assert_eq!(d["graph"]["fields"], update["changes"]["fields"]);
            let copy = json!({"op":"newMaterial","class":class,"name":"Copy","folder":"materials","base":d["id"],"digest":d["digest"]});
            let result: Value =
                serde_json::from_slice(&manage(&root, &mut lib, &copy).unwrap()).unwrap();
            let other = result["library"]["materials"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == result["id"])
                .unwrap();
            assert_ne!(other["id"], d["id"]);
            assert_eq!(other["graph"]["fields"], d["graph"]["fields"]);
            manage(
                &root,
                &mut lib,
                &json!({"op":"deleteMaterial","id":other["id"],"digest":other["digest"]}),
            )
            .unwrap();
            if class == "Engine.TexCoordSource" {
                assert_eq!(d["graph"]["uv"], 1);
            }
            assert!(
                manage(
                    &root,
                    &mut lib,
                    &json!({"op":"deleteMaterial","id":doc["id"],"digest":doc["digest"]})
                )
                .is_err()
            );
            manage(
                &root,
                &mut lib,
                &json!({"op":"deleteMaterial","id":d["id"],"digest":d["digest"]}),
            )
            .unwrap();
            assert!(!root.join("materials/Sample.json").exists());
            let dependency = again["materials"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == dep["id"])
                .unwrap();
            manage(
                &root,
                &mut lib,
                &json!({"op":"deleteMaterial","id":dependency["id"],"digest":dependency["digest"]}),
            )
            .unwrap();
        }
        assert_eq!(tested, 213);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
#[ignore = "requires a local multi-section GLB via L2_TEST_MODEL"]
fn persistent_slot() {
    let dir = std::env::temp_dir().join(format!("l2-assign-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap();
    crate::library::init(
        &root,
        &[PathBuf::from(std::env::var_os("L2_TEST_MODEL").unwrap())],
    )
    .unwrap();
    let mut lib = Library::open(&root).unwrap();
    let response: Value = serde_json::from_slice(
        &manage(
            &root,
            &mut lib,
            &json!({"op":"newMaterial","class":"Engine.Shader","folder":"materials","name":"Test"}),
        )
        .unwrap(),
    )
    .unwrap();
    let d = &response["library"]["materials"][0];
    let settings =
        &serde_json::from_slice::<Value>(&lib.test_catalog()).unwrap()["models"][0]["settings"];
    let mut cmd = json!({"changes":[{"id":"sample-001","previous":settings,"settings":settings,"previousAssignments":{},"assignments":{"1":{"kind":"material","id":d["id"]}}}]});
    lib.save_mesh(&root, &cmd).unwrap();
    let data: Value =
        serde_json::from_slice(&Library::open(&root).unwrap().test_catalog()).unwrap();
    let slots = &data["models"][0]["slots"];
    assert!(slots[0].is_null());
    assert_eq!(slots[1]["source"], d["graph"]["source"]);
    assert!(lib.save_mesh(&root, &cmd).is_err());
    assert!(
        manage(
            &root,
            &mut lib,
            &json!({"op":"deleteMaterial","id":d["id"],"digest":d["digest"]})
        )
        .is_err()
    );
    cmd["changes"][0]["previousAssignments"] = cmd["changes"][0]["assignments"].clone();
    cmd["changes"][0]["assignments"] = json!({});
    lib.save_mesh(&root, &cmd).unwrap();
    let data: Value =
        serde_json::from_slice(&Library::open(&root).unwrap().test_catalog()).unwrap();
    assert!(data["models"][0]["slots"][1].is_null());
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "Requires imported DarkElf.ukx in L2_TEST_CONTENT"]
fn skeletal_slot_roundtrip() {
    let source = PathBuf::from(std::env::var_os("L2_TEST_CONTENT").unwrap())
        .canonicalize()
        .unwrap();
    let mut project: Project = registry::current(&source).unwrap();
    let tex = project.assets.iter().find(|a| a.kind == "texture").unwrap();
    let tex_id = tex.id.clone();
    let tex_path = tex.path.clone();
    project
        .assets
        .retain(|a| a.id == tex_id || a.kind == "skeletal" && a.name == "_00_FDarkElf_ALL");
    assert_eq!(project.assets.len(), 2);
    let asset = project
        .assets
        .iter()
        .find(|a| a.kind == "skeletal")
        .unwrap();
    let id = asset.id.clone();
    let bytes = read_limited(&local(&source, &asset.path).unwrap(), MODEL_LIMIT).unwrap();
    let dir = std::env::temp_dir().join(format!("l2-skin-slot-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap();
    let path = root.join(&asset.path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::create_dir(root.join("materials")).unwrap();
    fs::write(&path, &bytes).unwrap();
    let dest = root.join(&tex_path);
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::copy(source.join(&tex_path), dest).unwrap();
    project.assignments.clear();
    project.mesh_settings.clear();
    project.sound_settings.clear();
    project.lods.clear();
    registry::fixture(&root, &mut project).unwrap();
    let mut lib = Library::open(&root).unwrap();
    let before: Value = serde_json::from_slice(&lib.test_catalog()).unwrap();
    let response:Value=serde_json::from_slice(&manage(&root,&mut lib,&json!({"op":"newMaterial","class":"Engine.Shader","folder":"materials","name":"SlotTest"})).unwrap()).unwrap();
    let mat = &response["library"]["materials"][0];
    let settings =
        &serde_json::from_slice::<Value>(&lib.test_catalog()).unwrap()["models"][0]["settings"];
    let mut cmd = json!({"changes":[{"id":id,"previous":settings,"settings":settings,"previousAssignments":{},"assignments":{"3":{"kind":"material","id":mat["id"]}}}]});
    let mut invalid = cmd.clone();
    invalid["changes"][0]["assignments"]["999"] = json!({"kind":"material","id":mat["id"]});
    let original = fs::read(root.join(MANIFEST)).unwrap();
    assert!(lib.save_mesh(&root, &invalid).is_err());
    assert_eq!(original, fs::read(root.join(MANIFEST)).unwrap());
    let response = lib.save_mesh(&root, &cmd).unwrap();
    let patch: Value = serde_json::from_slice(&response).unwrap();
    assert!(patch.get("materials").is_none());
    assert_eq!(
        patch["models"][0],
        serde_json::from_slice::<Value>(&lib.test_catalog()).unwrap()["models"][0]
    );

    let snapshot =
        || serde_json::from_slice::<Value>(&Library::open(&root).unwrap().test_catalog()).unwrap();
    let reopened = snapshot();
    let model = &reopened["models"][0];
    assert_eq!(model["assignments"]["3"]["id"], mat["id"]);
    for (i, n) in model["slot_numbers"].as_array().unwrap().iter().enumerate() {
        if n == 3 {
            assert_eq!(model["slots"][i]["source"], mat["graph"]["source"]);
        } else {
            assert_eq!(model["slots"][i], before["models"][0]["slots"][i]);
        }
    }
    assert!(lib.save_mesh(&root, &cmd).is_err());
    for kind in ["texture", "none"] {
        cmd["changes"][0]["previousAssignments"] = cmd["changes"][0]["assignments"].clone();
        cmd["changes"][0]["assignments"] = json!({"3":{"kind":"texture","id":mat["id"]}});
        assert!(lib.save_mesh(&root, &cmd).is_err());
        cmd["changes"][0]["assignments"]["3"] = if kind == "none" {
            json!({"kind":"none"})
        } else {
            json!({"kind":"texture","id":tex_id})
        };
        lib.save_mesh(&root, &cmd).unwrap();
        let data = snapshot();
        let m = &data["models"][0];
        assert_eq!(data["materials"].as_array().unwrap().len(), 1);
        for (i, n) in m["slot_numbers"].as_array().unwrap().iter().enumerate() {
            if n != 3 {
                assert_eq!(m["slots"][i], before["models"][0]["slots"][i]);
            } else if kind == "none" {
                assert!(m["slots"][i].is_null());
            } else {
                assert_eq!(m["slots"][i]["texture"], tex_id);
            }
        }
    }
    cmd["changes"][0]["previousAssignments"] = cmd["changes"][0]["assignments"].clone();
    cmd["changes"][0]["assignments"] = json!({});
    lib.save_mesh(&root, &cmd).unwrap();
    assert_eq!(
        snapshot()["models"][0]["slots"],
        before["models"][0]["slots"]
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
    fs::remove_dir_all(root).unwrap();
}
