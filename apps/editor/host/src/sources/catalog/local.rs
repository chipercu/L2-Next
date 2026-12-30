//! Freeze the active metadata source into a project-local, read-only input set.
use super::*;
pub(in crate::sources) fn localize(content: &Path) -> io::Result<()> {
    let mut saved = Saved::load()?;
    let cfg = saved
        .list
        .iter_mut()
        .find(|s| s.id == saved.active)
        .ok_or_else(|| err("No active source"))?;
    let path = cfg
        .snapshot
        .as_ref()
        .ok_or_else(|| err("No metadata input"))?
        .canonicalize()?;
    let root = path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| err("Invalid metadata path"))?;
    let rev = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| err("Invalid revision"))?;
    let base = content
        .parent()
        .ok_or_else(|| err("No project"))?
        .join(".local")
        .join("source-data");
    if path.starts_with(&base) {
        return Err(err("Already local"));
    }
    let dest = base.join(rev);
    let index = dest.join("index").join(format!("{rev}.json"));
    let mut db: Registry = serde_json::from_slice(&fs::read(&path)?)?;
    let attr = root.join("attributes").join(format!("{rev}.json"));
    let mut data: Value = serde_json::from_slice(&fs::read(attr)?)?;
    if data["schema"] != 1 || data["revision"] != rev {
        return Err(err("Invalid attributes"));
    }
    data.as_object_mut().unwrap().retain(|k, _| {
        matches!(
            k.as_str(),
            "schema" | "revision" | "sequences" | "procedural" | "cubes"
        )
    });
    let textures = dest.join("textures");
    for d in [&textures, &dest.join("index"), &dest.join("attributes")] {
        fs::create_dir_all(d)?;
    }
    let mut linked = 0;
    let mut missing = 0;
    let mut names = std::collections::HashSet::new();
    for a in &mut db.assets {
        let Some(s) = &a.surface else { continue };
        let Some(d) = s["digest"]
            .as_str()
            .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        let (Some(w), Some(h), Some(n)) = (
            s["width"].as_u64(),
            s["height"].as_u64(),
            s["levels"].as_u64(),
        ) else {
            continue;
        };
        let name = format!("{d}-{w}x{h}-{n}.ktx2");
        if !names.insert(name.clone()) {
            continue;
        }
        let src = root.join("textures").join(&name);
        let dst = textures.join(&name);
        if !src.try_exists()? {
            missing += 1;
            continue;
        }
        if src.symlink_metadata()?.file_type().is_symlink() {
            return Err(err("Unexpected texture link"));
        }
        if !dst.try_exists()? {
            fs::hard_link(src, dst)?;
        }
        linked += 1;
    }
    println!("{linked} local texture names, {missing} unavailable");
    for (file, bytes) in [
        (index.clone(), serde_json::to_vec(&db)?),
        (
            dest.join("attributes").join(format!("{rev}.json")),
            serde_json::to_vec(&data)?,
        ),
    ] {
        if file.try_exists()? {
            if fs::read(file)? != bytes {
                return Err(err("Local source conflict"));
            }
        } else {
            use std::io::Write;
            fs::File::create_new(file)?.write_all(&bytes)?;
        }
    }
    let before = scan(cfg, &Job::default(), true)?;
    cfg.snapshot = Some(index.canonicalize()?);
    let after = scan(cfg, &Job::default(), false)?;
    if !after.warning.is_empty()
        || after.rows.is_empty()
        || after.rows.len() != before.rows.len()
        || after.metadata.profiles.len() != before.metadata.profiles.len()
    {
        return Err(err("Local source verification failed"));
    }
    println!(
        "Verified {} rows, {} profiles",
        after.rows.len(),
        after.metadata.profiles.len()
    );
    saved.save()
}
