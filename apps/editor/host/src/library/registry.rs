//! Project storage. A command holds a revision token from preview to publication.
//! Read snapshots are cached by revision. SQLite owns the only durable catalogue.
use super::*;
use rusqlite::{Connection, OpenFlags, params};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
mod documents;
mod settings;
pub(super) use documents::{asset_bytes, document, edit, is_document, store_document};
pub(super) type Sql<T> = rusqlite::Result<T>;
pub(super) fn sql<T>(r: Sql<T>) -> io::Result<T> {
    r.map_err(io::Error::other)
}
fn token(db: &Connection) -> io::Result<Vec<u8>> {
    sql(
        db.query_row("SELECT revision FROM project WHERE singleton=1", [], |r| {
            r.get(0)
        }),
    )
}
fn connect(path: &Path, flags: OpenFlags) -> io::Result<Connection> {
    let db = sql(Connection::open_with_flags(path, flags))?;
    sql(db.busy_timeout(std::time::Duration::from_secs(10)))?;
    sql(db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA cache_size=-24576;",
    ))?;
    db.set_prepared_statement_cache_capacity(48);
    Ok(db)
}
pub(super) fn open(root: &Path) -> io::Result<Connection> {
    let db = connect(&local(root, MANIFEST)?, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let version: (i64, i64) = sql(db.query_row(
        "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ))?;
    if version != (1278365267, 2) {
        return Err(invalid("Unsupported project.sqlite schema"));
    }
    Ok(db)
}
pub(super) fn revision(root: &Path) -> io::Result<Option<Vec<u8>>> {
    if root.join(MANIFEST).try_exists()? {
        return token(&open(root)?).map(Some);
    }
    if root.join("project.json").try_exists()? {
        return Err(invalid(
            "SQLite project required. Original data left intact",
        ));
    }
    Ok(None)
}
pub(super) fn write<T>(
    root: &Path,
    old: Option<&[u8]>,
    f: impl FnOnce(&Connection) -> io::Result<T>,
) -> io::Result<T> {
    let new = old.is_none();
    let path = root.join(MANIFEST);
    if new {
        if revision(root)?.is_some() {
            return Err(invalid("Project already exists"));
        }
        fs::File::create_new(&path)?;
    }
    let result = (|| {
        let mut db = if new {
            connect(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?
        } else {
            open(root)?
        };
        let tx = sql(db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate))?;
        if let Some(expected) = old {
            if token(&tx)? != expected {
                return Err(invalid("Project changed during edit"));
            }
        } else {
            sql(tx.execute_batch(include_str!("registry/schema.sql")))?;
        }
        let value = f(&tx)?;
        sql(tx.commit())?;
        Ok(value)
    })();
    if result.is_err() && new {
        let _ = fs::remove_file(path);
    }
    result
}
pub(super) fn update<T>(
    root: &Path,
    f: impl FnOnce(&Connection) -> io::Result<T>,
) -> io::Result<T> {
    let rev = revision(root)?;
    write(root, rev.as_deref(), f)
}
thread_local! {static LAST:RefCell<Option<(PathBuf,Vec<u8>,Project)>>=const{RefCell::new(None)};}
fn remember(root: &Path, revision: Vec<u8>, p: Project) {
    LAST.with(|c| *c.borrow_mut() = Some((root.to_owned(), revision, p)));
}
pub(super) fn read(root: &Path, rev: &[u8]) -> io::Result<Project> {
    if let Some(p) = LAST.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(path, k, _)| path == root && k == rev)
            .map(|(_, _, p)| p.clone())
    }) {
        return Ok(p);
    }
    fresh(root, rev)
}
pub(super) fn fresh(root: &Path, rev: &[u8]) -> io::Result<Project> {
    let db = open(root)?;
    sql(db.execute_batch("BEGIN"))?;
    if token(&db)? != rev {
        return Err(invalid("Stale project revision"));
    }
    let mut p = Project {
        version: 1,
        ..Default::default()
    };
    p.root_maps = sql(
        sql(db.prepare("SELECT path FROM root_maps ORDER BY pos"))?.query_map([], |r| r.get(0))
    )?
    .collect::<Sql<_>>()
    .map_err(io::Error::other)?;
    let mut stmt = sql(
        db.prepare("SELECT id,kind,name,path,source,imported_blake3 FROM assets ORDER BY ordinal")
    )?;
    p.assets = sql(stmt.query_map([], |r| {
        Ok(Asset {
            id: r.get(0)?,
            kind: r.get(1)?,
            name: r.get(2)?,
            path: r.get(3)?,
            source: r.get(4)?,
            imported_blake3: r.get(5)?,
        })
    }))?
    .collect::<Sql<_>>()
    .map_err(io::Error::other)?;
    sql(settings::load(&db, &mut p))?;
    remember(root, rev.to_vec(), p.clone());
    Ok(p)
}
pub(super) fn current(root: &Path) -> io::Result<Project> {
    read(
        root,
        &revision(root)?.ok_or_else(|| invalid("Missing project"))?,
    )
}
fn parent(path: &str) -> io::Result<&str> {
    if path.contains(['\\', ':'])
        || path
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return Err(invalid("Invalid resource path"));
    }
    path.rsplit_once('/')
        .map(|v| v.0)
        .ok_or_else(|| invalid("Missing resource folder"))
}
fn options<'a>(
    p: &'a Project,
    id: &str,
) -> (
    Option<&'a mesh_settings::Settings>,
    Option<&'a sound::Settings>,
    Option<&'a Vec<String>>,
    Option<&'a BTreeMap<usize, material::SurfaceRef>>,
    Option<&'a TextureDisplay>,
) {
    (
        p.mesh_settings.get(id),
        p.sound_settings.get(id),
        p.lods.get(id),
        p.assignments.get(id),
        p.texture_modes.get(id),
    )
}
pub(super) struct Plan {
    pub header: Vec<u8>,
    project: Project,
    assets: Vec<usize>,
    settings: Vec<usize>,
    removed: Vec<String>,
    maps: bool,
}
impl Plan {
    pub fn new(p: &Project, old: Option<&[u8]>) -> io::Result<Self> {
        if p.version != 1 {
            return Err(invalid("Unsupported project"));
        }
        LAST.with(|cache| {
            let cache = cache.borrow();
            let base = cache
                .as_ref()
                .filter(|(_, v, _)| Some(v.as_slice()) == old)
                .map(|(_, _, p)| p);
            if old.is_some() && base.is_none() {
                return Err(invalid("Project snapshot changed. Retry."));
            }
            let mut ids = HashSet::new();
            let mut paths = HashSet::new();
            let mut previous = HashMap::new();
            if let Some(b) = base {
                for a in &b.assets {
                    previous.insert(&a.id, a);
                }
            }
            let mut assets = vec![];
            let mut settings = vec![];
            let mut hash = blake3::Hasher::new();
            hash.update(old.unwrap_or_default());
            let maps = base.is_none_or(|b| b.root_maps != p.root_maps);
            if maps {
                hash.update(&serde_json::to_vec(&p.root_maps)?);
            }
            for (i, a) in p.assets.iter().enumerate() {
                parent(&a.path)?;
                if !ids.insert(&a.id) || !paths.insert(a.path.to_lowercase()) {
                    return Err(invalid(format!("Duplicate resource {}", a.id)));
                }
                let before = previous.remove(&a.id);
                if before != Some(a) {
                    assets.push(i);
                    hash.update(&serde_json::to_vec(a)?);
                }
                let now = options(p, &a.id);
                if base.is_none_or(|b| options(b, &a.id) != now)
                    && (now != (None, None, None, None, None) || before.is_some())
                {
                    settings.push(i);
                    hash.update(&serde_json::to_vec(&(&a.id, now))?);
                }
            }
            let mut removed = previous.keys().map(|k| (**k).clone()).collect::<Vec<_>>();
            removed.sort();
            hash.update(&serde_json::to_vec(&removed)?);
            Ok(Self {
                header: hash.finalize().as_bytes().to_vec(),
                project: p.clone(),
                assets,
                settings,
                removed,
                maps,
            })
        })
    }
    fn apply(&self, root: &Path, db: &Connection) -> io::Result<()> {
        let p = &self.project;
        if self.maps {
            sql(db.execute("DELETE FROM root_maps", []))?;
            for (n, path) in p.root_maps.iter().enumerate() {
                sql(db.execute("INSERT INTO root_maps VALUES(?,?)", params![n as i64, path]))?;
            }
        }
        for id in &self.removed {
            sql(db.execute("DELETE FROM assets WHERE id=?", [id]))?;
        }
        let mut next: i64 = sql(db.query_row(
            "SELECT coalesce(max(ordinal),-1)+1 FROM assets",
            [],
            |r| r.get(0),
        ))?;
        let mut save=sql(db.prepare("INSERT INTO assets(id,ordinal,kind,name,path,source,imported_blake3,folder,search,digest,bytes) VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,name=excluded.name,path=excluded.path,source=excluded.source,imported_blake3=excluded.imported_blake3,folder=excluded.folder,search=excluded.search,digest=CASE WHEN excluded.kind IN ('motion','material','textureAnimation') THEN assets.digest ELSE excluded.digest END,bytes=CASE WHEN excluded.kind IN ('motion','material','textureAnimation') THEN assets.bytes ELSE excluded.bytes END"))?;
        for &i in &self.assets {
            let a = &p.assets[i];
            let folder = parent(&a.path)?;
            let search = format!("{}\n{}\n{}", a.name, a.id, a.path).to_lowercase();
            let len = if is_document(&a.path) {
                0
            } else {
                fs::metadata(root.join(&a.path))
                    .map(|m| m.len())
                    .unwrap_or(0)
            };
            sql(save.execute(params![
                a.id,
                next,
                a.kind,
                a.name,
                a.path,
                a.source,
                a.imported_blake3,
                folder,
                search,
                a.imported_blake3,
                len as i64
            ]))?;
            next += 1;
        }
        for &i in &self.settings {
            sql(settings::save(db, p, &p.assets[i].id))?;
        }
        Ok(())
    }
}
pub(super) fn publish<T>(
    root: &Path,
    old: Option<&[u8]>,
    plan: Plan,
    files: usize,
    f: impl FnOnce(&Connection) -> io::Result<T>,
) -> io::Result<T> {
    let (result, rev) = write(root, old, |db| {
        plan.apply(root, db)?;
        let val = f(db)?;
        sql(db.execute("UPDATE project SET revision=randomblob(32)", []))?;
        let rev = token(db)?;
        if files > 0 {
            sql(db.execute(
                "INSERT INTO import_history(revision,files) VALUES(?,?)",
                params![rev, files as i64],
            ))?;
        }
        Ok((val, rev))
    })?;
    remember(root, rev, plan.project);
    Ok(result)
}
pub(super) fn commit(root: &Path, old: Option<&[u8]>, plan: Plan) -> io::Result<()> {
    publish(root, old, plan, 0, |_| Ok(()))
}
#[cfg(test)]
pub(super) fn fixture(root: &Path, p: &mut Project) -> io::Result<()> {
    let ids: HashSet<_> = p.assets.iter().map(|a| a.id.as_str()).collect();
    p.lods.retain(|k, _| ids.contains(k.as_str()));
    p.texture_modes.retain(|k, _| ids.contains(k.as_str()));
    p.sound_settings.retain(|k, _| ids.contains(k.as_str()));
    p.mesh_settings.retain(|k, _| ids.contains(k.as_str()));
    p.assignments.retain(|k, _| ids.contains(k.as_str()));
    let old = revision(root)?;
    if let Some(r) = &old {
        read(root, r)?;
    }
    publish(
        root,
        old.as_deref(),
        Plan::new(p, old.as_deref())?,
        0,
        |db| {
            for a in &p.assets {
                if is_document(&a.path) && root.join(&a.path).exists() {
                    store_document(db, &a.path, &fs::read(root.join(&a.path))?)?;
                }
            }
            Ok(())
        },
    )
}

