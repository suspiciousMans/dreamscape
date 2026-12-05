//! Dream cards: the pick-three-after-every-dream upgrade system, rebuilt
//! around a **resonance** layer that the original game never had.
//!
//! Everything here is pure data + functions so a run can be simulated and
//! tested headless. A card is never stored as an object with mutable state:
//! the run keeps a `Vec<&'static CardDef>` and asks [`aggregate`] /
//! [`resonance`] what the totals are. That keeps card math one pure
//! function instead of state that can drift out of sync.

use crate::rng::Rng;

/// The four dream suits. Each one has its own colour and its own reward for
/// collecting several cards of that suit (the resonance tiers).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Suit {
    /// Depth, water, memory.
    Fathom,
    /// Speed, attack, appetite.
    Ember,
    /// Quiet, stealth, patience.
    Hush,
    /// Growth, recovery, generosity.
    Bloom,
}

impl Suit {
    pub const ALL: [Suit; 4] = [Suit::Fathom, Suit::Ember, Suit::Hush, Suit::Bloom];

    pub fn label(self) -> &'static str {
        match self {
            Suit::Fathom => "FATHOM",
            Suit::Ember => "EMBER",
            Suit::Hush => "HUSH",
            Suit::Bloom => "BLOOM",
        }
    }

    pub fn color(self) -> [f32; 3] {
        match self {
            Suit::Fathom => [0.35, 0.75, 1.0],
            Suit::Ember => [1.0, 0.52, 0.25],
            Suit::Hush => [0.75, 0.6, 1.0],
            Suit::Bloom => [0.45, 0.95, 0.6],
        }
    }

    /// One line describing what the tier-`tier` resonance actually does.
    /// Kept next to the colours so the UI never has to hard-code a rule
    /// that the simulation applies somewhere else.
    pub fn boon(self, tier: u8) -> &'static str {
        match (self, tier) {
            (Suit::Fathom, 1) => "+2 sight, wider shard pull",
            (Suit::Fathom, 2) => "+5 sight, shards are worth 1 more",
            (Suit::Ember, 1) => "+4 strike damage",
            (Suit::Ember, 2) => "+9 strike damage, +10% speed",
            (Suit::Hush, 1) => "dream enemies move 12% slower",
            (Suit::Hush, 2) => "dream enemies move 25% slower",
            (Suit::Bloom, 1) => "+1 nerve",
            (Suit::Bloom, 2) => "+2 nerve, one more shard of sight",
            _ => "",
        }
    }
}

#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize,
)]
pub enum Rarity {
    Common,
    Rare,
    Mythic,
}

impl Rarity {
    pub fn label(self) -> &'static str {
        match self {
            Rarity::Common => "COMMON",
            Rarity::Rare => "RARE",
            Rarity::Mythic => "MYTHIC",
        }
    }

    pub fn color(self) -> [f32; 3] {
        match self {
            Rarity::Common => [0.82, 0.84, 0.88],
            Rarity::Rare => [0.45, 0.8, 1.0],
            Rarity::Mythic => [1.0, 0.78, 0.35],
        }
    }
}

/// The three active abilities a card can teach. The run holds two slots, so
/// a third ability card is refused rather than silently overwriting a slot
/// the player chose.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Ability {
    /// A short forward burst.
    Dash,
    /// A longer, instant reposition.
    Blink,
    /// A few seconds of immunity.
    Aegis,
}

