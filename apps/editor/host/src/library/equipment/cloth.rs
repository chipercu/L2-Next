//! SimulationMesh stores three consecutive UE2 lazy arrays after an empty array.
//! Absolute end offsets distinguish the render data from the other mesh streams.
use super::*;
pub(crate) mod hem;
use l2_import::package::{Export, Package, Reader};
type R<T> = Result<T, &'static str>;

fn array<'a>(data: &'a [u8], offset: usize, cursor: &mut usize, stride: usize) -> R<&'a [u8]> {
    let mut reader = Reader::new(&data[*cursor..]);
    let end = (reader.word()? as usize)
        .checked_sub(offset)
        .ok_or("invalid lazy offset")?;
    let n = reader.compact()?;
    if !(1..=65536).contains(&n) {
        return Err("invalid cloth count");
    }
    let values = reader.take(n as usize * stride)?;
    if data.len() - reader.remaining() != end {
        return Err("cloth length mismatch");
    }
    *cursor = end;
    Ok(values)
}
fn short(s: &[u8]) -> usize {
    u16::from_le_bytes([s[0], s[1]]) as usize
}
fn floats<const N: usize>(s: &[u8]) -> R<[f32; N]> {
    let v = std::array::from_fn(|i| f32::from_le_bytes(s[i * 4..][..4].try_into().unwrap()));
    if v.iter().all(|x| x.is_finite()) {
        Ok(v)
    } else {
        Err("nonfinite cloth data")
    }
}
#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Level {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) wedges: Vec<(usize, [f32; 2])>,
    pub(crate) faces: Vec<([usize; 3], usize)>,
}
#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Cloth {
    pub(crate) levels: Vec<Level>,
    pub(crate) grids: BTreeMap<String, Grid>,
    pub(crate) cues: BTreeMap<String, Vec<Cue>>,
}
#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Grid {
    pub(crate) node_to_point: BTreeMap<usize, Vec<usize>>,
    pub(crate) springs: Vec<[Spring; 8]>,
    pub(crate) anchors: Vec<usize>,
    widths: Vec<usize>,
    pub(crate) contacts: Vec<Contact>,
    pub(crate) sensitivity: Vec<[f32; 3]>,
    pub(crate) neighbours: Vec<u8>,
}
fn geometry(bytes: &[u8], base: usize, mut at: usize) -> R<Level> {
    let w = array(bytes, base, &mut at, 10)?;
    let f = array(bytes, base, &mut at, 8)?;
    let p = array(bytes, base, &mut at, 12)?;
    let positions = p.chunks_exact(12).map(floats::<3>).collect::<R<Vec<_>>>()?;
    let mut wedges = vec![];
    for v in w.chunks_exact(10) {
        if short(v) >= positions.len() {
            return Err("invalid cloth point");
        }
        wedges.push((short(v), floats::<2>(&v[2..])?));
    }
    let mut faces = vec![];
    for v in f.chunks_exact(8) {
        let tri = [short(v), short(&v[2..]), short(&v[4..])];
        if tri.iter().any(|i| *i >= wedges.len()) {
            return Err("invalid cloth triangle");
        }
        faces.push((tri, short(&v[6..])));
    }
    Ok(Level {
        positions,
        wedges,
        faces,
    })
}
fn payload<'a>(bytes: &'a [u8], e: &Export) -> R<&'a [u8]> {
    bytes
        .get(e.offset as usize..)
        .and_then(|v| v.get(..e.size as usize))
        .ok_or("cloth bounds")
}
fn field_reader<'a>(reader: &mut Reader<'a>, pkg: &Package, name: &str) -> R<Reader<'a>> {
    if pkg
        .names
        .get(reader.compact()? as usize)
        .map(String::as_str)
        != Some(name)
    {
        return Err("cloth field");
    }
    let size = match reader.take(1)?[0] {
        0x59 => reader.take(1)?[0] as usize,
        0x69 => short(reader.take(2)?),
        _ => return Err("cloth field type"),
    };
    Ok(Reader::new(reader.take(size)?))
}
fn ints(reader: &mut Reader<'_>, pkg: &Package, name: &str) -> R<Vec<usize>> {
    let mut r = field_reader(reader, pkg, name)?;
    let count = r.compact()?;
    if !(1..=65536).contains(&count) || r.remaining() != count as usize * 4 {
        return Err("cloth field size");
    }
    (0..count).map(|_| r.word().map(|v| v as usize)).collect()
}
#[derive(serde::Deserialize, serde::Serialize, Default, Clone, Copy)]
pub(crate) struct Spring {
    pub(crate) neighbour: Option<usize>,
    pub(crate) distance: Option<f32>,
    pub(crate) responsiveness: Option<u32>,
    stiffness: Option<f32>,
}
fn springs(bytes: &[u8], pkg: &Package, r: &mut Reader<'_>) -> R<Vec<[Spring; 8]>> {
    let mut refs = field_reader(r, pkg, "SpringConstraintData")?;
    let n = refs.compact()? as usize;
    if !(1..=65536).contains(&n) {
        return Err("spring count");
    }
    if n > refs.remaining() {
        return Err("truncated springs");
    }
    let mut rows = Vec::with_capacity(n);
    for _ in 0..n {
        let idx = refs.compact()?;
        if idx <= 0 {
            return Err("invalid spring reference");
        }
        let e = pkg
            .exports
            .get(idx as usize - 1)
            .ok_or("spring reference bounds")?;
        if e.class >= 0 || pkg.path("", e.class)? != "Engine.SimulationSpringConstraint" {
            return Err("spring owner");
        }
        let mut stream = Reader::new(payload(bytes, e)?);
        let mut row = [Spring::default(); 8];
        loop {
            let name = pkg
                .names
                .get(stream.compact()? as usize)
                .ok_or("spring key")?;
            if name == "None" {
                break;
            }
            let tag = stream.take(1)?[0];
            let index = if tag & 128 == 0 {
                0
            } else {
                stream.take(1)?[0] as usize
            };
            let s = row.get_mut(index).ok_or("spring slot")?;
            let v = stream.word()?;
            let number = f32::from_bits(v);
            match (name.as_str(), tag & 127) {
                ("NeighbourIndex", 0x22) if (v as usize) < n => s.neighbour = Some(v as usize),
                ("DistAtRest", 0x24) if number.is_finite() && number >= 0. => {
                    s.distance = Some(number)
                }
                ("Responsiveness", 0x22) => s.responsiveness = Some(v),
                ("Stiffness", 0x24) if number.is_finite() => s.stiffness = Some(number),
                _ => return Err("invalid spring property"),
            }
        }
        rows.push(row);
    }
    if refs.remaining() != 0 {
        return Err("trailing springs");
    }
    Ok(rows)
}
// Match the interleaved simulation stream by a full coordinate bijection.
// Reject ambiguous permutations and verify every authored rest length.
fn node_order(data: &[u8], level: &Level, rows: &[[Spring; 8]]) -> Option<Vec<usize>> {
    let n = rows.len();
    if n != level.positions.len() || n > 4096 {
        return None;
    }
    let by_pos: BTreeMap<_, _> = level
        .positions
        .iter()
        .enumerate()
        .map(|(i, p)| (p.map(f32::to_bits), i))
        .collect();
    if by_pos.len() != n {
        return None;
    }
    let mut found = None;
    for start in 0..data.len().saturating_sub(32 * n) {
        let mut r = Reader::new(&data[start..]);
        if r.compact().ok() != Some(n as i32) {
            continue;
        }
        let Ok(stream) = r.take(n * 32) else { continue };
        let Some(order) = stream
            .chunks_exact(32)
            .map(|s| by_pos.get(&floats::<3>(s).ok()?.map(f32::to_bits)).copied())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        if order
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != n
        {
            continue;
        }
        if rows.iter().enumerate().any(|(i, row)| {
            row.iter().any(|s| {
                let Some(d) = s.distance else { return true };
                let a = level.positions[order[i]];
                let b = level.positions[order[s.neighbour.unwrap_or(0)]];
                let actual = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
                (actual - d).abs() > 0.0001
            })
        }) {
            continue;
        }
        if found.as_ref().is_some_and(|old| old != &order) {
            return None;
        }
        found = Some(order)
    }
    found.or_else(|| by_distance(level, rows))
}
// UV seams duplicate stream vertices. Resolve only uniquely determined
// correspondences by propagating authored distances between candidate sets.
fn by_distance(level: &Level, rows: &[[Spring; 8]]) -> Option<Vec<usize>> {
    let p = &level.positions;
    let n = p.len();
    if n > 192 {
        return None;
    }
    let distances: Vec<Vec<f32>> = p
        .iter()
        .map(|a| {
            p.iter()
                .map(|b| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt())
                .collect()
        })
        .collect();
    let mut sets = vec![(0..n).collect::<Vec<_>>(); n];
    for iteration in 0..16 {
        let mut changed = false;
        for (i, row) in rows.iter().enumerate() {
            let mut candidates = std::mem::take(&mut sets[i]);
            let prev = candidates.len();
            for s in row {
                let j = s.neighbour.unwrap_or(0);
                let d = s.distance?;
                if j == i {
                    if d > 0.0001 {
                        return None;
                    }
                    continue;
                }
                candidates.retain(|&v| {
                    sets[j]
                        .iter()
                        .any(|&w| w != v && (distances[v][w] - d).abs() < 0.0001)
                });
            }
            if candidates.is_empty() {
                return None;
            }
            changed |= prev != candidates.len();
            sets[i] = candidates;
        }
        if !changed {
            break;
        }
        if iteration == 15 {
            return None;
        }
    }
    if sets.iter().any(|s| s.len() != 1) {
        return None;
    }
    let order: Vec<_> = sets.iter().map(|s| s[0]).collect();
    (order
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        == n)
        .then_some(order)
}
impl Grid {
    fn simulation(&self, idx: usize, rest: &[[f32; 3]]) -> Option<l2_motion::cloth::Cloth> {
        let order = self.node_to_point.get(&idx)?;
        let anchors: Vec<_> = self.anchors.iter().map(|&i| order[i]).collect();
        let links = self.springs.iter().enumerate().flat_map(|(i, row)| {
            row.iter().map(move |s| {
                (
                    order[i],
                    order[s.neighbour.unwrap_or(0)],
                    s.distance.unwrap(),
                )
            })
        });
        l2_motion::cloth::Cloth::new(rest.to_vec(), &anchors, links)
    }
}
use l2_import::package::actor;
use l2_motion::cloth::Cue;

