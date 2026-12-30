use super::*;
// Wire format: L2TX, LE header length, UTF-8 JSON, then RGBA8 or big-endian G16.
fn frame(header: serde_json::Value, pixels: &[u8]) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&header)?;
    let mut out = Vec::with_capacity(8 + bytes.len() + pixels.len());
    out.extend_from_slice(b"L2TX");
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&bytes);
    out.extend_from_slice(pixels);
    Ok(out)
}
use serde_json::json;

#[cfg(test)]
fn encode(w: usize, h: usize, rgba: &[u8]) -> io::Result<Vec<u8>> {
    encode_pixels(w, h, rgba, false)
}
pub(crate) fn encode_pixels(w: usize, h: usize, rgba: &[u8], gray: bool) -> io::Result<Vec<u8>> {
    encode_for_preview(w, h, rgba, gray, false)
}

pub(crate) fn encode_for_preview(
    w: usize,
    h: usize,
    rgba: &[u8],
    gray: bool,
    preview: bool,
) -> io::Result<Vec<u8>> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, w as u32, h as u32);
    if preview {
        encoder.set_compression(png::Compression::Fastest);
    }
    encoder.set_color(if gray {
        png::ColorType::Grayscale
    } else {
        png::ColorType::Rgba
    });
    encoder.set_depth(if gray {
        png::BitDepth::Sixteen
    } else {
        png::BitDepth::Eight
    });
    encoder
        .write_header()
        .map_err(io::Error::other)?
        .write_image_data(rgba)
        .map_err(io::Error::other)?;
    Ok(bytes)
}

pub fn texture(
    root: &Path,
    lib: &mut Library,
    source: &str,
    name: &str,
    data: &[u8],
    reference: i32,
    selection: &str,
) -> io::Result<Vec<u8>> {
    if name.is_empty() || name.len() > 512 || data.len() > 256 * 1024 * 1024 {
        return Err(invalid("Invalid texture input"));
    }
    if let Some(level) = selection.strip_prefix("mip/") {
        let index = level
            .parse::<usize>()
            .map_err(|_| invalid("Unknown mip level"))?;
        let p = l2_import::package::parse(data).map_err(invalid)?;
        let mip = l2_import::package::texture::decode_level(&p, data, source, reference, index)
            .map_err(invalid)?;
        return frame(
            json!({"w":mip.width,"h":mip.height,"format":mip.format,"level":index}),
            &mip.pixels,
        );
    }
    let l2_import::package::texture::Decoded {
        width: w,
        height: h,
        pixels,
        animation,
        levels: mips,
        format,
    } = l2_import::package::texture::decode(data, source, reference).map_err(invalid)?;

    let old = import::manifest(root)?;
    let mut project: Project = registry::read(
        root,
        old.as_deref().ok_or_else(|| invalid("Project required"))?,
    )?;
    let id = format!("tex-{}", &blake3::hash(source.as_bytes()).to_hex()[..32]);
    let (path, leaf) = AssetFormat::Texture.destination(name)?;

    let mut key = blake3::Hasher::new();
    key.update(source.as_bytes())
        .update(data)
        .update(old.as_ref().unwrap());
    let state = if let Some(asset) = project
        .assets
        .iter()
        .find(|a| a.id == id || a.path.to_lowercase() == path.to_lowercase())
    {
        let current = read_limited(&local(root, &asset.path)?, 24 << 20)?;
        key.update(&current);
        if asset.source == source && current == encode_pixels(w, h, &pixels, format == "G16")? {
            "same"
        } else {
            "conflict"
        }
    } else if root.join(&path).try_exists()? {
        "conflict"
    } else {
        "new"
    };
    let token = key.finalize().to_hex().to_string();
    if selection == "preview" {
        return frame(
            json!({"animation":{"next":animation.next,"minFrameRate":animation.min,"maxFrameRate":animation.max,"primeCount":animation.prime},"id":id,"name":name,"w":w,"h":h,"format":format,"levels":mips,"state":state,"token":token,"path":path}),
            &pixels,
        );
    }
    if selection != token || state != "new" {
        return Err(invalid("Stale or conflicting plan"));
    }
    let png = encode_pixels(w, h, &pixels, format == "G16")?;
    let hash = blake3::hash(&png).to_hex().to_string();
    project.assets.push(Asset {
        id: id.clone(),
        kind: "texture".into(),
        path: path.clone(),
        name: leaf.to_string(),
        source: source.into(),
        imported_blake3: hash,
    });
    *lib = import::publish(root, old, project, vec![(path, png)])?;
    Ok(serde_json::to_vec(&json!({"id":id}))?)
}
#[test]
fn hidden_rgb_roundtrip() {
    let b = encode(2, 1, &[8, 7, 6, 0, 1, 2, 3, 128]).unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(b))
        .read_info()
        .unwrap();
    let mut out = [0; 8];
    decoder.next_frame(&mut out).unwrap();
    assert_eq!(out, [8, 7, 6, 0, 1, 2, 3, 128]);
}

