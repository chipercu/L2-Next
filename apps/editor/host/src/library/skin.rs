//! UKX bind pose conversion adapted from l2-bevy l2-export/fighter (MIT).
mod binary;
pub(super) mod rig;
pub(super) use binary::Binary;
use l2_import::package::skeletal::Level;
use serde_json::{Value as V, json};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn check(ok: bool, reason: &'static str) -> R<()> {
    if !ok {
        return Err(reason.into());
    }
    Ok(())
}
fn primitive(bin: &mut Binary, g: &Level, s: f64, sole: f64, axis: [f64; 3]) -> R<Vec<V>> {
    let rows = || g.vertices.iter();
    let positions = rows()
        .map(|v| {
            let p = rig::translate(v.attributes[..3].try_into().unwrap(), s, sole);
            std::array::from_fn::<_, 3, _>(|k| p[k] * axis[k])
        })
        .collect::<Vec<_>>();
    let mut normals = rows()
        .map(|v| {
            rig::normal([
                v.attributes[3] / axis[0],
                v.attributes[4] / axis[2],
                v.attributes[5] / axis[1],
            ])
            .unwrap_or([0.; 3])
        })
        .collect::<Vec<_>>();
    let missing = normals.iter().any(|n| *n == [0.; 3]);
    let mut sums = if missing {
        vec![[0.; 3]; normals.len()]
    } else {
        vec![]
    };
    let mut score = 0.;
    let mut indices = g.indices.clone();
    for tri in indices.chunks_exact(3) {
        let a = tri[0];
        let delta =
            |i: usize| -> [f64; 3] { std::array::from_fn(|k| positions[i][k] - positions[a][k]) };
        let [x, y, z] = delta(tri[1]);
        let [u, v, w] = delta(tri[2]);
        let face = [y * w - z * v, z * u - x * w, x * v - y * u];
        for &id in tri {
            for k in 0..3 {
                score += face[k] * normals[id][k];
                if missing {
                    sums[id][k] += face[k];
                }
            }
        }
    }
    check(
        score.is_finite() && score.abs() > 1e-8,
        "degenerate surface",
    )?;
    if score < 0. {
        for tri in indices.chunks_exact_mut(3) {
            tri.swap(1, 2)
        }
    }

    if missing {
        for (n, sum) in normals.iter_mut().zip(sums) {
            if *n == [0.; 3] {
                let length = l2_import::package::skeletal::norm(&sum);
                if length == 0. {
                    continue;
                }
                check(length.is_finite(), "invalid face normal")?;
                *n = sum.map(|v| v * score.signum() / length);
            }
        }
    }
    // A collapsed triangle can have no face normal. Keep its vertices and skin intact.
    if missing && normals.contains(&[0.; 3]) {
        let mut queue = std::collections::VecDeque::new();
        let mut adjacent = vec![Vec::new(); positions.len()];
        let mut points = std::collections::HashMap::new();
        for (i, p) in positions.iter().enumerate() {
            if normals[i] != [0.; 3] {
                queue.push_back(i);
            }
            if let Some(j) = points.insert(p.map(f64::to_bits), i) {
                adjacent[i].push(j);
                adjacent[j].push(i);
            }
        }
        for t in indices.chunks_exact(3) {
            for &i in t {
                adjacent[i].extend_from_slice(t);
            }
        }
        while let Some(i) = queue.pop_front() {
            for &j in &adjacent[i] {
                if normals[j] == [0.; 3] {
                    normals[j] = normals[i];
                    queue.push_back(j);
                }
            }
        }
        // Disconnected, collapsed geometry has no visible surface. Use a unit
        // placeholder only where every incident triangle has zero area.
        for tri in indices.chunks_exact(3) {
            if !tri.iter().any(|&i| normals[i] == [0.; 3]) {
                continue;
            }
            let edge = |i: usize| -> [f64; 3] {
                std::array::from_fn(|k| positions[tri[i]][k] - positions[tri[0]][k])
            };
            let [x, y, z] = edge(1);
            let [a, b, c] = edge(2);
            let face = [y * c - z * b, z * a - x * c, x * b - y * a];
            let len = l2_import::package::skeletal::norm(&face);
            if len > 0. {
                for &i in tri {
                    if normals[i] == [0.; 3] {
                        normals[i] = face.map(|v| score.signum() * v / len);
                    }
                }
            }
        }
        for n in &mut normals {
            if *n == [0.; 3] {
                *n = [0., 1., 0.];
            }
        }
    }
    let p = bin.floats(positions, true)?;
    let n = bin.floats(normals, false)?;
    let uv = bin.floats(rows().map(|v| [v.attributes[6], v.attributes[7]]), false)?;
    let joints = bin.shorts(rows().map(|v| v.joints))?;
    let weights = bin.floats(rows().map(|v| v.weights), false)?;
    let mut start = 0;
    let mut parts = vec![];
    for &(slot, count) in &g.sections {
        let end = start + 3 * count;
        if count > 0 {
            let faces = bin.shorts(indices[start..end].iter().map(|&i| [i]))?;
            parts.push(json!({"extras":{"sourceSlot":slot},"indices":faces,"attributes":{"POSITION":p,"NORMAL":n,"TEXCOORD_0":uv,"JOINTS_0":joints,"WEIGHTS_0":weights}}));
        }
        start = end;
    }
    Ok(parts)
}

