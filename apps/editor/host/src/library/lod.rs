use super::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
const BAD: &str = "Invalid LOD link";
const FORMAT: &str = "Unsupported LOD layout";

pub(super) fn validate(models: &[Model], links: &BTreeMap<String, Vec<String>>) -> io::Result<()> {
    let sizes: HashMap<_, _> = models.iter().map(|m| (&m.id, m.triangles)).collect();
    for (base, chain) in links {
        let mut prev = *sizes.get(base).ok_or_else(|| invalid(BAD))?;
        for id in chain {
            let size = *sizes.get(id).ok_or_else(|| invalid(BAD))?;
            if size >= prev || links.contains_key(id) {
                return Err(invalid(BAD));
            }
            prev = size;
        }
    }
    Ok(())
}

pub(crate) fn manage(root: &Path, lib: &mut Library, q: &Value) -> io::Result<Vec<u8>> {
    let old = import::manifest(root)?;
    let mut project: Project = registry::read(root, old.as_deref().ok_or_else(|| invalid(BAD))?)?;
    let base = q["model"].as_str().ok_or_else(|| invalid(BAD))?;
    let source = project
        .assets
        .iter()
        .find(|a| a.kind == "model" && !a.source.contains("#Engine.VertMesh:") && a.id == base)
        .ok_or_else(|| invalid(BAD))?;
    let levels = project.lods.entry(base.into()).or_default();
    if q["previous"] != json!(levels) {
        return Err(invalid("Model changed on disk"));
    }
    let mut pending = vec![];
    let target = q["target"].as_str().unwrap_or_default();
    let id = match q["action"].as_str() {
        Some("link") => {
            levels.push(target.into());
            target.to_owned()
        }
        Some("unlink") => {
            let i = levels
                .iter()
                .position(|x| x == target)
                .ok_or_else(|| invalid(BAD))?;
            levels.remove(i);
            if levels.is_empty() {
                project.lods.remove(base);
            }
            base.to_owned()
        }
        Some("generate") => {
            let percent = q["percent"]
                .as_u64()
                .filter(|x| (1..100).contains(x))
                .ok_or_else(|| invalid(BAD))?;
            let data = read_limited(&local(root, &source.path)?, MODEL_LIMIT)?;
            let (_, faces, _) = geometry(&data)?;
            let goal = (faces * percent as usize / 100).max(1);
            let output = reduce(&data, goal)?;
            let (vertices, triangles, sections) = geometry(&output)?;
            let (n, _, count) = geometry(&data)?;
            if sections != count || triangles >= faces || vertices >= n {
                return Err(invalid("Cannot reduce further"));
            }
            if let Some(last) = levels.last() {
                let prev = project
                    .assets
                    .iter()
                    .find(|a| a.id == *last)
                    .ok_or_else(|| invalid(BAD))?;
                if triangles >= geometry(&read_limited(&local(root, &prev.path)?, MODEL_LIMIT)?)?.1
                {
                    return Err(invalid("Choose fewer triangles"));
                }
            }
            let asset = variant(source, levels.len() + 1, &output);
            let id = asset.id.clone();
            let path = asset.path.clone();
            if project.assets.iter().any(|a| a.id == id) {
                return Err(invalid("Choose fewer triangles"));
            }
            project.assets.push(asset);
            if let Some(map) = project.assignments.get(base).cloned() {
                project.assignments.insert(id.clone(), map);
            }
            pending.push((path, output));
            levels.push(id.clone());
            id
        }
        _ => return Err(invalid(BAD)),
    };
    *lib = import::publish(root, old, project, pending)?;
    Ok(serde_json::to_vec(
        &json!({"id":id,"library":serde_json::from_slice::<Value>(&lib.catalog)?}),
    )?)
}

