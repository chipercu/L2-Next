//! Build a self-contained inspection scene from the current library snapshot.
use super::*;
use serde_json::{Value, json};
pub(super) fn dir(parent: &Path, leaf: &str) -> io::Result<PathBuf> {
    let path = parent.join(leaf);
    if !path.exists() {
        fs::create_dir(&path)?
    }
    if !path.symlink_metadata()?.is_dir() || path.canonicalize()? != path {
        return Err(invalid("Invalid build folder"));
    }
    Ok(path)
}
pub(super) fn store(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.is_file() {
            return Err(invalid("Invalid cache file"));
        }
        if meta.len() == data.len() as u64 {
            let mut f = fs::File::open(path)?;
            let mut buf = [0; 16384];
            let mut same = true;
            for chunk in data.chunks(buf.len()) {
                f.read_exact(&mut buf[..chunk.len()])?;
                if &buf[..chunk.len()] != chunk {
                    same = false;
                    break;
                }
            }
            if same {
                return Ok(());
            }
        }
    }
    let tmp = path.with_extension("writing");
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn cook(lib: &Library, root: &Path, clip: &l2_material::clip::Clip) -> io::Result<Vec<u8>> {
    clip.cook(|id| {
        let source = lib
            .texture_image(root, &format!("/assets/textures/{id}.png"))
            .ok_or("Missing animation frame")?;
        decode_map(source)
    })
    .map_err(invalid)
}
fn decode_map(source: impl AsRef<[u8]>) -> Result<(u32, u32, Vec<u8>), &'static str> {
    let source = source.as_ref();
    let mut decoder = png::Decoder::new(io::Cursor::new(source));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| "Invalid frame PNG")?;
    let n = reader
        .output_buffer_size()
        .filter(|n| *n <= 64 << 20)
        .ok_or("Frame too large")?;
    let mut bytes = vec![0; n];
    let info = reader
        .next_frame(&mut bytes)
        .map_err(|_| "Invalid frame pixels")?;
    if info.width > 4096 || info.height > 4096 {
        return Err("Frame too large");
    }
    let pixels = match info.color_type {
        png::ColorType::Rgba => bytes,
        png::ColorType::Rgb => bytes
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Grayscale => bytes.into_iter().flat_map(|x| [x, x, x, 255]).collect(),
        png::ColorType::GrayscaleAlpha => bytes
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => return Err("Unsupported frame format"),
    };
    Ok((info.width, info.height, pixels))
}
impl Library {
    pub(crate) fn save_clip(&mut self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let entry = q["entry"]
            .as_str()
            .ok_or_else(|| invalid("Invalid texture ID"))?;
        let manifest = import::manifest(root)?.ok_or_else(|| invalid("Missing project"))?;
        let mut project: Project = registry::read(root, &manifest)?;
        if q["previous"].is_null() {
            let asset = project
                .assets
                .iter()
                .find(|a| {
                    a.kind == "texture" && a.id == entry && material::key("tex", &a.source) == entry
                })
                .ok_or_else(|| invalid("Missing source texture"))?;
            let rel = asset
                .path
                .strip_prefix("textures/")
                .and_then(|p| p.strip_suffix(".png"))
                .ok_or_else(|| invalid("Invalid source path"))?;
            let name = rel.replace('/', ".");
            let (path, _) = AssetFormat::Clip.destination(&name)?;
            let id = material::key("ani", &asset.source);
            if project
                .assets
                .iter()
                .any(|a| a.id == id || a.path.eq_ignore_ascii_case(&path))
            {
                return Err(invalid("Animation already exists"));
            }
            let clip: l2_material::clip::Clip = serde_json::from_value(q["clip"].clone())?;
            cook(self, root, &clip)?;
            let data = serde_json::to_vec_pretty(&clip)?;
            if data.len() > 1 << 20 {
                return Err(invalid("Animation too large"));
            }
            project.assets.push(Asset {
                id,
                name: asset.name.clone(),
                kind: "textureAnimation".into(),
                path: path.clone(),
                source: asset.source.clone(),
                imported_blake3: blake3::hash(&data).to_hex().to_string(),
            });
            *self = import::publish(root, Some(manifest), project, vec![(path, data)])?;
            return Ok(self.catalog.clone());
        }
        let asset = project
            .assets
            .iter()
            .find(|a| a.kind == "textureAnimation" && material::key("tex", &a.source) == entry)
            .ok_or_else(|| invalid("Missing animation"))?;
        if !asset.path.starts_with("texture-animations/") || !asset.path.ends_with(".json") {
            return Err(invalid("Invalid clip path"));
        }
        let path = asset.path.clone();
        let old = registry::asset_bytes(root, &path, 1 << 20)?;
        let original: l2_material::clip::Clip = serde_json::from_slice(&old)?;
        if serde_json::to_value(original)? != q["previous"] {
            return Err(invalid("Animation changed on disk"));
        }
        let clip: l2_material::clip::Clip = serde_json::from_value(q["clip"].clone())?;
        cook(self, root, &clip)?;
        let data = serde_json::to_vec_pretty(&clip)?;
        if data.len() > 1 << 20
            || registry::asset_bytes(root, &path, 1 << 20)? != old
            || import::manifest(root)?.as_deref() != Some(&manifest)
        {
            return Err(invalid("Animation changed during save"));
        }
        let old_digest = blake3::hash(&old).to_hex().to_string();
        *self = import::publish_reporting(
            Some(self),
            root,
            Some(manifest),
            project,
            vec![(path.clone(), data)],
            BTreeMap::from([(path, old_digest)]),
            BTreeMap::new(),
            &mut |_| Ok(()),
        )?;
        Ok(self.catalog.clone())
    }
    pub fn animation_page(&self, root: &Path, id: &str) -> io::Result<Vec<u8>> {
        let catalog: Value = serde_json::from_slice(&self.catalog)?;
        cook(
            self,
            root,
            &serde_json::from_value(catalog["textureAnimations"][id].clone())?,
        )
    }
    pub(crate) fn pack(&self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let bad = || invalid("Invalid scene");
        let id = q["model"].as_str().ok_or_else(bad)?;
        let model = self
            .response(&format!("/assets/library/{id}.glb"))
            .ok_or_else(bad)?
            .0;
        let model = model.as_ref();
        let slots: l2_material::Bindings = serde_json::from_value(q["slots"].clone())?;
        if !l2_material::valid_slots(&slots) {
            return Err(bad());
        }
        let project = import::manifest(root)?
            .map(|v| registry::read(root, &v))
            .transpose()?;
        let settings = project
            .as_ref()
            .and_then(|p| p.mesh_settings.get(id))
            .cloned()
            .unwrap_or_default();
        settings.validate()?;
        let manual = project
            .as_ref()
            .and_then(|p| p.lods.get(id))
            .cloned()
            .unwrap_or_default();
        let mut levels = BTreeMap::new();
        let mut geometry = BTreeMap::new();
        let mut extra_pixels = std::collections::BTreeSet::new();
        for key in settings.original.iter().flatten().chain(manual.iter()) {
            if key == id || levels.contains_key(key) {
                continue;
            }
            let bytes = self
                .response(&format!("/assets/library/{key}.glb"))
                .ok_or_else(|| invalid(format!("Missing LOD: {key}")))?
                .0;
            let level: l2_material::Bindings = serde_json::from_value(q["levels"][key].clone())
                .map_err(|_| invalid("Missing LOD bindings"))?;
            if !l2_material::valid_slots(&level) {
                return Err(bad());
            }
            for plan in level.iter().flatten().flat_map(l2_material::Binding::plans) {
                for name in &plan.ids {
                    if !self.textures.contains_key(name) {
                        return Err(bad());
                    }
                    extra_pixels.insert(name.clone());
                }
            }
            levels.insert(key.clone(), level);
            geometry.insert(key.clone(), bytes);
        }
        let mut textures = BTreeMap::new();
        for plan in slots.iter().flatten().flat_map(l2_material::Binding::plans) {
            for key in &plan.ids {
                if !self.textures.contains_key(key) {
                    return Err(bad());
                }
                textures.insert(key.clone(), blake3::Hash::from_bytes([0; 32]));
            }
        }
        for name in &extra_pixels {
            textures
                .entry(name.clone())
                .or_insert(blake3::Hash::from_bytes([0; 32]));
        }
        // Resolve only the entry points referenced by the material. A frame is
        // a pixel source even when it also names another clip.
        let mut prepared = vec![];
        let mut animations = BTreeMap::new();
        let keys = textures
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        if !keys.is_empty() {
            let project: Project = registry::current(root)?;
            for asset in project
                .assets
                .iter()
                .filter(|a| a.kind == "textureAnimation")
            {
                let entry = material::key("tex", &asset.source);
                if !keys.contains(&entry) {
                    continue;
                }
                let clip: l2_material::clip::Clip =
                    serde_json::from_slice(&registry::asset_bytes(root, &asset.path, 1 << 20)?)?;
                clip.validate().map_err(invalid)?;
                let page = cook(self, root, &clip)?;
                let digest = blake3::hash(&page);
                if animations
                    .insert(entry.clone(), digest.to_hex().to_string())
                    .is_some()
                {
                    return Err(invalid("Duplicate clip"));
                }
                prepared.push((entry, clip, digest));
            }
        }

        use l2_material::arrays;
        let mut layout = arrays::Layout::default();
        let mut index = arrays::Index::new();
        // A texture page is shared only if every level can bind the same index.
        let mut common = arrays::candidates(&slots);
        for level in levels.values() {
            let allowed = arrays::candidates(level);
            common.retain(|key| allowed.contains(key));
        }
        for name in common {
            if animations.contains_key(&name) {
                continue;
            }
            let source = self
                .texture_image(root, &format!("/assets/textures/{name}.png"))
                .ok_or_else(bad)?;
            let reader = png::Decoder::new(io::Cursor::new(source))
                .read_info()
                .map_err(|_| bad())?;
            let info = reader.info();
            index.insert(
                name,
                layout
                    .push(info.width, info.height)
                    .ok_or_else(|| invalid("Texture array budget exceeded"))?,
            );
        }
        let shape = if matches!(settings.collision, mesh_settings::Collision::Original) {
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for point in settings.hull.iter().flatten() {
                for axis in 0..3 {
                    min[axis] = min[axis].min(point[axis]);
                    max[axis] = max[axis].max(point[axis]);
                }
            }
            json!({"min":min,"max":max,"parts":[]})
        } else {
            mesh_settings::shape(&settings.collision, model)?
        };
        let (motion, pages) = super::motion::bake(root, project.as_ref(), id, model)?;
        let data = serde_json::to_vec(
            &json!({"motion":motion,"model":id,"manualLods":manual,"lodBindings":levels,"meshSettings":settings,"shape":shape,"slots":slots,"textureAnimations":animations,"textureArrays":index}),
        )?;
        let mut key = blake3::Hasher::new_derive_key("l2-next inspection scene v5");
        key.update(blake3::hash(&data).as_bytes());
        key.update(blake3::hash(model).as_bytes());
        for page in &pages {
            key.update(blake3::hash(page).as_bytes());
        }
        for bytes in geometry.values() {
            key.update(blake3::hash(bytes).as_bytes());
        }
        for (name, digest) in &mut textures {
            let png = self
                .texture_image(root, &format!("/assets/textures/{name}.png"))
                .ok_or_else(bad)?;
            *digest = blake3::hash(&png);
            key.update(blake3::hash(name.as_bytes()).as_bytes())
                .update(digest.as_bytes());
        }
        let hash = key.finalize().to_hex();
        let base = dir(&dir(root.parent().ok_or_else(bad)?, "target")?, "client")?;
        let out = dir(&base, hash.as_str())?;
        let folder = dir(&out, "assets")?;
        let maps = dir(&folder, "textures")?;
        let models = dir(&folder, "library")?;
        for (id, clip, digest) in prepared {
            let page = cook(self, root, &clip)?;
            if blake3::hash(&page) != digest {
                return Err(invalid("Animation changed during build"));
            }
            store(&maps.join(format!("{id}.{digest}.l2anim")), &page)?;
        }

        // Do not perturb cutout silhouettes or blended opacity. A shared page
        // inherits the strictest requirement of its consumers.
        let exact: std::collections::BTreeSet<_> = slots
            .iter()
            .chain(levels.values().flatten())
            .flatten()
            .filter(|b| b.mode != "opaque")
            .flat_map(|b| b.plans())
            .flat_map(|plan| &plan.ids)
            .filter_map(|id| index.get(id).map(|a| a.0))
            .collect();
        let mut compressed = Vec::new();
        for (page, [w, h, n]) in layout.pages.into_iter().enumerate() {
            let size = arrays::length(w, h, 1).ok_or_else(bad)?;
            let mut bytes = vec![0; size * n as usize];
            for (name, &(p, layer)) in &index {
                if p != page as u32 {
                    continue;
                }
                let png = self
                    .texture_image(root, &format!("/assets/textures/{name}.png"))
                    .ok_or_else(bad)?;
                if blake3::hash(&png) != textures[name] {
                    return Err(invalid("Texture changed during build"));
                }
                let (width, height, pixels) = decode_map(png).map_err(invalid)?;
                if (width, height, pixels.len()) != (w, h, (w * h * 4) as usize) {
                    return Err(bad());
                }
                let at = layer as usize * size;
                arrays::build_layer(&pixels, &mut bytes[at..at + size], w, h);
            }
            if !exact.contains(&(page as u32))
                && let Some(blocks) = l2_material::bc::cook([w, h, n], &bytes)
            {
                store(
                    &maps.join(format!("{page}.l2bc")),
                    &arrays::encode_page([w, h, n], &blocks, true)?,
                )?;
                compressed.push(page);
            }
            store(
                &maps.join(format!("{page}.l2array")),
                &arrays::encode([w, h, n], &bytes)?,
            )?;
        }
        for (name, digest) in &textures {
            if index.contains_key(name) {
                continue;
            }
            let png = self
                .texture_image(root, &format!("/assets/textures/{name}.png"))
                .ok_or_else(bad)?;
            if blake3::hash(&png) != *digest {
                return Err(invalid("Texture changed during build"));
            }
            store(&maps.join(format!("{name}.png")), &png)?;
        }
        for (i, page) in pages.iter().enumerate() {
            store(&models.join(format!("{i}.l2motion")), page)?;
        }
        for (lod, bytes) in geometry {
            store(&models.join(format!("{lod}.glb")), &bytes)?;
        }
        store(&models.join(format!("{id}.glb")), model)?;
        let mut scene: Value = serde_json::from_slice(&data)?;
        scene["bcPages"] = json!(compressed);
        store(&folder.join("main.l2scene"), &serde_json::to_vec(&scene)?)?;
        Ok(serde_json::to_vec(
            &json!({"path":format!("target/client/{}/assets",hash.as_str())}),
        )?)
    }
}