impl Ability {
    pub fn label(self) -> &'static str {
        match self {
            Ability::Dash => "DASH",
            Ability::Blink => "BLINK",
            Ability::Aegis => "AEGIS",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Ability::Dash => "A hard shove forward. Cuts through a closing gap.",
            Ability::Blink => "Step out of the dream and back in somewhere else.",
            Ability::Aegis => "For a breath, nothing can touch you.",
        }
    }

    pub fn cooldown(self) -> f32 {
        match self {
            Ability::Dash => 3.5,
            Ability::Blink => 7.0,
            Ability::Aegis => 11.0,
        }
    }

    /// How long the effect lasts (only `Aegis` has a duration; the others
    /// are instant).
    pub fn duration(self) -> f32 {
        match self {
            Ability::Dash => 0.18,
            Ability::Blink => 0.0,
            Ability::Aegis => 3.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    /// Multiplicative: `0.12` means "+12%".
    MoveSpeed(f32),
    /// Multiplicative, same convention as [`Effect::MoveSpeed`].
    Jump(f32),
    /// Additive world units of tunnel-vision sight.
    Sight(f32),
    /// Multiplicative on enemy speed; negative slows them.
    EnemySpeed(f32),
    /// Additive percent of the dust payout.
    DustPct(f32),
    /// Extra nerve capacity.
    MaxNerve(i32),
    /// Extra shard pickup radius, world units.
    Magnet(f32),
    /// Multiplicative on the per-dream instability rise.
    Instability(f32),
    /// Additive melee damage.
    StrikeDamage(f32),
    /// Extra lucidity per shard collected.
    ShardValue(i32),
    /// Grants an ability into the first free slot.
    Ability(Ability),
}

pub struct CardDef {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub suit: Suit,
    pub rarity: Rarity,
    pub cursed: bool,
    pub effects: &'static [Effect],
}

/// Every card in the game. Cursed cards are separate definitions with
/// `cursed: true`, rolled *instead* of a plain card — never alongside it.
pub const CARDS: &[CardDef] = &[
    // --- Fathom: depth, sight, memory -------------------------------------
    CardDef {
        id: "far_eye",
        name: "FAR EYE",
        blurb: "The dark gives up a little more of itself.",
        suit: Suit::Fathom,
        rarity: Rarity::Common,
        cursed: false,
        effects: &[Effect::Sight(4.0)],
    },
    CardDef {
        id: "tide_pull",
        name: "TIDE PULL",
        blurb: "Shards lean toward you like iron filings.",
        suit: Suit::Fathom,
        rarity: Rarity::Common,
        cursed: false,
        effects: &[Effect::Magnet(2.5)],
    },
    CardDef {
        id: "deep_pocket",
        name: "DEEP POCKET",
        blurb: "You keep more of every dream than you should.",
        suit: Suit::Fathom,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::DustPct(0.3), Effect::ShardValue(1)],
    },
    CardDef {
        id: "long_remembering",
        name: "LONG REMEMBERING",
        blurb: "You recall the layout before you see it.",
        suit: Suit::Fathom,
        rarity: Rarity::Mythic,
        cursed: false,
        effects: &[
            Effect::Sight(9.0),
            Effect::Magnet(3.0),
            Effect::ShardValue(2),
        ],
    },
    // --- Ember: speed, strike, appetite -----------------------------------
    CardDef {
        id: "quick_heels",
        name: "QUICK HEELS",
        blurb: "The floor barely notices you.",
        suit: Suit::Ember,
        rarity: Rarity::Common,
        cursed: false,
        effects: &[Effect::MoveSpeed(0.12)],
    },
    CardDef {
        id: "high_step",
        name: "HIGH STEP",
        blurb: "The gap was always smaller than it looked.",
        suit: Suit::Ember,
        rarity: Rarity::Common,
        cursed: false,
        effects: &[Effect::Jump(0.18)],
    },
    CardDef {
        id: "hard_hand",
        name: "HARD HAND",
        blurb: "Your strike lands like a slammed door.",
        suit: Suit::Ember,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::StrikeDamage(6.0)],
    },
    CardDef {
        id: "wild_blood",
        name: "WILD BLOOD",
        blurb: "Everything is faster now, including the things that chase you.",
        suit: Suit::Ember,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::MoveSpeed(0.28), Effect::EnemySpeed(0.1)],
    },
    // --- Hush: quiet, patience --------------------------------------------
    CardDef {
        id: "held_breath",
        name: "HELD BREATH",
        blurb: "The dream loses interest in you.",
        suit: Suit::Hush,
        rarity: Rarity::Common,
        cursed: false,
        effects: &[Effect::EnemySpeed(-0.18)],
    },
    CardDef {
        id: "slow_heart",
        name: "SLOW HEART",
        blurb: "What rises in you rises slowly.",
        suit: Suit::Hush,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::Instability(-0.35)],
    },
    CardDef {
        id: "stillness",
        name: "STILLNESS",
        blurb: "For a moment you are part of the wallpaper.",
        suit: Suit::Hush,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::EnemySpeed(-0.3), Effect::Sight(2.0)],
    },
    CardDef {
        id: "dreamless",
        name: "DREAMLESS",
        blurb: "You move through the dream like a rumour.",
        suit: Suit::Hush,
        rarity: Rarity::Mythic,
        cursed: false,
        effects: &[Effect::EnemySpeed(-0.42), Effect::Instability(-0.5)],
    },
    // --- Bloom: recovery, generosity --------------------------------------
    CardDef {
        id: "second_breath",
        name: "SECOND BREATH",
        blurb: "One more nerve to lose.",
        suit: Suit::Bloom,
        rarity: Rarity::Common,
        cursed: false,
        effects: &[Effect::MaxNerve(1)],
    },
    CardDef {
        id: "soft_landing",
        name: "SOFT LANDING",
        blurb: "You come down like dust.",
        suit: Suit::Bloom,
        rarity: Rarity::Common,
        cursed: false,
        effects: &[Effect::Jump(0.1), Effect::MaxNerve(1)],
    },
    CardDef {
        id: "wider_bowl",
        name: "WIDER BOWL",
        blurb: "You can hold more of the good part.",
        suit: Suit::Bloom,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::MaxNerve(2), Effect::DustPct(0.15)],
    },
    // --- Abilities ---------------------------------------------------------
    CardDef {
        id: "lunge",
        name: "LUNGE",
        blurb: "The dream closes; you are already elsewhere. Teaches DASH.",
        suit: Suit::Ember,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::Ability(Ability::Dash)],
    },
    CardDef {
        id: "elsewhere",
        name: "ELSEWHERE",
        blurb: "You remember being somewhere else. Teaches BLINK.",
        suit: Suit::Fathom,
        rarity: Rarity::Rare,
        cursed: false,
        effects: &[Effect::Ability(Ability::Blink)],
    },
    CardDef {
        id: "borrowed_skin",
        name: "BORROWED SKIN",
        blurb: "For a breath nothing can reach you. Teaches AEGIS.",
        suit: Suit::Hush,
        rarity: Rarity::Mythic,
        cursed: false,
        effects: &[Effect::Ability(Ability::Aegis)],
    },
    // --- Cursed ------------------------------------------------------------
    CardDef {
        id: "curse_long_way",
        name: "THE LONG WAY DOWN",
        blurb: "You are fast. Everything else is also fast.",
        suit: Suit::Ember,
        rarity: Rarity::Rare,
        cursed: true,
        effects: &[Effect::MoveSpeed(0.38), Effect::EnemySpeed(0.28)],
    },
    CardDef {
        id: "curse_borrowed_legs",
        name: "BORROWED LEGS",
        blurb: "You jump like a held thing. You feel like one too.",
        suit: Suit::Ember,
        rarity: Rarity::Rare,
        cursed: true,
        effects: &[Effect::Jump(0.35), Effect::MaxNerve(-1)],
    },
    CardDef {
        id: "curse_wide_open",
        name: "WIDE OPEN",
        blurb: "You can see the whole dream. It can see all of you.",
        suit: Suit::Fathom,
        rarity: Rarity::Rare,
        cursed: true,
        effects: &[Effect::Sight(12.0), Effect::EnemySpeed(0.22)],
    },
    CardDef {
        id: "curse_hollow",
        name: "HOLLOW",
        blurb: "Nothing can follow you. There is less of you to follow.",
        suit: Suit::Hush,
        rarity: Rarity::Mythic,
        cursed: true,
        effects: &[
            Effect::EnemySpeed(-0.5),
            Effect::MoveSpeed(-0.1),
            Effect::MaxNerve(-1),
        ],
    },
];

