fn main() -> std::io::Result<()> {
    let project = std::env::args_os().nth(1).unwrap_or_else(|| ".".into());
    let content = l2_editor::content_root(std::path::Path::new(&project))?;
    println!("Content: {}", content.display());
    Ok(())
}
