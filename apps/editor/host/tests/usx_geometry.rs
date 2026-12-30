//! Independent comparison of USX streams with the accessors a glTF reader consumes.
use l2_import::{
    Source,
    package::{Reader, mesh},
};
use serde_json::Value;

fn number(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}
fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
fn xyz(b: &[u8]) -> [f64; 3] {
    std::array::from_fn(|k| f32::from_bits(word(&b[k * 4..])) as f64)
}

fn verify(native: &[u8], glb: &[u8]) -> (usize, usize, usize) {
    let json_len = word(&glb[12..]) as usize;
    let doc: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
    let bin = &glb[28 + json_len..];
    let data = |idx: &Value, width: usize| {
        let a = &doc["accessors"][number(idx)];
        let v = &doc["bufferViews"][number(&a["bufferView"])];
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize
            + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        &bin[start..start + width * number(&a["count"])]
    };
    let primitives = doc["meshes"][0]["primitives"].as_array().unwrap();
    let attrs = &primitives[0]["attributes"];
    let pos = data(&attrs["POSITION"], 12);
    let normal = data(&attrs["NORMAL"], 12);
    let mut r = Reader::new(native);
    r.take(41).unwrap();
    let sections = r.compact().unwrap() as usize;
    let headers = r.take(sections * 14).unwrap();
    r.take(25).unwrap();
    let n = r.compact().unwrap() as usize;
    let stream = r.take(n * 24).unwrap();
    assert_eq!(pos.len(), n * 12);
    assert_eq!(normal.len(), n * 12);
    let mut corrected = 0;
    for (i, vertex) in stream.chunks_exact(24).enumerate() {
        let [x, y, z] = xyz(vertex);
        assert_eq!(
            xyz(&pos[i * 12..]),
            [x, z, y].map(|v| (v / 100.) as f32 as f64)
        );
        let [x, y, z] = xyz(&vertex[12..]);
        let length = (x * x + y * y + z * z).sqrt();
        let output = xyz(&normal[i * 12..]);
        assert!((output.iter().map(|v| v * v).sum::<f64>() - 1.).abs() < 1e-5);
        if length >= 0.01 {
            assert!(
                output
                    .into_iter()
                    .zip([x, z, y])
                    .all(|(a, b)| (a - b / length).abs() < 1e-6)
            );
        } else {
            corrected += 1;
        }
    }

    r.take(4).unwrap();
    for _ in 0..2 {
        let colors = r.compact().unwrap() as usize;
        r.take(colors * 4 + 4).unwrap();
    }
    let channels = r.compact().unwrap();
    for channel in 0..channels {
        let size = r.compact().unwrap() as usize;
        let uv = r.take(size * 8).unwrap();
        if size == n {
            assert!(
                data(&attrs[format!("TEXCOORD_{channel}")], 8) == uv,
                "UV mismatch"
            );
        }
        r.take(8).unwrap();
    }
    let count = r.compact().unwrap() as usize;
    let indices = r.take(count * 2).unwrap();
    let mut offset = 0;
    for primitive in primitives {
        assert_eq!(&primitive["attributes"], attrs);
        let slot = number(&primitive["extras"]["sourceSlot"]);
        let head = &headers[slot * 14..];
        let faces = u16::from_le_bytes(head[12..14].try_into().unwrap()) as usize;
        let output = data(&primitive["indices"], 2);
        assert_eq!(output.len(), faces * 6);
        assert_eq!(
            offset,
            2 * u16::from_le_bytes(head[4..6].try_into().unwrap()) as usize
        );
        assert!(output == &indices[offset..offset + output.len()]);
        offset += output.len();
    }
    assert_eq!(offset, indices.len());
    (n, count / 3, corrected)
}

#[test]
#[ignore = "set L2_AUDIT_USX to readable package paths"]
fn source_geometry() {
    let mut totals = (0, 0, 0, 0);
    for path in std::env::split_paths(&std::env::var_os("L2_AUDIT_USX").unwrap()) {
        let bytes = std::fs::read(&path).unwrap();
        let source = Source::new(path.file_name().unwrap().to_str().unwrap(), &bytes).unwrap();
        let raw = mesh::Source::new(&bytes, path.file_stem().unwrap().to_str().unwrap()).unwrap();
        let before = totals.0;
        for (id, _) in source.meshes() {
            let (n, t, c) = verify(raw.mesh(id).unwrap().native, &source.convert(id).unwrap());
            totals = (totals.0 + 1, totals.1 + n, totals.2 + t, totals.3 + c);
        }
        assert!(totals.0 > before);
    }
    println!("meshes vertices triangles exceptional_normals {totals:?}");
}
