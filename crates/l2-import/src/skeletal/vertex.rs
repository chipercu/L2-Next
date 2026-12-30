//! Lineage II UE2 LodMesh v5 with packed positions and normals per frame.
use super::*;

pub struct VertexMesh {
    pub wedges: Vec<(usize, [f64; 2])>,
    pub sections: std::collections::BTreeMap<usize, Vec<[usize; 3]>>,
    pub materials: Vec<Option<i32>>,
    pub points: usize,
    pub positions: Vec<u32>,
    pub normals: Vec<u32>,
    pub clips: Vec<Clip>,
}

pub fn decode(pkg: &Package, data: &[u8], index: usize) -> Result<VertexMesh> {
    let e = pkg.exports.get(index).ok_or("vertex mesh export")?;
    check(
        pkg.path("", e.class)? == "Engine.VertMesh",
        "vertex mesh class",
    )?;
    check(
        (123..=132).contains(&(pkg.version & 65535)) && (37..=40).contains(&(pkg.version >> 16)),
        "unsupported VertMesh package version",
    )?;
    let body = actor::tags(Reader::new(actor::body(data, e)?), pkg, true, |_, _| Ok(()))?;
    read(&mut Cursor {
        r: Reader::new(body),
        names: &pkg.names,
        end: body.len(),
    })
}
fn read(r: &mut Cursor) -> Result<VertexMesh> {
    r.skip(41)?;
    check(r.int()? == 5, "VertMesh version")?;
    let points = r.int()? as usize;
    check((1..=65536).contains(&points), "VertMesh point count")?;
    let positions = r.list(500_000, |r| r.r.word())?;
    let textures = r.list(8192, |r| r.r.compact())?;
    let scale = r.vec::<3>()?;
    let origin = r.vec::<3>()?;
    let rotation = [r.int()?, r.int()?, r.int()?];
    check(
        scale == [1.; 3] && origin == [0.; 3] && rotation == [0; 3],
        "unsupported VertMesh transform",
    )?;
    r.array(2)?;
    let mut sections = std::collections::BTreeMap::<usize, Vec<[usize; 3]>>::new();
    for _ in 0..r.count(1_000_000)? {
        let face = [r.word()?, r.word()?, r.word()?];
        sections.entry(r.word()?).or_default().push(face);
    }
    check(!sections.is_empty(), "no drawable faces")?;
    r.array(2)?;
    let wedges = r.list(65536, |r| {
        let point = r.word()?;
        check(point < points, "VertMesh point index")?;
        Ok((point, r.vec()?))
    })?;
    let materials = r.list(8192, |r| {
        r.skip(4)?;
        Ok(textures
            .get(r.int()? as usize)
            .copied()
            .filter(|id| *id != 0))
    })?;
    for (&slot, faces) in &sections {
        check(
            slot < materials.len() && faces.iter().flatten().all(|&i| i < wedges.len()),
            "VertMesh face index",
        )?;
    }
    r.skip(28)?;
    r.r.compact()?;
    r.skip(60)?;
    r.array(32)?; // Cached render stream
    r.skip(4)?;
    r.array(4)?;
    r.array(4)?;
    let clips = r.list(8192, |r| motion::sequence(r, 0..0))?;
    let normals = r.list(500_000, |r| r.r.word())?;
    check(r.int()? as usize == points, "VertMesh point count mismatch")?;
    let frames = r.int()? as usize;
    check(
        (1..=4096).contains(&frames)
            && positions.len() == points * frames
            && normals.len() == positions.len(),
        "VertMesh frame data",
    )?;
    for clip in &clips {
        check(
            (clip.start as usize) < frames && clip.frames > 0 && clip.rate > 0.,
            "VertMesh clip range",
        )?;
    }
    for width in [25, 16] {
        check(r.count(4096)? == frames, "VertMesh frame bounds")?;
        r.skip(width * frames)?;
    }
    check(r.r.remaining() == 0, "VertMesh trailing data")?;
    Ok(VertexMesh {
        wedges,
        sections,
        materials,
        points,
        positions,
        normals,
        clips,
    })
}

#[test]
fn vertex_mesh_checks_indices_and_frame_extents() {
    // One triangle, two frames, no named clip or cached stream.
    let mut data = vec![0; 41];
    data.extend(5i32.to_le_bytes());
    data.extend(3i32.to_le_bytes());
    data.push(6);
    data.extend([0; 24]);
    data.extend([1, 0x81]); // material reference -1
    data.extend(1f32.to_le_bytes().repeat(3));
    data.extend([0; 24]);
    data.extend([0, 1]);
    let face = data.len();
    data.extend([0, 0, 1, 0, 2, 0, 0, 0]);
    data.extend([0, 3]);
    for i in 0..3 {
        data.push(i);
        data.extend([0; 9]);
    }
    data.push(1);
    data.extend([0; 8 + 28 + 1 + 60]);
    data.extend([0; 1 + 4 + 1 + 1 + 1]);
    data.push(6);
    data.extend([0; 24]);
    data.extend(3i32.to_le_bytes());
    let count = data.len();
    data.extend(2i32.to_le_bytes());
    data.push(2);
    data.extend([0; 50]);
    data.push(2);
    data.extend([0; 32]);
    let parse = |b: &[u8]| {
        read(&mut Cursor {
            r: Reader::new(b),
            names: &[],
            end: b.len(),
        })
    };
    let mesh = parse(&data).unwrap();
    assert_eq!(mesh.materials, [Some(-1)]);
    assert_eq!(mesh.sections[&0], [[0, 1, 2]]);
    for len in 0..data.len() {
        assert!(parse(&data[..len]).is_err())
    }
    data[count] = 3;
    assert_eq!(parse(&data).err(), Some("VertMesh frame data"));
    data[count] = 2;
    data[face] = 3;
    assert_eq!(parse(&data).err(), Some("VertMesh face index"));
}