#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Contact {
    pub(crate) a: usize,
    pub(crate) b: usize,
    pub(crate) radius: f32,
    pub(crate) caps: [bool; 2],
}
fn contact(bytes: &[u8], pkg: &Package, owner: usize, id: i32) -> R<Contact> {
    let obj = pkg
        .exports
        .get(id.checked_sub(1).ok_or("contact index")? as usize)
        .ok_or("contact bounds")?;
    // Low detail meshes can share the high detail grid's collision objects.
    let parent = pkg
        .exports
        .get(obj.object.outer.checked_sub(1).ok_or("contact owner")? as usize)
        .ok_or("contact grid")?;
    if obj.class >= 0
        || parent.class >= 0
        || pkg.path("", parent.class)? != "Engine.SimulationData"
        || parent.object.outer != pkg.exports[owner - 1].object.outer
    {
        return Err("contact owner");
    }
    let sphere = match pkg.path("", obj.class)?.as_str() {
        "Engine.SimulationCylinderCollision" => false,
        "Engine.SimulationSphereCollision" => true,
        _ => return Err("contact class"),
    };
    let mut a = None;
    let mut b = None;
    let mut radius = 0.;
    let mut caps = [sphere; 2];
    let tail = actor::properties(bytes, pkg, obj, |key, v| {
        match (key, v.ty) {
            ("Radius", 4) => radius = floats::<1>(v.data)?[0],
            ("BoneIndexA", 2) => a = Some(Reader::new(v.data).word()? as usize),
            ("BoneIndexB", 2) => b = Some(Reader::new(v.data).word()? as usize),
            ("SphereA", 3) => caps[0] = v.flag,
            ("SphereB", 3) => caps[1] = v.flag,
            _ => return Err("contact property"),
        }
        Ok(())
    })?;
    let a = a.ok_or("contact start")?;
    let b = if sphere { a } else { b.ok_or("contact end")? };
    if !tail.is_empty() || radius <= 0. || a >= 256 || b >= 256 {
        return Err("contact dimensions");
    }
    Ok(Contact { a, b, radius, caps })
}
fn grid_fields(
    bytes: &[u8],
    pkg: &Package,
    owner: usize,
    r: &mut Reader<'_>,
    grid: &mut Grid,
) -> R<()> {
    let n = grid.springs.len();
    loop {
        let name = pkg.names.get(r.compact()? as usize).ok_or("grid field")?;
        if name == "None" {
            break;
        }
        let size = match r.take(1)?[0] {
            0x59 => r.take(1)?[0] as usize,
            0x69 => short(r.take(2)?),
            0x29 => 4,
            _ => return Err("grid field type"),
        };
        let mut value = Reader::new(r.take(size)?);
        let count = value.compact()? as usize;
        match name.as_str() {
            "CollisionObjects" if count <= 32 => {
                for _ in 0..count {
                    grid.contacts
                        .push(contact(bytes, pkg, owner, value.compact()?)?)
                }
            }
            "NeighbourState" if count == n => grid.neighbours = value.take(n)?.to_vec(),
            "ForceSensitiveness" if count <= 65536 => {
                for _ in 0..count {
                    grid.sensitivity.push(floats::<3>(value.take(12)?)?)
                }
            }
            "SimulationPoints" | "SimulationVersID" | "SimulationInverseVersID" => continue,
            _ => return Err("grid array or size"),
        }
        if value.remaining() != 0 {
            return Err("grid field size");
        }
    }
    if r.remaining() != 0 || grid.neighbours.len() != n {
        return Err("invalid grid tail");
    }
    Ok(())
}
fn cue(bytes: &[u8], pkg: &Package, obj: &Export) -> R<Cue> {
    let mut out = Cue::default();
    let tail = actor::properties(bytes, pkg, obj, |k, v| {
        let scalar = || -> R<f32> { Ok(floats::<1>(v.data)?[0]) };
        match (k, v.ty) {
            ("Force", 10) if v.structure == Some("Vector") => out.force = floats(v.data)?,
            ("UseForce", 3) => out.use_force = v.flag,
            ("Stiffness", 4) => out.stiffness = scalar()?,
            ("ResetFactor", 4) => out.reset = scalar()?,
            ("frame", 4) => out.frame = scalar()?,
            ("TerrainCollision", 3) => out.terrain = v.flag,
            ("TerrainCollisionZ", 4) => out.height = scalar()?,
            _ => return Err("unsupported simulation notify"),
        }
        Ok(())
    })?;
    if !tail.is_empty() || !out.valid() {
        return Err("invalid simulation notify");
    }
    Ok(out)
}
// The native tail contains compact mesh-owned grid references, followed by
// (sequence name, notify export) pairs and a terminating empty array.
type MeshTail = (Vec<i32>, BTreeMap<String, Vec<Cue>>);
fn cues(bytes: &[u8], pkg: &Package, id: usize, data: &[u8]) -> R<MeshTail> {
    let mut children = BTreeMap::new();
    let mut grids = std::collections::BTreeSet::new();
    for (i, obj) in pkg.exports.iter().enumerate() {
        if obj.object.outer != id as i32 + 1 || obj.class >= 0 {
            continue;
        }
        match pkg.path("", obj.class)?.as_str() {
            "Engine.SimulationData" => {
                grids.insert(i as i32 + 1);
            }
            "Engine.SimulationNotify" => {
                children.insert(i as i32 + 1, cue(bytes, pkg, obj)?);
            }
            _ => {}
        }
    }
    let count = children.len();
    let decode = |mut r: Reader<'_>| -> R<MeshTail> {
        let n = r.compact()? as usize;
        if n == 0 || n > grids.len() {
            return Err("grid count");
        }
        let mut used = Vec::with_capacity(n);
        for _ in 0..n {
            let idx = r.compact()?;
            if !grids.contains(&idx) || used.contains(&idx) {
                return Err("grid reference");
            }
            used.push(idx)
        }
        if r.compact()? as usize != count {
            return Err("notify count");
        }
        let mut out = BTreeMap::<String, Vec<Cue>>::new();
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..count {
            let name = pkg.names.get(r.compact()? as usize).ok_or("clip name")?;
            let key = r.compact()?;
            if !seen.insert(key) {
                return Err("duplicate notify reference");
            }
            out.entry(name.to_ascii_lowercase())
                .or_default()
                .push(*children.get(&key).ok_or("notify reference")?);
        }
        if r.compact()? != 0 || r.remaining() != 0 {
            return Err("notify tail");
        }
        Ok((used, out))
    };
    let start = data.len().saturating_sub(15 + 5 * grids.len() + 10 * count);
    let end = data.len().saturating_sub(2 * count + 3);
    for pos in start..end {
        if let Ok(out) = decode(Reader::new(&data[pos..])) {
            return Ok(out);
        }
    }
    Err("missing clip to notify map")
}