/// Look one card up by its stable id (save files store ids, never pointers).
pub fn card(id: &str) -> Option<&'static CardDef> {
    CARDS.iter().find(|card| card.id == id)
}

/// Totals across a run's cards. Multipliers are 1.0 by default so a run
/// with no cards behaves exactly like the base game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mods {
    pub move_speed: f32,
    pub jump: f32,
    pub sight: f32,
    pub enemy_speed: f32,
    pub dust_pct: f32,
    pub max_nerve: i32,
    pub magnet: f32,
    pub instability: f32,
    pub strike: f32,
    pub shard_value: i32,
    pub abilities: [Option<Ability>; 2],
}

impl Default for Mods {
    fn default() -> Self {
        Self {
            move_speed: 1.0,
            jump: 1.0,
            sight: 0.0,
            enemy_speed: 1.0,
            dust_pct: 0.0,
            max_nerve: 0,
            magnet: 0.0,
            instability: 1.0,
            strike: 0.0,
            shard_value: 0,
            abilities: [None, None],
        }
    }
}

impl Mods {
    /// Applies one card on top of the current totals. Adding a third
    /// ability is dropped on purpose: the run has exactly two slots and
    /// silently replacing one would make a pick feel like a loss.
    fn apply(&mut self, card: &CardDef) {
        for effect in card.effects {
            match *effect {
                Effect::MoveSpeed(v) => self.move_speed += v,
                Effect::Jump(v) => self.jump += v,
                Effect::Sight(v) => self.sight += v,
                Effect::EnemySpeed(v) => self.enemy_speed += v,
                Effect::DustPct(v) => self.dust_pct += v,
                Effect::MaxNerve(v) => self.max_nerve += v,
                Effect::Magnet(v) => self.magnet += v,
                Effect::Instability(v) => self.instability += v,
                Effect::StrikeDamage(v) => self.strike += v,
                Effect::ShardValue(v) => self.shard_value += v,
                Effect::Ability(ability) => {
                    if let Some(slot) = self.abilities.iter_mut().find(|s| s.is_none()) {
                        *slot = Some(ability);
                    }
                }
            }
        }
    }
}

