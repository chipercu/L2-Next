use super::*;
use material::SurfaceRef;
use mesh_settings::{Collision, Socket};

pub(super) fn save(db: &Connection, p: &Project, id: &str) -> rusqlite::Result<()> {
    for table in [
        "mesh_settings",
        "mesh_lods",
        "assignments",
        "sound_settings",
        "texture_settings",
    ] {
        db.prepare_cached(&format!("DELETE FROM {table} WHERE id=?"))?
            .execute([id])?;
    }
    if let Some(m) = p.mesh_settings.get(id) {
        let kind = match m.collision {
            Collision::None => "none",
            Collision::Bounds => "bounds",
            Collision::Triangles => "triangles",
            Collision::Original => "original",
        };
        db.prepare_cached("INSERT INTO mesh_settings VALUES(?,?,?,?,?,?)")?
            .execute(params![
                id,
                kind,
                m.original[0],
                m.original[1],
                m.distances[0],
                m.distances[1]
            ])?;
        let mut param = db.prepare_cached("INSERT INTO mesh_parameters VALUES(?,?,?,?)")?;
        for (kind, values) in [("flag", &m.flags), ("override", &m.overrides)] {
            for (k, v) in values {
                param.execute(params![id, kind, k, v])?;
            }
        }
        for (k, v) in &m.numbers {
            param.execute(params![id, "number", k, v])?;
        }
        let mut socket =
            db.prepare_cached("INSERT INTO mesh_sockets VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
        for (n, s) in m.sockets.iter().enumerate() {
            let [x, y, z] = s.position;
            let [a, b, c] = s.rotation;
            let [u, v, w] = s.scale;
            socket.execute(params![
                id, n as i64, s.name, s.bone, x, y, z, a, b, c, u, v, w
            ])?;
        }
        let mut point = db.prepare_cached("INSERT INTO mesh_hull VALUES(?,?,?,?,?)")?;
        for (n, [x, y, z]) in m.hull.iter().flatten().enumerate() {
            point.execute(params![id, n as i64, x, y, z])?;
        }
    }
    for (skinned, levels) in [
        (false, p.lods.get(id)),
        (true, p.mesh_settings.get(id).map(|s| &s.skeletal_lods)),
    ] {
        for (n, target) in levels.into_iter().flatten().enumerate() {
            db.prepare_cached("INSERT INTO mesh_lods VALUES(?,?,?,?)")?
                .execute(params![id, skinned, n as i64, target])?;
        }
    }
    for (slot, r) in p.assignments.get(id).into_iter().flatten() {
        let (kind, target) = match r {
            SurfaceRef::None => ("none", None),
            SurfaceRef::Texture(x) => ("texture", Some(x)),
            SurfaceRef::Material(x) => ("material", Some(x)),
        };
        db.prepare_cached("INSERT INTO assignments VALUES(?,?,?,?)")?
            .execute(params![id, *slot as i64, kind, target])?;
    }
    if let Some(s) = p.sound_settings.get(id) {
        db.prepare_cached("INSERT INTO sound_settings VALUES(?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![
                id, s.category, s.volume, s.pitch, s.repeat, s.spatial, s.near, s.far, s.priority,
                s.loading
            ])?;
    }
    if let Some(t) = p.texture_modes.get(id) {
        for (custom, s) in [(false, Some(t.source)), (true, t.custom)] {
            if let Some(d) = s {
                let mode = match d.mode {
                    TextureMode::Opaque => "opaque",
                    TextureMode::Blend => "blend",
                    TextureMode::Mask => "mask",
                };
                db.prepare_cached("INSERT INTO texture_settings VALUES(?,?,?,?,?)")?
                    .execute(params![id, custom, mode, d.alpha_ref, d.two_sided])?;
            }
        }
    }
    Ok(())
}
pub(super) fn load(db: &Connection, p: &mut Project) -> rusqlite::Result<()> {
    let bad = || rusqlite::Error::InvalidQuery;
    macro_rules! each {
        ($sql:expr,$id:ident,$r:ident,$body:block) => {{
            let mut stmt = db.prepare($sql)?;
            let mut rows = stmt.query([])?;
            while let Some($r) = rows.next()? {
                let $id: String = $r.get(0)?;
                $body
            }
        }};
    }
    each!("SELECT * FROM mesh_settings", id, r, {
        let collision = match r.get::<_, String>(1)?.as_str() {
            "none" => Collision::None,
            "bounds" => Collision::Bounds,
            "triangles" => Collision::Triangles,
            "original" => Collision::Original,
            _ => return Err(bad()),
        };
        p.mesh_settings.insert(
            id,
            mesh_settings::Settings {
                collision,
                original: [r.get(2)?, r.get(3)?],
                distances: [r.get(4)?, r.get(5)?],
                ..Default::default()
            },
        );
    });
    each!("SELECT * FROM mesh_parameters", id, r, {
        let m = p.mesh_settings.get_mut(&id).ok_or_else(bad)?;
        let name = r.get(2)?;
        let value: f32 = r.get(3)?;
        match r.get::<_, String>(1)?.as_str() {
            "flag" => {
                m.flags.insert(name, value != 0.);
            }
            "override" => {
                m.overrides.insert(name, value != 0.);
            }
            "number" => {
                m.numbers.insert(name, value);
            }
            _ => return Err(bad()),
        }
    });
    each!("SELECT * FROM mesh_sockets ORDER BY id,pos", id, r, {
        p.mesh_settings
            .get_mut(&id)
            .ok_or_else(bad)?
            .sockets
            .push(Socket {
                name: r.get(2)?,
                bone: r.get(3)?,
                position: [r.get(4)?, r.get(5)?, r.get(6)?],
                rotation: [r.get(7)?, r.get(8)?, r.get(9)?],
                scale: [r.get(10)?, r.get(11)?, r.get(12)?],
            });
    });
    each!("SELECT * FROM mesh_hull ORDER BY id,pos", id, r, {
        let m = p.mesh_settings.get_mut(&id).ok_or_else(bad)?;
        let i = r.get::<_, u32>(1)? as usize;
        if i % 3 == 0 {
            m.hull.push([[0.; 3]; 3]);
        }
        m.hull.get_mut(i / 3).ok_or_else(bad)?[i % 3] = [r.get(2)?, r.get(3)?, r.get(4)?];
    });
    each!("SELECT * FROM mesh_lods ORDER BY id,skeletal,pos", id, r, {
        if r.get::<_, bool>(1)? {
            p.mesh_settings
                .get_mut(&id)
                .ok_or_else(bad)?
                .skeletal_lods
                .push(r.get(3)?);
        } else {
            p.lods.entry(id).or_default().push(r.get(3)?);
        }
    });
    each!("SELECT * FROM assignments", id, r, {
        let value = match r.get::<_, String>(2)?.as_str() {
            "none" => SurfaceRef::None,
            "texture" => SurfaceRef::Texture(r.get(3)?),
            "material" => SurfaceRef::Material(r.get(3)?),
            _ => return Err(bad()),
        };
        p.assignments
            .entry(id)
            .or_default()
            .insert(r.get::<_, u32>(1)? as usize, value);
    });
    each!("SELECT * FROM sound_settings", id, r, {
        p.sound_settings.insert(
            id,
            sound::Settings {
                category: r.get(1)?,
                volume: r.get(2)?,
                pitch: r.get(3)?,
                repeat: r.get(4)?,
                spatial: r.get(5)?,
                near: r.get(6)?,
                far: r.get(7)?,
                priority: r.get(8)?,
                loading: r.get(9)?,
            },
        );
    });
    each!(
        "SELECT * FROM texture_settings ORDER BY id,custom",
        id,
        r,
        {
            let mode = match r.get::<_, String>(2)?.as_str() {
                "opaque" => TextureMode::Opaque,
                "blend" => TextureMode::Blend,
                "mask" => TextureMode::Mask,
                _ => return Err(bad()),
            };
            let d = DisplaySettings {
                mode,
                alpha_ref: r.get(3)?,
                two_sided: r.get(4)?,
            };
            if r.get::<_, bool>(1)? {
                p.texture_modes.get_mut(&id).ok_or_else(bad)?.custom = Some(d);
            } else {
                p.texture_modes.insert(
                    id,
                    TextureDisplay {
                        source: d,
                        custom: None,
                    },
                );
            }
        }
    );
    Ok(())
}
