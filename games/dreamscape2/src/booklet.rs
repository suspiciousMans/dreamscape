//! The **booklet**: everything that survives a run — banked dust, best
//! depths, ascension level, unlocked perks, the codex of things seen, and a
//! one-slot autosave so a run can be continued later.
//!
//! A run itself is not serialized. Because dream layout, card offers and
//! enemy placement are all derived from `(seed, depth)`, resuming only needs
//! the seed, depth, card ids and a few counters — so the save is a small RON
//! file that stays human-readable and version-tolerant.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Enough to put a player back into the run they left. Dream content is
/// regenerated from `seed` + `depth`, so nothing about the world is stored.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RunSnapshot {
    pub seed: u64,
    pub depth: u32,
    pub shards: u32,
    pub dust: u32,
    pub nerve: i32,
    /// Card ids, in pick order (order decides ability slots).
    pub cards: Vec<String>,
    pub reroll_used: bool,
}

/// Cross-run progress.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Booklet {
    pub dust: u64,
    pub runs: u32,
    pub best_depth: u32,
    pub best_shards: u32,
    /// 0..=9. Each ascension adds one more rule to every dream.
    pub ascension: u32,
    /// Perk ids bought in the Lucid Store.
    pub perks: Vec<String>,
    /// Dream themes and threats that have been met (deduplicated).
    pub codex: Vec<String>,
    #[serde(default)]
    pub snapshot: Option<RunSnapshot>,
}

impl Default for Booklet {
    fn default() -> Self {
        Self {
            dust: 0,
            runs: 0,
            best_depth: 0,
            best_shards: 0,
            ascension: 0,
            perks: Vec::new(),
            codex: Vec::new(),
            snapshot: None,
        }
    }
}

impl Booklet {
    pub fn has_perk(&self, id: &str) -> bool {
        self.perks.iter().any(|perk| perk == id)
    }

    /// Buys one perk. Returns `false` for an unknown id, one already owned,
    /// or one the player can't afford — and in every one of those cases
    /// nothing is charged.
    pub fn buy_perk(&mut self, id: &str) -> bool {
        let Some(perk) = PERKS.iter().find(|perk| perk.id == id) else {
            return false;
        };
        if self.has_perk(id) || self.dust < perk.cost {
            return false;
        }
        self.dust -= perk.cost;
        self.perks.push(id.to_string());
        true
    }

    /// Records a finished run: banks its dust (doubled for a win), bumps the
    /// run counter and bests, and drops the autosave. Returns the dust
    /// actually banked so the summary screen can show the number.
    pub fn record_run(&mut self, depth: u32, shards: u32, dust_earned: u32, won: bool) -> u32 {
        let banked = if won {
            dust_earned.saturating_mul(2)
        } else {
            dust_earned
        };
        self.dust = self.dust.saturating_add(banked as u64);
        self.runs = self.runs.saturating_add(1);
        self.best_depth = self.best_depth.max(depth);
        self.best_shards = self.best_shards.max(shards);
        self.snapshot = None;
        banked
    }

    pub fn meet(&mut self, codex_entry: &str) {
        if !self.codex.iter().any(|entry| entry == codex_entry) {
            self.codex.push(codex_entry.to_string());
        }
    }
}

pub struct Perk {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub cost: u64,
}

/// Multi-run perks sold by the moth in the Lucid Store. Every one of these
/// is read through a helper below, never by id at a call site, so renaming
/// a perk can't silently disable it.
pub const PERKS: &[Perk] = &[
    Perk {
        id: "first_light",
        name: "FIRST LIGHT",
        blurb: "Start every run with one more nerve.",
        cost: 30,
    },
    Perk {
        id: "slow_heart",
        name: "SLOW HEART",
        blurb: "Enemies in the dream move 10% slower.",
        cost: 45,
    },
    Perk {
        id: "deep_memory",
        name: "DEEP MEMORY",
        blurb: "Every run banks 25% more dust.",
        cost: 60,
    },
    Perk {
        id: "heavy_eyelids",
        name: "HEAVY EYELIDS",
        blurb: "The dream destabilises 30% more slowly.",
        cost: 50,
    },
    Perk {
        id: "second_wind",
        name: "SECOND WIND",
        blurb: "Once a run, a catch leaves you at one nerve instead.",
        cost: 90,
    },
    Perk {
        id: "long_stride",
        name: "LONG STRIDE",
        blurb: "You move 8% faster in every dream.",
        cost: 40,
    },
    Perk {
        id: "dust_magnet",
        name: "DUST MAGNET",
        blurb: "Shards pull toward you from further away.",
        cost: 35,
    },
];

