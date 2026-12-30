//! Editor imports either the original crest BLOB or ExPledgeEmblem bodies
//! after transport framing and opcode removal. Never connect the editor to SQL.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use l2_import::package::texture::{Format, Mip};
use serde_json::{Value, json};
const BLOCK: usize = 14336;
const LIMIT: usize = 65664;
type R<T> = Result<T, &'static str>;
fn word(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}

fn assemble(files: Vec<Vec<u8>>) -> R<(String, Vec<u8>)> {
    if files.len() == 1 && files[0].starts_with(b"DDS ") {
        let bytes = files.into_iter().next().unwrap();
        return Ok((
            format!("dds_{}", &blake3::hash(&bytes).to_hex()[..16]),
            bytes,
        ));
    }
    let mut identity = None;
    let mut parts: [Option<Vec<u8>>; 5] = Default::default();
    for mut b in files {
        if b.len() < 24 {
            return Err("Неполный заголовок ExPledgeEmblem");
        }
        let key = (word(&b, 0), word(&b, 4), word(&b, 8));
        if identity.replace(key).is_some_and(|v| v != key) {
            return Err("Выбраны фрагменты разных гербов");
        }
        let i = word(&b, 12);
        let n = word(&b, 20);
        if i >= 5
            || word(&b, 16) != LIMIT
            || n == 0
            || n > BLOCK
            || n + 24 != b.len()
            || i * BLOCK + n > LIMIT
            || parts[i].is_some()
        {
            return Err("Некорректный фрагмент герба");
        }
        parts[i] = Some(b.split_off(24));
    }
    let (server, clan, crest) = identity.ok_or("Нет данных герба")?;
    let mut data = Vec::new();
    for (i, part) in parts.into_iter().enumerate() {
        if let Some(part) = part {
            if data.len() != i * BLOCK {
                return Err("Пропущен фрагмент герба");
            }
            data.extend(part)
        }
    }
    Ok((format!("s{server}_clan{clan}_crest{crest}"), data))
}