type Point = [f64; 3];
type Face = [usize; 3];
fn delta(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
fn area(p: &[Point], [a, b, c]: Face) -> Point {
    cross(delta(p[b], p[a]), delta(p[c], p[a]))
}

// Collapse disjoint one-rings per pass. Keep the surviving vertex's entire attribute tuple.
fn simplify(p: &[Point], parts: &mut [Vec<Face>], goal: usize) {
    let mut total: usize = parts.iter().map(Vec::len).sum();
    for _ in 0..32 {
        if total <= goal {
            break;
        }
        let mut incident = vec![vec![]; p.len()];
        let mut edges = HashMap::new();
        for (s, faces) in parts.iter().enumerate() {
            for &f in faces {
                for k in 0..3 {
                    let a = f[k];
                    let b = f[(k + 1) % 3];
                    incident[a].push((s, f));
                    *edges.entry((a.min(b), a.max(b))).or_insert(0usize) += 1;
                }
            }
        }
        let mut lock = vec![false; p.len()];
        let mut candidates = vec![];
        for ((a, b), count) in edges {
            if count != 2 {
                lock[a] = true;
                lock[b] = true;
                continue;
            }
            let d = delta(p[a], p[b]);
            candidates.push((dot(d, d), a, b));
        }
        candidates.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
        let mut remap: Vec<_> = (0..p.len()).collect();
        let mut busy = vec![false; p.len()];
        let mut left: Vec<_> = parts.iter().map(Vec::len).collect();
        let start = total;
        for (_, a, b) in candidates {
            if total <= goal {
                break;
            }
            if busy[a] || busy[b] {
                continue;
            }
            for (from, to) in [(a, b), (b, a)] {
                let ring = &incident[from];
                let section = ring[0].0;
                if lock[from]
                    || left[section] <= 2
                    || ring.len() > 128
                    || incident[to].len() > 128
                    || ring
                        .iter()
                        .any(|(s, f)| *s != section || f.iter().any(|&v| busy[v]))
                {
                    continue;
                }
                let near = |v: usize| {
                    incident[v]
                        .iter()
                        .flat_map(|(_, f)| *f)
                        .filter(|&i| i != v)
                        .collect::<HashSet<_>>()
                };
                if near(from).intersection(&near(to)).count() != 2 {
                    continue;
                }
                let mut seen = HashSet::new();
                if !ring.iter().chain(&incident[to]).all(|(_, f)| {
                    if f.contains(&to) && f.contains(&from) {
                        return true;
                    }
                    let t = f.map(|i| if i == from { to } else { i });
                    let mut key = t;
                    key.sort_unstable();
                    let x = area(p, *f);
                    let y = area(p, t);
                    seen.insert(key) && dot(x, y) > 0.75 * (dot(x, x) * dot(y, y)).sqrt()
                }) {
                    continue;
                }
                remap[from] = to;
                left[section] -= 2;
                total -= 2;
                for (_, f) in ring.iter().chain(&incident[to]) {
                    for &i in f {
                        busy[i] = true
                    }
                }
                break;
            }
        }
        if total == start {
            break;
        }
        for faces in parts.iter_mut() {
            faces.retain_mut(|f| {
                let [a, b, c] = *f;
                *f = f.map(|v| remap[v]);
                ![(a, b), (b, c), (c, a)]
                    .iter()
                    .any(|&(x, y)| x != y && remap[x] == remap[y])
            });
        }
    }
}

fn reduce(bytes: &[u8], goal: usize) -> io::Result<Vec<u8>> {
    let glb = gltf::Gltf::from_slice(bytes).map_err(|_| invalid(FORMAT))?;
    let bin = glb.blob.as_deref().ok_or_else(|| invalid(FORMAT))?;
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut doc: Value = serde_json::from_slice(&bytes[20..20 + len])?;
    let mesh = glb.meshes().next().ok_or_else(|| invalid(FORMAT))?;
    let prim = &doc["meshes"][0]["primitives"];
    let attrs = prim[0]["attributes"].clone();
    let mut parts = Vec::new();
    let mut points = vec![];
    for (i, primitive) in mesh.primitives().enumerate() {
        if prim[i]["attributes"] != attrs {
            return Err(invalid(FORMAT));
        }
        let reader = primitive.reader(|_| Some(bin));
        if i == 0 {
            points = reader
                .read_positions()
                .ok_or_else(|| invalid(FORMAT))?
                .map(|p| p.map(f64::from))
                .collect();
        }
        let indices: Vec<_> = reader
            .read_indices()
            .ok_or_else(|| invalid(FORMAT))?
            .into_u32()
            .map(|v| v as usize)
            .collect();
        if indices.iter().any(|&v| v >= points.len()) || indices.len() % 3 != 0 {
            return Err(invalid(FORMAT));
        }
        parts.push(
            indices
                .chunks_exact(3)
                .map(|t| [t[0], t[1], t[2]])
                .collect::<Vec<_>>(),
        );
    }
    if points.len() > 65536 || parts.iter().map(Vec::len).sum::<usize>() > 300000 {
        return Err(invalid(FORMAT));
    }
    simplify(&points, &mut parts, goal);
    let mut ids: Vec<_> = parts.iter().flatten().flatten().copied().collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() >= points.len() {
        return Err(invalid("Cannot reduce further"));
    }
    let mut map = vec![0u16; points.len()];
    for (j, &v) in ids.iter().enumerate() {
        map[v] = j as u16;
    }
    let mut out = Vec::new();
    let mut views = vec![];
    let mut accessors = vec![];
    for (key, v) in attrs.as_object().ok_or_else(|| invalid(FORMAT))? {
        let idx = v.as_u64().ok_or_else(|| invalid(FORMAT))? as usize;
        let a = glb.accessors().nth(idx).ok_or_else(|| invalid(FORMAT))?;
        let view = a.view().ok_or_else(|| invalid(FORMAT))?;
        if a.sparse().is_some()
            || a.count() != points.len()
            || a.data_type() != gltf::accessor::DataType::F32
        {
            return Err(invalid(FORMAT));
        }
        let start = out.len();
        for &i in &ids {
            let pos = view.offset() + a.offset() + i * view.stride().unwrap_or(a.size());
            out.extend_from_slice(
                bin.get(pos..pos + a.size())
                    .ok_or_else(|| invalid(FORMAT))?,
            );
        }
        let mut entry = doc["accessors"][idx].clone();
        entry["count"] = json!(ids.len());
        entry["byteOffset"] = json!(0);
        entry["bufferView"] = json!(views.len());
        if key == "POSITION" {
            for (k, op, init) in [
                ("min", f64::min as fn(f64, f64) -> f64, f64::INFINITY),
                ("max", f64::max as fn(f64, f64) -> f64, f64::NEG_INFINITY),
            ] {
                entry[k] = json!(
                    [0, 1, 2].map(|axis| ids.iter().map(|&i| points[i][axis]).fold(init, op))
                );
            }
        } else if let Some(obj) = entry.as_object_mut() {
            obj.remove("min");
            obj.remove("max");
        }
        for primitive in doc["meshes"][0]["primitives"].as_array_mut().unwrap() {
            primitive["attributes"][key] = json!(accessors.len());
        }
        views.push(
            json!({"buffer":0,"byteOffset":start,"byteLength":out.len()-start,"target":34962}),
        );
        accessors.push(entry);
    }

    let start = out.len();
    let index_view = views.len();
    let mut offsets = BTreeMap::new();
    for (i, faces) in parts.iter().enumerate() {
        let offset = out.len() - start;
        let mut lo = u16::MAX;
        let mut hi = 0;
        for &j in faces.iter().flatten() {
            let v = map[j];
            lo = lo.min(v);
            hi = hi.max(v);
            out.extend(v.to_le_bytes());
        }
        let primitive = &mut doc["meshes"][0]["primitives"][i];
        let slot = primitive["extras"]["sourceSlot"]
            .as_u64()
            .unwrap_or(i as u64);
        offsets.insert(slot, (offset / 2, faces.len(), lo, hi));
        primitive["indices"] = json!(accessors.len());
        accessors.push(json!({"bufferView":index_view,"byteOffset":offset,"componentType":5123,"type":"SCALAR","count":faces.len()*3}));
    }
    views.push(json!({"buffer":0,"byteOffset":start,"byteLength":out.len()-start,"target":34963}));
    if let Some(extras) = doc["meshes"][0]["extras"].as_object_mut() {
        extras.retain(|k, _| k == "source" || k == "sections");
        if let Some(sections) = extras.get_mut("sections").and_then(Value::as_array_mut) {
            for section in sections {
                if let Some((first, faces, lo, hi)) =
                    section["slot"].as_u64().and_then(|s| offsets.get(&s))
                {
                    section["first"] = json!(first);
                    section["faces"] = json!(faces);
                    section["lo"] = json!(lo);
                    section["hi"] = json!(hi);
                }
            }
        }
    }
    doc["bufferViews"] = json!(views);
    doc["accessors"] = json!(accessors);
    doc["buffers"][0]["byteLength"] = json!(out.len());
    let mut header = serde_json::to_vec(&doc)?;
    header.resize(header.len().next_multiple_of(4), 32);
    out.resize(out.len().next_multiple_of(4), 0);
    let mut data = bytes[..8].to_vec();
    data.extend(((28 + header.len() + out.len()) as u32).to_le_bytes());
    for (tag, chunk) in [(0x4e4f534au32, header), (0x004e4942, out)] {
        data.extend((chunk.len() as u32).to_le_bytes());
        data.extend(tag.to_le_bytes());
        data.extend(chunk);
    }
    Ok(data)
}

#[test]
fn lod_grid_keeps_edges() {
    let points: Vec<_> = (0..25)
        .map(|i| [(i % 5) as f64, (i / 5) as f64, 0.])
        .collect();
    let mut parts = vec![vec![]];
    for i in 0..20 {
        if i % 5 != 4 {
            parts[0].extend([[i, i + 1, i + 5], [i + 1, i + 6, i + 5]])
        }
    }
    simplify(&points, &mut parts, 16);
    assert!(parts[0].len() < 32);
    for i in 0..25 {
        if i % 5 == 0 || i % 5 == 4 || i < 5 || i >= 20 {
            assert!(parts[0].iter().any(|f| f.contains(&i)));
        }
    }
}

fn variant(source: &Asset, level: usize, output: &[u8]) -> Asset {
    let hash = blake3::hash(output).to_hex().to_string();
    let suffix = format!("_LOD{level}_{}", &hash[..6]);
    Asset {
        id: format!("lod-{}", &hash[..32]),
        kind: "model".into(),
        name: format!("{}{suffix}", source.name),
        path: format!("{}{suffix}.glb", source.path.trim_end_matches(".glb")),
        source: format!("lod:{}:{hash}", source.id),
        imported_blake3: hash,
    }
}

fn targets(mode: &str, faces: usize) -> &'static [usize] {
    match (mode, faces) {
        ("off", _) | (_, 0..500) => &[],
        ("frequent", 500..2000) => &[50],
        (_, 500..2000) => &[],
        (_, 2000..=5000) => &[50, 25],
        _ => &[50, 25, 12],
    }
}