pub fn starting_nerve(booklet: &Booklet) -> i32 {
    if booklet.has_perk("first_light") {
        1
    } else {
        0
    }
}

pub fn enemy_speed_mult(booklet: &Booklet) -> f32 {
    if booklet.has_perk("slow_heart") {
        0.9
    } else {
        1.0
    }
}

pub fn dust_mult(booklet: &Booklet) -> f32 {
    if booklet.has_perk("deep_memory") {
        1.25
    } else {
        1.0
    }
}

pub fn instability_mult(booklet: &Booklet) -> f32 {
    if booklet.has_perk("heavy_eyelids") {
        0.7
    } else {
        1.0
    }
}

pub fn move_speed_mult(booklet: &Booklet) -> f32 {
    if booklet.has_perk("long_stride") {
        1.08
    } else {
        1.0
    }
}

pub fn magnet_bonus(booklet: &Booklet) -> f32 {
    if booklet.has_perk("dust_magnet") {
        2.0
    } else {
        0.0
    }
}

pub fn second_wind(booklet: &Booklet) -> bool {
    booklet.has_perk("second_wind")
}

/// Where the booklet lives. A single file in the working directory keeps this
/// build self-contained; a shipped game would point it at its save folder.
pub fn default_path() -> PathBuf {
    PathBuf::from("booklet.ron")
}

/// Loads the booklet, degrading to a fresh one on a missing or corrupt file
/// (a broken save should never stop the game from starting).
pub fn load(path: &Path) -> Booklet {
    match std::fs::read_to_string(path) {
        Ok(text) => match ron::from_str(&text) {
            Ok(booklet) => booklet,
            Err(err) => {
                log::warn!("booklet at {path:?} is corrupt ({err}); starting a fresh one");
                Booklet::default()
            }
        },
        Err(err) => {
            log::debug!("no booklet at {path:?} ({err}); starting a fresh one");
            Booklet::default()
        }
    }
}

