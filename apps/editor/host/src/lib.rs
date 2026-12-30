//! Read-only project discovery. The host never creates missing author data.
pub mod library;
pub mod sources;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn content_root(project: &Path) -> io::Result<PathBuf> {
    let path = project.canonicalize()?.join("content");
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_dir() || path.canonicalize()? != path {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a local content directory",
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_requires_an_existing_content_directory() {
        let root = std::env::temp_dir().join(format!("l2-next-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        assert_eq!(
            content_root(&root).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let content = root.join("content");
        fs::write(&content, b"").unwrap();
        assert_eq!(
            content_root(&root).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        fs::remove_file(&content).unwrap();
        fs::create_dir(&content).unwrap();
        assert_eq!(
            content_root(&root).unwrap(),
            content.canonicalize().unwrap()
        );
        fs::remove_dir(content).unwrap();
        fs::remove_dir(root).unwrap();
    }
}

mod workers;