#[test]
fn pack_checks_inputs_before_writing() {
    let mut library = Library {
        recent_avatars: Default::default(),
        scan: Default::default(),
        models: vec![],
        by_id: Default::default(),
        sounds: vec![],
        graphs: vec![],
        audio: Default::default(),
        disk_models: Default::default(),
        files: BTreeMap::new(),
        textures: BTreeMap::new(),
        catalog: vec![],
    };
    let root = Path::new("content");
    assert!(
        library
            .pack(root, &json!({"model":"../invalid","slots":[]}))
            .is_err()
    );
    library
        .files
        .insert("/assets/library/example.glb".into(), vec![]);
    assert!(
        library
            .pack(root, &json!({"model":"example","slots":[{"plan":{}}]}))
            .is_err()
    );
}

#[test]
fn scene_key_tracks_bytes_and_clip_order() {
    let tmp = std::env::temp_dir().join(format!(
        "l2-pack-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&tmp).unwrap();
    let base = tmp.canonicalize().unwrap();
    let root = base.join("content");
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("textures")).unwrap();
    fs::create_dir(root.join("texture-animations")).unwrap();
    let src = "A.utx#Engine.Texture:A.A";
    let a = material::key("tex", src);
    let b = material::key("tex", "A.utx#Engine.Texture:A.B");

    let png = |n| encode_pixels(1, 1, &[n, 2, 3, 255], false).unwrap();
    fs::write(root.join("textures/a.png"), png(1)).unwrap();
    fs::write(root.join("textures/b.png"), png(2)).unwrap();
    fs::create_dir_all(root.join("models")).unwrap();
    let mut meta:Project=serde_json::from_value(json!({"version":1,"rootMaps":[],"assets":[{"id":material::key("ani",src),"kind":"textureAnimation","path":"texture-animations/A.json","source":src,"imported_blake3":"","name":"A"},{"id":"test","kind":"model","path":"models/Test.glb","source":"Test","imported_blake3":"","name":"Test"}]})).unwrap();
    registry::fixture(&root, &mut meta).unwrap();
    let mut clip = json!({"version":1,"frames":[a,b,a],"loopStart":1,"fps":12,"timing":[{},{},{}]});
    registry::edit(
        &root,
        &registry::revision(&root).unwrap().unwrap(),
        "texture-animations/A.json",
        clip.to_string().as_bytes(),
    )
    .unwrap();
    let model = "/assets/library/test.glb".to_string();
    let mut lib = Library {
        recent_avatars: Default::default(),
        scan: Default::default(),
        models: vec![],
        by_id: Default::default(),
        sounds: vec![],
        graphs: vec![],
        audio: Default::default(),
        disk_models: Default::default(),
        files: BTreeMap::from([(model.clone(), vec![1])]),
        textures: BTreeMap::from([
            (a.clone(), "textures/a.png".into()),
            (b.clone(), "textures/b.png".into()),
        ]),
        catalog: vec![],
    };
    let q = json!({"model":"test","slots":[{"mode":"opaque","twoSided":false,"plan":{"ids":[a],"ops":[{"op":"map","index":0,"clamp":[false,false],"uv":[]}]}}]});
    let build =
        |lib: &Library| -> Value { serde_json::from_slice(&lib.pack(&root, &q).unwrap()).unwrap() };
    let c = material::key("tex", "A.utx#Engine.Texture:A.C");
    lib.textures.insert(c.clone(), "textures/a.png".into());
    let mix = json!({"mode":"opaque","twoSided":false,"plan":{"ids":[b,c],"ops":[
      {"op":"map","index":0,"uv":[]},
      {"op":"map","index":1,"uv":[{"type":"pan","speed":[0.125,0.0]}]},
      {"op":"map","index":0,"uv":[]},
      {"op":"mix","a":0,"b":1,"mask":2,"rgb":5,"alpha":3,"gain":1,"invert":false}]}});
    let result: Value = serde_json::from_slice(
        &lib.pack(&root, &json!({"model":"test","slots":[mix,mix]}))
            .unwrap(),
    )
    .unwrap();
    let folder = base.join(result["path"].as_str().unwrap());
    meta.lods.insert("test".into(), vec!["reduced".into()]);
    registry::fixture(&root, &mut meta).unwrap();
    assert!(lib.pack(&root, &q).is_err());
    let reduced = "/assets/library/reduced.glb".to_owned();
    lib.files.insert(reduced.clone(), vec![9]);
    let with_lod = json!({"model":"test","slots":[mix,mix],"levels":{"reduced":[mix,mix]}});
    let run = |lib: &Library| -> Value {
        serde_json::from_slice(&lib.pack(&root, &with_lod).unwrap()).unwrap()
    };
    let first = run(&lib);
    let out = base.join(first["path"].as_str().unwrap());
    assert_eq!(fs::read(out.join("library/reduced.glb")).unwrap(), [9]);
    assert!(out.join("textures/0.l2array").exists());
    assert_eq!(run(&lib), first);
    lib.files.insert(reduced, vec![8]);
    assert_ne!(first, run(&lib));
    meta.lods.clear();
    registry::fixture(&root, &mut meta).unwrap();
    let page = fs::read(folder.join("textures/0.l2array")).unwrap();
    let (shape, page) = l2_material::arrays::decode(&page).unwrap();
    assert_eq!(shape, [1, 1, 2]);
    let asset: Value =
        serde_json::from_slice(&fs::read(folder.join("main.l2scene")).unwrap()).unwrap();
    for (name, value) in [(&b, 2), (&c, 1)] {
        let layer = asset["textureArrays"][name][1].as_u64().unwrap() as usize;
        assert_eq!(page[4 * layer], value);
        assert!(!folder.join(format!("textures/{name}.png")).exists());
    }
    let first = build(&lib);
    let path = base.join(first["path"].as_str().unwrap());
    let data: Value =
        serde_json::from_slice(&fs::read(path.join("main.l2scene")).unwrap()).unwrap();
    let bytes = fs::read(path.join(format!(
        "textures/{a}.{}.l2anim",
        data["textureAnimations"][&a].as_str().unwrap()
    )))
    .unwrap();
    assert_eq!(
        data["textureAnimations"][&a],
        blake3::hash(&bytes).to_hex().as_str()
    );
    assert_eq!(l2_material::clip::page(&bytes).unwrap().layers, 2);
    assert_eq!(first, build(&lib));
    fs::write(root.join("textures/b.png"), png(3)).unwrap();
    let second = build(&lib);
    assert_ne!(first, second);
    lib.files.insert(model, vec![2]);
    let third = build(&lib);
    assert_ne!(second, third);
    clip["frames"].as_array_mut().unwrap().swap(0, 1);
    registry::edit(
        &root,
        &registry::revision(&root).unwrap().unwrap(),
        "texture-animations/A.json",
        clip.to_string().as_bytes(),
    )
    .unwrap();
    assert_ne!(third, build(&lib));
    fs::remove_dir_all(tmp).unwrap();
}

#[test]
#[ignore = "Requires imported FDarkElf textures and L2_TEST_GLB"]
fn imported_maps_pack_losslessly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()
        .unwrap();
    let mut lib = Library::open(&root).unwrap();
    let model = fs::read(std::env::var_os("L2_TEST_GLB").unwrap()).unwrap();
    geometry(&model).unwrap();
    lib.files
        .insert("/assets/library/array-test.glb".into(), model);
    let ids = [
        "tex-9b1009e33e3b6d27246f83c483920a2f",
        "tex-dd7364fc88d1c202a87821e17c341961",
        "tex-1719d1fe379e7cf0a088ed259a177245",
    ];
    let q = json!({"model":"array-test","slots":[{"mode":"opaque","twoSided":true,"plan":{"ids":ids,"ops":[
 {"op":"map","index":0,"uv":[]},
 {"op":"map","index":1,"uv":[{"type":"pan","speed":[0.1,-0.2]}]},
 {"op":"map","index":2,"uv":[]},
 {"op":"mix","a":0,"b":1,"mask":2,"rgb":5,"alpha":3,"gain":1,"invert":false}]}}]});
    let result: Value = serde_json::from_slice(&lib.pack(&root, &q).unwrap()).unwrap();
    let folder = root
        .parent()
        .unwrap()
        .join(result["path"].as_str().unwrap());
    let data: Value =
        serde_json::from_slice(&fs::read(folder.join("main.l2scene")).unwrap()).unwrap();
    let index: l2_material::arrays::Index =
        serde_json::from_value(data["textureArrays"].clone()).unwrap();
    for id in ids {
        let (p, l) = index[id];
        let page = fs::read(folder.join(format!("textures/{p}.l2array"))).unwrap();
        let ([w, h, n], page) = l2_material::arrays::decode(&page).unwrap();
        assert!(l < n);
        let (x, y, bytes) = decode_map(
            lib.texture_image(&root, &format!("/assets/textures/{id}.png"))
                .unwrap(),
        )
        .unwrap();
        assert_eq!((w, h), (x, y));
        let pos = |v: u32, n: u32| {
            let step = if n.is_power_of_two() {
                (n / 256).max(1)
            } else {
                1
            };
            v / step + (v % step) * 256
        };
        for (i, rgba) in bytes.chunks_exact(4).enumerate() {
            let at = l as usize * l2_material::arrays::length(w, h, 1).unwrap()
                + 4 * (pos(i as u32 / w, h) * w + pos(i as u32 % w, w)) as usize;
            assert_eq!(rgba, &page[at..at + 4]);
        }
        println!("{id}: {w}x{h} page {p} layer {l}");
    }
    assert_eq!(data["bcPages"], json!([0]));
    let blocks = fs::read(folder.join("textures/0.l2bc")).unwrap();
    let (shape, blocks) = l2_material::arrays::decode_page(&blocks, true).unwrap();
    assert_eq!(shape, [256, 256, 3]);
    assert_eq!(blocks.len(), 262224);
    let mut cutout = q.clone();
    cutout["slots"][0]["mode"] = json!("mask");
    let build: Value = serde_json::from_slice(&lib.pack(&root, &cutout).unwrap()).unwrap();
    let dir = root.parent().unwrap().join(build["path"].as_str().unwrap());
    let manifest: Value =
        serde_json::from_slice(&fs::read(dir.join("main.l2scene")).unwrap()).unwrap();
    assert_eq!(manifest["bcPages"], json!([]));
    assert!(!dir.join("textures/0.l2bc").exists());
    println!("{}", folder.display());
}