pub(crate) fn convert(src: &l2_import::Source<'_>, id: i32) -> std::io::Result<(Vec<u8>, V)> {
    build(src, id).map_err(|e| super::invalid(e.to_string()))
}
fn build(src: &l2_import::Source<'_>, id: i32) -> R<(Vec<u8>, V)> {
    let part = src.skeletal(id)?;
    build_level(src, &part, 0)
}
pub(crate) fn all_levels(src: &l2_import::Source<'_>, id: i32) -> std::io::Result<Vec<Vec<u8>>> {
    let part = src.skeletal(id).map_err(super::invalid)?;
    (0..part.levels.len())
        .map(|i| {
            build_level(src, &part, i)
                .map(|v| v.0)
                .map_err(|e| super::invalid(format!("LOD {i}: {e}")))
        })
        .collect()
}
fn build_level(
    src: &l2_import::Source<'_>,
    part: &l2_import::package::skeletal::Part,
    index: usize,
) -> R<(Vec<u8>, V)> {
    let h = &part.header;
    let bones = &h.bones;
    let g = &part.levels[index];
    let s = h.scale[0] / 100.;
    check(
        h.scale.iter().all(|x| x.is_finite() && *x > 0.),
        "invalid scale",
    )?;
    let axis = [1., h.scale[2] / h.scale[0], h.scale[1] / h.scale[0]];
    let sole = 0.;
    let mut bin = Binary::new();
    bin.doc["asset"]["extras"] = json!({"lod":index,"scale":h.scale,"origin":h.origin,"rotation":h.rotation,"animation":h.reference,"materials":h.materials});
    let mut nodes = vec![];
    let mut poses: Vec<rig::Pose> = vec![];
    for (i, b) in bones.iter().enumerate() {
        let pose = rig::Pose {
            p: rig::translate(b.pose[4..].try_into()?, s, if i == 0 { sole } else { 0. }),
            q: rig::orient(b.pose[..4].try_into()?, i)?,
        };
        nodes.push(json!({"name":b.name,"translation":pose.p,"rotation":pose.q}));
        if i != 0 {
            let children = &mut nodes[b.parent]["children"];
            if children.is_null() {
                *children = json!([])
            }
            children.as_array_mut().unwrap().push(json!(i));
            poses.push(poses[b.parent].child(pose)?)
        } else {
            poses.push(pose)
        }
    }
    let body = nodes.len();
    nodes.push(json!({"name":"Body","skin":0,"mesh":0}));
    // Bake the model axes into positions. Preserve the local rotations of every joint.
    let root = if axis == [1.; 3] {
        0
    } else {
        nodes.push(json!({"name":"ModelScale","scale":axis,"children":[0]}));
        nodes.len() - 1
    };
    let bind = bin.floats(
        poses.into_iter().map(|pose| {
            let mut m = pose.inverse();
            for i in 0..3 {
                for j in 0..3 {
                    m[4 * i + j] /= axis[i];
                }
            }
            m
        }),
        false,
    )?;
    bin.doc["nodes"] = V::Array(nodes);
    bin.doc["skins"] =
        json!([{"joints":(0..body).collect::<Vec<_>>(),"skeleton":0,"inverseBindMatrices":bind}]);

    let parts = primitive(&mut bin, g, s, sole, axis)?;
    let info = json!({"bones":bones.iter().map(|b|&b.name).collect::<Vec<_>>(),"vertices":g.vertices.len(),"triangles":g.indices.len()/3,"sections":parts.len(),"slot_numbers":g.sections.iter().filter(|s|s.1>0).map(|s|s.0).collect::<Vec<_>>(),"warnings":[],"materials":[],"issue":"","slots":vec![V::Null;parts.len()],"lodCount":part.levels.len()});
    let sections = g
        .sections
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|&(slot, _)| {
            let material = h.material_ref(slot).and_then(|id| {
                src.object_path(id)
                    .ok()
                    .map(|path| json!({"ref":id,"path":path}))
            });
            json!({"slot":slot,"material":material})
        })
        .collect::<Vec<_>>();
    bin.doc["meshes"] = json!([{"primitives":parts,"extras":{"source":{"file":src.package_file()},"sections":sections}}]);
    bin.doc["scene"] = json!(0);
    bin.doc["scenes"] = json!([{"nodes":[root,body]}]);
    Ok((bin.finish()?, info))
}