pub(super) fn generate_new(
    root: &Path,
    project: &mut Project,
    pending: &mut Vec<(String, Vec<u8>)>,
    mode: &str,
    available: usize,
    progress: &mut Progress<'_>,
) -> io::Result<Value> {
    if !matches!(mode, "auto" | "off" | "frequent") {
        return Err(invalid("Unknown LOD mode"));
    }
    let initial = project.assets.len() - pending.len();
    let mut created = 0usize;
    let mut skipped = 0usize;
    let mut size = 0;
    let originals: HashSet<_> = project
        .mesh_settings
        .iter()
        .filter(|(_, s)| s.original.iter().any(Option::is_some))
        .flat_map(|(id, s)| std::iter::once(id.clone()).chain(s.original.iter().flatten().cloned()))
        .collect();
    let jobs: Vec<_> = project.assets[initial..]
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            a.kind == "model"
                && !a.source.contains("#Engine.VertMesh:")
                && !originals.contains(&a.id)
        })
        .map(|(i, _)| i)
        .collect();
    if mode != "off" && !jobs.is_empty() {
        let mut remaining = TOTAL_LIMIT;
        for a in project.assets[..initial]
            .iter()
            .filter(|a| a.kind == "model")
        {
            remaining =
                remaining.saturating_sub(fs::metadata(local(root, &a.path)?)?.len() as usize);
        }
        for &i in &jobs {
            remaining = remaining.saturating_sub(pending[i].1.len());
        }
        remaining = remaining.min(available);
        let mut occupied = None;
        for (done, &i) in jobs.iter().enumerate() {
            let base = project.assets[initial + i].id.clone();
            let (mut vertices, faces, sections) = geometry(&pending[i].1)?;
            let plan = targets(mode, faces);
            if plan.is_empty() {
                continue;
            }
            progress(
                json!({"step":"objects","name":format!("LOD · {}",project.assets[initial+i].name),"done":done,"total":jobs.len()}),
            )?;
            let mut last = faces;
            let mut chain = Vec::new();

            for &pct in plan {
                let Ok(out) = reduce(&pending[i].1, faces * pct / 100) else {
                    break;
                };
                let Ok((n, t, s)) = geometry(&out) else { break };
                if s != sections
                    || n >= vertices
                    || t * 5 > last * 4
                    || out.len() >= pending[i].1.len()
                {
                    break;
                }
                if out.len() > remaining {
                    continue;
                }
                let asset = variant(&project.assets[initial + i], chain.len() + 1, &out);
                let (ids, paths) = occupied.get_or_insert_with(|| {
                    let ids: HashSet<_> = project.assets.iter().map(|a| a.id.clone()).collect();
                    let paths: HashSet<_> = project
                        .assets
                        .iter()
                        .map(|a| a.path.to_ascii_lowercase())
                        .collect();
                    (ids, paths)
                });
                let path = asset.path.to_ascii_lowercase();
                if root.join(&asset.path).try_exists()?
                    || ids.contains(&asset.id)
                    || paths.contains(&path)
                {
                    break;
                }
                ids.insert(asset.id.clone());
                paths.insert(path);
                remaining -= out.len();
                size += out.len();
                chain.push(asset.id.clone());
                pending.push((asset.path.clone(), out));
                project.assets.push(asset);
                last = t;
                vertices = n;
            }
            created += chain.len();
            skipped += plan.len() - chain.len();
            if !chain.is_empty() {
                project.lods.insert(base, chain);
            }
        }
    }
    Ok(json!({"mode":mode,"created":created,"skipped":skipped,"bytes":size}))
}

#[test]
fn lod_import_thresholds() {
    for (faces, auto, frequent) in [
        (499, 0, 0),
        (500, 0, 1),
        (1999, 0, 1),
        (2000, 2, 2),
        (5000, 2, 2),
        (5001, 3, 3),
    ] {
        assert_eq!(targets("auto", faces).len(), auto);
        assert_eq!(targets("frequent", faces).len(), frequent);
        assert!(targets("off", faces).is_empty());
    }
}
