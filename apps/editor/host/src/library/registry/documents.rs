//! Keep exact import bytes for conflict checks. Only decompress the selected document.
use super::*;
pub(in crate::library) fn is_document(path: &str) -> bool {
    path.ends_with(".json") && path.starts_with("materials/")
        || path.ends_with(".json")
            && (path.starts_with("animations/") || path.starts_with("texture-animations/"))
}
pub(in crate::library) fn document(
    db: &Connection,
    path: &str,
    limit: usize,
) -> io::Result<Vec<u8>> {
    let mut stmt = sql(db.prepare_cached(
        "SELECT d.body,a.digest,a.bytes FROM documents d JOIN assets a ON a.id=d.id WHERE a.path=?",
    ))?;
    let (body, digest, bytes): (Vec<u8>, String, u32) =
        sql(stmt.query_row([path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))))?;
    let bytes = bytes as usize;
    if bytes > limit {
        return Err(invalid("Document size limit"));
    }
    let data = zstd::bulk::decompress(&body, bytes)?;
    if data.len() != bytes || blake3::hash(&data).to_hex().as_str() != digest {
        return Err(invalid(format!("Damaged document {path}")));
    }
    Ok(data)
}
pub(in crate::library) fn asset_bytes(
    root: &Path,
    path: &str,
    limit: usize,
) -> io::Result<Vec<u8>> {
    if is_document(path) {
        document(&open(root)?, path, limit)
    } else {
        read_limited(&local(root, path)?, limit)
    }
}
#[derive(Deserialize)]
struct ClipInfo {
    frames: u32,
    rate: f32,
    tracks: Vec<serde::de::IgnoredAny>,
    #[serde(default)]
    events: Vec<(f64, String, i64)>,
}
pub(in crate::library) fn store_document(
    db: &Connection,
    path: &str,
    data: &[u8],
) -> io::Result<()> {
    let mut find = sql(db.prepare_cached("SELECT id,kind FROM assets WHERE path=?"))?;
    let (id, kind): (String, String) = sql(find.query_row([path], |r| Ok((r.get(0)?, r.get(1)?))))?;
    match kind.as_str() {
        "material" => {
            let g: material::Graph = serde_json::from_slice(data)?;
            sql(db.prepare_cached("INSERT OR REPLACE INTO materials VALUES(?,?,?,?,?,?,?,?)"))?
                .execute(params![
                    id,
                    g.class,
                    g.texture,
                    g.mode,
                    g.two_sided,
                    g.uv,
                    g.opacity,
                    g.alpha_ref
                ])
                .map_err(io::Error::other)?;
            let mut fields =
                sql(db.prepare_cached("INSERT INTO material_parameters VALUES(?,?,?)"))?;
            for (name, v) in &g.fields {
                use rusqlite::types::Value as V;
                let value = match v {
                    serde_json::Value::Null => V::Null,
                    serde_json::Value::String(s) => V::Text(s.clone()),
                    serde_json::Value::Bool(b) => V::Integer(*b as i64),
                    serde_json::Value::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            V::Integer(i)
                        } else {
                            V::Real(n.as_f64().ok_or_else(|| invalid("Invalid number"))?)
                        }
                    }
                    _ => V::Blob(zstd::bulk::compress(&serde_json::to_vec(v)?, 1)?),
                };
                sql(fields.execute(params![id, name, value]))?;
            }
        }
        "motion" => {
            let info: ClipInfo = serde_json::from_slice(data)?;
            sql(
                sql(db.prepare_cached("INSERT OR REPLACE INTO animations VALUES(?,?,?,?)"))?
                    .execute(params![
                        id,
                        info.frames,
                        info.rate,
                        info.tracks.len() as i64
                    ]),
            )?;
            let mut events =
                sql(db.prepare_cached("INSERT INTO animation_events VALUES(?,?,?,?,?)"))?;
            for (n, (time, name, r)) in info.events.iter().enumerate() {
                sql(events.execute(params![id, n as i64, time, name, r]))?;
            }
        }
        "textureAnimation" => {
            let clip: l2_material::clip::Clip = serde_json::from_slice(data)?;
            clip.validate().map_err(invalid)?;
            sql(db.execute("DELETE FROM texture_frames WHERE id=?", [&id]))?;
            for (n, texture) in clip.frames.iter().enumerate() {
                sql(db.execute(
                    "INSERT INTO texture_frames VALUES(?,?,?)",
                    params![id, n as i64, texture],
                ))?;
            }
        }
        _ => return Err(invalid("Invalid document kind")),
    }
    let body = zstd::bulk::compress(data, 1)?;
    sql(
        sql(db.prepare_cached("INSERT OR REPLACE INTO documents VALUES(?,?)"))?
            .execute(params![id, body]),
    )?;
    sql(
        sql(db.prepare_cached("UPDATE assets SET bytes=?,digest=? WHERE id=?"))?.execute(params![
            data.len() as i64,
            blake3::hash(data).to_hex().as_str(),
            id
        ]),
    )?;
    Ok(())
}
pub(in crate::library) fn edit(root: &Path, rev: &[u8], path: &str, data: &[u8]) -> io::Result<()> {
    write(root, Some(rev), |db| {
        store_document(db, path, data)?;
        sql(db.execute("UPDATE project SET revision=randomblob(32)", []))?;
        Ok(())
    })
}
