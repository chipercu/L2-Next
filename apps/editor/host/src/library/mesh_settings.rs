use super::*;
use serde_json::Value;
#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sockets: Vec<Socket>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skeletal_lods: Vec<String>,
    pub original: [Option<String>; 2],
    pub flags: BTreeMap<String, bool>,
    #[serde(default)]
    pub overrides: BTreeMap<String, bool>,
    pub numbers: BTreeMap<String, f32>,
    pub collision: Collision,
    pub hull: Vec<[[f32; 3]; 3]>,
    pub distances: [Option<f32>; 2],
}
#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Collision {
    #[default]
    None,
    Bounds,
    Triangles,
    Original,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Socket {
    pub(super) name: String,
    pub(super) bone: Option<String>,
    pub(super) position: [f32; 3],
    pub(super) rotation: [f32; 3],
    pub(super) scale: [f32; 3],
}
impl Settings {
    pub fn validate_sockets(&self, bones: &[String]) -> io::Result<()> {
        let mut names = std::collections::BTreeSet::new();
        if self.sockets.len() > 128
            || self.sockets.iter().any(|s| {
                bones.is_empty()
                    || s.name.trim().is_empty()
                    || s.name.len() > 128
                    || !names.insert(s.name.trim().to_lowercase())
                    || s.bone
                        .as_ref()
                        .is_some_and(|key| bones.iter().filter(|b| *b == key).count() != 1)
                    || s.position
                        .iter()
                        .chain(&s.rotation)
                        .chain(&s.scale)
                        .any(|n| !n.is_finite())
                    || s.scale.iter().any(|n| *n <= 0.)
            })
        {
            return Err(invalid("Invalid socket settings"));
        }
        Ok(())
    }
}
impl Settings {
    pub fn validate(&self) -> io::Result<()> {
        if self.overrides.keys().any(|k| {
            !matches!(
                k.as_str(),
                "bStaticMeshLod"
                    | "bStaticMeshLodBlend"
                    | "UseSimpleBoxCollision"
                    | "UseSimpleLineCollision"
                    | "UseSimpleKarmaCollision"
                    | "UseVertexColor"
                    | "bMakeTwoSideMesh"
                    | "bSwayObject"
                    | "bUseBillBoard"
            )
        }) {
            return Err(invalid("Invalid mesh settings"));
        }
        let [a, b] = self.distances;
        if matches!(self.collision, Collision::Original) && self.hull.is_empty()
            || self
                .distances
                .iter()
                .flatten()
                .any(|x| !x.is_finite() || *x < 0.)
            || matches!((a,b),(Some(x),Some(y)) if x>y)
        {
            return Err(invalid("Invalid mesh settings"));
        }
        Ok(())
    }
}
impl Library {
    pub(crate) fn save_mesh(&mut self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let old = import::manifest(root)?;
        let mut project: Project = registry::read(
            root,
            old.as_deref().ok_or_else(|| invalid("Project required"))?,
        )?;
        let changes = q["changes"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 64)
            .ok_or_else(|| invalid("Invalid mesh settings"))?;
        let mut replacements = BTreeMap::new();
        let mut updated = vec![];
        for change in changes {
            let id = change["id"]
                .as_str()
                .ok_or_else(|| invalid("Unknown model"))?;
            let index = *self.by_id.get(id).ok_or_else(|| invalid("Unknown model"))?;
            let mut model = self.detail(&self.models[index])?;
            let a = project
                .assets
                .iter()
                .find(|a| {
                    a.id == id
                        && a.path == model.path
                        && matches!(a.kind.as_str(), "model" | "skeletal")
                })
                .ok_or_else(|| invalid("Unknown model"))?;
            let prev: Settings = serde_json::from_value(change["previous"].clone())?;
            let next: Settings = serde_json::from_value(change["settings"].clone())?;
            let old_slots: BTreeMap<usize, material::SurfaceRef> =
                serde_json::from_value(change["previousAssignments"].clone())?;
            let assignments: BTreeMap<usize, material::SurfaceRef> =
                serde_json::from_value(change["assignments"].clone())?;
            if model.settings != prev
                || model.assignments != old_slots
                || project.mesh_settings.get(id).cloned().unwrap_or_default() != prev
                || project.assignments.get(id).cloned().unwrap_or_default() != old_slots
                || next.hull != prev.hull
                || next.original != prev.original
                || next.skeletal_lods != prev.skeletal_lods
                || next.flags != prev.flags
                || next.numbers != prev.numbers
            {
                return Err(invalid("Model changed on disk"));
            }
            next.validate()?;
            if a.kind == "skeletal" {
                next.validate_sockets(&model.bones)?;
                let mut expected = prev.clone();
                expected.sockets = next.sockets.clone();
                if expected != next {
                    return Err(invalid("Invalid mesh settings"));
                }
            } else if !next.sockets.is_empty() {
                return Err(invalid("Invalid socket settings"));
            }
            if prev != next {
                project.mesh_settings.insert(id.into(), next.clone());
            }
            model.settings = next;
            for (index, n) in model.slot_numbers.iter().enumerate() {
                if let Some(original) = model.original_slots.get(n) {
                    model.slots[index] = original.clone();
                }
            }
            model.original_slots.clear();
            let inputs = project
                .assets
                .iter()
                .filter(|a| a.kind == "texture")
                .map(|a| (a.id.clone(), a.source.clone()))
                .collect();
            for (n, mid) in &assignments {
                if !model.slot_numbers.contains(n) {
                    return Err(invalid("Invalid mesh slot"));
                }
                let graph = material::assigned(&self.graphs, &inputs, &project.texture_modes, mid)?;
                for (slot, num) in model.slots.iter_mut().zip(&model.slot_numbers) {
                    if n == num {
                        model.original_slots.insert(*n, slot.clone());
                        *slot = graph.clone();
                    }
                }
            }
            if assignments.is_empty() {
                project.assignments.remove(id);
            } else {
                project.assignments.insert(id.into(), assignments.clone());
            }
            model.assignments = assignments;
            if replacements.insert(index, updated.len()).is_some() {
                return Err(invalid("Duplicate model"));
            }
            updated.push(model);
        }
        #[derive(Serialize)]
        struct Patch {
            models: Vec<Model>,
        }
        let patch = Patch { models: updated };
        let response = serde_json::to_vec(&patch)?;
        let keys: Vec<_> = patch.models.iter().map(|m| m.id.as_str()).collect();
        registry::save_settings(
            root,
            old.as_deref().ok_or_else(|| invalid("Project required"))?,
            project,
            &keys,
        )?;
        for mut m in patch.models {
            m.skeleton = vec![];
            m.bones = vec![];
            m.slots = vec![];
            m.original_slots.clear();
            let i = self.by_id[&m.id];
            self.models[i] = m;
        }
        Ok(response)
    }
}
#[test]
fn lod_ranges() {
    let mut s = Settings {
        distances: [Some(2.), Some(2.)],
        ..Default::default()
    };
    assert!(s.validate().is_ok());
    s.distances = [Some(-1.), None];
    assert!(s.validate().is_err());
    s.distances = [Some(20.), Some(10.)];
    assert!(s.validate().is_err());
}

