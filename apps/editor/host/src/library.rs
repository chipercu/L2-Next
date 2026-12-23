//! Local, read-only snapshot of the first small editor library.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const MODEL_LIMIT: usize = 16 * 1024 * 1024;
const TOTAL_LIMIT: usize = 64 * 1024 * 1024;
const MANIFEST: &str = "project.json";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Project {
    version: u32,
    root_maps: Vec<String>,
    assets: Vec<Asset>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    id: String,
    kind: String,
    name: String,
    path: String,
    source: String,
    imported_blake3: String,
}

#[derive(Serialize)]
struct Model {
    id: String,
    name: String,
    path: String,
    bytes: usize,
    vertices: usize,
    triangles: usize,
    sections: usize,
    modified: bool,
}

pub struct Library {
    pub catalog: Vec<u8>,
    files: BTreeMap<String, Vec<u8>>,
}

fn read_limited(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Expected a regular file"));
    }
    file.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("Preview size limit exceeded"));
    }
    Ok(bytes)
}

fn local(root: &Path, name: &str) -> io::Result<PathBuf> {
    if name.contains(['\\', ':'])
        || name
            .split('/')
            .any(|c| c.is_empty() || c == "." || c == "..")
    {
        return Err(invalid("Invalid relative path"));
    }
    let mut file = root.to_owned();
    for part in Path::new(name).components() {
        let Component::Normal(part) = part else {
            return Err(invalid("Invalid component"));
        };
        file.push(part);
        let meta = fs::symlink_metadata(&file)?;
        if meta.is_symlink() || file.canonicalize()? != file {
            return Err(invalid("Links are not permitted in the library"));
        }
    }
    Ok(file)
}

fn geometry(data: &[u8]) -> io::Result<(usize, usize, usize)> {
    let glb = gltf::Gltf::from_slice(data).map_err(|e| invalid(format!("Invalid GLB: {e}")))?;
    let bin = glb
        .blob
        .as_deref()
        .ok_or_else(|| invalid("Missing GLB binary chunk"))?;
    if glb.buffers().len() != 1
        || glb
            .buffers()
            .any(|b| !matches!(b.source(), gltf::buffer::Source::Bin) || b.length() > bin.len())
        || glb.images().len() != 0
        || glb.skins().len() != 0
        || glb.animations().len() != 0
        || glb.nodes().len() != 1
        || glb.meshes().len() != 1
    {
        return Err(invalid(
            "Expected one static mesh without images or external buffers",
        ));
    }
    let node = glb.nodes().next().unwrap();
    if node.mesh().is_none()
        || node.transform().decomposed() != ([0.; 3], [0., 0., 0., 1.], [1.; 3])
    {
        return Err(invalid("Expected a single untransformed mesh node"));
    }
    let mesh = glb.meshes().next().unwrap();
    let mut vertices = BTreeMap::new();
    let mut triangles = 0;
    for primitive in mesh.primitives() {
        if primitive.mode() != gltf::mesh::Mode::Triangles || primitive.morph_targets().len() != 0 {
            return Err(invalid("Only static triangles can be previewed"));
        }
        let reader = primitive.reader(|_| Some(bin));
        let positions = reader
            .read_positions()
            .ok_or_else(|| invalid("Missing positions"))?;
        let count = positions.len();
        if count == 0 || positions.flatten().any(|x| !x.is_finite()) {
            return Err(invalid("Invalid vertex positions"));
        }
        let normals = reader
            .read_normals()
            .ok_or_else(|| invalid("Missing normals"))?;
        let uv = reader
            .read_tex_coords(0)
            .ok_or_else(|| invalid("Missing UV0"))?
            .into_f32();
        if normals.len() != count
            || uv.len() != count
            || normals.flatten().any(|x| !x.is_finite())
            || uv.flatten().any(|x| !x.is_finite())
        {
            return Err(invalid("Invalid normals or UVs"));
        }
        let pos = primitive.get(&gltf::Semantic::Positions).unwrap();
        vertices.insert(pos.index(), count);
        let indices = reader
            .read_indices()
            .ok_or_else(|| invalid("Missing indices"))?
            .into_u32();
        let n = indices.len();
        if n == 0 || n % 3 != 0 || indices.into_iter().any(|i| i as usize >= count) {
            return Err(invalid("Invalid triangle indices"));
        }
        triangles += n / 3;
    }
    if triangles == 0 {
        return Err(invalid("Empty mesh"));
    }
    Ok((vertices.values().sum(), triangles, mesh.primitives().len()))
}