/// The inspection renderer draws raw primitives without a joint palette.
/// Keep the authoring file intact and omit skin semantics from this view.
pub(crate) fn bind_view(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    use super::invalid;
    let doc = super::material::mesh_json(bytes)?;
    let glb = gltf::Gltf::from_slice(bytes).map_err(|_| invalid("Invalid skin"))?;
    bind_parsed(doc, glb)
}
pub(super) fn bind_parsed(mut doc: V, glb: gltf::Gltf) -> std::io::Result<Vec<u8>> {
    use super::invalid;
    for p in doc["meshes"][0]["primitives"]
        .as_array_mut()
        .ok_or_else(|| invalid("Invalid mesh"))?
    {
        let attrs = p["attributes"]
            .as_object_mut()
            .ok_or_else(|| invalid("Missing attributes"))?;
        attrs.remove("JOINTS_0");
        attrs.remove("WEIGHTS_0");
    }
    doc.as_object_mut().unwrap().remove("skins");
    doc["nodes"] = json!([{"mesh":0}]);
    doc["scenes"] = json!([{"nodes":[0]}]);
    doc["scene"] = json!(0);
    let bin = glb.blob.ok_or_else(|| invalid("Missing GLB payload"))?;
    l2_import::glb::binary(&doc.to_string(), bin, super::MODEL_LIMIT).map_err(invalid)
}
#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn ukx_source_materials() {
    let root =
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap()).join("Animations");
    for (file, expected) in [("Fighter.ukx", false), ("LineageNpcs.ukx", true)] {
        let snap = l2_import::Snapshot::new(file, std::fs::read(root.join(file)).unwrap()).unwrap();
        let src = snap.source();
        let mut found = false;
        for id in src.skeletal_ids() {
            let Ok((data, _)) = convert(&src, id) else {
                continue;
            };
            let view = bind_view(&data).unwrap();
            let links = super::material::slots(&view).unwrap();
            if links.is_empty() || links.iter().any(Option::is_some) != expected {
                continue;
            }
            assert_eq!(
                links.len(),
                super::material::slot_numbers(&data).unwrap().len()
            );
            for link in links.iter().flatten() {
                assert!(!link.path.is_empty());
                println!("{file} {id} {}", link.path);
            }
            found = true;
            break;
        }
        assert!(found, "{file}");
    }
}
#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn ukx_bind_view() {
    let root =
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap()).join("Animations");
    for (file, id, joints) in [("Fighter.ukx", 2574, 70), ("LineageWeapons.ukx", 32, 1)] {
        let snap = l2_import::Snapshot::new(file, std::fs::read(root.join(file)).unwrap()).unwrap();
        let (data, info) = convert(&snap.source(), id).unwrap();
        let g = gltf::Gltf::from_slice(&data).unwrap();
        assert_eq!(g.skins().next().unwrap().joints().count(), joints);
        let stats = super::inspect_geometry(&data, true).unwrap();
        assert_eq!(stats.0, info["vertices"].as_u64().unwrap() as usize);
        assert_eq!(stats, super::geometry(&bind_view(&data).unwrap()).unwrap());
    }
}