pub(super) fn shape(mode: &Collision, data: &[u8]) -> io::Result<Value> {
    if matches!(mode, Collision::None | Collision::Original) {
        return Ok(Value::Null);
    }
    let glb = gltf::Gltf::from_slice(data).map_err(|_| invalid("Invalid collider"))?;
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut parts = vec![];
    for primitive in glb.meshes().flat_map(|m| m.primitives()) {
        let r = primitive.reader(|_| glb.blob.as_deref());
        let points = r
            .read_positions()
            .ok_or_else(|| invalid("Missing positions"))?;
        for v in points {
            for i in 0..3 {
                min[i] = min[i].min(v[i]);
                max[i] = max[i].max(v[i]);
            }
        }
        if matches!(mode, Collision::Triangles) {
            parts.push(serde_json::json!({"positions":primitive.get(&gltf::Semantic::Positions).unwrap().index(),"indices":primitive.indices().ok_or_else(||invalid("Missing indices"))?.index()}));
        }
    }
    if !min.iter().all(|v| v.is_finite()) {
        return Err(invalid("Empty collider"));
    }
    Ok(serde_json::json!({"min":min,"max":max,"parts":parts}))
}

#[test]
fn scoped_sockets() {
    let mut s = Settings::default();
    let socket = Socket {
        name: "Tip".into(),
        bone: Some("Grip".into()),
        position: [0.; 3],
        rotation: [0.; 3],
        scale: [1.; 3],
    };
    s.sockets.push(socket.clone());
    assert!(s.validate_sockets(&[]).is_err());
    assert!(s.validate_sockets(&["Grip".into()]).is_ok());
    s.sockets.push(Socket {
        name: "tip".into(),
        ..socket
    });
    assert!(s.validate_sockets(&["Grip".into()]).is_err());
}
