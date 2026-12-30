use super::*;
pub struct Vertex {
    pub attributes: [f64; 8],
    pub joints: [usize; 4],
    pub weights: [f64; 4],
}
pub struct Level {
    pub sections: Vec<(usize, usize)>,
    pub indices: Vec<usize>,
    pub vertices: Vec<Vertex>,
    pub blended: usize,
    pub max_error: f64,
    pub used: Vec<usize>,
}
pub struct Header {
    pub bones: Vec<Bone>,
    pub reference: i32,
    pub materials: Vec<i32>,
    pub texture_indices: Vec<i32>,
    pub scale: [f64; 3],
    pub origin: [f64; 3],
    pub rotation: [i32; 3],
}
impl Header {
    pub fn material_ref(&self, slot: usize) -> Option<i32> {
        let index = usize::try_from(*self.texture_indices.get(slot)?).ok()?;
        self.materials.get(index).copied().filter(|id| *id != 0)
    }
}
#[test]
fn material_slots_are_indirect_and_optional() {
    let h = Header {
        bones: vec![],
        reference: 0,
        materials: vec![0, -29, 17],
        texture_indices: vec![2, 0, 1, -1, 99],
        scale: [1.; 3],
        origin: [0.; 3],
        rotation: [0; 3],
    };
    assert_eq!(
        (0..6).map(|i| h.material_ref(i)).collect::<Vec<_>>(),
        [Some(17), None, Some(-29), None, None, None]
    );
}
pub struct Part {
    pub header: Header,
    pub levels: Vec<Level>,
}
pub(super) fn header(r: &mut Cursor) -> Result<Header> {
    check(r.name()? == "None", "mesh properties")?;
    r.skip(41)?;
    check(r.int()? == 5, "mesh version")?;
    r.skip(4)?;
    r.array(4)?;
    let materials = r.list(8192, |r| r.r.compact())?;
    let scale = r.vec()?;
    let origin = r.vec()?;
    let rotation = [r.int()?, r.int()?, r.int()?];
    for width in [2, 8, 2, 10] {
        r.array(width)?
    }
    let texture_indices = r.list(8192, |r| {
        r.skip(4)?;
        r.int()
    })?;
    r.skip(28)?;
    r.r.compact()?;
    r.skip(60)?;
    r.array(12)?;
    Ok(Header {
        materials,
        texture_indices,
        scale,
        origin,
        rotation,
        bones: r.skeleton(true)?,
        reference: r.r.compact()?,
    })
}
pub(super) fn read(r: &mut Cursor) -> Result<Part> {
    let header = header(r)?;
    r.skip(4)?;
    for _ in 0..r.count(8192)? {
        r.array(2)?;
        r.skip(4)?;
    }
    r.array(4)?;
    let n = r.list(8192, |r| r.name())?.len();
    check(
        n == r.list(8192, |r| r.name())?.len() && n == r.count(8192)?,
        "alias count",
    )?;
    r.skip(n * 48)?;
    let levels = r.list(16, |r| level(r, header.bones.len()))?;
    check(!levels.is_empty(), "missing LOD")?;
    Ok(Part { header, levels })
}
fn level(r: &mut Cursor, bones: usize) -> Result<Level> {
    let words = r.count(1_000_000)?;
    let commands = r.r.take(4 * words)?;
    let points = r.count(1_000_000)?;
    let packed = r.r.take(points * 16)?;
    let n = r.int()? as usize;
    if n == 0 {
        return rigid(r, bones);
    }
    check((1..=65536).contains(&n), "vertex count")?;
    let sections = r.list(256, |r| {
        let slot = r.word()?;
        r.skip(12)?;
        let first = r.word()?;
        let faces = r.word()?;
        let palette = r.list(1024, |r| {
            let bone = r.int()? as usize;
            check(bone < bones, "palette bone")?;
            Ok(bone)
        })?;
        Ok((first, faces, palette, slot))
    })?;
    check(r.count(0)? == 0, "rigid sections unsupported")?;
    let indices = r.list(1_000_000, |r| r.word())?;
    let mut maps = vec![None; n];
    let mut cursor = 0;
    for (id, (first, faces, _, _)) in sections.iter().enumerate() {
        check(
            first * 3 == cursor && cursor + faces * 3 <= indices.len(),
            "face range",
        )?;
        for &v in &indices[cursor..cursor + 3 * faces] {
            check(
                v < n && maps[v].replace(id).is_none_or(|prev| prev == id),
                "vertex palette",
            )?;
        }
        cursor += 3 * faces;
    }
    check(cursor == indices.len(), "unused indices")?;
    r.skip(4)?;
    r.count(0)?;
    r.skip(16)?;
    r.count(0)?;
    let mut arrays = [&[][..]; 4];
    for (a, width) in arrays.iter_mut().zip([8, 10, 8, 12]) {
        let end = r.int()? as usize;
        let len = r.count(1_000_000)?;
        *a = r.r.take(len * width)?;
        check(end == r.pos(), "lazy array end")?;
    }
    r.skip(28)?;
    let count = r.count(65536)?;
    if count == 0 {
        if arrays[..3].iter().all(|a| a.is_empty()) {
            return command_level(
                commands,
                packed,
                bones,
                n,
                indices,
                sections.iter().map(|s| (s.3, s.1)).collect(),
            );
        }
        return original_level(arrays, packed, bones);
    }
    check(count == n, "soft stream size")?;
    let mut out = Level {
        sections: sections.iter().map(|x| (x.3, x.1)).collect(),
        indices,
        vertices: vec![],
        blended: 0,
        max_error: 0.,
        used: vec![],
    };
    for id in maps {
        let palette = &sections[id.ok_or("unreferenced vertex")?].2;
        vertex(r, palette, &mut out)?;
    }
    Ok(out)
}
fn attributes(r: &mut Cursor) -> Result<[f64; 8]> {
    let mut v = [0.; 8];
    for (i, x) in v.iter_mut().enumerate() {
        *x = r.float().map_err(|e| match (e, i) {
            ("nonfinite float", 0..=2) => "nonfinite vertex position",
            ("nonfinite float", 3..=5) => "nonfinite vertex normal",
            ("nonfinite float", _) => "nonfinite UV",
            _ => e,
        })?;
    }
    Ok(v)
}
fn vertex(r: &mut Cursor, palette: &[usize], out: &mut Level) -> Result<()> {
    let attributes = attributes(r)?;
    let slots = r.r.take(4)?;
    let mut joints = [0; 4];
    let weights: [f64; 4] = r.vec()?;
    let mut active = 0;
    for (i, w) in weights.iter().enumerate() {
        check((0.0..=1.0).contains(w), "weight range")?;
        if *w > 0. {
            let id = *palette.get(slots[i] as usize).ok_or("invalid bone slot")?;
            joints[i] = id;
            active += 1;
            if !out.used.contains(&id) {
                out.used.push(id)
            }
        }
    }
    let sum = weights.iter().sum::<f64>();
    let err = (sum - 1.).abs();
    // Normalize a positive partial sum after the source reduced the influences.
    check(sum > 0. && sum <= 1.0001, "weight sum")?;
    out.max_error = out.max_error.max(err);
    out.blended += usize::from(active > 1);
    out.vertices.push(Vertex {
        attributes,
        joints,
        weights: weights.map(|w| w / sum),
    });
    Ok(())
}
#[test]
fn weight_sum_and_sentinel() {
    let mut b = [0; 52];
    b[32..36].copy_from_slice(&[1, 0, 255, 255]);
    b[36..40].copy_from_slice(&0.25f32.to_le_bytes());
    b[40..44].copy_from_slice(&0.75f32.to_le_bytes());
    let read = |b: &[u8]| {
        let mut o = Level {
            sections: vec![],
            indices: vec![],
            vertices: vec![],
            used: vec![],
            max_error: 0.,
            blended: 0,
        };
        vertex(
            &mut Cursor {
                r: Reader::new(b),
                end: b.len(),
                names: &[],
            },
            &[5, 9],
            &mut o,
        )?;
        Ok::<_, &str>(o.used)
    };
    assert_eq!(read(&b).unwrap(), [9, 5]);
    b[32] = 255;
    assert!(read(&b).is_err());
    b[32] = 1;
    b[36..40].copy_from_slice(&0.4f32.to_le_bytes());
    assert!(read(&b).is_err());
    b[36..40].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(read(&b).is_err());
}