pub fn save(booklet: &Booklet, path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let text = ron::ser::to_string_pretty(booklet, ron::ser::PrettyConfig::default())?;
    std::fs::write(path, text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_booklet_path(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "dreamscape2_booklet_{name}_{}.ron",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn default_booklet_is_empty() {
        let booklet = Booklet::default();
        assert_eq!(booklet.dust, 0);
        assert_eq!(booklet.runs, 0);
        assert_eq!(booklet.ascension, 0);
        assert!(booklet.perks.is_empty());
        assert!(booklet.snapshot.is_none());
    }

    #[test]
    fn buying_a_perk_costs_dust_and_is_one_off() {
        let mut booklet = Booklet {
            dust: 100,
            ..Default::default()
        };
        assert!(booklet.buy_perk("first_light"));
        assert_eq!(booklet.dust, 100 - 30);
        assert!(booklet.has_perk("first_light"));
        assert!(!booklet.buy_perk("first_light"), "already owned");
        assert_eq!(booklet.dust, 70);
    }

    #[test]
    fn buying_an_unknown_or_unaffordable_perk_changes_nothing() {
        let mut booklet = Booklet {
            dust: 10,
            ..Default::default()
        };
        assert!(!booklet.buy_perk("nope"));
        assert!(!booklet.buy_perk("first_light"));
        assert_eq!(booklet.dust, 10);
        assert!(booklet.perks.is_empty());
    }

    #[test]
    fn record_run_banks_dust_and_updates_bests() {
        let mut booklet = Booklet::default();
        let banked = booklet.record_run(4, 2, 12, false);
        assert_eq!(banked, 12);
        assert_eq!(booklet.dust, 12);
        assert_eq!(booklet.runs, 1);
        assert_eq!(booklet.best_depth, 4);
        assert_eq!(booklet.best_shards, 2);

        let banked = booklet.record_run(9, 6, 20, true);
        assert_eq!(banked, 40, "a won run pays double");
        assert_eq!(booklet.dust, 52);
        assert_eq!(booklet.runs, 2);
        assert_eq!(booklet.best_depth, 9);

        // A shallower run never lowers the bests.
        booklet.record_run(2, 1, 1, false);
        assert_eq!(booklet.best_depth, 9);
        assert_eq!(booklet.best_shards, 6);
    }

    #[test]
    fn record_run_clears_the_snapshot() {
        let mut booklet = Booklet {
            snapshot: Some(RunSnapshot::default()),
            ..Default::default()
        };
        booklet.record_run(1, 0, 0, false);
        assert!(booklet.snapshot.is_none());
    }

    #[test]
    fn codex_dedups() {
        let mut booklet = Booklet::default();
        booklet.meet("MYCELIUM GROVE");
        booklet.meet("THE TUNNEL");
        booklet.meet("MYCELIUM GROVE");
        assert_eq!(booklet.codex.len(), 2);
    }

    #[test]
    fn save_load_round_trip() {
        let path = temp_booklet_path("roundtrip");
        let booklet = Booklet {
            dust: 77,
            runs: 3,
            best_depth: 8,
            best_shards: 6,
            ascension: 2,
            perks: vec!["first_light".into()],
            codex: vec!["THE TUNNEL".into()],
            snapshot: Some(RunSnapshot {
                seed: 1234,
                depth: 5,
                shards: 2,
                dust: 9,
                nerve: 2,
                cards: vec!["far_eye".into(), "lunge".into()],
                reroll_used: true,
            }),
        };
        save(&booklet, &path).expect("save");
        let loaded = load(&path);
        assert_eq!(loaded.dust, 77);
        assert_eq!(loaded.ascension, 2);
        let snapshot = loaded.snapshot.expect("snapshot survives");
        assert_eq!(snapshot.seed, 1234);
        assert_eq!(snapshot.cards, vec!["far_eye", "lunge"]);
        assert!(snapshot.reroll_used);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn missing_or_corrupt_files_load_as_default() {
        let missing = temp_booklet_path("missing");
        assert_eq!(load(&missing).dust, 0);

        let corrupt = temp_booklet_path("corrupt");
        std::fs::write(&corrupt, "this is not ron {{{").expect("write");
        assert_eq!(load(&corrupt).dust, 0);
        let _ = std::fs::remove_file(&corrupt);
    }

    #[test]
    fn perk_helpers_follow_ownership() {
        let mut booklet = Booklet::default();
        assert_eq!(starting_nerve(&booklet), 0);
        assert_eq!(enemy_speed_mult(&booklet), 1.0);
        assert_eq!(dust_mult(&booklet), 1.0);
        assert_eq!(instability_mult(&booklet), 1.0);
        assert_eq!(move_speed_mult(&booklet), 1.0);
        assert_eq!(magnet_bonus(&booklet), 0.0);
        assert!(!second_wind(&booklet));

        for perk in PERKS {
            booklet.perks.push(perk.id.to_string());
        }
        assert_eq!(starting_nerve(&booklet), 1);
        assert!(enemy_speed_mult(&booklet) < 1.0);
        assert!(dust_mult(&booklet) > 1.0);
        assert!(instability_mult(&booklet) < 1.0);
        assert!(move_speed_mult(&booklet) > 1.0);
        assert!(magnet_bonus(&booklet) > 0.0);
        assert!(second_wind(&booklet));
    }

    #[test]
    fn perk_ids_and_costs_are_sane() {
        let mut ids: Vec<&str> = PERKS.iter().map(|perk| perk.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "duplicate perk ids");
        assert!(PERKS.len() >= 7);
        assert!(PERKS.iter().all(|perk| perk.cost > 0));
    }
}
