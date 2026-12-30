//! Loopback-only preview for the generated WASM bundle.
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    time::Duration,
};

// Separate local previews can run alongside the main editor.
const DEFAULT_PORT: u16 = 8038;
const INDEX: &str = include_str!("../web/index.html");

fn embedded(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/" => Some((INDEX, "text/html; charset=utf-8")),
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
    content: &Path,
    library: &mut l2_editor::library::Library,
    sources: &mut l2_editor::sources::Sources,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let mut reader = BufReader::with_capacity(8192, &stream);
    let mut line = String::new();
    use std::io::Read;
    // A confirmed batch carries up to 4096 decimal export references.
    reader.by_ref().take(40 * 1024).read_line(&mut line)?;
    let mut parts = line.split_ascii_whitespace();
    let method = parts.next();
    let path = match (method, parts.next(), parts.next()) {
        (Some("GET" | "POST"), Some(p), Some("HTTP/1.1")) => p,
        _ => "",
    };
    let address = stream.local_addr()?.to_string();
    let mut host_ok = false;
    let mut origin = false;
    let mut filename = String::new();
    let mut size = None;
    let mut headers = reader.by_ref().take(16384);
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
                host_ok = value.trim() == address;
            } else if key.eq_ignore_ascii_case("origin") {
                origin = value.trim() == format!("http://{address}");
            } else if key.eq_ignore_ascii_case("x-l2-package") {
                filename = value.trim().to_owned();
            } else if key.eq_ignore_ascii_case("content-length") {
                size = value.trim().parse::<usize>().ok();
            }
        }
    }
    let path = if host_ok { path } else { "" };
    if method == Some("POST") {
        let mut streaming = false;
        let result = (|| -> io::Result<Vec<u8>> {
            if origin && path == "/api/v1/sources" {
                let len = size
                    .filter(|n| (1..=2 * 1024 * 1024).contains(n))
                    .ok_or_else(|| io::Error::other("Invalid request size"))?;
                let mut body = vec![0; len];
                reader.read_exact(&mut body)?;
                let q: serde_json::Value = serde_json::from_slice(&body)?;
                if q["op"] != "importSelection" {
                    return sources.api(q, library, &mut |_| Ok(()));
                }
                streaming = true;
                let mut writer = &stream;
                writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
                return sources.api(q, library, &mut |event| {
                    let mut line = serde_json::to_vec(&event)?;
                    line.push(b'\n');
                    writer.write_all(&line)
                });
            }
            let Some(selection) = path
                .strip_prefix("/api/v1/static-mesh/")
                .filter(|_| origin && !filename.is_empty())
            else {
                return Err(io::Error::other("Invalid local import request"));
            };
            let length = size
                .filter(|n| (1..=256 * 1024 * 1024).contains(n))
                .ok_or_else(|| io::Error::other("Expected 1 byte to 256 MiB"))?;
            let mut data = Vec::new();
            reader.take(length as u64).read_to_end(&mut data)?;
            if data.len() != length {
                return Err(io::Error::other("Incomplete package"));
            }
            l2_editor::library::static_mesh(content, library, &filename, &data, selection)
        })();
        let (status, body) = match result {
            Ok(body) => ("200 OK", body),
            Err(e) => (
                "400 Bad Request",
                serde_json::to_vec(&serde_json::json!({"error":e.to_string()}))?,
            ),
        };
        if streaming {
            stream.write_all(&body)?;
            return stream.write_all(b"\n");
        }
        let content_type = if body.starts_with(b"L2TX") {
            "application/octet-stream"
        } else {
            "application/json"
        };
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        return stream.write_all(&body);
    }
    let (status, mime, length, mut data): (_, _, u64, Box<dyn Read>) = if let Some((body, mime)) =
        embedded(path)
    {
        ("200 OK", mime, body.len() as u64, Box::new(body.as_bytes()))
    } else if let Some(body) = sources.preview_bytes(path) {
        let mime = if path.ends_with(".glb") {
            "model/gltf-binary"
        } else {
            "image/png"
        };
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        return stream.write_all(&body);
    } else if let Some((body, mime)) = library.response(path) {
        (
            "200 OK",
            mime,
            body.len() as u64,
            Box::new(std::io::Cursor::new(body)),
        )
    } else if let Some(id) = path
        .strip_prefix("/assets/textures/")
        .and_then(|p| p.strip_suffix(".l2anim"))
    {
        let data = library.animation_page(
            content,
            id.split_once('.')
                .ok_or_else(|| io::Error::other("Invalid clip request"))?
                .0,
        )?;
        (
            "200 OK",
            "application/octet-stream",
            data.len() as u64,
            Box::new(io::Cursor::new(data)),
        )
    } else if let Some((file, mime)) = library.audio_file(content, path) {
        ("200 OK", mime, file.metadata()?.len(), Box::new(file))
    } else if let Some(image) = library.texture_image(content, path) {
        (
            "200 OK",
            "image/png",
            image.len() as u64,
            Box::new(io::Cursor::new(image)),
        )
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

pub fn serve(content: &Path, mut library: l2_editor::library::Library) -> io::Result<()> {
    let root = content
        .parent()
        .ok_or_else(|| io::Error::other("Project root missing"))?
        .join("target/editor-web");
    for file in ["ui.js", "editor.js", "editor_bg.wasm", CSS_PATH] {
        fs::metadata(root.join(file))?;
    }
    let port = match std::env::var("L2_EDITOR_PORT") {
        Ok(value) => value.parse::<u16>().map_err(io::Error::other)?,
        Err(_) => DEFAULT_PORT,
    };
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))?;
    let mut sources = l2_editor::sources::Sources::new(content)?;
    println!("http://{}/", listener.local_addr()?);
    for stream in listener.incoming() {
        if let Err(err) = respond(stream?, &root, content, &mut library, &mut sources) {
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
fn no_embedded_workspace() {
    assert!(embedded("/api/v1/workspace").is_none());
}
