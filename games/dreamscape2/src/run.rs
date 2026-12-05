//! A single run: the numbers that differ between one descent and the next.
//!
//! Everything here is deterministic given a seed and a booklet, and every
//! rule is a plain function, so the whole loop (dreams, cards, twists,
//! nerve, payout) can be tested without a window. `main.rs` owns the parts
//! that need a GPU: the world, drawing and input.

use serde::{Deserialize, Serialize};

use crate::booklet::{self, Booklet};
use crate::cards::{self, CardDef, Mods};
use crate::rng::Rng;

/// Nerve you have before any cards or perks.
pub const BASE_NERVE: i32 = 3;
/// Lucidity needed for the first wake door.
pub const SHARDS_TO_WAKE: u32 = 3;
/// A dream that offers a card is one you got through; every fifth is a
/// nightmare.
pub const NIGHTMARE_EVERY: u32 = 5;
/// Dust paid for clearing a HURRIED dream inside its clock.
pub const HURRIED_BONUS: u32 = 18;

/// Dream twists: one extra rule layered over a whole dream. They are the
/// rebuild's main new pressure valve — deeper dreams arrive changed, and the
/// player is told which rule they are walking into.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Twist {
    /// Gravity is almost gone; jumps go far, landings take a while.
    Weightless,
    /// The dream is knee-deep; everything moves slower, enemies included.
    Flooded,
    /// Only what is close is visible.
    Blackout,
    /// Twice the dream's usual threats.
    Swarming,
    /// The dream is closing: finish quickly for double dust.
    Hurried,
    /// Every shard and every coin is more than it looks.
    Gilded,
    /// The frame smears behind whatever moves.
    Stuttering,
}

impl Twist {
    pub const ALL: [Twist; 7] = [
        Twist::Weightless,
        Twist::Flooded,
        Twist::Blackout,
        Twist::Swarming,
        Twist::Hurried,
        Twist::Gilded,
        Twist::Stuttering,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Twist::Weightless => "WEIGHTLESS",
            Twist::Flooded => "FLOODED",
            Twist::Blackout => "BLACKOUT",
            Twist::Swarming => "SWARMING",
            Twist::Hurried => "HURRIED",
            Twist::Gilded => "GILDED",
            Twist::Stuttering => "STUTTERING",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Twist::Weightless => "You barely come down.",
            Twist::Flooded => "The dream is knee-deep.",
            Twist::Blackout => "Only the near dark exists.",
            Twist::Swarming => "Something brought friends.",
            Twist::Hurried => "The dream is closing. Finish quickly for double dust.",
            Twist::Gilded => "Everything is worth more. Everything.",
            Twist::Stuttering => "The dream repeats itself behind you.",
        }
    }

    pub fn gravity_mult(self) -> f32 {
        match self {
            Twist::Weightless => 0.35,
            _ => 1.0,
        }
    }

    pub fn move_mult(self) -> f32 {
        match self {
            Twist::Flooded => 0.72,
            _ => 1.0,
        }
    }

    pub fn sight_mult(self) -> f32 {
        match self {
            Twist::Blackout => 0.45,
            _ => 1.0,
        }
    }

    pub fn extra_enemies(self) -> usize {
        match self {
            Twist::Swarming => 4,
            _ => 0,
        }
    }

    pub fn trails(self) -> f32 {
        match self {
            Twist::Stuttering => 0.55,
            _ => 0.0,
        }
    }

    /// A time limit, for `Hurried`.
    pub fn time_limit(self) -> Option<f32> {
        match self {
            Twist::Hurried => Some(80.0),
            _ => None,
        }
    }
}

/// How a run ended, for the summary screen and the booklet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunEnd {
    /// Reached the wake door with enough lucidity.
    Woke,
    /// Ran out of nerve.
    Caught,
    /// Gave up from the pause menu.
    Abandoned,
}

