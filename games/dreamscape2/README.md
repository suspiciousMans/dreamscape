# Dreamscape: Reforged

A ground-up rebuild of Dreamscape on the newest parts of the Jame engine,
living beside the original so both can be run and compared:

```bash
cargo run -p dreamscape2     # from the repo root
cargo test -p dreamscape2    # 63 unit + 2 headless integration tests
```

Requires OpenGL 3.3, like every game on this engine.

## The same dream, rebuilt

The concepts survive: endless procedurally generated dreams, lucidity shards,
a white wake door you can refuse, a cyan way deeper, three-card picks after
every dream, rarity and curses, two ability slots, nerve, dream dust, a
multi-run store, nightmares every fifth dream, dream twists, tunnel vision,
a melting transition between dreams, a PS2-era look and a run summary.

Everything was re-derived rather than ported:

- **Dreams are a tile grid first.** `gen::Dream` is the level, and each one
  also yields an `engine::tilemap::Tilemap`; floors and walls are merged into
  maximal rectangles before becoming colliders, so physics sees dozens of
  boxes instead of thousands of tiles. Six atmospheric layouts (Mycelium
  Grove, The Tunnel, Fractal Cathedral, The Lattice, Sleeping Garden, Library
  of Rain) plus the Nightmare arena, each with its own generator, palette,
  fog, sky and shader strangeness.
- **Cards are data, not code.** 22 cards across four suits and three
  rarities, five of them cursed. Totals are one pure function
  (`cards::aggregate`), so a run's numbers cannot drift from its cards.
- **The interface is egui**, not a bespoke pixel UI: title, card picks, HUD
  with drawn nerve and pressure bars, pause menu, store, codex and summary.
- **The deck is finite.** A run is only ever offered cards it does not own;
  once all 22 are taken the dreams stop offering a pick, so no card's numbers
  can stack without limit.

## What's new on top

- **Resonance.** Cards carry a suit (Fathom, Ember, Hush, Bloom). Two cards of
  a suit unlock its first boon, four unlock the second — so a themed build is
  a real strategy, not a colour. Cursed cards count toward resonance.
- **Dream pressure.** Every dream builds instability while you linger. It
  raises enemy speed, then smears the screen with grain and trails. Sitting
  still is now a decision.
- **Announced twists.** Deeper dreams arrive changed — WEIGHTLESS, FLOODED,
  BLACKOUT, SWARMING, HURRIED, GILDED, STUTTERING — and the rule is shown in
  the HUD before you commit.
- **Lucid chains.** Shards collected in quick succession stack a chain that
  pays into the final dust total and shows up in the summary.
- **Ascension with teeth.** The title-screen ascension dial now actually
  changes the run: faster enemies, more dust.
- **Today's dream.** One seed per calendar day, the same for everyone.
- **Continue.** A run is snapshotted from `(seed, depth, cards, counters)` and
  regenerated on resume, so the save is a small readable RON file.

## Controls

| Input | Action |
|---|---|
| WASD | move (camera-relative) |
| Space | jump |
| F | strike the nearest thing in front of you |
| E / Q | ability slots 1 and 2 (taught by cards) |
| Left / Right arrows | turn the camera |
| Enter | at the wake door: wake up (only when you have the lucidity for it) |
| P / Esc | pause; from the title, Esc quits |
| 1 / 2 / 3, R, S | on a card pick: take, reroll (once a run), skip for dust |
| F2 | cycle the saved shader look (liminal / wobble / clean) |
| Enter / C / S / X / T | title: new run, continue, store, codex, today's dream |

## Engine features this build leans on

- `engine::tilemap` for the dream data model (`gen::Dream::tilemap`)
- `engine::material::Material` as per-object surface data (`Unlit` marks
  anything that should stay readable in the dark)
- `Renderer::{set_overlay, set_trails}` for vignette + grain and the
  STUTTERING smear, both driven by live game state
- `engine::screen_effect` and `engine::camera` shake for hits
- `Renderer::draw_particles` for shard bursts, deaths and ability trails
- `engine::profile` shader profiles, written to `profiles/` on first run
- `engine::ui::EguiState` and `engine::shader::ShaderVariantCache`

## Proven headlessly, and what still needs a GPU

`Session::update` is the one per-frame path the game runs. `Session` owns the
rules, the physics step, enemy steering, pickups, doors, cards, the store,
save/continue, audio cues and the egui screens; `main.rs` owns only the SDL
window, the GPU meshes/textures/renderer and the egui frame. Because of that
split the game can be driven by `Session::headless(...)`, which has no `Gfx`,
and two integration harnesses do exactly that with the same `update` the
window calls:

- `tests/descent.rs` drives one continuous descent through twelve dreams:
  held movement, jumps, strikes and dashes, pause/resume, shard pickups, a
  nightmare whose portal refuses until three sigils are taken, a reroll, a
  skip-for-dust, a pick that unlocks a resonance tier, a mid-run
  save → reload → continue round trip, a Lucid Store purchase, ascension
  changing the payout, a caught dreamer saved by Second Wind (nerve lost, run
  alive), the wake door taken with Enter, then a second run that ends in a
  real catch. Depth, dust, nerve, abilities, cards, codex and booklet counters
  are asserted at each stage.
- `tests/stress.rs` plays 40,000 seeded random frames (about eleven minutes),
  crossing 1,135 portals and 227 nightmares: void falls and respawns, twists,
  instability spawns, repeated store purchases, card screens, summary screens
  and fresh runs, checking every 250 frames for panics, non-finite state and
  broken invariants.

**Proven headlessly:** the update loop, physics and collision resolution,
player/enemy movement and respawns, shard and sigil pickups, portal and wake
rules, nightmare gating, cards, reroll, skip, store purchases, ascension,
death with Second Wind, waking, save/load/continue, the summary and booklet
accounting, the finite deck, and the follow-camera maths
(`Session::camera_view`).

**Still needs an OpenGL 3.3 machine:** the rendered image itself (geometry,
shaders, lighting, fog, particle bursts, trails, vignette/grain overlay), egui
layout and legibility, input feel and frame pacing, and audio. None of that
can be observed in a headless sandbox; run `cargo run -p dreamscape2` on a GPU
machine to see it.

## Layout

```
games/dreamscape2/
  src/lib.rs       the crate's modules
  src/gen.rs       dream generation, themes, palettes, rectangle merge
  src/cards.rs     card table, offers, totals, resonance
  src/run.rs       run state, nerve, twists, payout, snapshots
  src/booklet.rs   meta progression, perks, save/load
  src/rng.rs       deterministic SplitMix64
  src/session.rs   Session: world, rules, per-frame update, egui UI, Gfx
  src/main.rs      window: SDL + egui loop, GPU resources, render_scene
  tests/descent.rs scripted headless descent
  tests/stress.rs  randomized headless descent
  assets/shaders/  the mesh + post shaders
  profiles/        shader looks (generated on first run)
```

The original `games/dreamscape` is untouched — this is a sibling crate, so the
two versions can be run side by side.