fn decode(bytes: &[u8], pkg: &Package, id: usize) -> R<Cloth> {
    let e = &pkg.exports[id];
    let data = payload(bytes, e)?;
    let base = e.offset as usize;
    let mut levels = vec![];
    let mut grids = BTreeMap::new();
    for (i, tag) in data.windows(5).enumerate() {
        if tag[4] != 0 || u32::from_le_bytes(tag[..4].try_into().unwrap()) as usize != base + i + 5
        {
            continue;
        }
        if let Ok(mesh) = geometry(data, base, i + 5) {
            levels.push(mesh);
        }
    }
    if levels.is_empty() {
        return Err("missing geometry");
    }
    // Only referenced grids are active. A mesh may own a spare grid with
    // matching vertices and different anchors (FKamael_m008_Lsm_ad11).
    let (active, cues) = cues(bytes, pkg, id, data)?;
    for grid_id in active {
        let child_idx = grid_id as usize - 1;
        let child = &pkg.exports[child_idx];
        if child.object.outer != id as i32 + 1
            || child.class >= 0
            || pkg.path("", child.class)? != "Engine.SimulationData"
        {
            continue;
        }
        let mut r = Reader::new(payload(bytes, child)?);
        let anchors = ints(&mut r, pkg, "Anchors")?;
        let widths = ints(&mut r, pkg, "WidthNodesCounts")?;
        let n = widths
            .iter()
            .try_fold(0usize, |s, w| s.checked_add(*w))
            .ok_or("grid overflow")?;
        let rows = springs(bytes, pkg, &mut r)?;
        if n > 65536 || widths.contains(&0) || anchors.iter().any(|x| *x >= rows.len()) {
            return Err("invalid grid");
        }
        let mut grid = Grid {
            anchors,
            widths,
            node_to_point: levels
                .iter()
                .enumerate()
                .filter_map(|(i, l)| Some((i, node_order(data, l, &rows)?)))
                .collect(),
            springs: rows,
            contacts: vec![],
            sensitivity: vec![],
            neighbours: vec![],
        };
        grid_fields(bytes, pkg, child_idx + 1, &mut r, &mut grid)?;
        if grids
            .insert(pkg.names[child.object.name].clone(), grid)
            .is_some()
        {
            return Err("duplicate grid");
        }
    }
    if grids.is_empty() {
        return Err("missing grids");
    }
    for grid in grids.values() {
        for &i in grid.node_to_point.keys() {
            grid.simulation(i, &levels[i].positions)
                .ok_or("invalid cloth constraints")?;
        }
    }
    Ok(Cloth {
        levels,
        grids,
        cues,
    })
}
pub(super) fn collect(client: &Path) -> io::Result<BTreeMap<String, Cloth>> {
    let mut result = BTreeMap::new();
    let mut packages = Vec::new();
    for entry in fs::read_dir(client.join("Animations"))? {
        let path = entry?.path();
        let Some(name) = path
            .file_stem()
            .and_then(|x| x.to_str())
            .filter(|s| safe(s) && s.ends_with("Simulation"))
        else {
            continue;
        };
        if path.extension().and_then(|x| x.to_str()) != Some("uix") {
            continue;
        }
        packages.push((path.clone(), name.to_owned()));
    }
    // At most two 64 MiB source buffers. Publish in discovery order.
    for pair in packages.chunks(2) {
        let decoded = crate::workers::map(pair, 2, |(path, name)| -> io::Result<_> {
            let bytes = read_limited(path, 64 << 20)?;
            let mut meshes = Vec::new();
            let pkg = l2_import::package::parse(&bytes).map_err(invalid)?;
            for (i, e) in pkg.exports.iter().enumerate() {
                if e.class >= 0
                    || pkg.path(name, e.class).map_err(invalid)? != "Engine.SimulationMesh"
                {
                    continue;
                }
                let key = pkg.path(name, i as i32 + 1).map_err(invalid)?;
                let mesh =
                    decode(&bytes, &pkg, i).map_err(|err| invalid(format!("{key}: {err}")))?;
                meshes.push((key, mesh));
            }
            Ok(meshes)
        })?;
        for package in decoded {
            for (key, mesh) in package? {
                if result.insert(key, mesh).is_some() {
                    return Err(invalid("duplicate cloth mesh"));
                }
            }
        }
    }
    Ok(result)
}
pub fn import_cloth(root: &Path, client: &Path) -> io::Result<()> {
    let data = collect(client)?;
    registry::update(root, |db| store::write_cloth(db, &data))?;
    println!("{} cloth meshes", data.len());
    Ok(())
}
#[test]
#[ignore]
fn salvation_cloth() {
    let meshes = collect(Path::new("../../../../Eternity Salvation")).unwrap();
    println!("{} meshes", meshes.len());
    assert_eq!(meshes.len(), 94);
    println!(
        "mapped {:?}",
        meshes
            .iter()
            .filter(|(_, m)| m.grids.values().any(|g| !g.node_to_point.is_empty()))
            .count()
    );
    for (key, m) in &meshes {
        if m.grids.values().all(|g| g.node_to_point.is_empty()) {
            println!(
                "{key} {:?}",
                m.grids
                    .iter()
                    .map(|(k, g)| (k, g.node_to_point.len()))
                    .collect::<Vec<_>>()
            )
        }
    }
    let data = serde_json::to_vec(&meshes).unwrap();
    println!("{} bytes", data.len());
    let m = &meshes["FDarkElfSimulation.FDarkElf_m013_Lsm_ad11"];
    assert_eq!(
        (
            m.levels[0].positions.len(),
            m.levels[0].faces.len(),
            m.grids["SimulationData6"].anchors.len()
        ),
        (84, 132, 14)
    );
}

