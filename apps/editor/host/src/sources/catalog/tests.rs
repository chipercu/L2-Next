use super::*;

fn package(file: &str) -> Package {
    Package {
        file: file.into(),
        hash: String::new(),
        status: String::new(),
        version: Some(1),
        direct: true,
        count: 0,
        imports: 0,
    }
}
fn row(package: usize, reference: i32, path: &str) -> Row {
    Row {
        package,
        reference,
        path: path.into(),
        class: "Engine.Texture".into(),
        kind: "texture".into(),
        ..Default::default()
    }
}
fn link(reference: Option<i32>) -> Link {
    Link {
        reference,
        ..Default::default()
    }
}

#[test]
fn local_ids_are_scoped_and_users_preserve_each_slot() {
    let mut c = Catalog {
        packages: vec![package("A/X.utx"), package("B/X.utx")],
        rows: vec![row(0, 5, "X.T"), row(1, 5, "X.T"), row(1, 25, "X.Box")],
        ..Default::default()
    };
    c.rows[2].links = vec![
        link(Some(5)),
        link(Some(5)),
        link(None),
        link(Some(0)),
        link(Some(6)),
    ];
    c.resolve();
    assert_eq!(
        c.rows[2]
            .links
            .iter()
            .map(|l| l.status.as_str())
            .collect::<Vec<_>>(),
        ["local", "local", "absent", "null", "invalid"]
    );
    assert!(c.rows[0].users.is_empty());
    assert_eq!(c.rows[1].users, [(2, 0), (2, 1)]);
    assert_eq!(c.page(&json!({"view":"errors"}))["total"], 1);
    assert_eq!(c.page(&json!({"file":"A/X.utx","search":"5"}))["total"], 1);
}

#[test]
fn external_links_require_unique_packages_and_matching_classes() {
    for (target, class, status) in [
        ("Y.T", "Engine.Texture", "external"),
        ("Z.T", "Engine.Texture", "missing-package"),
        ("Y.Other", "Engine.Texture", "missing-object"),
        ("Y.T", "Engine.Shader", "class-mismatch"),
    ] {
        for duplicate in [false, true] {
            let mut c = Catalog {
                packages: vec![package("X.usx"), package("Y.utx")],
                rows: vec![row(0, -1, target), row(1, 1, "Y.T")],
                ..Default::default()
            };
            if duplicate {
                c.packages.push(package("More/Y.utx"))
            }
            c.rows[0].class = class.into();
            c.resolve();
            let expected = if duplicate && target.starts_with("Y.") {
                "ambiguous-package"
            } else {
                status
            };
            assert_eq!(c.rows[0].links[0].status, expected);
            assert_eq!(c.rows[1].users.len(), usize::from(expected == "external"));
        }
    }
}

