fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = std::path::PathBuf::from(args.next().expect("content directory")).canonicalize()?;
    let client = std::path::PathBuf::from(args.next().expect("client directory")).canonicalize()?;
    l2_editor::library::import_client_data(&root, &client)
}
