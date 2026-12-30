use super::*;

// Startup hint only. Explicit Rescan and import always read the original bytes.
pub(super) fn key(cfg: &Config, files: &[PathBuf]) -> Option<String> {
    let mut h = blake3::Hasher::new();
    // Invalidate catalogs built before VertMesh support.
    h.update(b"catalog-9");
    let attributes = cfg.snapshot.as_ref().and_then(|p| {
        Some(
            p.parent()?
                .parent()?
                .join("attributes")
                .join(format!("{}.json", p.file_stem()?.to_str()?)),
        )
    });
    for p in files
        .iter()
        .chain(cfg.snapshot.iter())
        .chain(attributes.iter().filter(|p| p.is_file()))
    {
        let m = p.metadata().ok()?;
        let t = m
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        h.update(p.as_os_str().as_encoded_bytes());
        h.update(&m.len().to_le_bytes());
        h.update(&t.as_nanos().to_le_bytes());
    }
    Some(h.finalize().to_hex().to_string())
}
pub(super) fn path(cfg: &Config) -> Option<PathBuf> {
    Some(location().ok()?.with_file_name(format!(
        "catalog-{}.json",
        blake3::hash(cfg.root.as_os_str().as_encoded_bytes()).to_hex()
    )))
}
pub(super) fn load(cfg: &Config, key: &str) -> Option<Catalog> {
    let raw = fs::read(path(cfg)?).ok()?;
    let (header, data) = raw.split_at_checked(128)?;
    if &header[..64] != key.as_bytes() || &header[64..] != blake3::hash(data).to_hex().as_bytes() {
        return None;
    }
    let mut cat: Catalog = serde_json::from_slice(data).ok()?;
    if cat.rows.iter().any(|r| r.package >= cat.packages.len()) {
        return None;
    }
    cat.revision = uid();
    cat.resolve();
    Some(cat)
}
pub(super) fn save(cfg: &Config, key: &str, c: &Catalog) -> Option<()> {
    let p = path(cfg)?;
    fs::create_dir_all(p.parent()?).ok()?;
    let data = serde_json::to_vec(c).ok()?;
    let tmp = p.with_extension(uid());
    let result = (|| {
        use std::io::Write;
        let mut out = fs::File::create_new(&tmp).ok()?;
        write!(out, "{}{}", key, blake3::hash(&data).to_hex()).ok()?;
        out.write_all(&data).ok()?;
        drop(out);
        fs::rename(&tmp, p).ok()
    })();
    if result.is_none() {
        let _ = fs::remove_file(tmp);
    }
    result
}