/// Folds every card in the order they were taken. Order never matters for
/// the additive totals, but folding in pick order keeps the ability slots
/// (which *are* position-sensitive) matching what the player picked first.
pub fn aggregate(cards: &[&'static CardDef]) -> Mods {
    let mut mods = Mods::default();
    for card in cards {
        mods.apply(card);
    }
    mods
}

/// Tier 1 at two cards of a suit, tier 2 at four. Cursed cards count: they
/// belong to a suit too, and leaning into a curse is supposed to be a real
/// choice with a real reward.
pub fn resonance_tier(cards: &[&'static CardDef], suit: Suit) -> u8 {
    let count = cards.iter().filter(|card| card.suit == suit).count();
    if count >= 4 {
        2
    } else if count >= 2 {
        1
    } else {
        0
    }
}

pub fn resonance(cards: &[&'static CardDef]) -> [(Suit, u8); 4] {
    [
        (Suit::Fathom, resonance_tier(cards, Suit::Fathom)),
        (Suit::Ember, resonance_tier(cards, Suit::Ember)),
        (Suit::Hush, resonance_tier(cards, Suit::Hush)),
        (Suit::Bloom, resonance_tier(cards, Suit::Bloom)),
    ]
}

/// Adds the resonance boons on top of card totals. This is the single place
/// that decides what a suit tier actually does, so the card UI's promise
/// and the simulation can't disagree.
pub fn with_resonance(mods: &mut Mods, cards: &[&'static CardDef]) {
    match resonance_tier(cards, Suit::Fathom) {
        1 => mods.sight += 2.0,
        2 => {
            mods.sight += 5.0;
            mods.shard_value += 1;
        }
        _ => {}
    }
    match resonance_tier(cards, Suit::Ember) {
        1 => mods.strike += 4.0,
        2 => {
            mods.strike += 9.0;
            mods.move_speed += 0.1;
        }
        _ => {}
    }
    match resonance_tier(cards, Suit::Hush) {
        1 => mods.enemy_speed -= 0.12,
        2 => mods.enemy_speed -= 0.25,
        _ => {}
    }
    match resonance_tier(cards, Suit::Bloom) {
        1 => mods.max_nerve += 1,
        2 => {
            mods.max_nerve += 2;
            mods.sight += 1.0;
        }
        _ => {}
    }
}

/// Whether a card can still be offered. A run holds a card once; taking a
/// cursed card does not also hand out its clean equivalent later, because
/// cursed cards are separate entries with their own one-off effects.
fn offerable(card: &'static CardDef, owned: &[&'static CardDef]) -> bool {
    !owned.iter().any(|o| o.id == card.id)
}

/// Rarity weights by depth: the deeper you go, the more often the good
/// stuff shows up. Depth is 1-based.
fn weights_for(depth: u32) -> (f32, f32, f32) {
    let t = (depth.saturating_sub(1) as f32).min(15.0) / 15.0;
    (
        74.0 - 34.0 * t, // common
        20.0 + 18.0 * t, // rare
        6.0 + 16.0 * t,  // mythic
    )
}

fn roll_rarity(rng: &mut Rng, depth: u32) -> Rarity {
    let (common, rare, mythic) = weights_for(depth);
    let roll = rng.unit() * (common + rare + mythic);
    if roll < common {
        Rarity::Common
    } else if roll < common + rare {
        Rarity::Rare
    } else {
        Rarity::Mythic
    }
}

/// Chance that a rolled card is replaced by a cursed one. Zero before depth
/// 2 so the first pick of a run is always a clean upgrade.
fn curse_chance(depth: u32) -> f32 {
    if depth < 2 {
        0.0
    } else {
        0.18
    }
}

/// Offers three distinct cards the run doesn't already hold. Rarity is
/// rolled per slot, then the nearest rarity bucket with an available card
/// is used (falling back down, then up) so an offer is never short a card
/// just because one rarity ran out.
pub fn offer(rng: &mut Rng, depth: u32, owned: &[&'static CardDef]) -> Vec<&'static CardDef> {
    let mut picked: Vec<&'static CardDef> = Vec::with_capacity(3);

    let available: Vec<&'static CardDef> =
        CARDS.iter().filter(|card| offerable(card, owned)).collect();

    let mut guard = 0;
    while picked.len() < 3 && guard < 400 {
        guard += 1;
        let want_cursed = rng.chance(curse_chance(depth));
        let rarity = roll_rarity(rng, depth);

        // Prefer cards matching the roll; widen the search if that bucket is
        // empty so a run can never stall on a short offer.
        let pool: Vec<&'static CardDef> = available
            .iter()
            .copied()
            .filter(|card| card.cursed == want_cursed)
            .filter(|card| card.rarity == rarity)
            .filter(|card| !picked.iter().any(|p| p.id == card.id))
            .collect();
        let pool = if pool.is_empty() {
            available
                .iter()
                .copied()
                .filter(|card| card.cursed == want_cursed)
                .filter(|card| !picked.iter().any(|p| p.id == card.id))
                .collect::<Vec<_>>()
        } else {
            pool
        };
        let pool = if pool.is_empty() {
            available
                .iter()
                .copied()
                .filter(|card| !picked.iter().any(|p| p.id == card.id))
                .collect::<Vec<_>>()
        } else {
            pool
        };
        if pool.is_empty() {
            break;
        }
        picked.push(*rng.pick(&pool));
    }

    // Owning the whole table means nothing is left to dream about. Returning a
    // short (or empty) offer is the honest answer: repeating an owned card
    // would stack its effects without limit.
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(ids: &[&str]) -> Vec<&'static CardDef> {
        ids.iter().filter_map(|id| card(id)).collect()
    }

    #[test]
    fn empty_cards_are_identity() {
        let mods = aggregate(&[]);
        assert_eq!(mods, Mods::default());
        assert_eq!(mods.move_speed, 1.0);
        assert_eq!(mods.enemy_speed, 1.0);
        assert_eq!(mods.instability, 1.0);
        assert_eq!(mods.abilities, [None, None]);
    }

    #[test]
    fn multipliers_compose_across_cards() {
        let cards = owned(&["quick_heels", "wild_blood"]);
        let mods = aggregate(&cards);
        assert!((mods.move_speed - (1.0 + 0.12 + 0.28)).abs() < 1e-6);
    }

    #[test]
    fn abilities_fill_two_slots_and_drop_the_third() {
        let cards = owned(&["lunge", "elsewhere", "borrowed_skin"]);
        let mods = aggregate(&cards);
        assert_eq!(mods.abilities, [Some(Ability::Dash), Some(Ability::Blink)]);
        // The third is refused, not swapped in over a slot.
        assert!(!mods.abilities.contains(&Some(Ability::Aegis)));
    }

    #[test]
    fn resonance_tiers_land_at_two_and_four() {
        let one = owned(&["far_eye"]);
        assert_eq!(resonance_tier(&one, Suit::Fathom), 0);
        let two = owned(&["far_eye", "tide_pull"]);
        assert_eq!(resonance_tier(&two, Suit::Fathom), 1);
        let four = owned(&["far_eye", "tide_pull", "deep_pocket", "elsewhere"]);
        assert_eq!(resonance_tier(&four, Suit::Fathom), 2);
        let tiers = resonance(&four);
        assert_eq!(tiers[0], (Suit::Fathom, 2));
        assert_eq!(tiers[3], (Suit::Bloom, 0));
    }

    #[test]
    fn resonance_adds_boons_to_mods() {
        let cards = owned(&["far_eye", "tide_pull"]);
        let mut mods = aggregate(&cards);
        let base_sight = mods.sight;
        with_resonance(&mut mods, &cards);
        assert!(mods.sight > base_sight);
    }

    #[test]
    fn every_card_id_resolves_and_is_unique() {
        let mut ids: Vec<&str> = CARDS.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "duplicate card ids");
        for card_def in CARDS {
            let found = card(card_def.id).expect("card(id) resolves every entry");
            assert_eq!(found.name, card_def.name);
        }
        assert!(card("nope").is_none());
    }

    #[test]
    fn cards_cover_every_suit() {
        for suit in Suit::ALL {
            let count = CARDS.iter().filter(|c| c.suit == suit && !c.cursed).count();
            assert!(count >= 3, "{:?} has only {count} plain cards", suit);
        }
    }

    #[test]
    fn offers_are_three_distinct_unowned_cards() {
        for depth in [1, 5, 12] {
            for seed in 0..500 {
                let mut rng = Rng::new(seed);
                let mut owned_cards = Vec::new();
                let picks = offer(&mut rng, depth, &owned_cards);
                assert_eq!(picks.len(), 3);
                assert_ne!(picks[0].id, picks[1].id);
                assert_ne!(picks[1].id, picks[2].id);
                assert_ne!(picks[0].id, picks[2].id);
                // Take one, then make sure it is never offered again.
                owned_cards.push(picks[0]);
                let again = offer(&mut rng, depth, &owned_cards);
                assert!(!again.iter().any(|c| c.id == picks[0].id));
            }
        }
    }

    #[test]
    fn cursed_cards_are_gated_behind_depth_two() {
        for seed in 0..800 {
            let mut rng = Rng::new(seed);
            let picks = offer(&mut rng, 1, &[]);
            assert!(
                !picks.iter().any(|c| c.cursed),
                "a cursed card showed up on the first pick"
            );
        }
    }

    #[test]
    fn cursed_cards_do_appear_when_deep_enough() {
        let mut seen = false;
        for seed in 0..400 {
            let mut rng = Rng::new(seed);
            if offer(&mut rng, 6, &[]).iter().any(|c| c.cursed) {
                seen = true;
                break;
            }
        }
        assert!(seen, "no cursed card in 400 offers at depth 6");
    }

    #[test]
    fn deeper_offers_are_rarer_on_average() {
        let mut shallow_score = 0.0;
        let mut deep_score = 0.0;
        for seed in 0..600 {
            for depth in [1u32, 14u32] {
                let mut rng = Rng::new(seed);
                let picks = offer(&mut rng, depth, &[]);
                let score: f32 = picks
                    .iter()
                    .map(|c| match c.rarity {
                        Rarity::Common => 0.0,
                        Rarity::Rare => 1.0,
                        Rarity::Mythic => 2.0,
                    })
                    .sum();
                if depth == 1 {
                    shallow_score += score;
                } else {
                    deep_score += score;
                }
            }
        }
        assert!(deep_score > shallow_score * 1.15);
    }

    #[test]
    fn a_full_collection_offers_nothing() {
        let all: Vec<&'static CardDef> = CARDS.iter().collect();
        let mut rng = Rng::new(11);
        let picks = offer(&mut rng, 10, &all);
        assert!(
            picks.is_empty(),
            "the deck is finite: owning it all must not repeat cards"
        );
    }

    #[test]
    fn a_nearly_full_collection_offers_only_the_rest() {
        let mut owned: Vec<&'static CardDef> = CARDS.iter().collect();
        let withheld = owned.pop().expect("a card to hold back");
        let mut rng = Rng::new(7);
        let picks = offer(&mut rng, 10, &owned);
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].id, withheld.id);
    }

    #[test]
    fn ability_metadata_is_sane() {
        for ability in [Ability::Dash, Ability::Blink, Ability::Aegis] {
            assert!(ability.cooldown() > 0.0);
            assert!(!ability.label().is_empty());
            assert!(!ability.blurb().is_empty());
        }
        assert!(Ability::Aegis.duration() > 0.0);
    }
}
