//! A whole descent, driven through the game's real update path with no window.
//!
//! `Session::headless` has no GPU resources, but every frame it runs is the
//! same `Session::update` the window calls: physics, enemy steering, shard
//! pickups, doors, sigils, cards, payout, saves. This test walks a run through
//! twelve dreams, a nightmare, a resonance pick, a reroll, a skip, a store
//! purchase, an ascension change, a caught dreamer (saved by Second Wind), a
//! save→reload→continue round trip, the wake door, and a lethal second run.
//!
//! What it can *not* prove is anything the renderer owns: visuals, egui
//! layout, input feel and audio. Those still need an OpenGL 3.3 machine.

use std::path::{Path, PathBuf};

use glam::Vec3;

use dreamscape2::booklet::{self, Booklet};
use dreamscape2::cards;
use dreamscape2::gen;
use dreamscape2::run::{RunEnd, NIGHTMARE_EVERY};
use dreamscape2::session::{Controls, Mode, Session};

use engine::sdl2::keyboard::Keycode;

const DT: f32 = 1.0 / 60.0;
const SEED: u64 = 0x5EED_D00D_1234_5678;

fn temp_booklet(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dreamscape2-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir for the booklet");
    dir.join("booklet.ron")
}

fn seeded_booklet(path: &Path, dust: u64) -> Booklet {
    let mut booklet = Booklet::default();
    booklet.dust = dust;
    booklet::save(&booklet, path).expect("seed the booklet");
    booklet
}

fn step(session: &mut Session, frames: usize) {
    let idle = Controls::default();
    for _ in 0..frames {
        session.update(DT, &idle);
    }
}

fn player_position(session: &Session) -> Vec3 {
    session
        .current_player_position()
        .expect("the dream always has a dreamer")
}

/// Uses the real teleport mechanic (the one BLINK calls) to stand on a tile,
/// then runs a real frame so pickups and doors observe it. This is test
/// staging, not a shortcut around the simulation: the frame still resolves
/// collisions, enemy movement and door logic.
fn stand_on(session: &mut Session, tile: (usize, usize)) {
    let from = player_position(session);
    let to = gen::tile_center(tile.0, tile.1) + Vec3::Y * 0.8;
    session.teleport_player(from, to);
    session.update(DT, &Controls::default());
}

/// A short burst of genuine play: held movement, jumps and abilities, with
/// physics, collision resolution and the follow camera all running.
fn play_frames(session: &mut Session, frames: usize) {
    for i in 0..frames {
        let controls = Controls {
            forward: true,
            jump: i % 20 == 0,
            strike: i % 25 == 0,
            ability: [i % 40 == 0, false],
            ..Default::default()
        };
        session.update(DT, &controls);
        if session.mode != Mode::Playing {
            break;
        }
    }
}

fn dream(session: &Session) -> &gen::Dream {
    session.dream.as_ref().expect("a dream is loaded")
}

fn run(session: &Session) -> &dreamscape2::run::Run {
    session.run.as_ref().expect("a run is in progress")
}

fn collect_all_shards(session: &mut Session) -> u32 {
    let before = run(session).shards;
    for tile in dream(session).shards.clone() {
        stand_on(session, tile);
    }
    run(session).shards - before
}

/// Walks onto the portal. Returns whether the dream actually advanced.
fn take_portal(session: &mut Session) -> bool {
    let portal = dream(session).portal;
    stand_on(session, portal);
    session.mode == Mode::CardPick
}

/// Takes the offered card whose suit the run already leans toward, so the
/// harness builds resonance the way a player chasing a suit would.
fn take_offered_card(session: &mut Session) -> cards::Suit {
    let tiers = cards::resonance(&run(session).cards);
    let best = session
        .offer
        .iter()
        .enumerate()
        .max_by_key(|(_, card)| {
            tiers
                .iter()
                .find(|(suit, _)| *suit == card.suit)
                .map(|(_, tier)| *tier)
                .unwrap_or(0)
        })
        .map(|(index, _)| index)
        .unwrap_or(0);
    let suit = session.offer[best].suit;
    let key = match best {
        0 => Keycode::Num1,
        1 => Keycode::Num2,
        _ => Keycode::Num3,
    };
    session.handle_key(key);
    suit
}

fn resonance_tiers(session: &Session) -> u8 {
    cards::resonance(&run(session).cards)
        .iter()
        .map(|(_, tier)| *tier)
        .sum()
}

