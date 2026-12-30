use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use notify::{RecursiveMode, Watcher};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

pub struct Index {
    db: Connection,
    first: bool,
    changed: Arc<Mutex<HashSet<String>>>,
    _watch: notify::RecommendedWatcher,
}

impl Index {
    pub fn open(root: &Path) -> io::Result<Self> {
        if registry::revision(root)?.is_none() {
            registry::update(root, |_| Ok(()))?;
        }
        let db = registry::open(root)?;
        let changed = Arc::new(Mutex::new(HashSet::new()));
        let mark = changed.clone();
        let base = root.to_owned();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if matches!(&event,Ok(e) if e.kind.is_access()) {
                    return;
                }
                let Ok(mut pending) = mark.lock() else { return };
                if let Ok(e) = event
                    && !e.need_rescan()
                    && !e.paths.is_empty()
                {
                    for path in e.paths {
                        if let Ok(relative) = path.strip_prefix(&base)
                            && let Some(parent) = relative.parent()
                        {
                            let folder = parent.to_string_lossy().replace('\\', "/");
                            if !folder.is_empty() {
                                pending.insert(relative.to_string_lossy().replace('\\', "/"));
                            }
                        }
                    }
                } else {
                    pending.insert(String::new());
                }
            })
            .map_err(io::Error::other)?;
        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(io::Error::other)?;
        Ok(Self {
            db,
            first: true,
            changed,
            _watch: watcher,
        })
    }
    fn refresh(&mut self, root: &Path, library: Option<&Library>) -> io::Result<()> {
        let mut changed =
            std::mem::take(&mut *self.changed.lock().map_err(|_| invalid("Index watcher"))?);
        if !self.first && changed.is_empty() {
            return Ok(());
        }
        let first = std::mem::replace(&mut self.first, true) || changed.remove("");
        let tx = registry::sql(self.db.transaction())?;
        {
            let sql = if first {
                "SELECT id,path,kind,digest,bytes FROM assets WHERE kind IN ('texture','model','skeletal','sound')"
            } else {
                "SELECT id,path,kind,digest,bytes FROM assets WHERE path IN (SELECT value FROM json_each(?)) AND kind IN ('texture','model','skeletal','sound')"
            };
            let paths = serde_json::to_string(&changed)?;
            let args = if first { vec![] } else { vec![paths] };
            let mut stmt = registry::sql(tx.prepare(sql))?;
            let mut rows = registry::sql(stmt.query(rusqlite::params_from_iter(args)))?;
            let mut updates = Vec::new();
            let mut textures = Vec::new();
            while let Some(row) = registry::sql(rows.next())? {
                let id: String = registry::sql(row.get(0))?;
                let path: String = registry::sql(row.get(1))?;
                let kind: String = registry::sql(row.get(2))?;
                let old: String = registry::sql(row.get(3))?;
                let bytes: i64 = registry::sql(row.get(4))?;
                let (digest, size) = if kind == "texture" {
                    textures.push((id, path, old, bytes));
                    continue;
                } else if let Some(m) = library.and_then(|l| l.scan.meshes.get(&id)) {
                    (m.hash.to_hex().to_string(), m.bytes as i64)
                } else {
                    continue;
                };
                if digest != old || size != bytes {
                    updates.push((id, digest, size));
                }
            }
            drop(rows);
            drop(stmt);
            // Bound simultaneous PNG reads. Only the owner of the transaction writes SQL.
            let hashes = crate::workers::map(&textures, 6, |(_, path, _, _)| {
                match local(root, path).and_then(|p| read_limited(&p, 24 << 20)) {
                    Ok(data) => (blake3::hash(&data).to_hex().to_string(), data.len() as i64),
                    Err(_) => (String::new(), 0),
                }
            })?;
            for ((id, _, old, bytes), (digest, size)) in textures.into_iter().zip(hashes) {
                if old != digest || bytes != size {
                    updates.push((id, digest, size))
                }
            }
            let mut update =
                registry::sql(tx.prepare("UPDATE assets SET digest=?,bytes=? WHERE id=?"))?;
            for (id, digest, size) in updates {
                registry::sql(update.execute(params![digest, size, id]))?;
            }
        }
        registry::sql(tx.commit())?;
        self.first = false;
        Ok(())
    }
    pub(crate) fn texture_snapshot(
        &mut self,
        root: &Path,
        lib: &Library,
        q: &Value,
    ) -> io::Result<Vec<u8>> {
        self.refresh(root, Some(lib))?;
        let cursor: String = registry::sql(self.db.query_row(
            "SELECT hex(token) FROM texture_revision",
            [],
            |r| r.get(0),
        ))?;
        if q["cursor"] == cursor {
            return Ok(serde_json::to_vec(&json!({"cursor":cursor}))?);
        }
        let rows = self.textures(root, Some(lib), "")?;
        Ok(serde_json::to_vec(&json!({"cursor":cursor,"rows":rows}))?)
    }
    pub fn query(&mut self, root: &Path, id: &str) -> io::Result<Value> {
        self.textures(root, None, id)
    }
    pub(crate) fn textures(
        &mut self,
        root: &Path,
        lib: Option<&Library>,
        id: &str,
    ) -> io::Result<Value> {
        self.refresh(root, lib)?;
        let mut stmt=self.db.prepare("SELECT id,name,path,digest,modified,source FROM assets WHERE kind='texture' AND (?1='' OR id=?1) ORDER BY name").map_err(io::Error::other)?;
        let mut rows = stmt
            .query_map([id], texture)
            .map_err(io::Error::other)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(io::Error::other)?;
        if id.is_empty() {
            return Ok(Value::Array(rows));
        }
        let mut row = rows.pop().ok_or_else(|| invalid("Unknown texture"))?;
        let file = row["path"]
            .as_str()
            .ok_or_else(|| invalid("Missing texture"))?;
        if !file.starts_with("textures/") || !file.ends_with(".png") {
            return Err(invalid("Invalid texture path"));
        }
        row["image"] = json!(STANDARD.encode(read_limited(&local(root, file)?, 24 << 20)?));
        Ok(row)
    }
    pub(crate) fn page(&mut self, root: &Path, lib: &Library, q: &Value) -> io::Result<Vec<u8>> {
        let folder = q["folder"].as_str().unwrap_or("");
        let query = q["query"].as_str().unwrap_or("").trim().to_lowercase();
        let collection = matches!(folder, ":favorites" | ":recent");
        let keys: Vec<String> = if collection {
            serde_json::from_value(q["keys"].clone())?
        } else {
            vec![]
        };
        let keys = serde_json::to_string(&keys)?;
        let modified = q["modified"] == true;
        // Non-texture cards come from the verified library. A name-only page
        // outside textures never needs to read PNGs or consume watcher events.
        if modified
            || q["order"] == "Size ↓"
            || collection
            || folder == "textures"
            || folder.starts_with("textures/")
            || (folder.is_empty() && !query.is_empty())
        {
            self.refresh(root, Some(lib))?;
        }
        let limit = q["limit"].as_u64().unwrap_or(80).clamp(1, 128);
        let offset = q["offset"]
            .as_u64()
            .unwrap_or_default()
            .min(i32::MAX as u64);
        let order = if folder == ":recent" {
            "k.key ASC"
        } else {
            match q["order"].as_str() {
                Some("Name ↓") => "a.name COLLATE NOCASE DESC",
                Some("Size ↓") => "a.bytes DESC",
                _ => "a.name COLLATE NOCASE ASC",
            }
        };
        let mut sql = String::from(" FROM assets a ");
        if collection {
            sql.push_str("JOIN json_each(?1) k ON k.value=CASE WHEN a.kind='texture' THEN 'texture:'||a.id WHEN a.kind='material' THEN 'material:'||a.id ELSE a.id END ")
        }
        sql.push_str("WHERE (?2=0 OR a.modified=1) AND (?3='' OR instr(a.search,?3)>0) ");
        if !collection {
            if query.is_empty() {
                sql.push_str("AND a.folder=?4 ")
            } else {
                sql.push_str("AND (?4='' OR substr(a.path,1,length(?4)+1)=?4||'/') ")
            }
        } else {
            sql.push_str("AND ?4 IS NOT NULL ")
        }
        let total: i64 = self
            .db
            .query_row(
                &format!("SELECT count(*){sql}"),
                params![keys, modified, query, folder],
                |r| r.get(0),
            )
            .map_err(io::Error::other)?;
        let mut stmt=self.db.prepare(&format!("SELECT a.id,a.name,a.path,a.digest,a.modified,a.source,a.kind,a.bytes{sql}ORDER BY {order},a.id LIMIT ?5 OFFSET ?6")).map_err(io::Error::other)?;
        let mut rows = stmt
            .query(params![
                keys,
                modified,
                query,
                folder,
                limit as i64,
                offset as i64
            ])
            .map_err(io::Error::other)?;
        let mut out = vec![];
        while let Some(row) = rows.next().map_err(io::Error::other)? {
            let id: String = row.get(0).map_err(io::Error::other)?;
            let kind: String = row.get(6).map_err(io::Error::other)?;
            let item = match kind.as_str() {
                "model" | "skeletal" => lib.card(&id)?,
                "material" => serde_json::to_value(
                    lib.graphs
                        .iter()
                        .find(|m| m.id == id)
                        .ok_or_else(|| invalid("Unknown material"))?,
                )?,
                "sound" => lib
                    .sounds
                    .iter()
                    .find(|s| s["id"] == id)
                    .ok_or_else(|| invalid("Unknown sound"))?
                    .clone(),
                "texture" => texture(row).map_err(io::Error::other)?,
                _ => {
                    json!({"id":id,"name":row.get::<_,String>(1).map_err(io::Error::other)?,"path":row.get::<_,String>(2).map_err(io::Error::other)?,"clip":kind,"bytes":row.get::<_,i64>(7).map_err(io::Error::other)?})
                }
            };
            out.push(item);
        }
        Ok(serde_json::to_vec(&json!({"total":total,"rows":out}))?)
    }
}
fn texture(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(
        json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"path":r.get::<_,String>(2)?,"digest":r.get::<_,String>(3)?,"modified":r.get::<_,bool>(4)?,"source":r.get::<_,String>(5)?}),
    )
}
