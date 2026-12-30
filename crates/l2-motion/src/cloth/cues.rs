//! Resolve missing SimulationNotify names once on clip installation.
//! Keep source records intact. A motion substitute must work from frame zero
//! and must not replay another motion's timed events.
use super::Profile;

#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Match {
    Spelling,
    Motion,
    Idle,
}

#[derive(serde::Serialize, Debug)]
pub struct UixSource {
    pub key: String,
    pub kind: Match,
}

impl Profile {
    fn constant(&self, key: &str) -> bool {
        let Some((first, rest)) = self.cues.get(key).and_then(|v| v.split_first()) else {
            return false;
        };
        first.frame <= 0. && rest.iter().all(|c| c == first)
    }

    /// None leaves the exact timeline (including any delayed start) untouched.
    pub fn uix_fallback(&self, name: &str) -> Option<UixSource> {
        let has = |k: &str| self.cues.get(k).is_some_and(|v| !v.is_empty());
        if self.cues.is_empty() || has(name) {
            return None;
        }
        // Some exported sequences have an extra uniqueness suffix or FX tag.
        let base = name
            .rsplit_once("__seq_")
            .filter(|(_, n)| n.parse::<u32>().is_ok())
            .map_or(name, |(s, _)| s);
        let stem = base.strip_suffix("_fx").unwrap_or(base);
        let (action, suffix) = stem.rsplit_once('_')?;
        let body = match suffix {
            "fdakfelf" | "fdarkefl" | "fdarfelf" | "fdakelf" => "fdarkelf",
            "fdwafr" => "fdwarf",
            "fkamel" => "fkamael",
            other => other,
        };
        // Spellings observed in the client. Never strip an arbitrary race
        // suffix or take a similarly named action from a different profile.
        let variants: &[&str] = match body {
            "fdarkelf" => &["fdarkelf", "fdarfelf", "fdarkefl", "fdakelf"],
            "fdwarf" => &["fdwarf", "fdwafr"],
            "fkamael" => &["fkamael", "fkamel"],
            "fmagic" => &["fmagic", "magic"],
            _ => &[body],
        };
        for variant in variants {
            let key = format!("{action}_{variant}");
            if has(&key) && (base == stem || self.constant(&key)) {
                return Some(UixSource {
                    key,
                    kind: if base == stem {
                        Match::Spelling
                    } else {
                        Match::Motion
                    },
                });
            }
        }

        let substitute = |motion: &str, kind| {
            let key = format!("{motion}_{body}");
            self.constant(&key).then_some(UixSource { key, kind })
        };
        let similar = |motion: &str| substitute(motion, Match::Motion);
        let (family, weapon) = action.split_once('_').unwrap_or((action, ""));
        if weapon == "gun"
            && let Some(src) = similar(&format!("{family}_bowgun"))
        {
            return Some(src);
        }
        if let Some(movement) = match family {
            "jumprun" | "dash" => Some("run"),
            "jumpwalk" => Some("walk"),
            "jumpstand" => Some("wait"),
            _ => None,
        } && let Some(src) = similar(&format!("{movement}_{weapon}"))
            .or_else(|| similar(&format!("{movement}_hand")))
        {
            return Some(src);
        }
        let choices: &[&str] = match action {
            "death_fx" | "swimdeath" => &["death", "deathwait"],
            "pub_sitwait" | "spwait_chairwait" => &["sitwait", "sit"],
            "spwait_chairsit" => &["sit", "sitwait"],
            "throwshield" => &["throwing_weapon", "atk01_1hs"],
            "honors" | "social_propose" => &["social_bow"],
            "social_cheer" | "social_cheer02" | "social_knight_awaken" => {
                &["social_victory", "social_clap"]
            }
            "social_slap" | "social_baseballa" | "social_baseballb" | "social_provocation" => {
                &["social_atk"]
            }
            "social_beauty" | "social_magicfan" => &["social_charming"],
            "social_playmusic" => &["social_dance"],
            "social_goaway" => &["social_no"],
            _ => match family {
                "social" => &["social_waiting_a"],
                "run" | "backdash" => &["run_hand"],
                "walk" => &["walk_hand"],
                "atkwait" => &["atkwait_hand"],
                x if x.starts_with("spcast") => &["castmid", "castmid_a"],
                x if x.starts_with("spatk") || x.starts_with("atk0") => {
                    &["atk01_hand", "atk01_1hs"]
                }
                _ => &[],
            },
        };
        choices
            .iter()
            .find_map(|s| similar(s))
            .or_else(|| substitute("wait_hand", Match::Idle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloth::Cue;

    #[test]
    fn exact_and_corrected_timelines_survive() {
        let mut p = Profile {
            scale: 0.01,
            sensitivity: vec![],
            responses: vec![],
            caps: vec![],
            cues: Default::default(),
        };
        let first = Cue::default();
        let late = Cue {
            frame: 7.,
            stiffness: 0.9,
            ..first
        };
        p.cues
            .insert("castend_b_fdarfelf".into(), vec![first, late]);
        let src = p.uix_fallback("castend_b_fdarkelf").unwrap();
        assert_eq!(src.kind, Match::Spelling);
        assert_eq!(p.cue(&src.key, 6.), Some(first));
        assert_eq!(p.cue(&src.key, 7.), Some(late));
        p.cues.insert("castend_b_fdarkelf".into(), vec![late]);
        assert!(p.uix_fallback("castend_b_fdarkelf").is_none());
        assert!(p.cue("castend_b_fdarkelf", 1.).is_none());
    }

    #[test]
    fn avoid_foreign_and_timed_substitutes() {
        let mut p = Profile {
            scale: 0.01,
            sensitivity: vec![],
            responses: vec![],
            caps: vec![],
            cues: Default::default(),
        };
        let first = Cue::default();
        assert!(p.uix_fallback("run_gun_felf").is_none());
        p.cues.insert("run_bowgun_melf".into(), vec![first]);
        p.cues.insert("wait_hand_melf".into(), vec![first]);
        assert!(p.uix_fallback("run_gun_felf").is_none());
        p.cues.insert("wait_hand_felf".into(), vec![first]);
        for list in [
            vec![],
            vec![Cue { frame: 3., ..first }],
            vec![first, Cue { frame: 4., ..first }],
        ] {
            p.cues.insert("run_bowgun_felf".into(), list);
            assert_eq!(p.uix_fallback("run_gun_felf").unwrap().kind, Match::Idle);
        }
        p.cues.insert("run_bowgun_felf".into(), vec![first]);
        assert_eq!(
            p.uix_fallback("run_gun_felf").unwrap().key,
            "run_bowgun_felf"
        );
        assert_eq!(
            p.drive("run_gun_felf", 0.).force,
            super::super::Drive::default().force
        );
    }
}