impl Library {
    pub fn open(root: &Path) -> io::Result<Self> {
        let project = if root.join(MANIFEST).try_exists()? {
            let bytes = read_limited(&local(root, MANIFEST)?, 1024 * 1024)?;
            serde_json::from_slice(&bytes).map_err(|e| invalid(format!("project.json: {e}")))?
        } else {
            Project {
                version: 1,
                root_maps: vec![],
                assets: vec![],
            }
        };
        if project.version != 1 || !project.root_maps.is_empty() {
            return Err(invalid("Expected project v1 without maps"));
        }
        let mut files = BTreeMap::new();
        let mut models = Vec::new();
        let mut remaining = TOTAL_LIMIT;
        for asset in project.assets {
            if asset.kind != "model"
                || asset.id.is_empty()
                || asset.id.len() > 64
                || !asset
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                || asset.name.trim().is_empty()
                || !asset.path.starts_with("models/")
                || !asset.path.ends_with(".glb")
            {
                return Err(invalid(format!("Invalid model: {}", asset.id)));
            }
            let path =
                local(root, &asset.path).map_err(|e| invalid(format!("{}: {e}", asset.path)))?;
            let bytes = read_limited(&path, remaining.min(MODEL_LIMIT))?;
            let (vertices, triangles, sections) =
                geometry(&bytes).map_err(|e| invalid(format!("{}: {e}", asset.path)))?;
            remaining -= bytes.len();
            let url = format!("/assets/library/{}.glb", asset.id);
            models.push(Model {
                id: asset.id,
                name: asset.name,
                path: asset.path,
                bytes: bytes.len(),
                vertices,
                triangles,
                sections,
                modified: blake3::hash(&bytes).to_hex().as_str() != asset.imported_blake3,
            });
            if files.insert(url, bytes).is_some() {
                return Err(invalid("Duplicate AssetId"));
            }
        }
        Ok(Self {
            catalog: serde_json::to_vec(&serde_json::json!({"version":1,"models":models}))?,
            files,
        })
    }

    pub fn count(&self) -> usize {
        self.files.len()
    }

    pub fn response(&self, url: &str) -> Option<(&[u8], &'static str)> {
        if url == "/api/v1/library" {
            return Some((&self.catalog, "application/json; charset=utf-8"));
        }
        self.files
            .get(url)
            .map(|data| (data.as_slice(), "model/gltf-binary"))
    }
}