fn rigid(r: &mut Cursor, bones: usize) -> Result<Level> {
    r.count(0)?;
    let mut total = 0;
    let mut sections = vec![];
    let mut bindings = vec![];
    for _ in 0..r.count(256)? {
        let slot = r.word()?;
        r.skip(8)?;
        let bone = r.word()?;
        check(bone < bones, "rigid bone")?;
        bindings.push(bone);
        r.skip(2)?;
        let first = r.word()?;
        check(first == total, "rigid range")?;
        let n = r.word()?;
        total += n;
        sections.push((slot, n));
        r.count(0)?;
    }
    r.count(0)?;
    r.skip(4)?;
    let mut indices = r.list(1_000_000, |r| r.word())?;

    check(total > 0, "no drawable faces")?;
    // Only ranges addressed by FirstFace/NumFaces are drawn.
    check(
        indices.len() >= 3 * total && indices.len() % 3 == 0,
        "rigid indices",
    )?;
    indices.truncate(3 * total);
    r.skip(16)?;
    let mut vertices = r.list(65536, |r| {
        Ok(Vertex {
            attributes: attributes(r)?,
            joints: [0; 4],
            weights: [1., 0., 0., 0.],
        })
    })?;
    check(indices.iter().all(|&i| i < vertices.len()), "rigid bounds")?;
    let mut owners = vec![None; vertices.len()];

    let mut cursor = 0;
    for ((_, count), &bone) in sections.iter().zip(&bindings) {
        let end = cursor + 3 * count;
        for &id in &indices[cursor..end] {
            check(
                owners[id].replace(bone).is_none_or(|old| old == bone),
                "conflicting rigid bones",
            )?;
            vertices[id].joints[0] = bone;
        }
        cursor = end;
    }
    // Back-to-back triangles sharing vertices cancel when averaged.
    // Split their corners only when all source normals are zero.
    if vertices.iter().all(|v| v.attributes[3..6] == [0.; 3])
        && indices.chunks_exact(6).remainder().is_empty()
        && indices
            .chunks_exact(6)
            .all(|p| p[0] == p[3] && p[1] == p[5] && p[2] == p[4])
    {
        check(indices.len() <= 65536, "too many rigid corners")?;
        let mut split = Vec::with_capacity(indices.len());
        for tri in indices.chunks_exact(3) {
            let a = &vertices[tri[0]].attributes;
            let delta = |i: usize| -> [f64; 3] {
                std::array::from_fn(|k| vertices[tri[i]].attributes[k] - a[k])
            };
            let [x, y, z] = delta(1);
            let [u, v, w] = delta(2);
            let normal = [y * w - z * v, z * u - x * w, x * v - y * u];
            check(norm(&normal) > 0., "degenerate rigid face")?;
            for &id in tri {
                let old = &vertices[id];
                let mut attributes = old.attributes;
                attributes[3..6].copy_from_slice(&normal);
                split.push(Vertex {
                    attributes,
                    joints: old.joints,
                    weights: old.weights,
                });
            }
        }
        vertices = split;
        indices = (0..vertices.len()).collect();
    }
    bindings.sort_unstable();
    bindings.dedup();
    for width in [8, 10, 8, 12] {
        let end = r.int()? as usize;
        r.array(width)?;
        check(end == r.pos(), "lazy array end")?;
    }
    r.skip(28)?;
    r.count(0)?;
    Ok(Level {
        sections,
        vertices,
        indices,
        blended: 0,
        max_error: 0.,
        used: bindings,
    })
}

