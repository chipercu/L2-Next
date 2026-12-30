use super::*;
use serde_json::{Value, json};
impl Library {
    pub(super) fn model(&self, id: &str) -> io::Result<&Model> {
        self.by_id
            .get(id)
            .map(|i| &self.models[*i])
            .ok_or_else(|| invalid("Unknown model"))
    }
    fn slot(&self, id: &str) -> io::Result<material::Graph> {
        if let Some(&n) = self.scan.graph_index.get(id) {
            return Ok(self.graphs[n].graph.clone());
        }
        material::assigned(
            &[],
            &self.scan.inputs,
            &self.scan.modes,
            &material::SurfaceRef::Texture(id.into()),
        )?
        .ok_or_else(|| invalid("Missing texture"))
    }
    fn surfaces(
        &self,
        m: &Model,
        mut original: Option<&mut BTreeMap<usize, Option<material::Graph>>>,
    ) -> io::Result<Vec<Option<material::Graph>>> {
        let targets = self
            .scan
            .targets
            .get(&m.id)
            .ok_or_else(|| invalid("Missing bindings"))?;
        targets
            .iter()
            .zip(&m.slot_numbers)
            .map(|(target, n)| {
                let base = target.as_deref().map(|k| self.slot(k)).transpose()?;
                if let Some(id) = m.assignments.get(n) {
                    if let Some(map) = original.as_mut() {
                        map.insert(*n, base);
                    }
                    material::assigned(&self.graphs, &self.scan.inputs, &self.scan.modes, id)
                } else {
                    Ok(base)
                }
            })
            .collect()
    }
    pub(super) fn detail(&self, m: &Model) -> io::Result<Model> {
        let mut full: Model = serde_json::from_value(serde_json::to_value(m)?)?;
        (full.bones, full.skeleton) = self.scan.rig(&m.id)?;
        full.slots = self.surfaces(m, Some(&mut full.original_slots))?;
        Ok(full)
    }
    pub(super) fn card(&self, id: &str) -> io::Result<Value> {
        let m = self.model(id)?;
        Ok(
            json!({"id":m.id,"path":m.path,"name":m.name,"triangles":m.triangles,"vertices":m.vertices,"sections":m.sections,"bytes":m.bytes,"modified":m.modified,"slots":self.surfaces(m,None)?,"summary":true}),
        )
    }
    pub(crate) fn context(&self, q: &Value) -> io::Result<Vec<u8>> {
        let ids: Vec<String> = serde_json::from_value(q["ids"].clone())?;
        if ids.len() > 128 {
            return Err(invalid("Too many open models"));
        }
        let mut needed = std::collections::BTreeSet::new();
        let wardrobe = q["profile"].as_u64();
        for id in &ids {
            let m = self.model(id)?;
            needed.insert(m.id.as_str());
            needed.extend(
                m.lods
                    .iter()
                    .chain(m.settings.original.iter().flatten())
                    .chain(&m.settings.skeletal_lods)
                    .map(String::as_str),
            );
        }
        let revision = blake3::hash(&self.catalog).to_hex().to_string();
        let mut out: Value = if q["catalogRevision"].as_str() == Some(revision.as_str()) {
            json!({"reuse":true})
        } else {
            serde_json::from_slice(&self.catalog)?
        };
        out["catalogRevision"] = json!(revision);
        let mut models = Vec::new();
        let mut choices = vec![];
        for m in &self.models {
            if needed.contains(m.id.as_str())
                || wardrobe
                    .is_some_and(|i| m.profile.as_ref().is_some_and(|p| p.column as u64 == i))
            {
                models.push(serde_json::to_value(self.detail(m)?)?);
            } else if wardrobe.is_some() && self.scan.meshes[&m.id].skinned {
                models.push(json!({"id":m.id,"name":m.name,"path":m.path,"sections":m.sections,"slot_numbers":m.slot_numbers,"profile":m.profile,"vertices":m.vertices,"triangles":m.triangles,"bytes":m.bytes,"modified":m.modified,"boneCount":self.scan.meshes[&m.id].bone_count,"hasHead":self.scan.meshes[&m.id].has_head,"summary":true}));
            }
            if !ids.is_empty() && !self.scan.meshes[&m.id].skinned && m.lods.is_empty() {
                choices.push(json!({"id":m.id,"name":m.name,"triangles":m.triangles}));
            }
        }
        out["models"] = Value::Array(models);
        out["choices"] = Value::Array(choices);
        Ok(serde_json::to_vec(&out)?)
    }
    pub(crate) fn surface_users(&self, q: &Value) -> io::Result<Vec<u8>> {
        let sources: std::collections::HashSet<String> =
            serde_json::from_value(q["sources"].clone())?;
        let mut rows = vec![];
        for m in &self.models {
            for (target, n) in self.scan.targets[&m.id].iter().zip(&m.slot_numbers) {
                let id = match m.assignments.get(n) {
                    Some(material::SurfaceRef::None) => None,
                    Some(material::SurfaceRef::Material(k) | material::SurfaceRef::Texture(k)) => {
                        Some(k)
                    }
                    None => target.as_ref(),
                };
                let source = id.and_then(|k| {
                    self.scan.inputs.get(k).or_else(|| {
                        self.scan
                            .graph_index
                            .get(k)
                            .map(|i| &self.graphs[*i].graph.source)
                    })
                });
                if source.is_some_and(|v| sources.contains(v)) {
                    rows.push((&m.path, n));
                }
            }
        }
        Ok(serde_json::to_vec(&rows)?)
    }
    #[cfg(test)]
    pub(crate) fn test_catalog(&self) -> Vec<u8> {
        let mut doc: Value = serde_json::from_slice(&self.catalog).unwrap();
        doc["models"] = Value::Array(
            self.models
                .iter()
                .map(|m| serde_json::to_value(self.detail(m).unwrap()).unwrap())
                .collect(),
        );
        serde_json::to_vec(&doc).unwrap()
    }
}