#[test]
fn import_edit_rebuild() {
    use std::time::{Duration, SystemTime};
    let dir = std::env::temp_dir().join(format!(
        "l2-tex-{}",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap().join("content");
    fs::create_dir(&root).unwrap();
    registry::fixture(
        &root,
        &mut Project {
            version: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let mut lib = Library::open(&root).unwrap();
    let mut index = Index::open(&root).unwrap();
    assert_eq!(index.query(&root, "").unwrap(), json!([]));
    let bytes = package_fixture();
    let stage = || {
        let d = l2_import::package::texture::decode(&bytes, "Test", 1).unwrap();
        let png = encode_pixels(d.width, d.height, &d.pixels, false).unwrap();
        let mut b = Batch::new(&root).unwrap();
        let added = b
            .attempt(|b| b.texture("Test.utx#Engine.Texture:Test.Pixel", "Test.Pixel", png))
            .unwrap();
        (b, added)
    };
    let (b, added) = stage();
    assert!(added);
    assert!(
        b.finish(&mut lib, json!({}), "outdated", &mut |_| Ok(()))
            .is_err()
    );
    assert!(!root.join("textures").exists());
    assert!(
        texture(
            &root,
            &mut lib,
            "bad",
            "bad",
            &encode(1, 1, &[0; 4]).unwrap(),
            1,
            "preview"
        )
        .is_err()
    );
    assert!(texture(&root, &mut lib, "bad", "bad", &bytes, 2, "preview").is_err());
    let run = |lib: &mut Library, key: &str| -> serde_json::Value {
        let data = texture(
            &root,
            lib,
            "Test.utx#Engine.Texture:Test.Pixel",
            "Test.Pixel",
            &bytes,
            1,
            key,
        )
        .unwrap();
        if key != "preview" {
            return serde_json::from_slice(&data).unwrap();
        }
        assert_eq!(&data[..4], b"L2TX");
        let end = 8 + u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        assert_eq!(&data[end..], &[0, 1, 2, 255]);
        serde_json::from_slice(&data[8..end]).unwrap()
    };
    let p = run(&mut lib, "preview");
    assert_eq!(p["state"], "new");
    let token = p["token"].as_str().unwrap();
    run(&mut lib, token);
    assert_eq!(run(&mut lib, "preview")["state"], "same");
    assert!(!stage().1);
    assert_eq!(p["path"], "textures/Test/Pixel.png");
    let file = root.join(p["path"].as_str().unwrap());
    let first = index.query(&root, "").unwrap();
    assert_eq!(first[0]["name"], "Pixel");
    let url = format!(
        "/assets/textures/{}.png?v=1",
        first[0]["id"].as_str().unwrap()
    );
    assert_eq!(
        lib.texture_image(&root, &url).unwrap(),
        fs::read(&file).unwrap()
    );
    assert!(
        lib.texture_image(&root, "/assets/textures/../project.json.png")
            .is_none()
    );
    let edit = encode(1, 1, &[20, 9, 2, 127]).unwrap();
    fs::write(&file, &edit).unwrap();
    assert_eq!(lib.texture_image(&root, &url).unwrap(), edit);
    for _ in 0..80 {
        if index.query(&root, "").unwrap()[0]["modified"] == true {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(index.query(&root, "").unwrap()[0]["modified"], true);
    assert_eq!(run(&mut lib, "preview")["state"], "conflict");
    assert!(
        texture(
            &root,
            &mut lib,
            "Test.utx#Engine.Texture:Test.Pixel",
            "Test.Pixel",
            &bytes,
            1,
            token
        )
        .is_err()
    );
    assert_eq!(fs::read(file).unwrap(), edit);
    drop(index);

    let mut fresh = Index::open(&root).unwrap();
    assert_eq!(fresh.query(&root, "").unwrap()[0]["id"], p["id"]);
    drop(fresh);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
fn package_fixture() -> Vec<u8> {
    // UE2 123/12. One BGRA mip, Engine.Texture imported through Engine.
    let mut b = vec![0; 36];
    for name in [
        "None", "Engine", "Texture", "Format", "Pixel", "Core", "Class", "Package",
    ] {
        b.push(name.len() as u8 + 1);
        b.extend(name.as_bytes());
        b.extend([0; 5]);
    }
    let imports = b.len() as u32;
    b.extend([5, 7, 0, 0, 0, 0, 1, 5, 6, 255, 255, 255, 255, 2]);
    let exports = b.len() as u32;
    let offset = exports + 14;
    b.extend([
        0x82,
        0,
        0,
        0,
        0,
        0,
        4,
        0,
        0,
        0,
        0,
        24,
        64 | (offset as u8 & 63),
        (offset >> 6) as u8,
    ]);
    b.extend([3, 1, 5, 0, 1]);
    b.extend((offset + 14).to_le_bytes());
    b.extend([4, 2, 1, 0, 255]);
    b.extend(1u32.to_le_bytes());
    b.extend(1u32.to_le_bytes());
    b.extend([0, 0]);
    for (i, v) in [
        0x9e2a83c1u32,
        123 | (12 << 16),
        0,
        8,
        36,
        1,
        exports,
        2,
        imports,
    ]
    .into_iter()
    .enumerate()
    {
        b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

#[test]
fn gray16_round_trip_preserves_low_byte() {
    let mut b = package_fixture();
    let pos = b.len() - 24;
    b[pos + 2] = 10;
    b[pos + 10..pos + 14].copy_from_slice(&[0x34, 0x12, 0x35, 0x12]);
    b[pos + 14] = 2;
    let d = l2_import::package::texture::decode(&b, "Test", 1).unwrap();
    assert_eq!(d.format, "G16");
    let encoded = encode_pixels(d.width, d.height, &d.pixels, true).unwrap();
    let mut png = png::Decoder::new(std::io::Cursor::new(encoded))
        .read_info()
        .unwrap();
    let mut data = [0; 4];
    let out = png.next_frame(&mut data).unwrap();
    assert_eq!(out.bit_depth, png::BitDepth::Sixteen);
    assert_eq!(out.color_type, png::ColorType::Grayscale);
    assert_eq!(data, [0x12, 0x34, 0x12, 0x35]);
}

#[test]
fn preview_reads_the_original_lower_mip_and_rejects_bad_extents() {
    let mut data = package_fixture();
    let start = data.len() - 24;
    data[start - 3] = 47;
    data[start + 4] = 2;
    data[start + 5..start + 9].copy_from_slice(&((start + 18) as u32).to_le_bytes());
    data[start + 9] = 8;
    data.splice(start + 14..start + 14, [0, 0, 0, 255]);
    data[start + 18] = 2;
    data[start + 26] = 1;
    data.extend(((start + 37) as u32).to_le_bytes());
    data.extend([4, 33, 22, 11, 0]);
    data.extend(1u32.to_le_bytes());
    data.extend(1u32.to_le_bytes());
    data.extend([0, 0]);
    let package = l2_import::package::parse(&data).unwrap();
    let decode = |b: &[u8], n| l2_import::package::texture::decode_level(&package, b, "Test", 1, n);
    let top = decode(&data, 0).unwrap();
    assert_eq!((top.width, top.height, top.levels), (2, 1, 2));
    assert_eq!(decode(&data, 1).unwrap().pixels, [11, 22, 33, 0]);
    assert!(decode(&data, 2).is_err());
    data[start + 28] += 1;
    assert!(decode(&data, 0).is_err());
}

#[test]
fn preview_compression_preserves_rgba_and_gray16() {
    for gray in [false, true] {
        let pixels: Vec<u8> = (0..17 * 19 * if gray { 2 } else { 4 })
            .map(|i| (i * 37) as u8)
            .collect();
        for preview in [true, false] {
            let bytes = encode_for_preview(17, 19, &pixels, gray, preview).unwrap();
            let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
                .read_info()
                .unwrap();
            let mut result = vec![0; pixels.len()];
            let info = reader.next_frame(&mut result).unwrap();
            assert_eq!((info.width, info.height), (17, 19));
            assert_eq!(info.buffer_size(), pixels.len());
            assert_eq!(result, pixels);
        }
    }
}
