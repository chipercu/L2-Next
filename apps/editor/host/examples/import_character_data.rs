use std::{env, io, path::Path};
fn main() -> io::Result<()> {
    let client = env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::other("Expected Salvation client directory"))?;
    let root = l2_editor::content_root(Path::new("."))?;
    l2_editor::library::import_character_data(&root, Path::new(&client))
}
