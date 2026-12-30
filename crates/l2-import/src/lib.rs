//! UE2 Static Mesh import adapted from l2-bevy l2-ue2 and l2-mesh (MIT, 7d650779).
mod geometry;
pub mod glb;
mod normals;
pub mod package;
mod uv1;

pub struct Source<'a> {
    inner: package::mesh::Source<'a>,
    bytes: &'a [u8],
    file: &'a str,
    stem: &'a str,
    pub hash: String,
}

impl<'a> Source<'a> {
    pub fn new(file: &'a str, bytes: &'a [u8]) -> Result<Self, &'static str> {
        let stem = std::path::Path::new(file)
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("package name")?;
        Ok(Self {
            inner: package::mesh::Source::new(bytes, stem)?,
            bytes,
            file,
            stem,
            hash: blake3::hash(bytes).to_hex().to_string(),
        })
    }
    pub fn package_file(&self) -> &str {
        self.file
    }
    pub fn object_path(&self, id: i32) -> Result<String, &'static str> {
        self.inner.table().path(self.stem, id)
    }
    pub fn skeletal_ids(&self) -> impl Iterator<Item = i32> + '_ {
        let table = self.inner.table();
        table.exports.iter().enumerate().filter_map(move |(i, e)| {
            (table.path(self.stem, e.class).ok()?.as_str() == "Engine.SkeletalMesh")
                .then_some(i as i32 + 1)
        })
    }
    pub fn skeletal(&self, id: i32) -> Result<package::skeletal::Part, &'static str> {
        package::skeletal::decode(
            self.inner.table(),
            self.bytes,
            (id as usize).wrapping_sub(1),
        )
    }
    pub fn vertex_mesh(
        &self,
        id: i32,
    ) -> Result<package::skeletal::vertex::VertexMesh, &'static str> {
        package::skeletal::vertex::decode(
            self.inner.table(),
            self.bytes,
            (id as usize).wrapping_sub(1),
        )
    }
    pub fn properties(&self, id: i32) -> Result<package::mesh::Properties, &'static str> {
        self.inner.properties(id)
    }
    pub fn meshes(&self) -> impl Iterator<Item = (i32, String)> + '_ {
        let table = &self.inner.table;
        table.exports.iter().enumerate().filter_map(move |(i, e)| {
            let id = i as i32 + 1;
            (table.path(self.stem, e.class).ok()?.as_str() == "Engine.StaticMesh")
                .then(|| (id, table.path(self.stem, id).unwrap_or_default()))
        })
    }
    pub fn convert(&self, id: i32) -> Result<Vec<u8>, &'static str> {
        self.convert_bound(id, &Default::default())
    }
    pub fn convert_bound(
        &self,
        id: i32,
        bindings: &std::collections::BTreeMap<usize, String>,
    ) -> Result<Vec<u8>, &'static str> {
        self.convert_resource(id, bindings).map(|(glb, _)| glb)
    }
    pub fn convert_resource(
        &self,
        id: i32,
        bindings: &std::collections::BTreeMap<usize, String>,
    ) -> Result<(Vec<u8>, Vec<[[f32; 3]; 3]>), &'static str> {
        let mesh = self.inner.mesh(id)?;
        let g = geometry::decode(
            &mesh,
            mesh.native.as_ptr() as usize - self.bytes.as_ptr() as usize,
        )?;
        let hull = if g.model_ref == 0 {
            Vec::new()
        } else {
            self.inner.hull(g.model_ref)?
        };
        Ok((
            glb::encode(self.file, &self.hash, id, &mesh, g, bindings)?,
            hull,
        ))
    }
}

#[test]
#[ignore = "L2_TEST_USX points at a readable static mesh package"]
fn audit_package() {
    let path = std::path::PathBuf::from(std::env::var_os("L2_TEST_USX").unwrap());
    let bytes = std::fs::read(&path).unwrap();
    let source = Source::new(path.file_name().unwrap().to_str().unwrap(), &bytes).unwrap();
    let mut textures = 0;
    let mut invalid = 0;
    for (idx, e) in source.inner.table().exports.iter().enumerate() {
        let p = source.inner.table();
        if p.path(source.stem, e.class).as_deref() == Ok("Engine.Texture") {
            if package::texture::decode_from(p, &bytes, source.stem, idx as i32 + 1).is_ok() {
                textures += 1
            } else {
                invalid += 1
            }
        }
    }
    println!("textures={textures} invalid={invalid}");
    let mut failures = std::collections::BTreeMap::new();
    let mut passed = 0;
    for (id, name) in source.meshes() {
        match source.convert(id) {
            Ok(data) => {
                if passed < 3 {
                    println!("{id} {name} {} bytes", data.len())
                }
                passed += 1
            }
            Err(reason) => *failures.entry(reason).or_insert(0usize) += 1,
        }
    }
    println!("Validated {passed}, rejected {failures:?}");
    assert!(passed > 0 && failures.is_empty() && invalid == 0);
}

/// Immutable preview source. The package table and hash always belong to the same bytes.
pub struct Snapshot {
    data: Vec<u8>,
    file: String,
    stem: String,
    hash: String,
    table: std::sync::Arc<package::Package>,
}
impl Snapshot {
    pub fn new(file: &str, data: Vec<u8>) -> Result<Self, &'static str> {
        let source = Source::new(file, &data)?;
        let stem = source.stem.to_owned();
        let hash = source.hash;
        let table = source.inner.table;
        Ok(Self {
            data,
            file: file.to_owned(),
            stem,
            hash,
            table,
        })
    }
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
    pub fn source(&self) -> Source<'_> {
        Source {
            bytes: &self.data,
            file: &self.file,
            stem: &self.stem,
            hash: self.hash.clone(),
            inner: package::mesh::Source::indexed(&self.data, &self.stem, self.table.clone()),
        }
    }
}