/// Counters that make the end-of-run summary worth reading.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Stats {
    pub dreams: u32,
    pub nightmares: u32,
    pub catches: u32,
    pub shards: u32,
    pub twists: u32,
    pub enemies_undone: u32,
    pub time_secs: f32,
    pub best_chain: u32,
}

/// One descent through the dreams.
pub struct Run {
    pub seed: u64,
    pub depth: u32,
    pub shards: u32,
    pub shards_needed: u32,
    pub dust: u32,
    pub nerve: i32,
    pub max_nerve: i32,
    pub cards: Vec<&'static CardDef>,
    pub reroll_used: bool,
    /// 0..=1, rises while you linger in one dream.
    pub instability: f32,
    pub dream_time: f32,
    pub twist: Option<Twist>,
    pub offer: Vec<&'static CardDef>,
    pub stats: Stats,
    pub ended: Option<RunEnd>,
    second_wind_used: bool,
    /// Consecutive shards picked up quickly (the lucid chain).
    pub chain: u32,
    chain_timer: f32,
}

impl Run {
    pub fn new(seed: u64, booklet: &Booklet) -> Self {
        let start_nerve = BASE_NERVE + booklet::starting_nerve(booklet);
        Self {
            seed,
            depth: 1,
            shards: 0,
            shards_needed: SHARDS_TO_WAKE,
            dust: 0,
            nerve: start_nerve,
            max_nerve: start_nerve,
            cards: Vec::new(),
            reroll_used: false,
            instability: 0.0,
            dream_time: 0.0,
            twist: None,
            offer: Vec::new(),
            stats: Stats::default(),
            ended: None,
            second_wind_used: false,
            chain: 0,
            chain_timer: 0.0,
        }
    }

    /// Final tuning for this run: cards + resonance + multi-run perks.
    pub fn mods(&self, booklet: &Booklet) -> Mods {
        let mut mods = cards::aggregate(&self.cards);
        cards::with_resonance(&mut mods, &self.cards);
        mods.enemy_speed *= booklet::enemy_speed_mult(booklet);
        mods.move_speed *= booklet::move_speed_mult(booklet);
        mods.instability *= booklet::instability_mult(booklet);
        mods.magnet += booklet::magnet_bonus(booklet);
        mods
    }

    pub fn max_nerve_for(&self, booklet: &Booklet) -> i32 {
        (BASE_NERVE + booklet::starting_nerve(booklet) + self.mods(booklet).max_nerve).max(1)
    }

    /// Takes a card. Nerve capacity from the card is granted immediately (a
    /// "+2 nerve" pick that arrives empty feels like a downgrade).
    pub fn take_card(&mut self, card: &'static CardDef, booklet: &Booklet) {
        self.cards.push(card);
        let new_max = self.max_nerve_for(booklet);
        let gained = (new_max - self.max_nerve).max(0);
        self.max_nerve = new_max;
        self.nerve = (self.nerve + gained).min(self.max_nerve);
    }

    /// Skip the offer for dust instead.
    pub fn skip_card(&mut self) {
        self.dust += 6 + self.depth * 2;
    }

    /// One reroll per run. Returns whether the offer was replaced.
    pub fn reroll(&mut self, rng: &mut Rng) -> bool {
        if self.reroll_used {
            return false;
        }
        self.reroll_used = true;
        self.offer = cards::offer(rng, self.depth, &self.cards);
        true
    }

    pub fn roll_offer(&mut self, rng: &mut Rng) {
        self.offer = cards::offer(rng, self.depth, &self.cards);
    }