#[test]
#[ignore]
fn cloth_coverage() {
    let meshes = collect(Path::new("../../../../Eternity Salvation")).unwrap();
    let catalog: Vec<serde_json::Value> = serde_json::from_slice(
        &equipment(&Path::new("../../../content").canonicalize().unwrap(), None).unwrap(),
    )
    .unwrap();
    let mut count = 0;
    let mut covered = 0;
    for item in catalog.iter().filter(|i| i["slot"] == "back") {
        let Some(list) = item["meshes"][3].as_array() else {
            continue;
        };
        let refs: Vec<_> = list
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| s.to_lowercase().contains("simulation."))
            .collect();
        if refs.is_empty() {
            continue;
        }
        count += 1;
        if refs
            .iter()
            .all(|s| meshes.keys().any(|key| key.eq_ignore_ascii_case(s)))
        {
            covered += 1
        }
    }
    println!("FDarkElf {covered}/{count}");
    assert!(count > 0);
    assert_eq!(covered, count);
}
#[test]
fn validate_cloth_arrays() {
    let mut raw = vec![];
    for (count, stride) in [(3u8, 10), (1, 8), (3, 12)] {
        let end = raw.len() + 5 + count as usize * stride;
        raw.extend_from_slice(&(end as u32).to_le_bytes());
        raw.push(count);
        raw.resize(end, 0);
    }
    raw[15] = 1;
    raw[25] = 2;
    raw[42] = 1;
    raw[44] = 2;
    assert!(geometry(&raw, 0, 0).is_ok());
    for n in 0..raw.len() {
        assert!(geometry(&raw[..n], 0, 0).is_err())
    }
    for i in [0, 5, 40] {
        let mut bad = raw.clone();
        bad[i] = 9;
        assert!(geometry(&bad, 0, 0).is_err());
    }
    raw[7..11].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(geometry(&raw, 0, 0).is_err());
}