fn pixels(b: &[u8]) -> R<(usize, usize, Vec<u8>)> {
    if !(128..=LIMIT).contains(&b.len())
        || !b.starts_with(b"DDS ")
        || word(b, 4) != 124
        || word(b, 76) != 32
        || word(b, 28) > 1
        || word(b, 112) != 0
        || word(b, 24) > 1
    {
        return Err("Ожидается плоский DDS герба без дополнительных уровней");
    }
    let (w, h) = (word(b, 16), word(b, 12));
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
        return Err("Размер герба вне диапазона");
    }
    let fmt = match &b[84..88] {
        b"DXT1" => Format::Dxt1,
        b"DXT3" => Format::Dxt3,
        b"DXT5" => Format::Dxt5,
        _ if word(b, 80) & 64 != 0
            && word(b, 88) == 32
            && word(b, 92) == 0xff0000
            && word(b, 96) == 0xff00
            && word(b, 100) == 255
            && word(b, 104) == 0xff000000 =>
        {
            Format::Bgra8
        }
        _ => return Err("Нужен DDS DXT1, DXT3, DXT5 или BGRA8"),
    };
    let rgba = Mip {
        w,
        h,
        data: &b[128..],
    }
    .rgba(fmt, None)?;
    Ok((w, h, rgba))
}
impl Library {
    pub(crate) fn import_emblem(&mut self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let files = q["files"]
            .as_array()
            .filter(|a| (1..=5).contains(&a.len()))
            .ok_or_else(|| invalid("Выберите DDS или до пяти фрагментов"))?;
        let files = files
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| s.len() <= LIMIT * 2)
                    .and_then(|s| STANDARD.decode(s).ok())
                    .ok_or_else(|| invalid("Неверные данные герба"))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let (name, data) = assemble(files).map_err(invalid)?;
        let (w, h, rgba) = pixels(&data).map_err(invalid)?;
        let png = texture::encode_pixels(w, h, &rgba, false)?;
        let source = format!("ExPledgeEmblem/{name}");
        let id = format!("tex-{}", &blake3::hash(source.as_bytes()).to_hex()[..32]);
        let path = format!("textures/ClanEmblems/{name}.png");
        let old = import::manifest(root)?;
        let mut project: Project =
            registry::read(root, old.as_deref().ok_or_else(|| invalid("Нет проекта"))?)?;
        let hash = blake3::hash(&png).to_hex().to_string();
        if let Some(a) = project
            .assets
            .iter()
            .find(|a| a.id == id || a.path.eq_ignore_ascii_case(&path))
        {
            if a.id != id
                || a.path != path
                || a.source != source
                || read_limited(&local(root, &path)?, 4 << 20)? != png
            {
                return Err(invalid("Герб уже существует с другими данными"));
            }
        } else {
            project.assets.push(Asset {
                id: id.clone(),
                kind: "texture".into(),
                name,
                path: path.clone(),
                source,
                imported_blake3: hash,
            });
            *self = import::publish(root, old, project, vec![(path, png)])?;
        }
        Ok(serde_json::to_vec(&json!({"id":id}))?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(i: usize, clan: u32, n: usize) -> Vec<u8> {
        let mut v: Vec<_> = [1, clan, 3, i as u32, LIMIT as u32, n as u32]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        v.resize(24 + n, i as u8);
        v
    }
    #[test]
    fn fragments() {
        let a = chunk(0, 2, BLOCK);
        let b = chunk(1, 2, 16);
        let (key, bytes) = assemble(vec![b.clone(), a.clone()]).unwrap();
        assert_eq!(key, "s1_clan2_crest3");
        assert_eq!(bytes[BLOCK], 1);
        assert!(assemble(vec![b.clone()]).is_err());
        assert!(assemble(vec![a.clone(), a.clone()]).is_err());
        assert!(assemble(vec![a, chunk(1, 4, 16)]).is_err());
        assert!(assemble(vec![chunk(0, 2, 16), b]).is_err());
        assert_eq!(
            assemble(
                (0..5)
                    .rev()
                    .map(|i| chunk(i, 2, BLOCK.min(LIMIT - i * BLOCK)))
                    .collect()
            )
            .unwrap()
            .1
            .len(),
            LIMIT
        );
    }
    #[test]
    fn short_dds() {
        let mut bytes = vec![0; 2176];
        for (i, v) in [(4, 124u32), (76, 32), (12, 64), (16, 64), (80, 4)] {
            bytes[i..i + 4].copy_from_slice(&v.to_le_bytes())
        }
        bytes[..4].copy_from_slice(b"DDS ");
        bytes[84..88].copy_from_slice(b"DXT1");
        let mut c = chunk(0, 2, bytes.len());
        c[24..].copy_from_slice(&bytes);
        assert_eq!(
            pixels(&assemble(vec![c]).unwrap().1).unwrap().2.len(),
            64 * 64 * 4
        );
        assert!(pixels(&bytes[..2175]).is_err());
        let dir = std::env::temp_dir().join(format!(
            "l2-emblem-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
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
        let req = json!({"files":[STANDARD.encode(&bytes)]});
        let first = lib.import_emblem(&root, &req).unwrap();
        assert_eq!(first, lib.import_emblem(&root, &req).unwrap());
        let project: Project = registry::current(&root).unwrap();
        assert_eq!(project.assets.len(), 1);
        let image = root.join(&project.assets[0].path);
        assert!(fs::read(&image).unwrap().starts_with(b"\x89PNG"));
        fs::write(&image, b"local edit").unwrap();
        assert!(lib.import_emblem(&root, &req).is_err());
        assert_eq!(fs::read(&image).unwrap(), b"local edit");
        fs::remove_dir_all(dir).unwrap();
    }
}