// Explicit one-time bootstrap. Never run during discovery or web startup.
pub fn init(root: &Path, inputs: &[PathBuf]) -> io::Result<()> {
    if inputs.is_empty()
        || fs::read_dir(root)?.any(|entry| entry.map_or(true, |e| e.file_name() != ".gitkeep"))
    {
        return Err(invalid("Provide GLB files and an empty content directory"));
    }
    let mut project = Project {
        version: 1,
        root_maps: vec![],
        assets: vec![],
    };
    let mut models = Vec::new();
    let mut remaining = TOTAL_LIMIT;
    for (index, source) in inputs.iter().enumerate() {
        let data = read_limited(source, remaining.min(MODEL_LIMIT))?;
        geometry(&data).map_err(|e| invalid(format!("{}: {e}", source.display())))?;
        remaining -= data.len();
        let id = format!("sample-{:03}", index + 1);
        let name = source
            .file_stem()
            .and_then(|n| n.to_str())
            .ok_or_else(|| invalid("Invalid model name"))?;
        project.assets.push(Asset {
            path: format!("models/examples/{id}.glb"),
            id,
            kind: "model".into(),
            name: name.into(),
            source: source.file_name().unwrap().to_string_lossy().into_owned(),
            imported_blake3: blake3::hash(&data).to_hex().to_string(),
        });
        models.push(data);
    }
    let manifest = serde_json::to_vec_pretty(&project)?;
    if manifest.len() > 1024 * 1024 {
        return Err(invalid("Manifest size limit exceeded"));
    }
    for folder in [
        "models",
        "models/examples",
        "textures",
        "materials",
        "prefabs",
        "maps",
        "actors",
        "animations",
    ] {
        fs::create_dir(root.join(folder))?;
    }
    for (asset, data) in project.assets.iter().zip(models) {
        fs::File::create_new(root.join(&asset.path))?.write_all(&data)?;
    }
    fs::File::create_new(root.join(MANIFEST))?.write_all(&manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle() -> Vec<u8> {
        let mut bin = Vec::new();
        for value in [
            0_f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1.,
            0., 0., 1.,
        ] {
            bin.extend(value.to_le_bytes());
        }
        bin.extend([0, 0, 1, 0, 2, 0, 0, 0]);
        let mut json=serde_json::to_vec(&serde_json::json!({
            "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2},"indices":3}]}],
            "buffers":[{"byteLength":bin.len()}],
            "bufferViews":[
                {"buffer":0,"byteOffset":0,"byteLength":36},
                {"buffer":0,"byteOffset":36,"byteLength":36},
                {"buffer":0,"byteOffset":72,"byteLength":24},
                {"buffer":0,"byteOffset":96,"byteLength":6}
            ],
            "accessors":[
                {"type":"VEC3","componentType":5126,"bufferView":0,"count":3,"min":[0,0,0],"max":[1,1,0]},
                {"type":"VEC3","componentType":5126,"bufferView":1,"count":3},
                {"type":"VEC2","componentType":5126,"bufferView":2,"count":3},
                {"type":"SCALAR","componentType":5123,"bufferView":3,"count":3}
            ]
        })).unwrap();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let mut out = b"glTF".to_vec();
        out.extend(2_u32.to_le_bytes());
        out.extend(((28 + json.len() + bin.len()) as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(json);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(bin);
        out
    }

    #[test]
    fn verifies_triangle_bounds() {
        let mut bytes = triangle();
        assert_eq!(geometry(&bytes).unwrap(), (3, 1, 1));
        let n = bytes.len();
        bytes[n - 4] = 3;
        assert!(geometry(&bytes).is_err());
        assert!(geometry(&bytes[..32]).is_err());
    }

    #[test]
    fn bootstrap_is_explicit_and_serves_only_the_manifest_snapshot() {
        let dir = std::env::temp_dir().join(format!(
            "next-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("content")).unwrap();
        let root = crate::content_root(&dir).unwrap();
        let source = dir.join("test.glb");
        fs::write(&source, triangle()).unwrap();
        assert_eq!(Library::open(&root).unwrap().count(), 0);
        assert!(!root.join(MANIFEST).exists());
        for bad in [
            "../test.glb",
            "models/../../test.glb",
            "C:/test.glb",
            "models\\test.glb",
            "/test.glb",
        ] {
            assert!(local(&root, bad).is_err());
        }
        let inputs = [source];
        init(&root, &inputs).unwrap();
        let before = fs::read(root.join(MANIFEST)).unwrap();
        assert!(init(&root, &inputs).is_err());
        assert_eq!(before, fs::read(root.join(MANIFEST)).unwrap());
        let snapshot = Library::open(&root).unwrap();
        assert_eq!(snapshot.count(), 1);
        for path in [
            "/assets/library/../test.glb",
            "/assets/library/test.glb",
            "/content/project.json",
            "/assets/library/sample-001.glb?x",
        ] {
            assert!(snapshot.response(path).is_none());
        }
        let mut data: serde_json::Value = serde_json::from_slice(&before).unwrap();
        let row = data["assets"][0].clone();
        data["assets"].as_array_mut().unwrap().push(row);
        fs::write(root.join(MANIFEST), serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(Library::open(&root).is_err());
        fs::write(root.join(MANIFEST), before).unwrap();
        fs::write(root.join("models/examples/sample-001.glb"), b"damaged").unwrap();
        assert!(Library::open(&root).is_err());
        assert_eq!(
            snapshot
                .response("/assets/library/sample-001.glb")
                .unwrap()
                .0,
            triangle()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
