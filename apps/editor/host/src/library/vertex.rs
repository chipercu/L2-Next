//! VertMesh keeps its shared point stream in mesh extras. Other GLB readers see the base pose.
use super::{invalid, skin::Binary};
use l2_motion::vertex::{VertexAnimation, VertexClip};
use serde_json::{Value, json};

pub(crate) fn convert(src: &l2_import::Source<'_>, id: i32) -> std::io::Result<(Vec<u8>, Value)> {
    build(src, id).map_err(|e| invalid(e.to_string()))
}
fn build(
    src: &l2_import::Source<'_>,
    id: i32,
) -> Result<(Vec<u8>, Value), Box<dyn std::error::Error>> {
    let m = src.vertex_mesh(id)?;
    let a = VertexAnimation {
        points: m.points,
        positions: m.positions,
        normals: m.normals,
        wedges: m.wedges.iter().map(|w| w.0).collect(),
        clips: m
            .clips
            .into_iter()
            .map(|c| VertexClip {
                name: c.name,
                start: c.start as usize,
                frames: c.frames as usize,
                rate: c.rate as f32,
                events: c.events,
            })
            .collect(),
    };
    if !a.valid() {
        return Err("invalid VertMesh animation".into());
    }
    let mut b = Binary::new();
    let pos = b.floats(a.wedges.iter().map(|&i| a.position(i).map(f64::from)), true)?;
    let normal = b.floats(a.wedges.iter().map(|&i| a.normal(i).map(f64::from)), false)?;
    let uv = b.floats(m.wedges.iter().map(|w| w.1), false)?;
    let mut parts = vec![];
    let mut sections = vec![];
    let mut triangles = 0;
    for (&slot, faces) in &m.sections {
        let indices = b.shorts(faces.iter().flat_map(|&[a, b, c]| [[a], [c], [b]]))?;
        triangles += faces.len();
        parts.push(json!({"extras":{"sourceSlot":slot},"indices":indices,"attributes":{"POSITION":pos,"NORMAL":normal,"TEXCOORD_0":uv}}));
        let material = m.materials[slot].and_then(|reference| {
            src.object_path(reference)
                .ok()
                .map(|path| json!({"ref":reference,"path":path}))
        });
        sections.push(json!({"slot":slot,"material":material}));
    }
    let info = json!({"vertexFrames":a.frames(),"vertices":m.wedges.len(),"triangles":triangles,
 "sections":parts.len(),"slot_numbers":m.sections.keys().collect::<Vec<_>>(),"warnings":[],
 "materials":[],"issue":"","slots":vec![Value::Null;parts.len()]});
    b.doc["nodes"] = json!([{"mesh":0}]);
    b.doc["scene"] = json!(0);
    b.doc["scenes"] = json!([{"nodes":[0]}]);
    b.doc["meshes"] = json!([{"primitives":parts,"extras":{"source":{"file":src.package_file()},"sections":sections,"vertexAnimation":a}}]);
    Ok((b.finish()?, info))
}

#[test]
#[ignore = "Requires L2_SOURCE_ROOT pointing to Eternity Salvation"]
fn salvation_vertex_roundtrip() {
    use super::{Batch, Library};
    let client =
        std::path::PathBuf::from(std::env::var_os("L2_SOURCE_ROOT").unwrap()).join("Animations");
    for (file, expected) in [
        ("BG_EffectMeshes.ukx", 22),
        ("LineageEffectMeshes.ukx", 135),
        ("LineageEffectMeshes2.ukx", 41),
        ("weapon_effectmesh.ukx", 2),
    ] {
        let bytes = std::fs::read(client.join(file)).unwrap();
        let table = l2_import::package::parse(&bytes).unwrap();
        let src = l2_import::Source::new(file, &bytes).unwrap();
        let root = std::env::temp_dir().join(format!("l2-vert-{}-{}", std::process::id(), file));
        std::fs::create_dir(&root).unwrap();
        let dir = root.canonicalize().unwrap();
        let mut lib = Library::open(&dir).unwrap();
        let mut count = 0;
        let mut key = String::new();
        for pass in 0..2 {
            let mut batch = Batch::new(&dir).unwrap();
            for (index, e) in table.exports.iter().enumerate() {
                if table.path("", e.class).unwrap() != "Engine.VertMesh" {
                    continue;
                }
                let id = index as i32 + 1;
                let name = src.object_path(id).unwrap();
                let (data, info) = convert(&src, id).unwrap_or_else(|e| panic!("{name}: {e}"));
                let mut doc = super::material::mesh_json(&data).unwrap();
                let a: VertexAnimation =
                    serde_json::from_value(doc["meshes"][0]["extras"]["vertexAnimation"].take())
                        .unwrap();
                assert!(a.valid() && a.frame(100.) < a.frames());
                assert_eq!(a.frames(), info["vertexFrames"].as_u64().unwrap() as usize);
                batch.vertex(file, &name, data).unwrap();
                if pass == 0 {
                    count += 1
                }
            }
            let result = batch
                .finish(&mut lib, json!({"lodMode":"auto"}), &key, &mut |_| Ok(()))
                .unwrap();
            let result: Value = serde_json::from_slice(&result).unwrap();
            key = result["digest"].as_str().unwrap().into();
            if pass == 0 {
                assert_eq!(count, expected)
            }
        }
        let lib = Library::open(&dir).unwrap();
        let catalog: Value = serde_json::from_slice(&lib.test_catalog()).unwrap();
        assert_eq!(catalog["models"].as_array().unwrap().len(), expected);
        println!("{file}: {count} vertex meshes");
        std::fs::remove_dir_all(root).unwrap();
    }
}
