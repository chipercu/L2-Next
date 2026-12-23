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
    if cmd == "--web" || cmd == "--init-library" {
        let root = content_root(Path::new("."))?;
        if cmd == "--web" {
            return web::serve(Library::open(&root)?);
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