/// UE2 lazy arrays when the optional Lineage hardware stream is empty.
fn original_level(
    [influences, wedges, faces, points]: [&[u8]; 4],
    packed: &[u8],
    bones: usize,
) -> Result<Level> {
    let word = |v: &[u8]| u16::from_le_bytes([v[0], v[1]]) as usize;
    let float = |v: &[u8]| f32::from_le_bytes(v[..4].try_into().unwrap()) as f64;
    let n = points.len() / 12;
    check(
        n > 0 && n <= 65536 && wedges.len() / 10 <= 65536 && !faces.is_empty(),
        "missing original arrays",
    )?;
    let mut weights = vec![Vec::new(); n];
    for v in influences.chunks_exact(8) {
        let (w, i, b) = (float(v), word(&v[4..]), word(&v[6..]));
        check(
            i < n && b < bones && (0.0..=1.0).contains(&w),
            "invalid original influence",
        )?;
        if w > 0. {
            weights[i].push((b, w));
        }
    }
    let mut out = Level {
        vertices: vec![],
        indices: vec![],
        sections: vec![],
        used: vec![],
        blended: 0,
        max_error: 0.,
    };
    for list in &mut weights {
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    for v in wedges.chunks_exact(10) {
        let i = word(v);
        check(i < n, "invalid original point")?;
        let p = &points[i * 12..][..12];
        let mut attributes = [
            float(p),
            float(&p[4..]),
            float(&p[8..]),
            0.,
            0.,
            0.,
            float(&v[2..]),
            float(&v[6..]),
        ];
        check(
            attributes.iter().all(|x| x.is_finite()),
            "nonfinite original vertex",
        )?;
        if let Some(q) = packed.get(i * 16..i * 16 + 16).filter(|q| &q[..12] == p) {
            let bits = u32::from_le_bytes(q[12..].try_into().unwrap());
            for k in 0..3 {
                attributes[k + 3] = ((bits >> (10 * k)) & 1023) as f64 - 512.;
            }
        }

        let mut joints = [0; 4];
        let mut ws = [0.; 4];
        for (k, &(bone, w)) in weights[i].iter().take(4).enumerate() {
            joints[k] = bone;
            ws[k] = w;
            if !out.used.contains(&bone) {
                out.used.push(bone);
            }
        }
        let sum = ws.iter().sum::<f64>();
        check(sum > 0., "missing original weight")?;
        out.max_error = out.max_error.max((1. - sum).abs());
        out.blended += usize::from(ws[1] > 0.);
        out.vertices.push(Vertex {
            attributes,
            joints,
            weights: ws.map(|w| w / sum),
        });
    }
    for f in faces.chunks_exact(8) {
        let slot = word(&f[6..]);
        if out.sections.last().is_none_or(|s| s.0 != slot) {
            out.sections.push((slot, 0))
        }
        out.sections.last_mut().unwrap().1 += 1;
        for k in 0..3 {
            let i = word(&f[k * 2..]);
            check(i < out.vertices.len(), "invalid original wedge")?;
            out.indices.push(i);
        }
    }
    Ok(out)
}

#[test]
fn original_weights_and_invalid_faces() {
    let mut influences = vec![];
    for (b, w) in [0.1f32, 0.1, 0.2, 0.3, 0.3].into_iter().enumerate() {
        influences.extend(w.to_le_bytes());
        influences.extend([0, 0, b as u8, 0]);
    }
    let mut f = [0u8; 8];
    f[6] = 7;
    let decode = |faces: &[u8]| original_level([&influences, &[0; 10], faces, &[0; 12]], &[], 5);
    let level = decode(&f).unwrap();
    assert_eq!(level.sections, [(7, 1)]);
    assert!((level.vertices[0].weights.iter().sum::<f64>() - 1.).abs() < 1e-6);
    assert_eq!(level.vertices[0].joints, [3, 4, 2, 0]);
    f[0] = 1;
    assert!(decode(&f).is_err());
}

// A point may be reused with different UVs. Joint and cache offsets are in
// six-word units. The upper nibble holds reuse and influence count minus one.
fn command_level(
    commands: &[u8],
    packed: &[u8],
    bones: usize,
    n: usize,
    indices: Vec<usize>,
    sections: Vec<(usize, usize)>,
) -> Result<Level> {
    let mut words = commands
        .chunks_exact(4)
        .map(|v| u32::from_le_bytes(v.try_into().unwrap()));
    let mut next = || words.next().ok_or("short skin stream");
    let mut points = packed.chunks_exact(16);
    let mut saved = Vec::<usize>::new();
    let mut out = Level {
        indices,
        sections,
        vertices: Vec::with_capacity(n),
        used: vec![],
        blended: 0,
        max_error: 0.,
    };
    for _ in 0..n {
        let first = next()?;
        let tag = first >> 28;
        let mut v = if tag == 15 {
            let offset = (first & 0x0fffffff) as usize;
            check(offset % 6 == 0, "unaligned skin reference")?;
            let prev = &out.vertices[*saved.get(offset / 6).ok_or("missing skin reference")?];
            Vertex {
                attributes: prev.attributes,
                joints: prev.joints,
                weights: prev.weights,
            }
        } else {
            let point = points.next().ok_or("missing skin point")?;
            let mut attributes = [0.; 8];
            let bits = u32::from_le_bytes(point[12..].try_into().unwrap());
            for k in 0..3 {
                attributes[k] =
                    f32::from_le_bytes(point[4 * k..4 * k + 4].try_into().unwrap()) as f64;
                attributes[k + 3] = ((bits >> (10 * k)) & 1023) as f64 - 512.;
            }
            if tag & 8 != 0 {
                saved.push(out.vertices.len());
            }
            let mut weights = [0.; 4];
            let mut joints = [0; 4];
            check(tag & 7 < 4, "too many skin influences")?;
            for j in 0..=(tag & 7) as usize {
                let word = if j == 0 { first } else { next()? };
                let offset = (word & 4095) as usize;
                check(offset % 6 == 0 && offset / 6 < bones, "invalid skin joint")?;
                joints[j] = offset / 6;
                weights[j] = ((word >> 12) & 65535) as f64;
                if !out.used.contains(&joints[j]) {
                    out.used.push(joints[j]);
                }
            }
            let sum = weights.iter().sum::<f64>();
            check(sum > 0. && sum <= 65535. * 1.0001, "invalid packed weights")?;
            out.max_error = out.max_error.max((1. - sum / 65535.).abs());
            Vertex {
                attributes,
                joints,
                weights: weights.map(|w| w / sum),
            }
        };

        v.attributes[6] = f32::from_bits(next()?) as f64;
        v.attributes[7] = f32::from_bits(next()?) as f64;
        check(
            v.attributes.iter().all(|v| v.is_finite()),
            "nonfinite skin point",
        )?;
        out.blended += usize::from(v.weights[1] > 0.);
        out.vertices.push(v);
    }
    check(
        next()? == u32::MAX && words.next().is_none() && points.next().is_none(),
        "invalid skin terminator",
    )?;
    Ok(out)
}

#[test]
fn packed_seam_keeps_weights_and_changes_uv() {
    let mut point = [0u8; 16];
    point[12..].copy_from_slice(&0x200803ffu32.to_le_bytes());
    let run = |reference: u32| {
        let words = [
            0x97fff006,
            0x07fff00c,
            0,
            0,
            reference,
            1f32.to_bits(),
            0,
            u32::MAX,
        ];
        let stream = words
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        command_level(&stream, &point, 3, 2, vec![], vec![])
    };
    let l = run(0xf0000000).unwrap();
    assert_eq!(l.vertices[1].joints, [1, 2, 0, 0]);
    assert_eq!(l.vertices[1].weights, [0.5, 0.5, 0., 0.]);
    assert_eq!(l.vertices[0].attributes[6], 0.);
    assert_eq!(l.vertices[1].attributes[6], 1.);
    assert!(run(0xf0000006).is_err());
    assert!(run(0xf0000001).is_err());
}
