mod web;
use l2_editor::{
    content_root,
    library::{self, Library},
};
use std::{
    io,
    path::{Path, PathBuf},
};

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let cmd = args.next().unwrap_or_else(|| ".".into());
    if cmd == "--import-effects" {
        let client = args
            .next()
            .ok_or_else(|| io::Error::other("Client folder"))?;
        return library::import_effects(&content_root(Path::new("."))?, Path::new(&client));
    }
    if cmd == "--import-client-data" {
        let client = args
            .next()
            .ok_or_else(|| io::Error::other("Client folder"))?;
        return library::import_client_data(&content_root(Path::new("."))?, Path::new(&client));
    }
    if cmd == "--import-cloth" {
        let client = args
            .next()
            .ok_or_else(|| io::Error::other("Client folder"))?;
        return library::import_cloth(&content_root(Path::new("."))?, Path::new(&client));
    }
    if cmd == "--import-equipment" {
        let client = args
            .next()
            .ok_or_else(|| io::Error::other("Client folder"))?;
        let items = args
            .next()
            .ok_or_else(|| io::Error::other("Item XML folder"))?;
        return library::import_equipment(
            &content_root(Path::new("."))?,
            Path::new(&client),
            Path::new(&items),
            args.next().map(PathBuf::from).as_deref(),
        );
    }
    if cmd == "--source-localize" {
        return l2_editor::sources::localize(&content_root(Path::new("."))?);
    }
    if cmd == "--source-add" {
        let path = args
            .next()
            .ok_or_else(|| io::Error::other("Expected client folder"))?;
        let name = args
            .next()
            .ok_or_else(|| io::Error::other("Expected connection name"))?;
        return l2_editor::sources::register(
            &content_root(Path::new("."))?,
            Path::new(&path),
            name.to_string_lossy().into(),
            args.next().map(PathBuf::from),
        );
    }
    if cmd == "--web" || cmd == "--init-library" {
        let root = content_root(Path::new("."))?;
        if cmd == "--web" {
            return web::serve(&root, Library::open(&root)?);
        }
        let sources: Vec<_> = args.map(PathBuf::from).collect();
        library::init(&root, &sources)?;
    }
    let root = content_root(if cmd == "--init-library" {
        Path::new(".")
    } else {
        Path::new(&cmd)
    })?;
    println!(
        "Content: {} ({} models)",
        root.display(),
        Library::open(&root)?.count()
    );
    Ok(())
}