    /// Moves on to the next dream: deeper, one more shard requirement, a
    /// new twist rolled from depth 3 on. Returns the twist if one arrived.
    pub fn advance_dream(&mut self, rng: &mut Rng) -> Option<Twist> {
        // Clear a HURRIED dream inside its clock and it pays out in dust
        // immediately, at the moment the pressure is actually beaten.
        if let (Some(Twist::Hurried), Some(limit)) =
            (self.twist, self.twist.and_then(|t| t.time_limit()))
        {
            if self.dream_time <= limit {
                self.dust += HURRIED_BONUS;
            }
        }
        self.depth += 1;
        self.stats.dreams += 1;
        self.shards_needed = (self.shards_needed + 2).min(12);
        self.instability = 0.0;
        self.dream_time = 0.0;
        self.chain = 0;
        self.chain_timer = 0.0;
        self.twist = roll_twist(rng, self.depth);
        if self.twist.is_some() {
            self.stats.twists += 1;
        }
        self.twist
    }

    pub fn is_nightmare(&self) -> bool {
        self.depth % NIGHTMARE_EVERY == 0
    }

    /// A shard's lucidity value (cards can raise it).
    pub fn shard_value(&self, booklet: &Booklet) -> u32 {
        (1 + self.mods(booklet).shard_value.max(0)) as u32
    }

    /// Picks up a shard, extends the lucid chain, and returns the lucidity
    /// gained. Chain is a pure flourish: it raises the dust payout a little
    /// and gives the HUD something to shout about.
    pub fn collect_shard(&mut self, booklet: &Booklet) -> u32 {
        let gained = self.shard_value(booklet);
        // A GILDED dream pays a little dust with every shard.
        if self.twist == Some(Twist::Gilded) {
            self.dust += 2;
        }
        self.shards += gained;
        self.stats.shards += gained;
        self.chain = if self.chain_timer > 0.0 {
            self.chain + 1
        } else {
            1
        };
        self.chain_timer = 3.0;
        self.stats.best_chain = self.stats.best_chain.max(self.chain);
        gained
    }

    /// One hit. Returns `true` when the run ends. `Second Wind` survives the
    /// first catch of a run at one nerve.
    pub fn hit(&mut self, booklet: &Booklet) -> bool {
        self.nerve -= 1;
        self.stats.catches += 1;
        self.instability = (self.instability + 0.12).min(1.0);
        if self.nerve > 0 {
            return false;
        }
        if booklet::second_wind(booklet) && !self.second_wind_used {
            self.second_wind_used = true;
            self.nerve = 1;
            return false;
        }
        self.nerve = 0;
        self.ended = Some(RunEnd::Caught);
        true
    }

    pub fn heal_one(&mut self) {
        self.nerve = (self.nerve + 1).min(self.max_nerve);
    }

    /// Instability rises with time in a dream; it speeds enemies up and
    /// eventually smears the screen. `Hurried` also runs a hard clock.
    pub fn tick(&mut self, dt: f32, mods: &Mods) {
        self.dream_time += dt;
        self.stats.time_secs += dt;
        if self.chain_timer > 0.0 {
            self.chain_timer -= dt;
            if self.chain_timer <= 0.0 {
                self.chain = 0;
            }
        }
        let rate = 0.012 * mods.instability.max(0.05);
        self.instability = (self.instability + rate * dt).min(1.0);
    }

    /// Enemy speed is the card/perk multiplier plus a push from instability,
    /// the dream's own depth and the chosen ascension level.
    pub fn enemy_speed(&self, booklet: &Booklet) -> f32 {
        let mods = self.mods(booklet);
        let depth = 1.0 + (self.depth as f32) * 0.035;
        let ascension = 1.0 + booklet.ascension as f32 * 0.06;
        (mods.enemy_speed * depth * ascension * (1.0 + self.instability * 0.55)).clamp(0.35, 3.5)
    }

    /// The dust a finished run banks, before the booklet's own multiplier.
    pub fn payout(&self, booklet: &Booklet) -> u32 {
        let mods = self.mods(booklet);
        let base = self.depth * 9 + self.shards * 3 + self.stats.nightmares * 18;
        let chain_bonus = self.stats.best_chain.min(6) * 2;
        // Ascension is a difficulty dial, so it pays for itself in dust.
        let ascension = 1.0 + booklet.ascension as f32 * 0.15;
        let total = (base as f32 + chain_bonus as f32 + self.dust as f32)
            * (1.0 + mods.dust_pct.max(-0.9))
            * booklet::dust_mult(booklet)
            * ascension;
        total.max(0.0).round() as u32
    }

