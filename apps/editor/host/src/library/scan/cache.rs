use super::*;
use registry::sql;
use rusqlite::{Connection, params};

impl Stamp {
    fn key(&self) -> String {
        let ticks = |t: SystemTime| {
            t.duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        };
        format!("{}:{}:{}", self.0, ticks(self.1), self.2.map_or(0, ticks))
    }
}
impl Scan {
    // Restore only compact geometry facts. GLBs are checked against their
    // original digest before serving or using rig data.
    pub(super) fn restore(
        &mut self,
        db: &Connection,
    ) -> io::Result<HashMap<String, Arc<MeshFacts>>> {
        let mut out = HashMap::<String, MeshFacts>::new();
        let mut stmt=sql(db.prepare("SELECT m.id,a.path,m.stamp,m.digest,m.vertices,m.triangles,m.sections,m.bone_count,m.has_head,a.kind FROM mesh_info m JOIN assets a USING(id) WHERE a.kind IN ('model','skeletal')"))?;
        let mut rows = sql(stmt.query([]))?;
        while let Some(row) = sql(rows.next())? {
            let id: String = sql(row.get(0))?;
            let path: String = sql(row.get(1))?;
            let Some(stamp) = self.stamps.get(&path) else {
                continue;
            };
            if self.rewritten.contains(&path) || stamp.key() != sql(row.get::<_, String>(2))? {
                continue;
            }
            let hash: Vec<u8> = sql(row.get(3))?;
            let size = |n: usize| sql(row.get::<_, u32>(n)).map(|v| v as usize);
            out.insert(
                id,
                MeshFacts {
                    path,
                    skinned: sql(row.get::<_, String>(9))? == "skeletal",
                    hash: blake3::Hash::from_bytes(
                        hash.try_into()
                            .map_err(|_| invalid("Invalid mesh checksum"))?,
                    ),
                    bytes: stamp.0 as usize,
                    vertices: size(4)?,
                    triangles: size(5)?,
                    sections: size(6)?,
                    bone_count: size(7)?,
                    has_head: sql(row.get(8))?,
                    slot_numbers: vec![],
                    links: vec![],
                },
            );
        }
        let mut stmt = sql(db.prepare(
            "SELECT id,slot,asset,file,reference,object,resolved FROM mesh_slots ORDER BY id,pos",
        ))?;
        let mut rows = sql(stmt.query([]))?;
        while let Some(r) = sql(rows.next())? {
            let id: String = sql(r.get(0))?;
            if let Some(m) = out.get_mut(&id) {
                m.slot_numbers.push(sql(r.get::<_, u32>(1))? as usize);
                m.links
                    .push(if let Some(file) = sql(r.get::<_, Option<String>>(3))? {
                        Some(material::Slot {
                            file,
                            asset: sql(r.get(2))?,
                            reference: sql(r.get(4))?,
                            path: sql(r.get(5))?,
                        })
                    } else {
                        None
                    });
                self.targets.entry(id).or_default().push(sql(r.get(6))?);
            }
        }
        Ok(out
            .into_iter()
            .filter(|(_, m)| m.sections == m.links.len())
            .map(|(id, m)| (id, Arc::new(m)))
            .collect())
    }
    pub(in crate::library) fn record(
        &self,
        db: &Connection,
        id: &str,
        targets: &[Option<String>],
    ) -> io::Result<()> {
        let m = &self.meshes[id];
        let Some(stamp) = self.stamps.get(&m.path) else {
            return Err(invalid("Missing GLB stamp"));
        };
        sql(
            sql(db.prepare_cached("INSERT OR REPLACE INTO mesh_info VALUES(?,?,?,?,?,?,?,?)"))?
                .execute(params![
                    id,
                    stamp.key(),
                    m.hash.as_bytes().as_slice(),
                    m.vertices as i64,
                    m.triangles as i64,
                    m.sections as i64,
                    m.bone_count as i64,
                    m.has_head
                ]),
        )?;
        let mut write = sql(db.prepare_cached("INSERT INTO mesh_slots VALUES(?,?,?,?,?,?,?,?)"))?;
        for (n, (num, link)) in m.slot_numbers.iter().zip(&m.links).enumerate() {
            let s = link.as_ref();
            sql(write.execute(params![
                id,
                n as i64,
                *num as i64,
                s.and_then(|v| v.asset.as_ref()),
                s.map(|v| &v.file),
                s.map(|v| v.reference),
                s.map(|v| &v.path),
                targets.get(n).and_then(|x| x.as_ref())
            ]))?;
        }
        Ok(())
    }
    pub(in crate::library) fn rig(&self, id: &str) -> io::Result<(Vec<String>, Vec<[f32; 3]>)> {
        let facts = self.meshes.get(id).ok_or_else(|| invalid("Missing mesh"))?;
        if !facts.skinned {
            return Ok(Default::default());
        }
        let bytes = read_limited(&local(&self.root, &facts.path)?, MODEL_LIMIT)?;
        if blake3::hash(&bytes) != facts.hash {
            return Err(invalid("Model changed since library scan"));
        }
        let g = gltf::Gltf::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
        let doc = material::mesh_json(&bytes)?;
        let names = g
            .skins()
            .next()
            .ok_or_else(|| invalid("Missing skin"))?
            .joints()
            .map(|n| {
                doc["nodes"][n.index()]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        Ok((names, skin::skeleton(&g)?))
    }
}
