//! One disk layout for all imported UE objects. Asset IDs stay in the manifest.
use super::{invalid, io};
pub(super) enum AssetFormat {
    Texture,
    Clip,
    Material,
    StaticMesh,
    SkeletalMesh,
    Motion,
    Sound,
}
impl AssetFormat {
    pub(super) fn destination(self, name: &str) -> io::Result<(String, &str)> {
        let (root, extension) = match self {
            Self::Motion => ("animations", "json"),
            Self::Clip => ("texture-animations", "json"),
            Self::Texture => ("textures", "png"),
            Self::Material => ("materials", "json"),
            Self::Sound => ("sounds", "wav"),
            Self::SkeletalMesh => ("skeletal-meshes", "glb"),
            Self::StaticMesh => ("models", "glb"),
        };
        let parts: Vec<_> = name.split('.').collect();
        if parts.len() < 2
            || parts.iter().any(|s| {
                let upper = s.to_uppercase();
                s.trim() != *s
                    || s.is_empty()
                    || s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                    || s.chars().any(char::is_control)
                    || matches!(
                        upper.as_str(),
                        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                    )
                    || upper
                        .strip_prefix("COM")
                        .or_else(|| upper.strip_prefix("LPT"))
                        .is_some_and(|n| {
                            matches!(
                                n,
                                "1" | "2"
                                    | "3"
                                    | "4"
                                    | "5"
                                    | "6"
                                    | "7"
                                    | "8"
                                    | "9"
                                    | "\u{b9}"
                                    | "\u{b2}"
                                    | "\u{b3}"
                            )
                        })
                    || s.encode_utf16().count() + extension.len() + 1 > 255
            })
        {
            return Err(invalid("Invalid asset path"));
        }
        let leaf = *parts.last().unwrap();

        Ok((format!("{root}/{}.{extension}", parts.join("/")), leaf))
    }
}
#[cfg(test)]
use AssetFormat::*;
#[test]
fn paths_preserve_package_groups_and_spelling() {
    for (kind, expected) in [
        (Texture, "textures/Pack/A/B/Stone_Wall.png"),
        (Material, "materials/Pack/A/B/Stone_Wall.json"),
        (StaticMesh, "models/Pack/A/B/Stone_Wall.glb"),
    ] {
        assert_eq!(
            kind.destination("Pack.A.B.Stone_Wall").unwrap(),
            (expected.into(), "Stone_Wall")
        );
    }
    assert_ne!(
        Material.destination("One.A.Rock").unwrap(),
        Material.destination("Two.A.Rock").unwrap()
    );
    assert_eq!(
        Material.destination("One.Rock").unwrap().0,
        "materials/One/Rock.json"
    );
}
#[test]
fn grouped_texture_paths() {
    assert_eq!(
        Texture.destination("Pack.Group.Sub.Leaf").unwrap(),
        ("textures/Pack/Group/Sub/Leaf.png".into(), "Leaf")
    );
    assert_eq!(
        Texture.destination("Pack.Leaf").unwrap().0,
        "textures/Pack/Leaf.png"
    );
    for bad in [
        "Pack..Leaf",
        "Pack.aux.Leaf",
        "Pack.a/b.Leaf",
        "Pack.C:.Leaf",
        "Pack.bad .Leaf",
    ] {
        assert!(Texture.destination(bad).is_err());
    }
}