    /// Ends the run and banks it into the booklet, returning the dust
    /// actually banked (a win pays double).
    pub fn finish(&mut self, end: RunEnd, booklet: &mut Booklet) -> u32 {
        self.ended = Some(end);
        let earned = self.payout(booklet);
        booklet.record_run(self.depth, self.shards, earned, end == RunEnd::Woke)
    }

    pub fn snapshot(&self) -> booklet::RunSnapshot {
        booklet::RunSnapshot {
            seed: self.seed,
            depth: self.depth,
            shards: self.shards,
            dust: self.dust,
            nerve: self.nerve,
            cards: self.cards.iter().map(|card| card.id.to_string()).collect(),
            reroll_used: self.reroll_used,
        }
    }

    /// Rebuilds a run from a snapshot. Unknown card ids (a save from an older
    /// build) are skipped rather than failing the whole resume.
    pub fn from_snapshot(snapshot: &booklet::RunSnapshot, booklet: &Booklet) -> Self {
        let mut run = Run::new(snapshot.seed, booklet);
        run.depth = snapshot.depth.max(1);
        run.shards = snapshot.shards;
        run.dust = snapshot.dust;
        run.reroll_used = snapshot.reroll_used;
        run.shards_needed = (SHARDS_TO_WAKE + (run.depth.saturating_sub(1)) * 2).min(12);
        run.cards = snapshot
            .cards
            .iter()
            .filter_map(|id| cards::card(id))
            .collect();
        run.max_nerve = run.max_nerve_for(booklet);
        run.nerve = snapshot.nerve.clamp(1, run.max_nerve);
        run
    }
}

