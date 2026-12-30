//! Kamael wing and waist panels use independent MeshAnimation skeletons.
use super::*;

pub(in crate::library) fn matches(base: &str, wing: &str) -> bool {
    ["FKamael", "MKamael"].iter().any(|body| {
        base.eq_ignore_ascii_case(&format!("skeletal-meshes/Kamael/_00_{body}_all.glb"))
            && wing.eq_ignore_ascii_case(&format!("skeletal-meshes/Kamael/{body}_m000_w_ad00.glb"))
    })
}

fn companion_name(name: &str) -> &str {
    match name {
        "knochback_fkamael" => "knockback_fkamael",
        "fly_moveauto_fkamael" => "fly_automove_fkamael",
        _ => name,
    }
}

fn rest(doc: &Value, g: &gltf::Gltf) -> io::Result<Sequence> {
    let mut parents = BTreeMap::new();
    let mut tracks = Vec::new();
    for (i, joint) in g
        .skins()
        .next()
        .ok_or_else(|| invalid("Нет скелета крыла"))?
        .joints()
        .enumerate()
    {
        for child in joint.children() {
            parents.insert(child.index(), i);
        }
        let parent = if i == 0 {
            0
        } else {
            *parents
                .get(&joint.index())
                .ok_or_else(|| invalid("Иерархия крыла"))?
        };
        tracks.push(Track {
            bone: doc["nodes"][joint.index()]["name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            parent,
            t: vec![0.],
            q: vec![[0.; 4]],
            p: vec![[0.; 3]],
        });
    }
    // prepare resolves empty client tracks from the mesh bind transforms.
    Ok(Sequence {
        frames: 1,
        rate: 1.,
        tracks,
        events: vec![],
    })
}

pub(in crate::library) fn skirt_matches(base: &str, path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    ["fkamael", "mkamael"].into_iter().any(|body| {
        base.eq_ignore_ascii_case(&format!("skeletal-meshes/Kamael/_00_{body}_all.glb"))
            && path
                .strip_prefix(&format!("skeletal-meshes/kamael/{body}_m"))
                .and_then(|s| s.strip_suffix("_l_ad00.glb"))
                .is_some_and(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn align_skirt(tracks: &mut [Track], doc: &Value, g: &gltf::Gltf) -> io::Result<()> {
    let skin = g
        .skins()
        .next()
        .ok_or_else(|| invalid("Нет костей полотнищ"))?;
    let names: Vec<_> = skin
        .joints()
        .map(|j| doc["nodes"][j.index()]["name"].as_str().unwrap_or_default())
        .collect();
    if names.len() != tracks.len() || names.is_empty() {
        return Err(invalid("Размер скелета полотнищ"));
    }
    // SkirtB_FKamael has two inconsistent labels. Correct only the known
    // chains. prepare subsequently checks every parent against the mesh.
    if tracks.len() == 65 && tracks[0].bone.eq_ignore_ascii_case("main_skirt") {
        for (i, from, to, prev) in [
            (7, "Bone02_Dummy", "Bone04_Dummy", "Bone02_02"),
            (62, "Bone08_04", "Bone02_04", "Bone08_03"),
        ] {
            if names[i].eq_ignore_ascii_case(to)
                && tracks[i].bone.eq_ignore_ascii_case(from)
                && tracks[i].parent == i - 1
                && names[i - 1].eq_ignore_ascii_case(prev)
                && (i == 7
                    || names[i + 1].eq_ignore_ascii_case("Bone08_05") && tracks[i + 1].parent == i)
            {
                tracks[i].bone = names[i].to_owned();
            }
        }
    }
    if tracks.len() == 28
        && names[0].eq_ignore_ascii_case("skirt_main01")
        && tracks[0].bone.eq_ignore_ascii_case("skirt_main")
    {
        tracks[0].bone = names[0].to_owned();
    }
    Ok(())
}
pub(super) fn append(
    root: &Path,
    db: &rusqlite::Connection,
    base: &str,
    id: &str,
    skirt: bool,
    name: &str,
    body: &mut Sequence,
    rig: &mut Value,
) -> io::Result<Option<String>> {
    let (source, path): (String, String) = registry::sql(db.query_row(
        "SELECT source,path FROM assets WHERE id=? AND kind='skeletal'",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ))?;
    if !(if skirt {
        skirt_matches(base, &path)
    } else {
        matches(base, &path)
    }) {
        return Err(invalid("Деталь не соответствует основе"));
    }
    let data = read_limited(&local(root, &path)?, MODEL_LIMIT)?;
    let doc = material::mesh_json(&data)?;
    let g = gltf::Gltf::from_slice(&data).map_err(|e| invalid(e.to_string()))?;
    let anim = doc["asset"]["extras"]["animation"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or_else(|| invalid("Нет ссылки на анимации детали"))?;
    let file = source.split('#').next().unwrap();
    let prefix = format!("{file}#Engine.MeshAnimation:{anim}");
    let lower = name.to_ascii_lowercase();
    let mut stmt=registry::sql(db.prepare("SELECT path,name FROM assets INDEXED BY assets_source WHERE kind='motion' AND source>=? AND source<? AND name=? COLLATE NOCASE LIMIT 2"))?;
    let mut find = |seq: &str| -> io::Result<Option<(String, String)>> {
        let mut rows = registry::sql(
            stmt.query_map([&format!("{prefix}:"), &format!("{prefix};"), seq], |r| {
                Ok((r.get(0)?, r.get(1)?))
            }),
        )?;
        let found = registry::sql(rows.next().transpose())?;
        if rows.next().is_some() {
            return Err(invalid("Неоднозначная анимация детали"));
        }
        Ok(found)
    };
    let mut hit = find(&lower)?;
    if hit.is_none() && companion_name(&lower) != lower {
        hit = find(companion_name(&lower))?;
    }
    let (mut part, used) = if let Some((p, seq)) = hit {
        (
            serde_json::from_slice::<Sequence>(&registry::document(db, &p, MODEL_LIMIT)?)?,
            Some(seq),
        )
    } else {
        (rest(&doc, &g)?, None)
    };
    if skirt {
        align_skirt(&mut part.tracks, &doc, &g)?;
    }
    let mut other = prepare(&data, &doc, &mut part, RigData::Skeleton)?;
    let valid = if skirt {
        matches!(
            part.tracks[0].bone.to_ascii_lowercase().as_str(),
            "main_skirt" | "skirt_main" | "skirt_main_2" | "skirt_main01"
        )
    } else {
        part.tracks.len() == 18 && part.tracks[0].bone.eq_ignore_ascii_case("main_wing")
    };
    if !valid || other["axis"] != rig["axis"] || part.tracks.len() + body.tracks.len() > 256 {
        return Err(invalid("Несовместимый дополнительный скелет"));
    }
    let scale = if skirt {
        1.0 / doc["asset"]["extras"]["scale"][0]
            .as_f64()
            .ok_or_else(|| invalid("Нет масштаба полотнищ"))? as f32
    } else {
        1.
    };
    if !(0.5..=2.).contains(&scale) {
        return Err(invalid("Масштаб полотнищ"));
    }
    if scale != 1. {
        let mut inv: Vec<[[f32; 4]; 4]> = serde_json::from_value(other["inverse"].take())?;
        for m in &mut inv {
            for x in &mut m[3][..3] {
                *x *= scale;
            }
        }
        other["inverse"] = json!(inv);
    }
    let offset = body.tracks.len();
    let anchor = if skirt {
        body.tracks
            .iter()
            .position(|t| {
                t.bone
                    .replace(' ', "_")
                    .eq_ignore_ascii_case("bip01_pelvis")
            })
            .ok_or_else(|| invalid("Нет крепления полотнищ"))?
    } else {
        body.tracks
            .iter()
            .find(|t| t.bone.replace(' ', "_").eq_ignore_ascii_case("bip01_neck"))
            .map(|t| t.parent)
            .filter(|&i| {
                body.tracks.get(i).is_some_and(|t| {
                    t.bone
                        .replace(' ', "_")
                        .eq_ignore_ascii_case("bip01_spine3")
                })
            })
            .ok_or_else(|| invalid("Нет крепления крыла у основания шеи"))?
    };
    // The fixed root is in model space. Move it with the body, retaining
    // the child tracks and normalizing the garment's export scale.
    let inv: [[f32; 4]; 4] = serde_json::from_value(rig["inverse"][anchor].clone())?;
    let mut bind = skin::joint_frames(&g)?[0];
    for x in &mut bind[3][..3] {
        *x *= scale;
    }
    let matrix =
        bind.map(|c| std::array::from_fn(|i| (0..4).map(|j| inv[j][i] * c[j]).sum::<f32>()));
    let (p, q, _) = gltf::scene::Transform::Matrix { matrix }.decomposed();
    let ratio = body.frames as f32 / part.frames as f32;
    for (i, t) in part.tracks.iter_mut().enumerate() {
        if i == 0 {
            t.parent = anchor;
            t.t = vec![0.];
            t.p = vec![p];
            t.q = vec![q];
        } else {
            t.parent += offset;
            for v in t.p.iter_mut().flatten() {
                *v *= scale;
            }
            for key in &mut t.t {
                *key *= ratio;
            }
        }
    }
    body.tracks.extend(part.tracks);
    rig["inverse"]
        .as_array_mut()
        .unwrap()
        .extend(other["inverse"].as_array().unwrap().iter().cloned());
    Ok(used)
}

#[test]
#[ignore = "requires Salvation Kamael models and motion documents"]
fn kamael_wing_sequences() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let db = registry::open(&root)?;
    let library = Library::open(&root)?;
    for sex in ["F", "M"] {
        let id = |name: &str| {
            registry::sql(db.query_row(
                "SELECT id FROM assets WHERE name=? COLLATE NOCASE AND kind='skeletal'",
                [name],
                |r| r.get::<_, String>(0),
            ))
        };
        let body = id(&format!("_00_{sex}Kamael_all"))?;
        let wing = id(&format!("{sex}Kamael_m000_w_ad00"))?;
        let menu: Value =
            serde_json::from_slice(&library.mesh_motion(&root, &json!({"id":body}))?)?;
        let mut matched = 0;
        let mut fallback = 0;
        for row in menu["clips"].as_array().unwrap() {
            let data = library
                .mesh_motion(&root, &json!({"id":body,"wing":wing,"clip":row["id"]}))
                .map_err(|e| invalid(format!("{}: {e}", row["name"])))?;
            let c: Value = serde_json::from_slice(&data)?;
            let seq: Sequence = serde_json::from_slice(&data)?;
            let n = seq.tracks.len() - 18;
            assert_eq!(seq.tracks.len(), c["inverse"].as_array().unwrap().len());
            assert_eq!(seq.tracks[n].bone.to_lowercase(), "main_wing");
            assert!(seq.tracks[n].parent < n);
            assert!(
                seq.tracks[n..]
                    .iter()
                    .enumerate()
                    .all(|(i, t)| t.parent < n + i
                        && (i == 0 || t.parent >= n)
                        && t.t[0] == 0.
                        && t.t.windows(2).all(|x| x[0] < x[1])
                        && *t.t.last().unwrap() < seq.frames as f32
                        && t.q
                            .iter()
                            .all(|q| (q.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 0.01)),
                "{}",
                row["name"]
            );
            if c["wingSequence"].is_string() {
                matched += 1;
            } else {
                fallback += 1;
                assert!(seq.tracks[n..].iter().all(|t| t.t.len() == 1));
            }
            if row["name"]
                .as_str()
                .unwrap()
                .to_ascii_lowercase()
                .starts_with("run_hand_")
            {
                assert!(
                    seq.tracks[n + 1..]
                        .iter()
                        .any(|t| t.q.windows(2).any(|x| x[0] != x[1]))
                );
            }
        }
        println!("{sex}Kamael animated={matched} rest={fallback}");
        assert!(matched >= 350);
    }
    Ok(())
}