#[test]
fn warm_index_rebuilds_reverse_links_and_rejects_stale_or_broken_cache() {
    let cfg = Config {
        id: uid(),
        root: std::env::temp_dir().join(uid()),
        name: "test".into(),
        snapshot: None,
    };
    let mut c = Catalog {
        packages: vec![package("Test.utx")],
        rows: vec![row(0, 1, "Test.A"), row(0, 2, "Test.B")],
        ..Default::default()
    };
    c.rows[1].links.push(link(Some(1)));
    let key = "a".repeat(64);
    cache::save(&cfg, &key, &c).unwrap();
    let warm = cache::load(&cfg, &key).unwrap();
    assert_eq!(warm.rows[0].users, [(1, 0)]);
    assert!(cache::load(&cfg, &"b".repeat(64)).is_none());
    let file = cache::path(&cfg).unwrap();
    fs::write(&file, b"partial").unwrap();
    assert!(cache::load(&cfg, &key).is_none());
    fs::remove_file(file).unwrap();
}
#[test]
fn probe_and_cache_key_track_package_changes() {
    let dir = std::env::temp_dir().join(uid());
    fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap();
    let cfg = Config {
        id: uid(),
        root: root.clone(),
        name: "test".into(),
        snapshot: None,
    };
    let p = root.join("test.utx");
    fs::write(&p, [0; 36]).unwrap();
    assert_eq!(probe(&root, "test.utx"), Err("invalid package magic"));
    let files = std::slice::from_ref(&p);
    let first = cache::key(&cfg, files).unwrap();
    let mut data = [0; 37];
    data[..4].copy_from_slice(&0x9e2a83c1u32.to_le_bytes());
    fs::write(&p, data).unwrap();
    assert_ne!(first, cache::key(&cfg, files).unwrap());
    assert!(probe(&root, "test.utx").is_ok());
    fs::remove_file(p).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn shared_dependencies_do_not_merge_identically_named_exports() {
    let mut c = Catalog {
        packages: vec![package("A/X.utx"), package("B/X.utx")],
        rows: vec![
            row(0, 1, "X.Box"),
            row(0, 2, "X.Shared"),
            row(1, 1, "X.Box"),
            row(0, 3, "X.Second"),
        ],
        ..Default::default()
    };
    c.rows[0].links = vec![link(Some(2)), link(Some(2))];
    c.rows[3].links = vec![link(Some(2)), link(Some(7))];
    c.rows[1].links = vec![link(Some(1))];
    c.resolve();
    let plan = c.plan(&[json!(0), json!(2), json!(3)]).unwrap();
    assert_eq!(plan["ids"], json!([0, 1, 2, 3]));
    assert_eq!(plan["unresolved"], 1);
    assert!(c.plan(&[json!(99)]).is_err())
}

#[test]
fn package_list_separates_metadata_and_skips_imports() {
    let mut partial = package("Metadata.utx");
    partial.direct = false;
    let mut cube = row(0, 2, "Open.Cube");
    cube.class = "Engine.Cubemap".into();
    let c = Catalog {
        packages: vec![package("Open.utx"), partial],
        rows: vec![
            row(0, 1, "Open.Color"),
            row(0, -1, "Metadata.Color"),
            cube,
            row(1, 1, "Metadata.Color"),
        ],
        ..Default::default()
    };
    let result = c.package_list();
    assert_eq!(result[0]["textureExports"], 1);
    assert_eq!(result[1]["textureExports"], 1);
    assert_eq!(result[0]["direct"], true);
    assert_eq!(result[1]["direct"], false);
}

#[test]
fn package_selection_separates_references_from_catalog_ids() {
    let mut shader = row(0, 51, "A.Shader");
    shader.class = "Engine.Shader".into();
    let c = Catalog {
        packages: vec![package("A.utx"), package("B.utx")],
        rows: vec![
            row(0, 42, "A.T"),
            shader,
            row(1, 42, "B.T"),
            row(0, -3, "A.Ref"),
        ],
        ..Default::default()
    };
    assert_eq!(c.package_refs(0).unwrap(), json!([0, 1]));
    assert!(c.package_refs(2).is_err());
    assert!(c.details(1).unwrap().get("used").is_none());
}

#[test]
fn same_stem_requires_unique_typed_export() {
    for (both, verified, expected) in [
        (false, true, "external"),
        (true, true, "ambiguous-package"),
        (false, false, "ambiguous-package"),
    ] {
        let mut c = Catalog {
            packages: vec![package("A.usx"), package("Y.usx"), package("Y.utx")],
            rows: vec![row(0, -1, "Y.T"), row(1, 1, "Y.T"), row(2, 1, "Y.T")],
            ..Default::default()
        };
        c.packages[1].direct = verified;
        if !both {
            c.rows[1].class = "Engine.StaticMesh".into()
        }
        c.resolve();
        let link = &c.rows[0].links[0];
        assert_eq!(link.status, expected);
        if expected == "external" {
            assert_eq!(link.targets, vec![2]);
        }
    }
}

#[test]
#[ignore = "L2_TEST_USX points at the Winter Giran package"]
fn winter_catalog_preview() {
    use crate::library::{Library, material};
    let path = PathBuf::from(std::env::var_os("L2_TEST_USX").unwrap())
        .canonicalize()
        .unwrap();
    let cfg = Config {
        id: uid(),
        root: path.parent().unwrap().to_owned(),
        name: "Validation".into(),
        snapshot: None,
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()
        .unwrap();
    let mut library = Library::open(&root).unwrap();
    let cat = scan(&cfg, &Job::default(), false).unwrap();
    let pkg = cat
        .packages
        .iter()
        .position(|p| p.file.ends_with("Winter_Giran_by_Pirat.usx"))
        .unwrap();
    let data = cat.mesh_bytes(&cfg.root, pkg).unwrap();
    let src = data.source();
    let mut total = 0;
    let mut multi = 0;
    let mut chosen = None;
    let mut missing = 0;
    for (idx, row) in cat
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.package == pkg && r.kind == "mesh")
    {
        let glb = src.convert(row.reference).unwrap();
        let info = material::preview_slots(&glb, &[], &BTreeMap::new()).unwrap();
        let slots = info["slot_numbers"].as_array().unwrap();
        assert_eq!(slots.len(), info["sections"].as_u64().unwrap() as usize);
        assert!(slots.windows(2).all(|s| s[0].as_u64() < s[1].as_u64()));
        if slots.len() > 1 {
            multi += 1;
            chosen = Some(idx)
        }
        if row
            .links
            .iter()
            .any(|l| l.field.starts_with("Slot ") && l.status.starts_with("missing"))
        {
            if missing == 0 {
                println!("Missing: {}", row.path);
            }
            missing += 1
        }
        total += 1;
    }
    println!("total={total} multi={multi} missing={missing}");
    assert_eq!(total, 220);
    let args = json!({"op":"materialPlan","preview":true,"indices":[chosen.unwrap()]});
    let result: Value = serde_json::from_slice(
        &cat.import_selection(&cfg, &root, &mut library, &args, &cat.metadata, &mut |_| {
            Ok(())
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(result["issue"], "");
    assert!(
        result["slots"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| !s.is_null())
    );
    println!(
        "preview {} {} sections",
        cat.rows[chosen.unwrap()].path,
        result["sections"]
    );
    let url = format!("/assets/library/{}.glb", result["id"].as_str().unwrap());
    assert!(cat.preview_bytes(&url).is_some());
    assert!(Arc::ptr_eq(&data, &cat.mesh_bytes(&cfg.root, pkg).unwrap()));
    cat.clear_preview();
    assert!(cat.preview_bytes(&url).is_none());
    let temp = std::env::temp_dir().join(format!("l2-usx-{}", uid()));
    fs::create_dir(&temp).unwrap();
    fs::create_dir(temp.join("target")).unwrap();
    let dst = temp.join("content");
    fs::create_dir(&dst).unwrap();
    let dst = dst.canonicalize().unwrap();
    let mut lib = Library::open(&dst).unwrap();
    let args = json!({"op":"importSelection","package":pkg,"indices":[chosen.unwrap()]});
    let response: Value = serde_json::from_slice(
        &cat.import_selection(&cfg, &dst, &mut lib, &args, &cat.metadata, &mut |_| Ok(()))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(response["report"]["issues"], json!([]));
    let mut confirmed = args;
    confirmed["selection"] = response["digest"].clone();
    let imported: Value = serde_json::from_slice(
        &cat.import_selection(&cfg, &dst, &mut lib, &confirmed, &cat.metadata, &mut |_| {
            Ok(())
        })
        .unwrap(),
    )
    .unwrap();
    assert!(imported["files"].as_u64().unwrap() > 0);
    let reopened = Library::open(&dst).unwrap();
    let saved: Value = serde_json::from_slice(&reopened.test_catalog()).unwrap();
    assert_eq!(saved["models"].as_array().unwrap().len(), 1);
    let bound = saved["models"][0]["slots"].as_array().unwrap();
    assert_eq!(bound.len(), 20);
    assert!(bound.iter().all(|slot| !slot.is_null()));
    let manifest: Value = crate::library::test_project(&dst);
    let assets = manifest["assets"].as_array().unwrap();
    let model = assets
        .iter()
        .find(|a| a["path"].as_str().unwrap().ends_with(".glb"))
        .unwrap();
    let glb = fs::read(dst.join(model["path"].as_str().unwrap())).unwrap();
    assert_eq!(
        result["slot_numbers"],
        material::preview_slots(&glb, &[], &BTreeMap::new()).unwrap()["slot_numbers"]
    );
    println!("Reopened {} assets", assets.len());
    fs::remove_dir_all(temp).unwrap();
}

#[test]
#[ignore = "requires local readable USX files"]
fn mesh_audit_packages() {
    for path in std::env::split_paths(&std::env::var_os("L2_AUDIT_USX").unwrap()) {
        let name = path.file_name().unwrap().to_str().unwrap();
        let bytes = fs::read(&path).unwrap();
        let src = l2_import::Source::new(name, &bytes).unwrap();
        let mut errors = BTreeMap::new();
        let mut ok = 0;
        for (id, _) in src.meshes() {
            match src.convert(id) {
                Ok(glb) => {
                    crate::library::material::preview_slots(&glb, &[], &BTreeMap::new()).unwrap();
                    ok += 1;
                }
                Err(e) => *errors.entry(e).or_insert(0usize) += 1,
            }
        }
        println!("{name}: {ok} valid, {errors:?}");
        assert!(ok > 0 && errors.is_empty());
    }
}

#[test]
#[ignore = "requires Winter Giran USX"]
fn mesh_preview_retention() {
    use crate::library::Library;
    let path = PathBuf::from(std::env::var_os("L2_TEST_USX").unwrap())
        .canonicalize()
        .unwrap();
    let cfg = Config {
        id: uid(),
        root: path.parent().unwrap().to_owned(),
        name: "Validation".into(),
        snapshot: None,
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()
        .unwrap();
    let mut library = Library::open(&root).unwrap();
    let cat = scan(&cfg, &Job::default(), false).unwrap();
    let pkg = cat
        .packages
        .iter()
        .position(|p| p.file.ends_with("Winter_Giran_by_Pirat.usx"))
        .unwrap();

    let mut previous = Vec::new();
    let mut snapshot = None;
    let mut peak = 0;
    let mut times = Vec::new();
    for round in 0..6 {
        for name in [
            "kamael_guild_set01",
            "Giran_V_Elevation01",
            "Giran_Church_Statue01_02_LOD",
        ] {
            let idx = cat
                .rows
                .iter()
                .position(|r| {
                    r.package == pkg && r.kind == "mesh" && r.path.ends_with(&format!(".{name}"))
                })
                .unwrap();
            let start = std::time::Instant::now();
            let args = json!({"op":"materialPlan","preview":true,"indices":[idx]});
            let result: Value = serde_json::from_slice(
                &cat.import_selection(&cfg, &root, &mut library, &args, &cat.metadata, &mut |_| {
                    Ok(())
                })
                .unwrap(),
            )
            .unwrap();
            times.push(start.elapsed().as_millis());
            assert_eq!(result["issue"] == "", name != "Giran_V_Elevation01");
            let cache = cat.preview.lock().unwrap();
            let data = &cache.package.as_ref().unwrap().2;
            let key = Arc::downgrade(data);
            assert!(
                snapshot
                    .as_ref()
                    .is_none_or(|old| std::sync::Weak::ptr_eq(old, &key))
            );
            snapshot = Some(key);
            assert!(!cache.files.is_empty());
            for item in previous.drain(..) {
                assert!(std::sync::Weak::upgrade(&item).is_none());
            }
            previous.extend(cache.files.values().map(Arc::downgrade));
            peak = peak.max(cache.files.values().map(|v| v.len()).sum::<usize>());
        }
        println!("round {} peak active bytes {peak}", round + 1);
    }
    cat.clear_preview();
    assert!(snapshot.unwrap().upgrade().is_none());
    assert!(previous.iter().all(|v| v.upgrade().is_none()));
    println!("elapsed ms: {times:?}");
}

#[test]
fn sound_selection_isolated_and_repeatable() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("l2-voice-{}", uid()));
    let root = dir.join("content");
    let src = dir.join("source");
    for d in [&root, &dir.join("target"), &src.join("Voice")] {
        fs::create_dir_all(d)?;
    }
    let root = root.canonicalize()?;
    let cfg = Config {
        id: uid(),
        name: "Test".into(),
        root: src.canonicalize()?,
        snapshot: None,
    };
    let mut cat = Catalog::default();
    for i in 0..3 {
        let file = format!("Voice/test{i}.ogg");
        let bytes = vec![i as u8; 120];
        fs::write(src.join(&file), &bytes)?;
        let mut pkg = package(&file);
        pkg.hash = native::digest(&bytes)?;
        cat.packages.push(pkg);
        let mut x = row(i, 1, &format!("test{i}"));
        x.kind = "sound".into();
        x.class = "Audio.Ogg".into();
        x.audio = Some((0, bytes.len(), blake3::hash(&bytes).to_hex().to_string()));
        cat.rows.push(x);
    }
    cat.packages.push(package("Missing.utx"));
    cat.rows.push(row(3, 1, "Missing.texture"));

    let body = (0..300).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    let mut pkg = package("Voice/Voices.uax");
    pkg.hash = native::digest(&body)?;
    fs::write(src.join(&pkg.file), &body)?;
    let k = cat.packages.len();
    cat.packages.push(pkg);
    let start = cat.rows.len();
    for (i, b) in body.iter().enumerate() {
        let mut x = row(k, i as i32 + 1, &format!("Voices.Group.clip_{i}"));
        x.kind = "sound".into();
        x.class = "Engine.Sound".into();
        x.audio = Some((i, 1, blake3::hash(&[*b]).to_hex().to_string()));
        cat.rows.push(x);
    }
    let ranges = (start..cat.rows.len()).collect::<Vec<_>>();
    let mut lib = crate::library::Library::open(&root)?;
    let mut run = |q: &Value| -> io::Result<Value> {
        let mut steps = vec![];
        let out = cat.import_selection(&cfg, &root, &mut lib, q, &cat.metadata, &mut |p| {
            if p["step"] == "objects" {
                steps.push(p["done"].as_u64().unwrap())
            }
            Ok(())
        })?;
        assert!(steps.windows(2).all(|v| v[0] <= v[1]));
        Ok(serde_json::from_slice(&out)?)
    };
    let mut q = json!({"indices":[2,1,0,1],"serial":true});
    let first = run(&q)?;
    q["serial"] = json!(false);
    assert_eq!(first, run(&q)?);
    assert_eq!(first["files"], 3);
    q["selection"] = first["digest"].clone();
    fs::write(src.join("Voice/test2.ogg"), b"changed")?;
    assert!(run(&q).is_err());
    assert!(!root.join("audio").exists());
    fs::write(src.join("Voice/test2.ogg"), vec![2u8; 120])?;
    run(&q)?;
    assert_eq!(
        fs::read(root.join("audio/Voice/test1.ogg"))?,
        vec![1u8; 120]
    );
    q["selection"] = Value::Null;
    assert_eq!(run(&q)?["files"], 0);
    let mut multi = json!({"indices":ranges});
    let plan = run(&multi)?;
    assert_eq!(plan["files"], 300);
    multi["selection"] = plan["digest"].clone();
    run(&multi)?;
    assert_eq!(
        fs::read(root.join("audio/Voice/Voices/Group/clip_299.wav"))?,
        [body[299]]
    );
    multi["selection"] = Value::Null;
    multi["importMode"] = json!("update");
    assert_eq!(run(&multi)?["files"], 0);
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn import_lookups_scope_texture_refs_and_rebuild_after_resolve() {
    let mut cat = Catalog {
        packages: vec![package("A/X.utx"), package("B/X.utx")],
        rows: vec![row(0, 1, "X.T"), row(1, 1, "X.U"), row(1, -1, "X.T")],
        ..Default::default()
    };
    assert_eq!(cat.texture_ref(0, 1).unwrap(), 0);
    assert_eq!(cat.texture_ref(1, 1).unwrap(), 1);
    assert_eq!(cat.texture_path("x.t").unwrap(), 0);
    assert!(cat.texture_path("X.V").is_err());
    assert!(cat.texture_ref(1, -1).is_err());
    cat.rows.push(row(1, 2, "x.t"));
    cat.resolve();
    assert!(
        cat.texture_path("X.T")
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
    assert_eq!(cat.texture_ref(1, 2).unwrap(), 3);
}