#[test]
#[ignore]
fn cloth_motion() {
    let meshes = collect(Path::new("../../../../Eternity Salvation")).unwrap();
    let mut count = 0;
    for (key, m) in &meshes {
        let mut tested = false;
        for grid in m.grids.values() {
            for (&idx, order) in &grid.node_to_point {
                let rest = &m.levels[idx].positions;
                let anchors: Vec<_> = grid.anchors.iter().map(|&i| order[i]).collect();
                let mut cloth = grid.simulation(idx, rest).unwrap();
                let mut target = rest.clone();
                let level = &m.levels[idx];
                let faces: Vec<_> = level
                    .faces
                    .iter()
                    .map(|(tri, _)| tri.map(|k| level.wedges[k].0))
                    .collect();
                let mut visible = rest.clone();
                let mut normals = vec![[0.; 3]; rest.len()];
                let frames = if key.ends_with("FDarkElf_m013_Lsm_ad11") {
                    360
                } else {
                    8
                };
                let mut moved = false;
                for frame in 0..frames {
                    for &i in &anchors {
                        target[i][0] = rest[i][0] + (frame as f32 * 0.04).sin()
                    }
                    assert!(cloth.step(&target, [0., 0., -98.1], &[]));
                    cloth.interpolate(0.5, &mut visible);
                    for &i in &anchors {
                        visible[i] = target[i]
                    }
                    assert!(l2_motion::cloth::surface_normals(
                        &visible,
                        &faces,
                        &mut normals
                    ));
                    assert!(
                        normals
                            .iter()
                            .all(|n| (n.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 0.001),
                        "{key} level {idx}"
                    );
                    for &i in &anchors {
                        assert_eq!(cloth.points()[i], target[i])
                    }
                    for (j, v) in cloth.points().iter().enumerate() {
                        assert!(v.iter().all(|x| x.is_finite() && x.abs() < 1000.), "{key}");
                        if !anchors.contains(&j) && (v[2] - rest[j][2]).abs() > 0.0001 {
                            moved = true
                        }
                    }
                }
                assert!(moved, "{key}");
                tested = true;
            }
        }
        if tested {
            count += 1
        }
    }
    println!("simulated {count}");
    assert!(count >= 91);
}

#[test]
fn ambiguous_binding() {
    let level = Level {
        positions: vec![[0.; 3], [1., 0., 0.]],
        faces: vec![],
        wedges: vec![],
    };
    let edge = |j| Spring {
        neighbour: Some(j),
        distance: Some(1.),
        ..Default::default()
    };
    assert!(by_distance(&level, &[[edge(1); 8], [edge(0); 8]]).is_none());
}

#[test]
#[ignore = "Needs the Salvation UIX packages"]
fn cloth_cue_motion() {
    use l2_motion::cloth::{Cloth as Solver, Drive, Profile};
    let all = collect(Path::new("../../../../Eternity Salvation")).unwrap();
    let cues: usize = all
        .values()
        .flat_map(|m| m.cues.values())
        .map(Vec::len)
        .sum();
    assert_eq!(cues, 30673);
    let k = &all["FKamaelSimulation.FKamael_m008_Lsm_ad11"];
    assert!(k.grids.contains_key("SimulationData7") && !k.grids.contains_key("SimulationData12"));
    let m = &all["FDarkElfSimulation.FDarkElf_m013_Lsm_ad11"];
    let grid = &m.grids["SimulationData6"];
    assert_eq!(grid.contacts.len(), 12);
    let order = &grid.node_to_point[&0];
    let points: Vec<_> = m.levels[0]
        .positions
        .iter()
        .map(|&[x, y, z]| [-x * 0.01, z * 0.01, -y * 0.01])
        .collect();
    let anchors: Vec<_> = grid.anchors.iter().map(|&i| order[i]).collect();
    let mut edges = vec![];
    let mut responses = vec![];
    for (i, row) in grid.springs.iter().enumerate() {
        for link in row {
            edges.push((
                order[i],
                order[link.neighbour.unwrap_or(0)],
                link.distance.unwrap() * 0.01,
            ));
            responses.push(link.responsiveness.unwrap_or(0) as u8);
        }
    }
    let profile = Profile {
        scale: 0.01,
        cues: m.cues.clone(),
        caps: vec![],
        sensitivity: vec![[1.; 3]; points.len()],
        responses,
    };
    for (clip, key) in [
        ("castend_b_fdarkelf", "castend_b_fdarfelf"),
        ("magicshot_c_fdakfelf", "magicshot_c_fdarfelf"),
        ("spatk007_hand_fdarkelf", "spatk007_hand_fdarkefl"),
        ("run_gun_fdarkelf", "run_bowgun_fdarkelf"),
        ("spcast01_dual_fdarkelf", "castmid_fdarkelf"),
        ("jumpwalk_dual_fdarkelf", "walk_dual_fdarkelf"),
        ("social_beauty_fdarkelf_fx", "social_charming_fdarkelf"),
    ] {
        let src = profile.uix_fallback(clip).unwrap();
        assert_eq!(src.key, key);
        assert!(profile.cue(&src.key, 0.).is_some());
        assert!(profile.cue(clip, 0.).is_none());
    }
    assert!(profile.uix_fallback("castend_j_fdarkelf").is_none());
    let wait = profile.drive("wait_hand_fdarkelf", 0.);
    let run = profile.drive("run_hand_fdarkelf", 0.);
    let walk = profile.drive("walk_hand_fdarkelf", 0.);
    assert_eq!((wait.stiffness, run.stiffness), (0.6, 0.9));
    assert!((run.force[2] - 5.).abs() < 1e-6);
    assert!((wait.force[1] + 5.).abs() < 1e-6);
    let simulation = || {
        let mut sim = Solver::new(points.clone(), &anchors, edges.iter().copied()).unwrap();
        assert!(sim.configure(&profile, &edges, 0));
        sim.set_directed(&edges, &profile.responses, &grid.neighbours)
            .unwrap();
        let lod = &m.levels[0];
        let faces: Vec<_> = lod
            .faces
            .iter()
            .map(|&(tri, _)| tri.map(|i| lod.wedges[i].0))
            .collect();
        assert!(sim.set_surface(&faces));
        sim
    };
    let sample = |drive: Drive| {
        let mut sim = simulation();
        for _ in 0..240 {
            assert!(sim.step_driven(&points, drive, &[]));
            for &i in &anchors {
                assert_eq!(sim.points()[i], points[i])
            }
        }
        let row = &order[order.len() - 7..];
        row.iter().map(|&i| sim.points()[i][2]).sum::<f32>() / 7.
    };
    let (idle, walking, running) = (sample(wait), sample(walk), sample(run));
    println!(
        "UIX cues={cues}, hem z after 240 ticks: wait {idle:.5}, walk {walking:.5}, run {running:.5}"
    );
    assert!(running > walking && walking > idle);
    // Switch the drive immediately, retaining the history of the sheet.
    let hem = |s: &Solver| {
        let last = &order[order.len() - 7..];
        std::array::from_fn::<_, 3, _>(|k| last.iter().map(|&i| s.points()[i][k]).sum::<f32>() / 7.)
    };
    let distance =
        |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
    let settle = |drive: Drive, ticks: usize| {
        let mut sim = simulation();
        for _ in 0..ticks {
            assert!(sim.step_driven(&points, drive, &[]));
        }
        sim
    };
    let target = hem(&settle(wait, 960));
    for name in [
        "run_hand_fdarkelf",
        "atk02_dual_fdarkelf",
        "knock_down_spinatk_fdarkelf",
        "knock_down_fdarkelf",
    ] {
        assert!(profile.cue(name, 0.).is_some(), "{name}");
        let current = profile.drive(name, 0.);
        let mut sim = settle(current, 480);
        let error = distance(hem(&sim), target);
        assert!(error > 0.001);
        let mut last_outside = 0;
        for tick in 1..=360 {
            assert!(sim.step_driven(&points, wait, &[]));
            let gap = distance(hem(&sim), target) / error;
            assert!(gap.is_finite());
            if gap > 0.1 {
                last_outside = tick;
            }
        }
        println!(
            "settle {name} -> wait, 90% in {:.3}s",
            (last_outside + 1) as f32 / 120.
        );
        assert!(last_outside < 120, "{name} still swinging at one second");
    }
}

#[test]
#[ignore = "Needs the original Simulation.uix packages"]
fn cloth_uix_models() {
    use l2_motion::cloth::{Cloth as Solver, Drive, Profile};
    let all = collect(Path::new("../../../../Eternity Salvation")).unwrap();
    let mut checked = 0;
    for (name, raw) in &all {
        let mut recovered;
        let sheet = if let Some(key) = hem::template(name, raw) {
            recovered =
                serde_json::from_value::<Cloth>(serde_json::to_value(raw).unwrap()).unwrap();
            hem::bind(&mut recovered, &all[key]).expect("validated hem");
            &recovered
        } else {
            raw
        };
        let mut tested = false;
        for grid in sheet.grids.values() {
            for (&level, order) in &grid.node_to_point {
                let points: Vec<_> = sheet.levels[level]
                    .positions
                    .iter()
                    .map(|&[x, y, z]| [-x * 0.01, z * 0.01, -y * 0.01])
                    .collect();
                let anchors: Vec<_> = grid.anchors.iter().map(|&i| order[i]).collect();
                let mut edges = vec![];
                let mut responses = vec![];
                for (i, row) in grid.springs.iter().enumerate() {
                    for e in row {
                        edges.push((
                            order[i],
                            order[e.neighbour.unwrap_or(0)],
                            e.distance.unwrap() * 0.01,
                        ));
                        responses.push(e.responsiveness.unwrap_or(0) as u8);
                    }
                }
                let p = Profile {
                    scale: 0.01,
                    cues: Default::default(),
                    sensitivity: vec![[1.; 3]; points.len()],
                    caps: vec![],
                    responses,
                };
                let mut sim = Solver::new(points.clone(), &anchors, edges.iter().copied()).unwrap();
                assert!(sim.configure(&p, &edges, 0));
                let lod = &sheet.levels[level];
                let faces: Vec<_> = lod
                    .faces
                    .iter()
                    .map(|&(tri, _)| tri.map(|i| lod.wedges[i].0))
                    .collect();
                assert!(sim.set_surface(&faces), "{name}");
                let mut targets = points.clone();
                let arcs = sim
                    .set_directed(&edges, &p.responses, &grid.neighbours)
                    .expect("directed UIX rows");
                assert_eq!(arcs, p.responses.iter().filter(|&&v| v > 0).count());
                if name.ends_with("FDarkElf_m013_Lsm_ad11") && level == 0 {
                    assert_eq!(arcs, 481);
                }
                for t in 0..48 {
                    for &i in &anchors {
                        targets[i][0] = points[i][0] + 0.01 * (t as f32 * 0.15).sin();
                    }
                    assert!(sim.step_driven(
                        &targets,
                        Drive {
                            force: [0., -3., 5.],
                            ..Default::default()
                        },
                        &[]
                    ));
                    assert!(
                        sim.points()
                            .iter()
                            .flatten()
                            .all(|v| v.is_finite() && v.abs() < 5.),
                        "{name}"
                    );
                    for &i in &anchors {
                        assert_eq!(sim.points()[i], targets[i]);
                    }
                }
                tested = true;
            }
        }
        if tested {
            checked += 1
        }
    }
    println!("UIX {checked} models");
    assert_eq!(checked, 94);
}
