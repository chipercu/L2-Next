//! A queue is bound to one source catalogue revision. Only selections are
//! durable. Preview tokens and overwrite permissions never survive a reload.
use super::*;
use registry::sql;
use rusqlite::params;
use serde_json::{Value, json};

pub(crate) fn queue(root: &Path, id: &str, rev: &str, q: &Value) -> io::Result<Value> {
    if q["op"] == "pendingImports" {
        if !root.join(MANIFEST).try_exists()? {
            return Ok(json!([]));
        }
        let db = registry::open(root)?;
        let mut stmt=sql(db.prepare("SELECT package,indices FROM import_queue WHERE source=? AND revision=? ORDER BY position"))?;
        let mut rows = sql(stmt.query(params![id, rev]))?;
        let mut results = vec![];
        while let Some(r) = sql(rows.next())? {
            let indices: Vec<u8> = sql(r.get(1))?;
            if indices.len() % 4 != 0 {
                return Err(invalid("Corrupt selection"));
            }
            let ids: Vec<u32> = indices
                .chunks_exact(4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            results.push((sql(r.get::<_, u32>(0))?, ids));
        }
        return Ok(serde_json::to_value(results)?);
    }
    let jobs: Vec<(u32, Vec<u32>)> = serde_json::from_value(q["jobs"].clone())?;
    registry::update(root, |db| {
        if q["op"] == "startQueue" {
            sql(db.execute("DELETE FROM import_queue WHERE source=?", [id]))?;
        }
        for (n, (package, ids)) in jobs.iter().enumerate() {
            let bytes = ids.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
            if q["op"] == "startQueue" {
                sql(db.execute(
                    "INSERT INTO import_queue VALUES(?,?,?,?,?)",
                    params![id, rev, package, n as i64, bytes],
                ))?;
            } else if ids.is_empty() {
                sql(db.execute(
                    "DELETE FROM import_queue WHERE source=? AND revision=? AND package=?",
                    params![id, rev, package],
                ))?;
            } else {
                sql(db.execute(
                    "UPDATE import_queue SET indices=? WHERE source=? AND revision=? AND package=?",
                    params![bytes, id, rev, package],
                ))?;
            }
        }
        Ok(json!(true))
    })
}
#[test]
fn only_unfinished_selections_survive_reopen() -> io::Result<()> {
    let temp = std::env::temp_dir().join(format!("l2-queue-{}", std::process::id()));
    fs::create_dir(&temp)?;
    let root = temp.canonicalize()?;
    let pending = json!({"op":"pendingImports"});
    queue(
        &root,
        "one",
        "a",
        &json!({"op":"startQueue","jobs":[[7,[12,20]],[5,[11]]]}),
    )?;
    assert_eq!(
        queue(&root, "one", "a", &pending)?,
        json!([[7, [12, 20]], [5, [11]]])
    );
    assert_eq!(queue(&root, "one", "b", &pending)?, json!([]));
    queue(
        &root,
        "one",
        "a",
        &json!({"op":"advanceQueue","jobs":[[7,[20]],[5,[]]]}),
    )?;
    assert_eq!(queue(&root, "one", "a", &pending)?, json!([[7, [20]]]));
    fs::remove_dir_all(temp)
}
