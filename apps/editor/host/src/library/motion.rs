use super::*;
pub(super) mod wing;
use l2_import::package::{self, skeletal};
pub(super) use l2_motion::Sequence;
use l2_motion::Track;
use serde_json::{Value, json};
impl Batch<'_> {
    pub(crate) fn motions(
        &mut self,
        pkg: &package::Package,
        data: &[u8],
        file: &str,
        name: &str,
        id: i32,
        issues: &mut Vec<(String, String)>,
    ) -> io::Result<()> {
        let a = skeletal::animation(pkg, data, id).map_err(invalid)?;
        let mut count = 0;
        let mut used = std::collections::BTreeSet::new();
        let original: std::collections::BTreeSet<_> =
            a.clips.iter().map(|c| c.name.to_lowercase()).collect();
        for (i, c) in a.clips.iter().enumerate() {
            let mut leaf = c.name.clone();
            if !used.insert(leaf.to_lowercase()) {
                leaf = format!("{}__seq_{}", c.name, i + 1);
                while original.contains(&leaf.to_lowercase()) || !used.insert(leaf.to_lowercase()) {
                    leaf.push('_')
                }
            }
            let path = format!("{name}.{leaf}");
            let source = format!("{file}#Engine.MeshAnimation:{id}:{leaf}");
            if self.reuse_asset(&material::key("motion", &source), &source)? {
                count += 1;
                continue;
            }
            let m = match skeletal::motion(pkg, data, &a, i) {
                Ok(m) if c.rate > 0. => m,
                other => {
                    issues.push((
                        path,
                        other.err().unwrap_or("invalid animation rate").to_string(),
                    ));
                    continue;
                }
            };
            let tracks = m
                .tracks
                .into_iter()
                .zip(&a.bones)
                .map(|(t, b)| Track {
                    bone: b.name.clone(),
                    parent: b.parent,
                    t: t.times.into_iter().map(|v| v as f32).collect(),
                    q: t.rotations
                        .into_iter()
                        .map(|q| q.map(|x| x as f32))
                        .collect(),
                    p: t.positions
                        .into_iter()
                        .map(|p| p.map(|x| x as f32))
                        .collect(),
                })
                .collect();
            let clip = Sequence {
                frames: c.frames,
                rate: c.rate as f32,
                events: c.events.clone(),
                tracks,
            };

            let (dest, leaf) = AssetFormat::Motion.destination(&path)?;
            self.add(
                "motion",
                material::key("motion", &source),
                dest,
                leaf,
                &source,
                serde_json::to_vec(&clip)?,
            )?;
            count += 1;
        }
        if count == 0 {
            return Err(invalid("Нет доступных клипов"));
        }
        Ok(())
    }
}
impl Library {
    pub(crate) fn mesh_motion(&self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let id = q["id"].as_str().ok_or_else(|| invalid("Invalid model"))?;
        let manifest = import::manifest(root)?.ok_or_else(|| invalid("Missing project"))?;
        let db = registry::open(root)?;
        let (file, model_path): (String, String) = registry::sql(db.query_row(
            "SELECT source,path FROM assets WHERE id=? AND kind='skeletal'",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        let bytes = read_limited(&local(root, &model_path)?, MODEL_LIMIT)?;
        let doc = material::mesh_json(&bytes)?;
        let extra = &doc["asset"]["extras"];
        let reference = extra["animation"].as_i64().unwrap_or(0);
        let file = file.split('#').next().unwrap();
        let prefix = format!("{file}#Engine.MeshAnimation:{reference}:");
        let upper = format!("{file}#Engine.MeshAnimation:{reference};");
        let Some(key) = q["clip"].as_str() else {
            let mut stmt=registry::sql(db.prepare("SELECT id,name FROM assets INDEXED BY assets_source WHERE kind='motion' AND source>=? AND source<? ORDER BY name,ordinal"))?;
            let list = registry::sql(stmt.query_map([&prefix, &upper], |r| {
                Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
            }))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(io::Error::other)?;
            return Ok(serde_json::to_vec(
                &json!({"file":file,"reference":reference,"clips":list}),
            )?);
        };
        let (path, sequence_name): (String, String) = registry::sql(db.query_row(
            "SELECT path,name FROM assets WHERE kind='motion' AND id=? AND source>=? AND source<?",
            [key, &prefix, &upper],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        let old = registry::document(&db, &path, MODEL_LIMIT)?;
        let digest = blake3::hash(&old).to_hex().to_string();
        let mut clip: Sequence = serde_json::from_slice(&old)?;
        if q["editing"] == true {
            return Ok(serde_json::to_vec(
                &json!({"digest":digest,"tracks":clip.tracks,"events":clip.events,"notifications":effects::cues(&db,key)?}),
            )?);
        }
        let mut pending = None;
        if let Some(patch) = q.get("patch") {
            if q["digest"] != digest {
                return Err(invalid("Клип изменён на диске"));
            }
            patch_motion(&mut clip, patch)?;
            for (_, event, r) in &clip.events {
                if *r != 0 {
                    continue;
                }
                if let Some(sound) = event.strip_prefix("@sound/")
                    && !registry::sql(db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM assets WHERE id=? AND kind='sound')",
                        [sound],
                        |r| r.get::<_, bool>(0),
                    ))?
                {
                    return Err(invalid("Звук отсутствует в проекте"));
                }
                if event
                    .strip_prefix("@fx/")
                    .is_some_and(|name| name.trim().is_empty())
                {
                    return Err(invalid("Не задано имя эффекта"));
                }
            }
            pending = Some(serde_json::to_vec(&clip)?);
        }

        // Skill actors already own the assembled skin, including the vertex weights.
        let rig_data = if q["npcPreview"] == true && q.get("patch").is_none() {
            RigData::NpcPreview
        } else if q["skillPreview"] == true {
            RigData::Skeleton
        } else {
            RigData::Skin
        };
        let mut rig = prepare(&bytes, &doc, &mut clip, rig_data)?;

        if let Some(data) = pending {
            clip.encode()?;
            if q["commit"] == true {
                if data.len() as u64 > MODEL_LIMIT as u64
                    || registry::asset_bytes(root, &path, MODEL_LIMIT)? != old
                {
                    return Err(invalid("Клип изменён или слишком велик"));
                }
                if let Some(name) = q.get("copyName") {
                    let project = registry::read(root, &manifest)?;
                    let parent = path
                        .rsplit_once('/')
                        .ok_or_else(|| invalid("Invalid clip path"))?
                        .0
                        .to_owned();
                    return copy_motion(
                        root,
                        manifest,
                        project,
                        &prefix,
                        &parent,
                        name.as_str().unwrap_or(""),
                        data,
                    );
                }
                registry::edit(root, &manifest, &path, &data)?;
            }
        }
        for (field, output) in [("wing", "wingSequence"), ("skirt", "skirtSequence")] {
            if let Some(id) = q[field].as_str() {
                let used = wing::append(
                    root,
                    &db,
                    &model_path,
                    id,
                    field == "skirt",
                    &sequence_name,
                    &mut clip,
                    &mut rig,
                )?;
                rig[output] = json!(used);
            }
        }
        let mut result = serde_json::to_value(&clip)?;
        result["id"] = json!(id);
        result["sequence"] = json!(sequence_name.to_ascii_lowercase());
        if q["skillPreview"] == true {
            result["notifications"] = effects::cues(&db, key)?;
        }
        if q["previewEffects"] == true {
            result["sprites"] = effects::preview(&db, key, &clip)?;
        }
        result
            .as_object_mut()
            .unwrap()
            .extend(rig.as_object().unwrap().clone());
        Ok(serde_json::to_vec(&result)?)
    }
}
// Some exports reorder sibling sockets. Only leaf tracks can move without
// rewriting child references. Never guess across different parent chains.
fn align_leaves(tracks: &mut [Track], names: &[&str], parents: &[usize]) -> io::Result<()> {
    if tracks.len() != names.len() || tracks.len() != parents.len() {
        return Err(invalid("Размер скелета"));
    }
    for i in 0..tracks.len() {
        if tracks[i].bone.eq_ignore_ascii_case(names[i]) {
            continue;
        }
        let parent = parents[i];
        if parent >= i {
            return Err(invalid(format!("Несовместимая кость {}", names[i])));
        }
        let mut matches = (i + 1..tracks.len()).filter(|&j| {
            tracks[j].parent == parent && tracks[j].bone.eq_ignore_ascii_case(names[i])
        });
        if let Some(j) = matches.next() {
            if matches.next().is_none() && !tracks.iter().any(|t| t.parent == j || t.parent == i) {
                tracks.swap(i, j);
                continue;
            }
        }
        // MFighter labels the right finger joint like the left one. Both the
        // parent and the mesh slot independently identify the right finger.
        if names[i].eq_ignore_ascii_case("Bip01_R_Finger01")
            && names[parent].eq_ignore_ascii_case("Bip01_R_Finger0")
            && tracks[i].parent == parent
            && tracks[i].bone.eq_ignore_ascii_case("Bip01_L_Finger01")
            && tracks.iter().enumerate().any(|(j, t)| {
                j != i
                    && t.bone.eq_ignore_ascii_case(&tracks[i].bone)
                    && names[j].eq_ignore_ascii_case(&t.bone)
            })
        {
            tracks[i].bone = names[i].to_owned();
            continue;
        }
        return Err(invalid(format!("Несовместимая кость {}", names[i])));
    }
    Ok(())
}
#[test]
fn sibling_sockets_require_same_parent() {
    let track = |s: &str, p| Track {
        bone: s.into(),
        parent: p,
        t: vec![],
        p: vec![],
        q: vec![],
    };
    let mut a = [track("hand", 0), track("weapon", 0), track("shield", 0)];
    let names = ["hand", "shield", "weapon"];
    align_leaves(&mut a, &names, &[0, 0, 0]).unwrap();
    assert_eq!(a[1].bone, "shield");
    a.swap(1, 2);
    a[2].parent = 1;
    assert!(align_leaves(&mut a, &names, &[0, 0, 0]).is_err());
}
// An NPC mesh can include extra sockets or order sibling branches
// differently. Remap by unique names and validate every parent edge.
fn npc_tracks(tracks: &mut Vec<Track>, names: &[&str], parents: &[usize]) -> io::Result<Vec<bool>> {
    let mut indices = BTreeMap::new();
    for (i, name) in names.iter().enumerate() {
        if name.is_empty() || indices.insert(name.to_ascii_lowercase(), i).is_some() {
            return Err(invalid("Ambiguous NPC joint"));
        }
    }
    let ids = tracks
        .iter()
        .map(|t| {
            indices
                .get(&t.bone.to_ascii_lowercase())
                .copied()
                .ok_or_else(|| invalid("Unknown NPC joint"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut slots: Vec<Option<Track>> = (0..names.len()).map(|_| None).collect();
    for (i, mut t) in std::mem::take(tracks).into_iter().enumerate() {
        let dst = ids[i];
        if (i == 0) != (dst == 0)
            || ids.get(t.parent) != Some(&parents[dst])
            || slots[dst].is_some()
        {
            return Err(invalid(format!("Несовместимая кость {}", t.bone)));
        }
        t.parent = parents[dst];
        slots[dst] = Some(t);
    }
    let missing = slots.iter().map(Option::is_none).collect();
    for (i, t) in slots.into_iter().enumerate() {
        // The normal empty-track path below reads the mesh's local bind transform.
        tracks.push(t.unwrap_or_else(|| Track {
            bone: names[i].into(),
            parent: parents[i],
            t: vec![0.],
            p: vec![[0.; 3]],
            q: vec![[0.; 4]],
        }));
    }
    Ok(missing)
}

// Keep every joint with a nonzero weight and all of its ancestors. Never
// truncate the first 256 indices or drop influences to satisfy the GPU limit.
fn npc_palette(
    tracks: &mut Vec<Track>,
    inverse: &mut Vec<[[f32; 4]; 4]>,
    joints: &mut [[u16; 4]],
    weights: &[[f32; 4]],
    missing: &[bool],
) -> io::Result<()> {
    let n = tracks.len();
    if n == 0 || n != inverse.len() || weights.len() != joints.len() {
        return Err(invalid("Invalid NPC skin"));
    }
    let mut used = vec![false; n];
    used[0] = true;
    for (js, ws) in joints.iter().zip(weights) {
        for (&j, &weight) in js.iter().zip(ws) {
            if weight != 0. {
                *used
                    .get_mut(j as usize)
                    .ok_or_else(|| invalid("Invalid NPC joint index"))? = true;
            }
        }
    }
    for i in (0..n).rev() {
        if !used[i] {
            continue;
        }
        let parent = tracks[i].parent;
        if missing.get(i) == Some(&true) || (i > 0 && parent >= i) || (i == 0 && parent != 0) {
            return Err(invalid(format!(
                "Нет совместимой дорожки для {}",
                tracks[i].bone
            )));
        }
        used[parent] = true;
    }
    if n <= 256 {
        return Ok(());
    }
    if used.iter().filter(|&&b| b).count() > 256 {
        return Err(invalid("Скелет NPC требует больше 256 костей"));
    }
    let mut map = vec![0; n];
    for (i, (mut track, matrix)) in std::mem::take(tracks)
        .into_iter()
        .zip(std::mem::take(inverse))
        .enumerate()
    {
        if !used[i] {
            continue;
        }
        map[i] = tracks.len();
        track.parent = map[track.parent];
        tracks.push(track);
        inverse.push(matrix);
    }
    for js in joints {
        for j in js {
            *j = map.get(*j as usize).copied().unwrap_or(0) as u16;
        }
    }
    Ok(())
}

#[test]
fn npc_sibling_branches_and_unused_sockets() {
    let track = |name: &str, parent| Track {
        bone: name.into(),
        parent,
        t: vec![],
        p: vec![],
        q: vec![],
    };
    let mut tracks = vec![
        track("root", 0),
        track("right", 0),
        track("tip", 1),
        track("left", 0),
    ];
    let missing = npc_tracks(
        &mut tracks,
        &["root", "left", "socket", "right", "tip"],
        &[0, 0, 1, 0, 3],
    )
    .unwrap();
    assert_eq!(tracks[4].parent, 3);
    assert_eq!(tracks[1].bone, "left");
    let mut inverse = vec![[[0.; 4]; 4]; 5];
    let mut joints = [[2, 0, 0, 0]];
    let weights = [[1., 0., 0., 0.]];
    assert!(npc_palette(&mut tracks, &mut inverse, &mut joints, &weights, &missing).is_err());
    tracks.extend((5..300).map(|_| track("unused", 0)));
    tracks[299].parent = 4;
    inverse.resize(300, [[0.; 4]; 4]);
    inverse[299][0][0] = 42.;
    joints[0][0] = 299;
    npc_palette(&mut tracks, &mut inverse, &mut joints, &weights, &missing).unwrap();
    assert_eq!(tracks.len(), 4);
    assert_eq!(tracks[3].parent, 2);
    assert_eq!(joints[0][0], 3);
    assert_eq!(inverse[3][0][0], 42.);
}

enum RigData {
    NpcPreview,
    TracksOnly,
    Skeleton,
    Skin,
}
fn prepare(bytes: &[u8], doc: &Value, clip: &mut Sequence, rig: RigData) -> io::Result<Value> {
    let extra = &doc["asset"]["extras"];
    let g = gltf::Gltf::from_slice(bytes).map_err(|_| invalid("Invalid skin"))?;
    let skin = g
        .skins()
        .next()
        .ok_or_else(|| invalid("Missing skeleton"))?;

    let scale: [f64; 3] = serde_json::from_value(extra["scale"].clone())?;
    let axis = [1., scale[2] / scale[0], scale[1] / scale[0]];
    let npc = matches!(rig, RigData::NpcPreview);
    if clip.frames < 1 || clip.rate <= 0. || (!npc && clip.tracks.len() != skin.joints().len()) {
        return Err(invalid("Несовместимый скелет или частота кадров"));
    }
    let mut parents = BTreeMap::new();
    for (i, node) in skin.joints().enumerate() {
        for child in node.children() {
            parents.insert(child.index(), i);
        }
    }
    let names: Vec<_> = skin
        .joints()
        .map(|n| doc["nodes"][n.index()]["name"].as_str().unwrap_or(""))
        .collect();
    let mut missing = vec![];
    if clip.tracks.len() != names.len()
        || clip
            .tracks
            .iter()
            .zip(&names)
            .any(|(t, n)| !t.bone.eq_ignore_ascii_case(n))
    {
        let ids: Vec<_> = skin
            .joints()
            .map(|n| parents.get(&n.index()).copied().unwrap_or(0))
            .collect();
        if npc {
            missing = npc_tracks(&mut clip.tracks, &names, &ids)?
        } else {
            align_leaves(&mut clip.tracks, &names, &ids)?;
        }
    }
    for (i, (node, t)) in skin.joints().zip(&mut clip.tracks).enumerate() {
        let mesh_parent = parents.get(&node.index()).copied().unwrap_or(0);
        // FFighter's animated skirt root has explicit spine-local keys.
        // Keep that hierarchy for playback, with the mesh inverse bind pose.
        let animated_skirt = t.bone.eq_ignore_ascii_case("Bone21")
            && names[mesh_parent].eq_ignore_ascii_case("Bip01_Pelvis")
            && t.parent < i
            && names[t.parent].eq_ignore_ascii_case("Bip01_Spine")
            && t.q != [[0.; 4]];
        if !doc["nodes"][node.index()]["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(&t.bone))
            || (t.parent != mesh_parent && !animated_skirt)
        {
            return Err(invalid(format!("Несовместимая кость {}", t.bone)));
        }
        if t.q == [[0.; 4]] && t.p == [[0.; 3]] && t.t == [0.] {
            let (p, q, _) = node.transform().decomposed();
            t.q[0] = q;
            t.p[0] = p;
            continue;
        }
        for v in &mut t.q {
            *v = skin::rig::orient(v.map(f64::from), i)
                .map_err(invalid)?
                .map(|x| x as f32);
        }
        for v in &mut t.p {
            *v = skin::rig::translate(v.map(f64::from), scale[0] / 100., 0.).map(|x| x as f32);
        }
    }
    if matches!(rig, RigData::TracksOnly) {
        return Ok(Value::Null);
    }
    let mut inverse: Vec<_> = skin
        .reader(|_| g.blob.as_deref())
        .read_inverse_bind_matrices()
        .ok_or_else(|| invalid("Missing inverse matrices"))?
        .collect();
    if matches!(rig, RigData::Skeleton) {
        return Ok(json!({"axis":axis,"inverse":inverse}));
    }
    let prim = g
        .meshes()
        .next()
        .and_then(|m| m.primitives().next())
        .ok_or_else(|| invalid("Missing section"))?;
    let r = prim.reader(|_| g.blob.as_deref());
    let mut joints: Vec<_> = r
        .read_joints(0)
        .ok_or_else(|| invalid("Missing joints"))?
        .into_u16()
        .collect();
    let weights: Vec<_> = r
        .read_weights(0)
        .ok_or_else(|| invalid("Missing weights"))?
        .into_f32()
        .collect();

    if npc {
        npc_palette(
            &mut clip.tracks,
            &mut inverse,
            &mut joints,
            &weights,
            &missing,
        )?;
    }
    Ok(json!({"axis":axis,"inverse":inverse,"joints":joints,"weights":weights}))
}
pub(super) fn bake(
    root: &Path,
    project: Option<&Project>,
    id: &str,
    model: &[u8],
) -> io::Result<(Value, Vec<Vec<u8>>)> {
    let Some(project) = project else {
        return Ok((Value::Null, vec![]));
    };
    let Some(a) = project
        .assets
        .iter()
        .find(|a| a.id == id && a.kind == "skeletal")
    else {
        return Ok((Value::Null, vec![]));
    };
    let original = read_limited(&local(root, &a.path)?, MODEL_LIMIT)?;
    if skin::bind_view(&original)? != model {
        return Err(invalid("Model changed during build"));
    }
    let model = original.as_slice();
    let doc = material::mesh_json(model)?;
    let reference = doc["asset"]["extras"]["animation"].as_i64().unwrap_or(0);
    if reference <= 0 {
        return Ok((Value::Null, vec![]));
    }
    let prefix = format!(
        "{}#Engine.MeshAnimation:{reference}:",
        a.source.split('#').next().unwrap()
    );
    let mut rig = Value::Null;
    let mut pages = vec![];
    let mut names = BTreeMap::new();
    for asset in project
        .assets
        .iter()
        .filter(|a| a.kind == "motion" && a.source.starts_with(&prefix))
    {
        let mut clip: Sequence =
            serde_json::from_slice(&registry::asset_bytes(root, &asset.path, MODEL_LIMIT)?)?;
        let shape = prepare(
            model,
            &doc,
            &mut clip,
            if pages.is_empty() {
                RigData::Skin
            } else {
                RigData::TracksOnly
            },
        )?;
        if pages.is_empty() {
            rig = shape
        }
        if names.insert(&asset.name, pages.len()).is_some() {
            return Err(invalid("Duplicate animation"));
        }
        pages.push(clip.encode()?);
    }
    if !pages.is_empty() {
        rig["clips"] = json!(names);
        rig["id"] = json!(id)
    }
    Ok((rig, pages))
}

#[test]
#[ignore = "requires imported DarkElf"]
fn motion_quality() {
    use std::time::{Duration, Instant};
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()
        .unwrap();
    let project = registry::current(&root).unwrap();
    let db = registry::open(&root).unwrap();
    let (mut source, mut raw, mut packed, mut n) = (0, 0, 0, 0);
    let (mut json, mut binary) = (Duration::ZERO, Duration::ZERO);
    let (mut angle, mut offset) = (0f64, 0f32);
    for asset in project
        .assets
        .iter()
        .filter(|a| a.kind == "motion" && a.path.starts_with("animations/DarkElf/FDarkElf_anim/"))
    {
        let data = registry::document(&db, &asset.path, MODEL_LIMIT).unwrap();
        let start = Instant::now();
        let c: Sequence = serde_json::from_slice(&data).unwrap();
        json += start.elapsed();
        let page = c.encode().unwrap();
        let start = Instant::now();
        let d = Sequence::decode(&page).unwrap();
        binary += start.elapsed();
        assert_eq!(c.events, d.events);
        assert_eq!(c.frames, d.frames);
        assert_eq!(c.rate, d.rate);
        source += data.len();
        packed += page.len();
        n += 1;
        for (a, b) in c.tracks.iter().zip(&d.tracks) {
            raw += 4 * (a.t.len() + a.q.len() * 4 + a.p.len() * 3);
            if b.t.len() > 1 {
                assert_eq!(a.t, b.t)
            }
            for (i, x) in a.q.iter().enumerate() {
                let y = b.q[i % b.q.len()].map(f64::from);
                let x = x.map(f64::from);
                let norm = |v: [f64; 4]| v.iter().map(|v| v * v).sum::<f64>().sqrt();
                let dot = x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>() / (norm(x) * norm(y));
                angle = angle.max(2. * dot.abs().min(1.).acos().to_degrees());
            }
            for (i, x) in a.p.iter().enumerate() {
                let y = b.p[i % b.p.len()];
                offset = offset.max(
                    x.iter()
                        .zip(y)
                        .map(|(x, y)| (x - y).powi(2))
                        .sum::<f32>()
                        .sqrt(),
                )
            }
        }
    }
    println!(
        "clips={n} json={source} raw={raw} packed={packed} decode_json={json:?} decode_bin={binary:?} max_angle={angle} max_offset={offset}"
    );
    assert_eq!(n, 362);
    assert!(angle < 0.005 && offset < 0.01);
}

#[test]
#[ignore = "requires imported DarkElf"]
fn cooked_motion_quality() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()
        .unwrap();
    let project: Project = registry::current(&root).unwrap();
    let model = project
        .assets
        .iter()
        .find(|a| a.kind == "skeletal" && a.name == "_00_FDarkElf_ALL")
        .unwrap();
    let glb = fs::read(root.join(&model.path)).unwrap();
    let (rig, pages) = bake(
        &root,
        Some(&project),
        &model.id,
        &skin::bind_view(&glb).unwrap(),
    )
    .unwrap();
    assert_eq!(pages.len(), 362);
    assert_eq!(rig["clips"].as_object().unwrap().len(), pages.len());
    let mut tracks = 0;
    for page in &pages {
        let clip = Sequence::decode(page).unwrap();
        assert_eq!(clip.tracks.len(), rig["inverse"].as_array().unwrap().len());
        tracks += clip.tracks.len()
    }
    println!(
        "pages={} bytes={} tracks={} rig_index_bytes={}",
        pages.len(),
        pages.iter().map(Vec::len).sum::<usize>(),
        tracks,
        serde_json::to_vec(&rig).unwrap().len()
    );
}

fn patch_motion(c: &mut Sequence, p: &Value) -> io::Result<()> {
    let events: Vec<(f64, String, i32)> = serde_json::from_value(p["events"].clone())?;
    if events.len() > 8192
        || events.iter().any(|(t, n, r)| {
            !(0.0..=1.0).contains(t)
                || n.trim().is_empty()
                || n.len() > 65535
                || (*r != 0 && !c.events.iter().any(|e| e.2 == *r))
        })
    {
        return Err(invalid("Недопустимое событие"));
    }
    c.events = events;
    c.events.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (key, value) in p["tracks"].as_object().ok_or_else(|| invalid("Tracks"))? {
        let t: Track = serde_json::from_value(value.clone())?;
        let old = c
            .tracks
            .get_mut(key.parse::<usize>().map_err(|_| invalid("Index"))?)
            .ok_or_else(|| invalid("Bone"))?;
        if old.parent != t.parent
            || old.bone != t.bone
            || t.t.len() > 4096
            || t.p.iter().flatten().any(|v| !v.is_finite())
            || t.q.iter().any(|q| q.iter().all(|v| *v == 0.))
        {
            return Err(invalid("Недопустимый ключ"));
        }
        *old = t;
    }
    Ok(())
}

#[test]
fn edit_motion_track_and_events() {
    let mut clip = Sequence {
        frames: 10,
        rate: 30.,
        events: vec![(0.1, "None".into(), 42)],
        tracks: vec![Track {
            parent: 0,
            bone: "root".into(),
            t: vec![0.],
            p: vec![[0.; 3]],
            q: vec![[0., 0., 0., 1.]],
        }],
    };
    let mut patch = json!({"events":[[0.6,"None",42],[0.2,"Hit",0]],"tracks":{"0":clip.tracks[0]}});
    patch["tracks"]["0"]["p"][0][0] = json!(3.);
    patch_motion(&mut clip, &patch).unwrap();
    assert_eq!(clip.events[1].2, 42);
    assert_eq!(clip.tracks[0].p[0][0], 3.);
    clip.encode().unwrap();
    patch["tracks"]["0"]["parent"] = json!(4);
    assert!(patch_motion(&mut clip, &patch).is_err());
    patch["tracks"] = json!({});
    patch["events"][0][2] = json!(999);
    assert!(patch_motion(&mut clip, &patch).is_err());
    patch["events"][0] = json!([1.2, "bad", 0]);
    assert!(patch_motion(&mut clip, &patch).is_err());
}

#[test]
#[ignore = "requires imported karik"]
fn karik_edit_roundtrip() -> io::Result<()> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let content = base.join("content");
    let tmp = base
        .join("target")
        .join("tmp")
        .join(format!("clip-test-{}", std::process::id()));
    fs::create_dir(&tmp)?;
    let lib = Library::open(&tmp)?;
    let mut project: Project = registry::current(&content)?;
    project.assets.retain(|a| {
        a.path.ends_with("/karik_m00.glb") || a.path.ends_with("/karik_re_anim/run.json")
    });
    project.lods.clear();
    project.assignments.clear();
    project.root_maps.clear();
    project.mesh_settings.clear();
    project.texture_modes.clear();
    project.sound_settings.clear();
    assert_eq!(project.assets.len(), 2);
    let mut q = json!({});
    for a in &project.assets {
        let path = tmp.join(&a.path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, registry::asset_bytes(&content, &a.path, MODEL_LIMIT)?)?;
        q[if a.kind == "motion" { "clip" } else { "id" }] = json!(a.id);
    }
    registry::fixture(&tmp, &mut project)?;
    let read = |q: &Value| -> io::Result<Value> {
        Ok(serde_json::from_slice(&lib.mesh_motion(&tmp, q)?)?)
    };
    q["editing"] = json!(true);
    let before = read(&q)?;
    let mut save = q.clone();
    save["editing"] = json!(false);
    save["digest"] = before["digest"].clone();
    save["commit"] = json!(true);
    save["patch"] = json!({"events":[[0.2,"TestMarker",0]],"tracks":{"0":before["tracks"][0]}});
    save["patch"]["tracks"]["0"]["p"][0][0] = json!(17.);
    let mut duplicate = save.clone();
    duplicate["copyName"] = json!("run_test");
    let result = read(&duplicate)?;
    assert!(read(&duplicate).is_err());
    duplicate["copyName"] = json!("../bad");
    assert!(read(&duplicate).is_err());
    let mut query = q.clone();
    query["clip"] = result["id"].clone();
    assert_eq!(read(&query)?["events"], save["patch"]["events"]);
    assert_eq!(read(&q)?["digest"], before["digest"]);
    read(&save)?;
    assert!(read(&save).is_err());
    let after = read(&q)?;
    assert_eq!(after["events"], save["patch"]["events"]);
    assert_eq!(after["tracks"][0]["p"][0][0], 17.);
    fs::remove_dir_all(tmp)
}

fn copy_motion(
    root: &Path,
    manifest: Vec<u8>,
    mut project: Project,
    prefix: &str,
    parent: &str,
    name: &str,
    data: Vec<u8>,
) -> io::Result<Vec<u8>> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > 96
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return Err(invalid(
            "Имя клипа может содержать буквы, цифры, дефис и подчёркивание",
        ));
    }
    let source = format!("{prefix}@local/{name}");
    let id = material::key("motion", &source);
    let path = format!("{parent}/{name}.json");
    if project.assets.iter().any(|a| {
        a.id == id
            || a.path.to_lowercase() == path.to_lowercase()
            || (a.kind == "motion"
                && a.source.starts_with(prefix)
                && a.name.to_lowercase() == name.to_lowercase())
    }) {
        return Err(invalid("Клип уже существует"));
    }
    project.assets.push(Asset {
        id: id.clone(),
        name: name.into(),
        kind: "motion".into(),
        source,
        path: path.clone(),
        imported_blake3: blake3::hash(&data).to_hex().to_string(),
    });
    import::publish(root, Some(manifest), project, vec![(path, data)])?;
    Ok(serde_json::to_vec(&json!({"id":id,"name":name}))?)
}

#[test]
#[ignore = "requires imported Salvation player bases and their MeshAnimation sets"]
fn profile_locomotion() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let library = Library::open(&root)?;
    let doc: Value = serde_json::from_slice(&library.test_catalog())?;
    let mut profiles = 0;
    let mut errors = vec![];
    for base in doc["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["profile"].is_object())
    {
        profiles += 1;
        let name = base["profile"]["body"].as_str().unwrap();
        let id = &base["id"];
        let menu: Value = serde_json::from_slice(&library.mesh_motion(&root, &json!({"id":id}))?)?;
        let clips = menu["clips"].as_array().unwrap();
        println!("{name} {}", clips.len());
        for action in ["run_hand", "walk_hand"] {
            let Some(row) = clips.iter().find(|row| {
                row["name"]
                    .as_str()
                    .unwrap()
                    .to_ascii_lowercase()
                    .starts_with(action)
            }) else {
                errors.push(format!("{name} {action} absent"));
                continue;
            };
            match library.mesh_motion(&root, &json!({"id":id,"clip":row["id"]})) {
                Ok(data) => {
                    let clip: Value = serde_json::from_slice(&data)?;
                    assert!(clip["frames"].as_f64().unwrap() > 1.);
                    assert_eq!(
                        clip["tracks"].as_array().unwrap().len(),
                        clip["inverse"].as_array().unwrap().len()
                    );
                }
                Err(e) => errors.push(format!("{name} {action} {e}")),
            }
        }
    }
    assert_eq!(profiles, 17);
    assert!(errors.is_empty(), "{errors:?}");
    Ok(())
}

#[test]
#[ignore = "requires local Salvation packages and imported player motions"]
fn player_motion_gaps() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let project: Project = registry::current(&root)?;
    let sources: std::collections::BTreeSet<_> = project
        .assets
        .iter()
        .filter(|x| x.kind == "motion")
        .map(|x| x.source.to_lowercase())
        .collect();
    let mut gaps = vec![];
    for race in [
        "DarkElf", "Fighter", "Elf", "Dwarf", "Magic", "Orc", "Shaman", "Kamael", "Ertheia",
    ] {
        let file = format!("{race}.ukx");
        let bytes = fs::read(root.join("../../Eternity Salvation/Animations").join(&file))?;
        let pkg = package::parse(&bytes).map_err(invalid)?;
        for id in 1..=if race == "Ertheia" { 1 } else { 2 } {
            let anim = skeletal::animation(&pkg, &bytes, id).map_err(invalid)?;
            for (i, clip) in anim.clips.iter().enumerate() {
                let source = format!("{file}#Engine.MeshAnimation:{id}:{}", clip.name);
                if sources.contains(&source.to_lowercase()) {
                    continue;
                }
                let reason = skeletal::motion(&pkg, &bytes, &anim, i).err();
                println!("{source} rate={} {reason:?}", clip.rate);
                if reason.is_none() && clip.rate > 0. {
                    gaps.push(source)
                }
            }
        }
    }
    assert!(gaps.is_empty(), "{gaps:?}");
    Ok(())
}