/// Twists only start at depth 3, and not in every dream.
pub fn roll_twist(rng: &mut Rng, depth: u32) -> Option<Twist> {
    if depth < 3 || rng.unit() > 0.55 {
        return None;
    }
    Some(*rng.pick(&Twist::ALL))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Run {
        Run::new(99, &Booklet::default())
    }

    #[test]
    fn a_new_run_starts_at_three_nerve_and_one_shard_rule() {
        let run = fresh();
        assert_eq!(run.nerve, 3);
        assert_eq!(run.max_nerve, 3);
        assert_eq!(run.depth, 1);
        assert_eq!(run.shards_needed, SHARDS_TO_WAKE);
        assert!(run.twist.is_none());
    }

    #[test]
    fn first_light_perk_adds_a_nerve() {
        let booklet = Booklet {
            perks: vec!["first_light".into()],
            ..Default::default()
        };
        let run = Run::new(1, &booklet);
        assert_eq!(run.nerve, 4);
        assert_eq!(run.max_nerve, 4);
    }

    #[test]
    fn taking_cards_updates_nerve_capacity_and_fills_it() {
        let booklet = Booklet::default();
        let mut run = Run::new(1, &booklet);
        let card = cards::card("wider_bowl").unwrap(); // +2 nerve, +15% dust
        run.take_card(card, &booklet);
        assert_eq!(run.max_nerve, 5);
        assert_eq!(run.nerve, 5);
        assert_eq!(run.cards.len(), 1);
    }

    #[test]
    fn resonance_boon_reaches_the_run_mods() {
        let booklet = Booklet::default();
        let mut run = Run::new(1, &booklet);
        for id in ["far_eye", "tide_pull"] {
            run.take_card(cards::card(id).unwrap(), &booklet);
        }
        let plain = Run::new(1, &booklet).mods(&booklet);
        assert!(run.mods(&booklet).sight > plain.sight);
    }

    #[test]
    fn shard_values_follow_cards_and_chain() {
        let booklet = Booklet::default();
        let mut run = Run::new(1, &booklet);
        assert_eq!(run.collect_shard(&booklet), 1);
        assert_eq!(run.chain, 1);
        assert_eq!(run.collect_shard(&booklet), 1);
        assert_eq!(run.chain, 2);
        assert_eq!(run.shards, 2);
    }

    #[test]
    fn hits_drain_nerve_then_end_the_run() {
        let booklet = Booklet::default();
        let mut run = Run::new(1, &booklet);
        assert!(!run.hit(&booklet));
        assert!(!run.hit(&booklet));
        assert!(run.hit(&booklet));
        assert_eq!(run.ended, Some(RunEnd::Caught));
    }

    #[test]
    fn second_wind_survives_the_first_catch_only() {
        let booklet = Booklet {
            perks: vec!["second_wind".into()],
            ..Default::default()
        };
        let mut run = Run::new(1, &booklet);
        assert!(!run.hit(&booklet));
        assert!(!run.hit(&booklet));
        assert!(!run.hit(&booklet), "second wind saves this one");
        assert_eq!(run.nerve, 1);
        assert!(run.hit(&booklet), "the next catch is real");
    }

    #[test]
    fn instability_rises_over_time_and_speeds_enemies() {
        let booklet = Booklet::default();
        let mut run = Run::new(1, &booklet);
        let mods = run.mods(&booklet);
        let before = run.enemy_speed(&booklet);
        for _ in 0..600 {
            run.tick(0.1, &mods);
        }
        assert!(run.instability > 0.05);
        assert!(run.enemy_speed(&booklet) > before);
    }

    #[test]
    fn payout_grows_with_depth_shards_and_dust() {
        let booklet = Booklet::default();
        let mut shallow = Run::new(1, &booklet);
        shallow.shards = 2;
        let mut deep = Run::new(1, &booklet);
        deep.depth = 6;
        deep.shards = 5;
        assert!(deep.payout(&booklet) > shallow.payout(&booklet));
    }

    #[test]
    fn winning_pays_twice_into_the_booklet() {
        let mut booklet = Booklet::default();
        let mut run = Run::new(1, &booklet);
        run.depth = 3;
        run.shards = 4;
        let expected = run.payout(&booklet);
        let banked = run.finish(RunEnd::Woke, &mut booklet);
        assert_eq!(banked, expected * 2);
        assert_eq!(booklet.dust, (expected * 2) as u64);
        assert!(booklet.snapshot.is_none());
    }

    #[test]
    fn advancing_raises_the_shard_rule_and_rolls_twists_only_from_depth_three() {
        let mut run = fresh();
        let mut rng = Rng::new(5);
        for depth in 2..=6 {
            let twist = run.advance_dream(&mut rng);
            assert_eq!(run.depth, depth);
            if depth < 3 {
                assert!(twist.is_none());
            }
        }
        // Each dream adds two to the requirement, capped at twelve.
        assert_eq!(run.shards_needed, 12);
        assert_eq!(run.stats.dreams, 5);
    }

    #[test]
    fn nightmares_land_every_fifth_dream() {
        let mut run = fresh();
        run.depth = 5;
        assert!(run.is_nightmare());
        run.depth = 6;
        assert!(!run.is_nightmare());
        run.depth = 10;
        assert!(run.is_nightmare());
    }

    #[test]
    fn skip_and_reroll_behave_as_advertised() {
        let mut rng = Rng::new(2);
        let mut run = fresh();
        let before = run.dust;
        run.skip_card();
        assert!(run.dust > before);

        run.roll_offer(&mut rng);
        assert_eq!(run.offer.len(), 3);
        assert!(run.reroll(&mut rng));
        assert!(run.reroll_used);
        assert!(!run.reroll(&mut rng));
    }

    #[test]
    fn snapshot_round_trips_cards_and_counters() {
        let booklet = Booklet::default();
        let mut run = Run::new(7, &booklet);
        run.take_card(cards::card("lunge").unwrap(), &booklet);
        run.take_card(cards::card("wider_bowl").unwrap(), &booklet);
        run.depth = 4;
        run.shards = 5;
        run.dust = 11;
        run.reroll_used = true;
        let snapshot = run.snapshot();

        let restored = Run::from_snapshot(&snapshot, &booklet);
        assert_eq!(restored.depth, 4);
        assert_eq!(restored.shards, 5);
        assert_eq!(restored.dust, 11);
        assert_eq!(restored.cards.len(), 2);
        assert_eq!(restored.cards[0].id, "lunge");
        assert!(restored.reroll_used);
        assert_eq!(restored.max_nerve, run.max_nerve);
    }

    #[test]
    fn snapshot_skips_unknown_card_ids() {
        let booklet = Booklet::default();
        let snapshot = booklet::RunSnapshot {
            cards: vec!["not_a_card".into(), "far_eye".into()],
            nerve: 9,
            ..Default::default()
        };
        let restored = Run::from_snapshot(&snapshot, &booklet);
        assert_eq!(restored.cards.len(), 1);
        assert!(restored.nerve <= restored.max_nerve);
    }

    #[test]
    fn twist_helpers_are_consistent() {
        for twist in Twist::ALL {
            assert!(!twist.label().is_empty());
            assert!(!twist.blurb().is_empty());
            assert!(twist.gravity_mult() > 0.0);
            assert!(twist.move_mult() > 0.0);
            assert!(twist.sight_mult() > 0.0);
        }
        assert_eq!(Twist::Weightless.gravity_mult(), 0.35);
        assert!(Twist::Hurried.time_limit().is_some());
        assert!(Twist::Stuttering.trails() > 0.0);
    }

    #[test]
    fn ascension_makes_enemies_faster_and_kinder_to_the_wallet() {
        let easy = Booklet::default();
        let hard = Booklet {
            ascension: 9,
            ..Default::default()
        };
        let run = Run::new(1, &easy);
        assert!(run.enemy_speed(&hard) > run.enemy_speed(&easy));

        let mut shallow = Run::new(1, &easy);
        shallow.depth = 4;
        let mut ascended = Run::new(1, &hard);
        ascended.depth = 4;
        assert!(ascended.payout(&hard) > shallow.payout(&easy));
    }

    #[test]
    fn gilded_shards_pay_extra_dust() {
        let booklet = Booklet::default();
        let mut run = Run::new(1, &booklet);
        run.collect_shard(&booklet);
        assert_eq!(run.dust, 0);
        run.dust = 0;
        run.twist = Some(Twist::Gilded);
        run.collect_shard(&booklet);
        assert_eq!(run.dust, 2);
    }

    #[test]
    fn clearing_a_hurried_dream_in_time_pays_the_bonus() {
        let booklet = Booklet::default();
        let mut rng = Rng::new(4);
        let mut quick = Run::new(1, &booklet);
        quick.twist = Some(Twist::Hurried);
        quick.dream_time = 10.0;
        quick.advance_dream(&mut rng);
        assert!(quick.dust >= HURRIED_BONUS);

        let mut rng = Rng::new(4);
        let mut slow = Run::new(1, &booklet);
        slow.twist = Some(Twist::Hurried);
        slow.dream_time = 500.0;
        slow.advance_dream(&mut rng);
        assert!(slow.dust < HURRIED_BONUS);
    }

    #[test]
    fn twists_never_appear_before_depth_three() {
        for seed in 0..200 {
            let mut rng = Rng::new(seed);
            assert!(roll_twist(&mut rng, 2).is_none());
        }
        let mut found = false;
        for seed in 0..200 {
            let mut rng = Rng::new(seed);
            if roll_twist(&mut rng, 5).is_some() {
                found = true;
                break;
            }
        }
        assert!(found, "no twist in 200 rolls at depth 5");
    }
}
