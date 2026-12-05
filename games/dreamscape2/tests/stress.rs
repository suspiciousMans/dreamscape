//! A long, pseudo-random descent. The scripted test proves the named
//! milestones happen; this one hammers the same real update path with messy
//! input for tens of thousands of frames to find panics in the corners:
//! falling off a dream, twist timers, instability spawns, respawns, repeated
//! card screens, summary screens and store purchases.
//!
//! It is deterministic (fixed seeds, a local xorshift) so a failure is
//! reproducible.

use std::path::PathBuf;

use glam::Vec3;

use dreamscape2::booklet::{self, Booklet};
use dreamscape2::gen;
use dreamscape2::session::{Controls, Mode, Session};

use engine::sdl2::keyboard::Keycode;

const DT: f32 = 1.0 / 60.0;

fn booklet_path() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dreamscape2-{}-stress", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join("booklet.ron")
}

struct Xor(u64);

impl Xor {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick(&mut self, len: usize) -> usize {
        (self.next() as usize) % len.max(1)
    }
}

fn check(session: &Session, frame: u32) {
    assert!(session.time.is_finite(), "frame {frame}: clock went bad");
    assert!(
        session.camera_target.is_finite(),
        "frame {frame}: camera target went bad"
    );
    assert!(
        session.camera_view().is_finite(),
        "frame {frame}: view matrix went bad"
    );
    if let Some(player) = session.current_player_position() {
        assert!(
            player.is_finite() && player.length() < 10_000.0,
            "frame {frame}: dreamer escaped the world at {player:?}"
        );
    }
    if let Some(run) = session.run.as_ref() {
        assert!(run.depth >= 1, "frame {frame}: depth reset");
        assert!(
            run.shards <= 100_000,
            "frame {frame}: shard count ran away: {} at depth {} chain {} with {} cards",
            run.shards,
            run.depth,
            run.chain,
            run.cards.len()
        );
        assert!(
            run.nerve <= run.max_nerve_for(&session.booklet),
            "frame {frame}: {} nerve over the cap {}",
            run.nerve,
            run.max_nerve_for(&session.booklet)
        );
        assert!(run.instability.is_finite());
        assert!(run.dream_time.is_finite());
    }
    if let Some(dream) = session.dream.as_ref() {
        assert_eq!(
            dream.tiles.len(),
            dream.width * dream.height,
            "frame {frame}: the dream map is ragged"
        );
        assert!(!dream.shards.is_empty(), "frame {frame}: no lucidity in the dream");
    }
    assert!(
        session.world.len() > 1,
        "frame {frame}: the world emptied out"
    );
}