#[test]
#[ignore = "Full GLB roundtrip requires L2_SOURCE_ROOT"]
fn ukx_all_glb() {
    let root =
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap()).join("Animations");
    let mut errors = std::collections::BTreeMap::new();
    let mut total = 0;
    let mut ready = 0;
    let mut weapons = 0;
    for f in std::fs::read_dir(root).unwrap() {
        let path = f.unwrap().path();
        if !path.to_string_lossy().to_lowercase().ends_with(".ukx") {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap();
        let snap = l2_import::Snapshot::new(name, std::fs::read(&path).unwrap()).unwrap();
        let src = snap.source();
        for id in src.skeletal_ids() {
            total += 1;
            let result = convert(&src, id).and_then(|(data, _)| {
                let a = super::inspect_geometry(&data, true)?;
                let b = super::geometry(&bind_view(&data)?)?;
                assert_eq!(a, b);
                Ok(())
            });
            match result {
                Ok(()) => {
                    ready += 1;
                    if name.to_ascii_lowercase().contains("weapon") {
                        weapons += 1
                    }
                }
                Err(e) => *errors.entry(e.to_string()).or_insert(0usize) += 1,
            }
        }
        println!("{name} {ready}/{total}");
    }
    println!("ready={ready}/{total} weapons={weapons} errors={errors:?}");
    assert_eq!(total, 11219);
    assert!(ready > 0);
}

