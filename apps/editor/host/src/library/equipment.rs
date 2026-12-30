pub(crate) mod client;
pub(crate) mod cloth;
pub(super) mod dat;
mod hair;
pub(crate) mod outfits;
pub(crate) mod store;
pub(crate) mod warrior;
use super::*;
use serde_json::json;

fn attr<'a>(row: &'a str, prefix: &str) -> Option<&'a str> {
    row.split_once(prefix)?.1.split_once('"').map(|v| v.0)
}
fn field<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    row.split("<set ")
        .skip(1)
        .filter_map(|s| s.split_once('>').map(|v| v.0))
        .find(|s| attr(s, "name=\"") == Some(key))
        .and_then(|s| attr(s, "val=\""))
}
fn safe(s: &str) -> bool {
    !s.is_empty() && s.len() < 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub fn import_equipment(
    root: &Path,
    client: &Path,
    items: &Path,
    names: Option<&Path>,
) -> io::Result<()> {
    let tables = dat::load(&client.join("System-ru"))?;
    let mut titles = tables.names;
    if let Some(path) = names {
        let txt = fs::read_to_string(path)?;
        for line in txt.trim_start_matches('\u{feff}').lines() {
            let mut fields = line.split('\t');
            if let (Some(id), Some(name)) = (fields.next(), fields.next())
                && let Ok(id) = id.parse::<u32>()
                && !name.trim().is_empty()
            {
                titles.insert(id, name.trim().to_owned());
            }
        }
        if titles.is_empty() {
            return Err(invalid("Expected UTF-8 ID and name columns"));
        }
    }
    let raw = read_limited(&client.join("SysTextures/Icon.utx"), 256 << 20)?;
    let pkg = l2_import::package::parse(&raw).map_err(invalid)?;
    let branch_raw = read_limited(&client.join("SysTextures/BranchIcon.utx"), 64 << 20)?;
    let branch_pkg = l2_import::package::parse(&branch_raw).map_err(invalid)?;
    let mut exports = BTreeMap::new();
    for (pkg, raw, package, prefix) in [
        (&pkg, &raw, "Icon", ""),
        (&branch_pkg, &branch_raw, "BranchIcon", "branchicon_"),
    ] {
        for (i, e) in pkg.exports.iter().enumerate() {
            let name = pkg.names[e.object.name].to_ascii_lowercase();
            if e.size > 0 {
                exports.insert(format!("{prefix}{name}"), (pkg, raw, package, i as i32 + 1));
            }
        }
    }
    let workers = crate::workers::limit();
    let files = fs::read_dir(items)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    let batches = crate::workers::map(&files, workers, |file| -> io::Result<Vec<_>> {
        let mut rows = Vec::new();
        if file.extension().and_then(|s| s.to_str()) != Some("xml") {
            return Ok(rows);
        }
        let src = fs::read_to_string(file)?;
        for row in src.split("<item ").skip(1) {
            let Some((row, _)) = row.split_once("</item>") else {
                continue;
            };
            let Some(slot) = field(row, "bodypart") else {
                continue;
            };
            if !matches!(
                slot,
                "hair"
                    | "hair2"
                    | "hairall"
                    | "head"
                    | "gloves"
                    | "chest"
                    | "legs"
                    | "feet"
                    | "back"
                    | "rhand"
                    | "lhand"
                    | "lrhand"
                    | "fullarmor"
                    | "onepiece"
            ) {
                continue;
            }
            let Some(id) = attr(row, "id=\"").and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let Some(title) = attr(row, "name=\"") else {
                continue;
            };
            let gear = tables.gear.get(&id);
            let Some(icon) = gear
                .map(|a| a.icon.as_str())
                .filter(|v| v.contains('.'))
                .or_else(|| field(row, "icon"))
            else {
                continue;
            };
            let lower = icon.to_ascii_lowercase();
            let branch = lower
                .strip_prefix("branchicon.")
                .and_then(|s| s.rsplit('.').next())
                .map(|s| format!("branchicon_{s}"));
            let key = branch
                .as_deref()
                .or_else(|| lower.strip_prefix("icon."))
                .filter(|s| safe(s));
            let name = titles.get(&id).map(String::as_str).unwrap_or(title);
            let mut entry = json!({"armorType":field(row,"armor_type"),"hand":gear.and_then(|a|a.hand),"counts":gear.map(|a|&a.counts),"looks":gear.map(|a|&a.looks),"meshes":gear.map(|a|&a.meshes),"hideMask":gear.map(|a|a.hide),"id":id,"name":name.replace("&amp;","&").replace("&apos;","'").replace("&quot;","\""),"slot":slot,"icon":icon,"image":key,"origin":if titles.contains_key(&id){"table"}else{"xml"}});
            if slot == "back"
                && let Some(g) = gear
            {
                for sex in 0..g.extra.len() {
                    // A rigid cloak can have a valid main mesh and a "None"
                    // extra. Only the empty main slot denotes the cloth list.
                    if g.meshes[sex]
                        .first()
                        .is_some_and(|m| m.eq_ignore_ascii_case("None"))
                        && !g.extra[sex].is_empty()
                    {
                        entry["meshes"][sex] = json!(g.extra[sex]);
                        entry["looks"][sex] = json!(g.extra_tex[sex]);
                    }
                }
            }
            rows.push((id, entry));
        }

        Ok(rows)
    })?;
    let mut rows = BTreeMap::new();
    for batch in batches {
        rows.extend(batch?)
    }
    let keys = rows
        .values()
        .filter_map(|v| v["image"].as_str().map(str::to_owned))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let decoded = crate::workers::map(
        &keys,
        workers,
        |key| -> io::Result<Option<(String, Vec<u8>)>> {
            if let Some(&(pkg, raw, package, index)) = exports.get(key) {
                if let Ok(mip) =
                    l2_import::package::texture::decode_level(pkg, raw, package, index, 0)
                    && mip.width <= 128
                    && mip.height <= 128
                    && mip.pixels.len() == mip.width as usize * mip.height as usize * 4
                {
                    let png = texture::encode_for_preview(
                        mip.width as usize,
                        mip.height as usize,
                        &mip.pixels,
                        false,
                        false,
                    )?;
                    return Ok(Some((key.clone(), png)));
                }
            }

            Ok(None)
        },
    )?;
    let mut icons = BTreeMap::new();
    for result in decoded {
        if let Some((k, v)) = result? {
            icons.insert(k, v);
        }
    }
    for v in rows.values_mut() {
        if v["image"].as_str().is_some_and(|k| !icons.contains_key(k)) {
            v["image"] = serde_json::Value::Null;
        }
    }
    if rows.is_empty() || icons.is_empty() {
        return Err(invalid("Empty equipment or icon catalog"));
    }

    for d in ["equipment", "equipment/icons"] {
        if !root.join(d).exists() {
            fs::create_dir(root.join(d))?
        }
        local(root, d)?;
    }
    for (key, png) in &icons {
        let file = format!("equipment/icons/{key}.png");
        if root.join(&file).try_exists()? {
            local(root, &file)?;
            continue;
        }
        fs::File::create_new(root.join(file))?.write_all(png)?;
    }
    let fabric = cloth::collect(client)?;
    let characters = warrior::load(client, tables.weapons)?;
    registry::update(root, |db| {
        store::write_cloth(db, &fabric)?;
        registry::sql(store::write_character(db, &characters))?;
        store::write_hair(db, &tables.locations)?;
        store::write_items(db, &rows.values().cloned().collect::<Vec<_>>())
    })?;
    println!(
        "{} entries, {} icons, {} head accessories",
        rows.len(),
        icons.len(),
        rows.values()
            .filter(|x| x["slot"].as_str().unwrap().starts_with("hair"))
            .count()
    );
    Ok(())
}
pub(crate) fn equipment(root: &Path, profile: Option<u32>) -> io::Result<Vec<u8>> {
    if !root.join(MANIFEST).exists() {
        return Ok(if profile.is_some() {
            br#"{"items":[],"hair":{},"outfits":null}"#.to_vec()
        } else {
            b"[]".to_vec()
        });
    }
    let db = registry::open(root)?;
    registry::sql(db.execute_batch("BEGIN"))?;
    let items = store::items(&db, profile)?;
    if let Some(index) = profile {
        return Ok(serde_json::to_vec(
            &json!({"items":items,"hair":hair::styles(&db,index)?,"outfits":outfits::read_sets(&db,index)?}),
        )?);
    }
    Ok(serde_json::to_vec(&items)?)
}
pub(super) fn icon(root: &Path, key: &str) -> Option<Vec<u8>> {
    if !safe(key) {
        return None;
    }
    read_limited(
        &local(root, &format!("equipment/icons/{key}.png")).ok()?,
        256 << 10,
    )
    .ok()
}
#[test]
fn equipment_fields() {
    let row = r#"id="5808" name="Party Mask"><set name="icon" val="icon.etc_party_mask_i00" /><set name="bodypart" val="hair" />"#;
    assert_eq!(field(row, "bodypart"), Some("hair"));
    assert_eq!(field(row, "icon"), Some("icon.etc_party_mask_i00"));
    assert!(safe("armor_t402_u_i00"));
    assert!(!safe("../other"));
}

#[test]
#[ignore = "requires the local Salvation client and server XML"]
fn salvation_equipment_output() -> io::Result<()> {
    let base = std::env::temp_dir().join(format!("l2-equipment-{}", std::process::id()));
    fs::create_dir(&base)?;
    let dir = base.join("content");
    fs::create_dir(&dir)?;
    let root = dir.canonicalize()?;
    let start = std::time::Instant::now();
    let result = import_equipment(
        &root,
        Path::new("../../../../Eternity Salvation"),
        Path::new("../../../../Salvation/SERVER/game_server/data/stats/items"),
        None,
    );
    println!("Equipment import {:?}", start.elapsed());
    let check = result.and_then(|_| {
        let items: serde_json::Value = serde_json::from_slice(&equipment(&root, None)?)?;
        let icons = fs::read_dir(root.join("equipment/icons"))?.count();
        if items.as_array().map(Vec::len) != Some(15828) || icons != 2067 {
            return Err(invalid("Unexpected Salvation equipment count"));
        }
        Ok(())
    });
    fs::remove_dir_all(base)?;
    check
}