#[test]
fn a_whole_descent_runs_headlessly() {
    let booklet_path = temp_booklet("descent");
    // A returning dreamer: 400 banked dust so the store purchase is a real
    // purchase, not a freebie.
    seeded_booklet(&booklet_path, 400);

    let mut session = Session::headless(booklet_path.clone());
    assert_eq!(session.booklet.dust, 400);
    assert_eq!(session.mode, Mode::Title);
    assert!(session.gfx.is_none(), "a headless session has no GPU resources");

    session.start_run(SEED);
    assert_eq!(session.mode, Mode::Playing);
    assert_eq!(run(&session).depth, 1);
    assert!(session.player.is_some());
    assert!(session.world.len() > 10, "a dream has geometry and life in it");
    assert!(
        session.booklet.snapshot.is_some(),
        "loading a dream autosaves a continue point"
    );

    // The simulation really runs without a renderer: held input walks the
    // dreamer, physics settles them on the floor, and the camera follows.
    let standing = player_position(&session);
    play_frames(&mut session, 30);
    let walked = player_position(&session);
    assert!(
        (walked - standing).length() > 0.5,
        "the dreamer did not move under held input: {standing:?} -> {walked:?}"
    );
    assert!(
        session.camera_target.distance(walked) < 8.0,
        "the follow camera lost the dreamer"
    );
    let yaw_before = session.camera_yaw;
    for _ in 0..30 {
        session.update(
            DT,
            &Controls {
                turn_left: true,
                ..Default::default()
            },
        );
    }
    assert!(
        (session.camera_yaw - yaw_before).abs() > 0.1,
        "turning must swing the camera"
    );
    let view = session.camera_view();
    assert!(view.is_finite(), "camera view must be a finite matrix");

    let mut transitions = 0u32;
    let mut saw_nightmare = false;
    let mut resonance_unlocked = false;
    let mut did_reroll = false;
    let mut did_skip = false;
    let mut did_pause = false;
    let mut skipped_dust = 0u32;
    let mut cards_taken = 0u32;
    let mut catch_survived = false;
    let mut save_round_trip = false;
    let mut ascension_checked = false;

    // Twelve dreams is more than enough to cross two nightmares (every fifth
    // dream) and still leave room for a save/continue half way down.
    while transitions < 12 {
        assert_eq!(session.mode, Mode::Playing, "the run stalled before a door");
        let depth = run(&session).depth;

        // Play a little for real: movement, a jump, a strike, an ability.
        // Physics, collision resolution and the camera follow all run here.
        play_frames(&mut session, 24);
        assert!(session.mode == Mode::Playing || session.mode == Mode::Summary);

        // Pause/resume through the real key path, proving the pause freeze.
        if !did_pause {
            let dream_time = run(&session).dream_time;
            session.handle_key(Keycode::P);
            assert!(session.paused);
            step(&mut session, 30);
            assert_eq!(
                run(&session).dream_time,
                dream_time,
                "a paused dream must not tick"
            );
            session.handle_key(Keycode::P);
            assert!(!session.paused);
            did_pause = true;
        }

        let collected = collect_all_shards(&mut session);
        assert!(collected > 0, "dream {depth} yielded no lucidity");
        assert!(run(&session).shards >= collected);

        // Every fifth dream is a nightmare with three sigils, and the portal
        // refuses until they are all taken.
        if !dream(&session).sigils.is_empty() {
            saw_nightmare = true;
            assert_eq!(depth % NIGHTMARE_EVERY, 0, "nightmares land on the fifth dream");
            let sigils = dream(&session).sigils.len();
            assert_eq!(sigils, 3, "a nightmare always has three sigils");
            let portal = dream(&session).portal;
            stand_on(&mut session, portal);
            assert_eq!(
                session.mode,
                Mode::Playing,
                "the way deeper must stay shut before the sigils"
            );
            for tile in dream(&session).sigils.clone() {
                stand_on(&mut session, tile);
            }
            assert_eq!(session.sigils_taken, sigils);
        }

        // Save/reload/continue mid-descent, from the file on disk.
        if transitions == 5 {
            session.save_snapshot();
            let snapshot = session
                .booklet
                .snapshot
                .clone()
                .expect("save_snapshot writes a snapshot");
            assert_eq!(snapshot.depth, depth);
            let expected_cards = run(&session).cards.len();
            let expected_nerve = run(&session).nerve;
            let expected_shards = run(&session).shards;

            let mut reloaded = Session::headless(booklet_path.clone());
            assert_eq!(
                reloaded.booklet.snapshot.as_ref().map(|s| s.depth),
                Some(depth),
                "the snapshot must survive the trip through disk"
            );
            reloaded.continue_run();
            assert_eq!(reloaded.mode, Mode::Playing);
            assert_eq!(run(&reloaded).depth, snapshot.depth);
            assert_eq!(run(&reloaded).shards, expected_shards);
            assert_eq!(run(&reloaded).nerve, expected_nerve);
            assert_eq!(run(&reloaded).cards.len(), expected_cards);
            assert_eq!(run(&reloaded).seed, SEED);
            session = reloaded;
            save_round_trip = true;

            // The store purchase happens mid-run, through the same method the
            // UI's buttons call.
            let dust_before = session.booklet.dust;
            assert!(
                session.buy_perk("second_wind"),
                "400 dust should afford Second Wind"
            );
            assert!(session.booklet.has_perk("second_wind"));
            assert!(session.booklet.dust < dust_before);

            // Ascension is read live: the payout multiplier climbs with it.
            let payout_before = run(&session).payout(&session.booklet);
            session.set_ascension(3);
            let payout_after = run(&session).payout(&session.booklet);
            assert_eq!(session.booklet.ascension, 3);
            assert!(
                payout_after > payout_before,
                "ascension must pay better ({payout_before} -> {payout_after})"
            );
            ascension_checked = true;
        }

        // The dreamer is caught once mid-descent. With Second Wind owned this
        // must cost a nerve but not the run — the real `Run::hit` path.
        if !catch_survived && transitions >= 7 {
            let nerve_before = run(&session).nerve;
            let catches_before = run(&session).stats.catches;
            session.run.as_mut().expect("run").nerve = 1;
            session.invuln = 0.0;
            session.aegis = 0.0;
            let position = player_position(&session);
            for _ in 0..180 {
                // Put the threat on the dreamer each frame: the point is to
                // force contact, not to test enemy pathing.
                for (_entity, (transform, _enemy)) in session
                    .world
                    .query::<(&mut engine::ecs::Transform, &dreamscape2::session::Enemy)>()
                    .iter()
                {
                    transform.position = position;
                }
                session.update(DT, &Controls::default());
                if run(&session).stats.catches > catches_before {
                    break;
                }
            }
            assert_eq!(
                run(&session).stats.catches,
                catches_before + 1,
                "the dreamer should have been caught exactly once"
            );
            assert!(
                run(&session).nerve < nerve_before,
                "a catch costs nerve"
            );
            assert_eq!(run(&session).nerve, 1, "Second Wind revives with one nerve");
            assert!(run(&session).ended.is_none(), "Second Wind kept the run alive");
            assert_eq!(session.mode, Mode::Playing);
            catch_survived = true;
            session.invuln = 0.0;
        }

        if !take_portal(&mut session) {
            if session.mode == Mode::Summary {
                break;
            }
            panic!("the portal did not open at depth {depth}");
        }

        // The card screen is real, not skipped over: reroll once, skip once,
        // and otherwise take the card that builds toward a resonance tier.
        assert_eq!(session.mode, Mode::CardPick);
        assert_eq!(session.offer.len(), 3);
        let pick_index = transitions;
        if pick_index == 1 && !did_reroll {
            let before: Vec<&str> = session.offer.iter().map(|card| card.id).collect();
            session.handle_key(Keycode::R);
            assert!(run(&session).reroll_used, "reroll must be spent once");
            assert_eq!(session.offer.len(), 3);
            let after: Vec<&str> = session.offer.iter().map(|card| card.id).collect();
            assert_ne!(before, after, "a reroll must turn over the cards");
            did_reroll = true;
        }
        if pick_index == 2 && !did_skip {
            let dust_before = run(&session).dust;
            let cards_before = run(&session).cards.len();
            session.handle_key(Keycode::S);
            assert_eq!(session.mode, Mode::Playing);
            assert!(
                run(&session).dust > dust_before,
                "skipping pays dust"
            );
            assert_eq!(run(&session).cards.len(), cards_before);
            skipped_dust = run(&session).dust - dust_before;
            did_skip = true;
        } else {
            let tier_before = resonance_tiers(&session);
            let taken = take_offered_card(&mut session);
            cards_taken += 1;
            assert_eq!(session.mode, Mode::Playing);
            assert_eq!(
                run(&session).cards.len(),
                cards_taken as usize,
                "every taken card is in the run"
            );
            let suit_cards = run(&session)
                .cards
                .iter()
                .filter(|card| card.suit == taken)
                .count();
            let tier_now = cards::resonance_tier(&run(&session).cards, taken);
            if tier_before == 0 && tier_now >= 1 {
                assert!(suit_cards >= 2, "a tier needs two cards of its suit");
                resonance_unlocked = true;
            }
        }

        assert!(
            run(&session).nerve <= run(&session).max_nerve_for(&session.booklet),
            "nerve can never exceed its cap"
        );
        assert!(run(&session).nerve >= 0);
        assert!(!session.booklet.codex.is_empty());
        transitions += 1;
        assert_eq!(run(&session).depth, depth + 1, "each portal is one dream deeper");

    }

    assert!(transitions >= 10, "the descent must cross ten dreams");
    assert!(saw_nightmare, "the descent must cross a nightmare");
    assert!(resonance_unlocked, "a picked card must unlock a resonance tier");
    assert!(did_reroll, "the harness must roll the cards");
    assert!(did_skip, "the harness must skip a pick for dust");
    assert!(
        skipped_dust >= 6,
        "a skip always pays at least its floor of dust"
    );
    assert!(save_round_trip, "the run must survive a save/continue");
    assert!(ascension_checked, "ascension must be exercised");
    assert!(catch_survived, "the dreamer must be caught and saved once");
    assert!(session.booklet.has_perk("second_wind"));

    // --- the wake door, with the confirm input ------------------------------
    let needed = run(&session).shards_needed;
    if run(&session).shards < needed {
        // Topping up is ordinary play: any remaining shards are on the floor.
        collect_all_shards(&mut session);
    }
    assert!(
        run(&session).shards >= needed,
        "a full descent collects enough lucidity to wake"
    );
    let depth_woken = run(&session).depth;
    let wake = dream(&session).wake;
    stand_on(&mut session, wake);
    assert!(session.at_wake(), "standing in the door must register");
    step(&mut session, 30);
    assert_eq!(
        session.mode,
        Mode::Playing,
        "the door must wait for the confirm key, never wake on proximity"
    );
    assert!(session.at_wake());
    session.handle_key(Keycode::Return);
    assert_eq!(session.mode, Mode::Summary, "Enter must take the door");
    let summary = session.summary.as_ref().expect("a summary is written");
    assert_eq!(summary.end, RunEnd::Woke);
    assert_eq!(summary.depth, depth_woken);
    assert_eq!(session.booklet.runs, 1);
    assert_eq!(session.booklet.best_depth, depth_woken);
    assert!(
        session.booklet.snapshot.is_none(),
        "finishing a run clears the continue snapshot"
    );
    assert!(session.run.is_none(), "waking ends the run");

    // --- a second, shorter run that really ends in a catch ------------------
    session.handle_key(Keycode::Return); // summary -> title
    assert_eq!(session.mode, Mode::Title);
    session.start_run(SEED ^ 0xA5A5);
    assert_eq!(session.mode, Mode::Playing);
    let runs_before = session.booklet.runs;
    // Second Wind was consumed in the previous run? No: it is per-run, so the
    // first catch here revives. Catch twice to reach the lethal one.
    session.run.as_mut().expect("run").nerve = 1;
    session.invuln = 0.0;
    let mut lethal = false;
    for attempt in 0..4 {
        if session.mode != Mode::Playing {
            break;
        }
        session.run.as_mut().expect("run").nerve = 1;
        session.invuln = 0.0;
        session.aegis = 0.0;
        let position = player_position(&session);
        for _ in 0..240 {
            for (_entity, (transform, _enemy)) in session
                .world
                .query::<(&mut engine::ecs::Transform, &dreamscape2::session::Enemy)>()
                .iter()
            {
                transform.position = position;
            }
            session.update(DT, &Controls::default());
            if session.mode == Mode::Summary {
                break;
            }
        }
        if session.mode == Mode::Summary {
            lethal = true;
            assert!(attempt <= 1, "Second Wind should only save one catch");
            break;
        }
    }
    assert!(lethal, "the second run must end in a catch");
    let ending = session.summary.as_ref().expect("summary for the caught run");
    assert_eq!(ending.end, RunEnd::Caught);
    assert_eq!(session.booklet.runs, runs_before + 1);
    assert!(session.run.is_none());
    assert!(
        session.booklet.dust >= 200,
        "the purchase and the banked runs leave dust in the booklet"
    );
    assert_eq!(session.booklet.ascension, 3, "ascension persists in the booklet");

    // Everything the windowed build owns is still untouched and unbuilt.
    assert!(session.gfx.is_none());

    let _ = std::fs::remove_file(&booklet_path);
}