pub(super) fn skeleton(glb: &gltf::Gltf) -> std::io::Result<Vec<[f32; 3]>> {
    let skin = glb
        .skins()
        .next()
        .ok_or_else(|| super::invalid("Missing skin"))?;
    let mut parents = std::collections::HashMap::new();
    for node in glb.nodes() {
        for child in node.children() {
            if parents.insert(child.index(), node.clone()).is_some() {
                return Err(super::invalid("Multiple parents"));
            }
        }
    }
    let mut out = Vec::new();
    let mut points = std::collections::HashMap::new();
    for joint in skin.joints() {
        let mut point = [0., 0., 0., 1.];
        let mut node = Some(joint.clone());
        let mut depth = 0;
        while let Some(n) = node {
            depth += 1;
            if depth > 512 {
                return Err(super::invalid("Invalid joint hierarchy"));
            }
            let m = n.transform().matrix();
            point = std::array::from_fn(|i| (0..4).map(|j| m[j][i] * point[j]).sum::<f32>());
            node = parents.get(&n.index()).cloned();
        }
        let [x, y, z, _] = point;
        if !point.iter().all(|v| v.is_finite()) {
            return Err(super::invalid("Invalid joint position"));
        }
        points.insert(joint.index(), [x, y, z]);
    }
    let mut span = 0f32;
    for j in skin.joints() {
        let p = points[&j.index()];
        if let Some(&q) = parents.get(&j.index()).and_then(|n| points.get(&n.index())) {
            out.extend([p, q]);
            for i in 0..3 {
                span = span.max((p[i] - q[i]).abs());
            }
        }
    }
    for j in skin.joints() {
        let p = points[&j.index()];
        for i in 0..3 {
            for s in [-1., 1.] {
                let mut a = p;
                a[i] += s * (span * 0.015).max(0.003);
                out.push(a);
            }
        }
    }
    Ok(out)
}
#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn ukx_levels() {
    let file = "BranchDarkElf.ukx";
    let bytes = std::fs::read(
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap())
            .join("Animations")
            .join(file),
    )
    .unwrap();
    let src = l2_import::Source::new(file, &bytes).unwrap();
    let levels = all_levels(&src, 37).unwrap();
    assert_eq!(levels.len(), 4);
    let mut pose = None;
    for (bytes, triangles) in levels.iter().zip([2960, 1477, 485, 137]) {
        assert_eq!(super::inspect_geometry(bytes, true).unwrap().1, triangles);
        assert_eq!(
            super::geometry(&bind_view(bytes).unwrap()).unwrap().1,
            triangles
        );
        let lines = skeleton(&gltf::Gltf::from_slice(bytes).unwrap()).unwrap();
        assert!(lines.len() > 6);
        assert_eq!(pose.get_or_insert(lines.clone()), &lines);
    }
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn ukx_library_levels() {
    let file = "BranchDarkElf.ukx";
    let bytes = std::fs::read(
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap())
            .join("Animations")
            .join(file),
    )
    .unwrap();
    let src = l2_import::Source::new(file, &bytes).unwrap();
    let root = std::env::temp_dir().join(format!("l2-skin-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let dir = root.join("content");
    std::fs::create_dir(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut lib = super::Library::open(&dir).unwrap();
    let mut key = String::new();
    for _ in 0..2 {
        let mut batch = super::Batch::new(&dir).unwrap();
        batch
            .skeletal(
                file,
                &src.object_path(37).unwrap(),
                all_levels(&src, 37).unwrap(),
            )
            .unwrap();
        let result = batch
            .finish(&mut lib, json!({}), &key, &mut |_| Ok(()))
            .unwrap();
        key = serde_json::from_slice::<V>(&result).unwrap()["digest"]
            .as_str()
            .unwrap()
            .into();
    }
    let reopened = super::Library::open(&dir).unwrap();
    let catalog = serde_json::from_slice::<V>(&reopened.test_catalog()).unwrap();
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models.len(), 4);
    assert!(models.iter().any(|m| {
        m["settings"]["skeletal_lods"]
            .as_array()
            .is_some_and(|v| v.len() == 3)
    }));
    if std::env::var_os("L2_KEEP_PREVIEW").is_some() {
        println!("preview {}", root.display());
    } else {
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn darkelf_import() {
    let file = "DarkElf.ukx";
    let bytes = std::fs::read(
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap())
            .join("Animations")
            .join(file),
    )
    .unwrap();
    let src = l2_import::Source::new(file, &bytes).unwrap();
    let mut counts = std::collections::BTreeMap::new();
    let root = std::env::temp_dir().join(format!("l2-dark-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let dir = root.canonicalize().unwrap();
    let mut lib = super::Library::open(&dir).unwrap();
    let mut batch = super::Batch::new(&dir).unwrap();
    let mut ready = 0;
    let mut files = 0;
    for id in src.skeletal_ids() {
        let result = all_levels(&src, id).and_then(|levels| {
            for data in &levels {
                super::inspect_geometry(data, true)?;
                super::geometry(&bind_view(data)?)?;
            }
            let count = levels.len();
            batch.skeletal(file, &src.object_path(id).map_err(super::invalid)?, levels)?;
            Ok(count)
        });
        match result {
            Ok(n) => {
                ready += 1;
                files += n;
            }
            Err(e) => {
                let n = counts.entry(e.to_string()).or_insert(0usize);
                if *n == 0 {
                    println!("{} {} {}", id, src.object_path(id).unwrap(), e);
                }
                *n += 1;
            }
        }
    }
    println!("ready={ready} files={files} failures={counts:?}");
    assert_eq!(ready + counts.values().sum::<usize>(), 348);
    assert_eq!((ready, files), (348, 951));
    let report = batch
        .finish(&mut lib, json!({}), "", &mut |_| Ok(()))
        .unwrap();
    let digest = serde_json::from_slice::<V>(&report).unwrap()["digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut batch = super::Batch::new(&dir).unwrap();
    for id in src.skeletal_ids() {
        batch
            .skeletal(
                file,
                &src.object_path(id).unwrap(),
                all_levels(&src, id).unwrap(),
            )
            .unwrap();
    }
    batch
        .finish(&mut lib, json!({}), &digest, &mut |_| Ok(()))
        .unwrap();
    let reopened = super::Library::open(&dir).unwrap();
    assert_eq!(
        serde_json::from_slice::<V>(&reopened.test_catalog()).unwrap()["models"]
            .as_array()
            .unwrap()
            .len(),
        files
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// Column-major bind transforms, in the same order as skin.joints().
pub(super) fn joint_frames(g: &gltf::Gltf) -> std::io::Result<Vec<[[f32; 4]; 4]>> {
    let mut parents = std::collections::HashMap::new();
    for n in g.nodes() {
        for c in n.children() {
            parents.insert(c.index(), n.clone());
        }
    }
    let mut out = vec![];
    for joint in g
        .skins()
        .next()
        .ok_or_else(|| super::invalid("Missing skin"))?
        .joints()
    {
        let mut node = Some(joint);
        let mut frame: [[f32; 4]; 4] =
            std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1. } else { 0. }));
        let mut depth = 0;
        while let Some(n) = node {
            depth += 1;
            if depth > 512 {
                return Err(super::invalid("Invalid joint hierarchy"));
            }
            let q = n.transform().decomposed().1;
            if (q.iter().map(|v| v * v).sum::<f32>() - 1.).abs() > 0.001 {
                return Err(super::invalid("Non-unit joint orientation"));
            }
            let m = n.transform().matrix();
            frame = frame.map(|c| std::array::from_fn(|i| (0..4).map(|j| m[j][i] * c[j]).sum()));
            node = parents.get(&n.index()).cloned();
        }
        if frame.iter().flatten().any(|v| !v.is_finite()) {
            return Err(super::invalid("Invalid joint transform"));
        }
        out.push(frame);
    }
    Ok(out)
}
#[cfg(test)]
fn audit_set(src: &l2_import::Source<'_>, id: i32) -> std::io::Result<usize> {
    let levels = all_levels(src, id)?;
    let mut first = None;
    for data in &levels {
        super::inspect_geometry(data, true)?;
        let g = gltf::Gltf::from_slice(data).map_err(|_| super::invalid("GLB"))?;
        let frames = joint_frames(&g)?;
        if first.get_or_insert_with(|| frames.clone()) != &frames {
            return Err(super::invalid("LOD bind pose mismatch"));
        }
        let sk = g.skins().next().unwrap();
        let inv = sk
            .reader(|_| g.blob.as_deref())
            .read_inverse_bind_matrices()
            .unwrap();
        if inv.len() != frames.len() {
            return Err(super::invalid("Bind count"));
        }
        for (m, b) in frames.iter().zip(inv) {
            for j in 0..4 {
                for i in 0..4 {
                    let x = (0..4).map(|k| m[k][i] * b[j][k]).sum::<f32>();
                    if !x.is_finite() || (x - if i == j { 1. } else { 0. }).abs() > 0.001 {
                        return Err(super::invalid("Bind inverse mismatch"));
                    }
                }
            }
        }
        for prim in g.meshes().next().unwrap().primitives() {
            if prim
                .reader(|_| g.blob.as_deref())
                .read_normals()
                .unwrap()
                .any(|v| (v.iter().map(|x| x * x).sum::<f32>() - 1.).abs() > 0.001)
            {
                return Err(super::invalid("Non-unit normal"));
            }
        }
    }
    Ok(levels.len())
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn ukx_all_levels() {
    let root =
        std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap()).join("Animations");
    let files: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ukx")))
        .collect();
    let skipped = std::sync::Mutex::new(0);
    let jobs = std::sync::Mutex::new(files);
    let totals = std::sync::Mutex::new((0, 0, 0));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let Some(path) = jobs.lock().unwrap().pop() else {
                        break;
                    };
                    let name = path.file_name().unwrap().to_str().unwrap();
                    let snap =
                        l2_import::Snapshot::new(name, std::fs::read(&path).unwrap()).unwrap();
                    let src = snap.source();
                    let (mut ok, mut levels, mut failed) = (0, 0, 0);
                    for id in src.skeletal_ids() {
                        match audit_set(&src, id) {
                            Ok(n) => {
                                ok += 1;
                                levels += n
                            }
                            Err(e) => {
                                if INVALID_EXPORTS
                                    .iter()
                                    .any(|&(file, index, object, reason)| {
                                        file.eq_ignore_ascii_case(name)
                                            && index == id
                                            && reason == e.to_string()
                                            && src
                                                .object_path(id)
                                                .is_ok_and(|p| p.rsplit('.').next() == Some(object))
                                    })
                                {
                                    println!("KNOWN {name} {id} {e}");
                                    *skipped.lock().unwrap() += 1;
                                    continue;
                                }
                                println!("FAIL {name} {id} {e}");
                                failed += 1
                            }
                        }
                    }
                    println!("SET {name} {ok} {levels} {failed}");
                    let mut t = totals.lock().unwrap();
                    t.0 += ok;
                    t.1 += levels;
                    t.2 += failed;
                }
            });
        }
    });
    let t = totals.into_inner().unwrap();
    println!("TOTAL {t:?} excluded={}", skipped.into_inner().unwrap());
    assert!(t.0 > 0);
    assert_eq!(t.2, 0);
}

