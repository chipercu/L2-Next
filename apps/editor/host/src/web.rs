//! Loopback-only preview for the generated WASM bundle.
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    time::Duration,
};

const ADDRESS: &str = "127.0.0.1:8038";
const INDEX: &str = include_str!("../web/index.html");

const WORKSPACE: &str = include_str!("../../protocol/workspace-v1.json");

fn embedded(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/" => Some((INDEX, "text/html; charset=utf-8")),
        "/api/v1/workspace" => Some((WORKSPACE, "application/json; charset=utf-8")),
        _ => None,
    }
}

const CSS_URL: &str = "/assets/styles/workspace.css";
const CSS_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../ui/assets/styles/workspace.css"
);

fn asset(path: &str) -> Option<(&str, &str)> {
    match path {
        CSS_URL => Some((CSS_PATH, "text/css; charset=utf-8")),
        "/ui.js" => Some(("ui.js", "text/javascript")),
        "/editor.js" => Some(("editor.js", "text/javascript")),
        "/editor_bg.wasm" => Some(("editor_bg.wasm", "application/wasm")),
        _ => None,
    }
}

fn respond(
    mut stream: TcpStream,
    root: &Path,
    library: &l2_editor::library::Library,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let mut reader = BufReader::with_capacity(8192, &stream);
    let mut line = String::new();
    use std::io::Read;
    reader.by_ref().take(4096).read_line(&mut line)?;
    let mut parts = line.split_ascii_whitespace();
    let path = match (parts.next(), parts.next(), parts.next()) {
        (Some("GET"), Some(p), Some("HTTP/1.1")) => p,
        _ => "",
    };
    let mut host_ok = false;
    let mut headers = reader.take(16384);
    loop {
        let mut header = String::new();
        if headers.read_line(&mut header)? == 0 {
            return Ok(());
        }
        if header == "\r\n" {
            break;
        }
        if let Some((key, value)) = header.split_once(':') {
            if key.eq_ignore_ascii_case("host") {
                host_ok = value.trim() == ADDRESS;
            }
        }
    }
    let path = if host_ok { path } else { "" };
    let (status, mime, length, mut data): (_, _, u64, Box<dyn Read>) =
        if let Some((body, mime)) = embedded(path) {
            ("200 OK", mime, body.len() as u64, Box::new(body.as_bytes()))
        } else if let Some((body, mime)) = library.response(path) {
            ("200 OK", mime, body.len() as u64, Box::new(body))
        } else if let Some((name, mime)) = asset(path) {
            let file = fs::File::open(root.join(name))?;
            ("200 OK", mime, file.metadata()?.len(), Box::new(file))
        } else {
            ("404 Not Found", "text/plain", 0, Box::new(io::empty()))
        };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        length
    )?;
    io::copy(&mut data, &mut stream)?;
    Ok(())
}

pub fn serve(library: l2_editor::library::Library) -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/editor-web");
    for file in ["ui.js", "editor.js", "editor_bg.wasm", CSS_PATH] {
        fs::metadata(root.join(file))?;
    }
    let listener = TcpListener::bind(ADDRESS)?;
    println!("http://{ADDRESS}/");
    for stream in listener.incoming() {
        if let Err(err) = respond(stream?, &root, &library) {
            eprintln!("{err}");
        }
    }
    Ok(())
}

#[test]
fn bundle_excludes_author_data() {
    assert_eq!(asset("/editor_bg.wasm").unwrap().1, "application/wasm");
    assert_eq!(asset("/ui.js").unwrap().1, "text/javascript");
    assert_eq!(asset(CSS_URL).unwrap().0, CSS_PATH);
    for path in [
        "/api/v1/workspace/../project.json",
        "/api/v1/workspace?path=content",
        "/api/v2/workspace",
        "/assets/styles/other.css",
        "/assets/styles/../Cargo.toml",
        "/content/map",
        "/../Cargo.toml",
        "/editor_bg.wasm/..",
        "/editor.js.map",
        "/ui.js.map",
        "/node_modules/react/index.js",
    ] {
        assert!(asset(path).is_none() && embedded(path).is_none());
    }
}

#[test]
fn workspace_is_an_embedded_preview_only() {
    let (body, mime) = embedded("/api/v1/workspace").unwrap();
    assert_eq!(mime, "application/json; charset=utf-8");
    assert_eq!(body, WORKSPACE);
    assert!(!body.contains("content/"));
    assert!(asset("/api/v1/workspace").is_none());
}