pub(super) fn save_settings(root: &Path, old: &[u8], p: Project, ids: &[&str]) -> io::Result<()> {
    let rev = write(root, Some(old), |db| {
        for id in ids {
            sql(settings::save(db, &p, id))?;
        }
        sql(db.execute("UPDATE project SET revision=randomblob(32)", []))?;
        token(db)
    })?;
    remember(root, rev, p);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn motion_sql_only_commit_rollback_and_fresh_read() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("l2-sql-clip-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let root = dir.canonicalize()?;
        let mut lib = Library::open(&root)?;
        let path = "animations/Test/Run.json";
        let run = |lib: &mut Library,
                   n: u32,
                   selection: &str,
                   cancel: bool|
         -> io::Result<serde_json::Value> {
            let mut b = Batch::new(&root)?;
            let bytes = serde_json::to_vec(
                &json!({"frames":n,"rate":30.0,"tracks":[],"events":[[0.2,"step",0]]}),
            )?;
            b.add(
                "motion",
                "motion-one".into(),
                path.into(),
                "Run",
                "Test.ukx#Engine.MeshAnimation:2:Run",
                bytes,
            )?;
            Ok(serde_json::from_slice(&b.finish(
                lib,
                json!({}),
                selection,
                &mut |ev| {
                    if cancel && ev["step"] == "finalize" {
                        Err(invalid("cancel"))
                    } else {
                        Ok(())
                    }
                },
            )?)?)
        };
        let plan = run(&mut lib, 4, "", false)?;
        run(&mut lib, 4, plan["digest"].as_str().unwrap(), false)?;
        assert!(!root.join(path).exists());
        assert_eq!(lib.catalog, Library::open(&root)?.catalog);
        let token = revision(&root)?.unwrap();
        let next = run(&mut lib, 6, "", false)?;
        let digest = next["digest"].as_str().unwrap();
        assert!(run(&mut lib, 6, digest, true).is_err());
        assert_eq!(revision(&root)?.unwrap(), token);
        run(&mut lib, 6, digest, false)?;
        assert!(write(&root, Some(&token), |_| Ok(())).is_err());
        let db = open(&root)?;
        assert_eq!(
            sql(db.query_row("SELECT frames FROM animations", [], |r| r.get::<_, u32>(0)))?,
            6
        );
        assert_eq!(
            sql(
                db.query_row("SELECT count(*) FROM animation_events", [], |r| r
                    .get::<_, u32>(0))
            )?,
            1
        );
        drop(db);
        fs::remove_dir_all(&dir)
    }
}