impl super::Library {
    pub(crate) fn socket_frame(
        &self,
        root: &std::path::Path,
        id: &str,
    ) -> std::io::Result<Vec<u8>> {
        let model = self.model(id)?;
        let bytes = super::read_limited(&super::local(root, &model.path)?, super::MODEL_LIMIT)?;
        let g = gltf::Gltf::from_slice(&bytes).map_err(|_| super::invalid("Invalid mesh"))?;
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in g
            .meshes()
            .next()
            .ok_or_else(|| super::invalid("Empty mesh"))?
            .primitives()
        {
            for v in p
                .reader(|_| g.blob.as_deref())
                .read_positions()
                .ok_or_else(|| super::invalid("No positions"))?
            {
                for i in 0..3 {
                    min[i] = min[i].min(v[i]);
                    max[i] = max[i].max(v[i]);
                }
            }
        }
        let center: [f32; 3] = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
        let size = (0..3).map(|i| max[i] - min[i]).fold(0f32, f32::max);
        if size <= 0. || !size.is_finite() {
            return Err(super::invalid("Invalid mesh bounds"));
        }
        let frames = if !self.scan.meshes[id].skinned {
            vec![]
        } else {
            joint_frames(&g)?
        };
        Ok(serde_json::to_vec(
            &json!({"center":center,"scale":2.4/size,"frames":frames}),
        )?)
    }
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn ukx_weapon_npc_roundtrip() {
    let root = std::env::temp_dir().join(format!("l2-weapon-npc-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let dir = root.canonicalize().unwrap();
    let mut lib = super::Library::open(&dir).unwrap();
    let mut assets = vec![];
    for (file, id) in [
        ("LineageWeapons.ukx", 5),
        ("LineageWeapons.ukx", 172),
        ("LineageNpcs.ukx", 2470),
        ("LineageNPCs5.ukx", 1028),
        ("LineageMonsters7.ukx", 4991),
        ("LineageNPCs2.ukx", 5554),
        ("LineageEffectMeshes.ukx", 100),
    ] {
        let data = std::fs::read(
            std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap())
                .join("Animations")
                .join(file),
        )
        .unwrap();
        let src = l2_import::Source::new(file, &data).unwrap();
        let path = src.object_path(id).unwrap();
        let levels = all_levels(&src, id).unwrap();
        println!("{file} {path} {id} levels={}", levels.len());
        assets.push((file, path, levels));
    }
    let mut key = String::new();
    for _ in 0..2 {
        let mut batch = super::Batch::new(&dir).unwrap();
        for (file, path, levels) in &assets {
            batch.skeletal(file, path, levels.clone()).unwrap();
        }
        let data = batch
            .finish(&mut lib, json!({}), &key, &mut |_| Ok(()))
            .unwrap();
        key = serde_json::from_slice::<V>(&data).unwrap()["digest"]
            .as_str()
            .unwrap()
            .to_owned();
    }
    let reopened = super::Library::open(&dir).unwrap();
    let catalog: V = serde_json::from_slice(&reopened.test_catalog()).unwrap();
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(
        models.len(),
        assets.iter().map(|a| a.2.len()).sum::<usize>()
    );
    for m in models {
        let frames: V = serde_json::from_slice(
            &reopened
                .socket_frame(&dir, m["id"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            frames["frames"].as_array().unwrap().len(),
            m["bones"].as_array().unwrap().len()
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT"]
fn ukx_reject_invalid_source_fields() {
    for (file, id, object, expected) in INVALID_EXPORTS {
        let data = std::fs::read(
            std::path::PathBuf::from(std::env::var("L2_SOURCE_ROOT").unwrap())
                .join("Animations")
                .join(file),
        )
        .unwrap();
        let src = l2_import::Source::new(file, &data).unwrap();
        assert_eq!(
            src.object_path(id).unwrap().rsplit('.').next(),
            Some(object)
        );
        let e = all_levels(&src, id).unwrap_err();
        assert_eq!(e.to_string(), expected, "{file} {id}");
    }
}

#[cfg(test)]
const INVALID_EXPORTS: [(&str, i32, &str, &str); 4] = [
    (
        "LineageWeapons.ukx",
        562,
        "gracia_soldier_shield_m00_wp",
        "nonfinite bind transform",
    ),
    (
        "LineageAccessory4.ukx",
        1,
        "FErtheia_ice_circlet_m007_a",
        "no drawable faces",
    ),
    (
        "Kamael.ukx",
        2604,
        "FKamael_m000_l_ad00",
        "nonfinite vertex position",
    ),
    ("DropItems.ukx", 597, "drop_crystal_m00", "nonfinite UV"),
];