#[test]
fn a_long_random_descent_never_panics() {
    let path = booklet_path();
    let mut booklet = Booklet::default();
    booklet.dust = 5_000;
    booklet::save(&booklet, &path).expect("seed booklet");

    let mut session = Session::headless(path.clone());
    session.start_run(0xD15C_0DE5);
    let mut rng = Xor(0x9E37_79B9_7F4A_7C15);
    let mut transitions = 0u32;
    let mut nightmare_dreams = 0u32;
    let mut depth_seen = 1u32;
    let mut nightmare_depth_seen = 0u32;

    for frame in 0..40_000u32 {
        // Deal with whatever screen we are on, through the real key handlers.
        match session.mode {
            Mode::CardPick => {
                match rng.next() % 3 {
                    0 if !session.run.as_ref().map(|r| r.reroll_used).unwrap_or(true) => {
                        session.handle_key(Keycode::R);
                    }
                    1 => {
                        session.handle_key(Keycode::S);
                    }
                    _ => {
                        session.handle_key(match rng.pick(3) {
                            0 => Keycode::Num1,
                            1 => Keycode::Num2,
                            _ => Keycode::Num3,
                        });
                    }
                }
            }
            Mode::Summary => {
                session.handle_key(Keycode::Return);
                if session.mode == Mode::Title && session.booklet.dust > 300 {
                    session.handle_key(Keycode::Return);
                }
            }
            Mode::Store | Mode::Codex => {
                session.handle_key(Keycode::Escape);
            }
            Mode::Title => {
                if session.booklet.dust > 600 {
                    let perk = ["second_wind", "long_stride", "deep_pockets", "quick_hands"]
                        [rng.pick(4)];
                    let _ = session.buy_perk(perk);
                }
                session.handle_key(Keycode::Return);
            }
            Mode::Playing => {
                if session.paused {
                    session.handle_key(Keycode::P);
                    continue;
                }
                // Occasionally fall off the edge on purpose: respawn, pit and
                // last-safe-spot logic all live on this path.
                if rng.chance(1) {
                    let (width, height) = {
                        let dream = session.dream.as_ref().expect("dream");
                        (dream.width, dream.height)
                    };
                    let x = rng.pick(width);
                    let z = rng.pick(height);
                    if let Some(from) = session.current_player_position() {
                        session.teleport_player(from, gen::tile_center(x, z) + Vec3::Y * 0.9);
                    }
                }
                // Occasionally take a door or a sigil so 40k frames actually
                // descend instead of walking one maze forever. Every hop goes
                // through the real teleport + update path, so portal, sigil and
                // wake rules still decide what happens.
                let roll = rng.next() % 1000;
                let target = {
                    let dream = session.dream.as_ref().expect("dream");
                    match roll {
                        0..=49 => Some(dream.portal),
                        50..=79 => Some(dream.wake),
                        80..=149 if !dream.sigils.is_empty() => {
                            Some(dream.sigils[rng.pick(dream.sigils.len())])
                        }
                        150..=229 => Some(dream.shards[rng.pick(dream.shards.len())]),
                        _ => None,
                    }
                };
                if let Some(tile) = target {
                    if let Some(from) = session.current_player_position() {
                        session.teleport_player(from, gen::tile_center(tile.0, tile.1) + Vec3::Y * 0.8);
                    }
                }
                let controls = Controls {
                    forward: rng.chance(55),
                    back: rng.chance(15),
                    left: rng.chance(15),
                    right: rng.chance(15),
                    jump: rng.chance(8),
                    strike: rng.chance(6),
                    ability: [rng.chance(3), rng.chance(2)],
                    turn_left: rng.chance(8),
                    turn_right: rng.chance(8),
                };
                session.update(DT, &controls);
            }
        }

        // Count portals and nightmares from the state the frame actually left
        // behind, not from an assumption about where the dreamer walked.
        if let Some(run) = session.run.as_ref() {
            if run.depth > depth_seen {
                transitions += run.depth - depth_seen;
                depth_seen = run.depth;
            } else if run.depth < depth_seen {
                // A fresh run starts back at dream one.
                depth_seen = run.depth;
            }
        }
        if let Some(dream) = session.dream.as_ref() {
            if !dream.sigils.is_empty() && dream.depth != nightmare_depth_seen {
                nightmare_dreams += 1;
                nightmare_depth_seen = dream.depth;
            }
        }
        if frame % 250 == 0 {
            check(&session, frame);
        }
        if frame % 500 == 0 {
            // CardPick is the only screen that requires a run; the title,
            // store, codex and summary are all reachable without one.
            if session.mode == Mode::CardPick {
                assert!(
                    session.run.is_some(),
                    "frame {frame}: a card screen with no run"
                );
            }
        }
    }

    check(&session, 40_000);
    assert!(
        transitions >= 10,
        "40k frames of play should cross ten dreams, not {transitions}"
    );
    assert!(
        nightmare_dreams >= 1,
        "the random descent should have met a nightmare"
    );
    println!(
        "random descent finished: 40000 frames, {transitions} portals, \
         {nightmare_dreams} nightmares, depth {}",
        session.run.as_ref().map(|run| run.depth).unwrap_or(0)
    );
    let _ = std::fs::remove_file(&path);
}
