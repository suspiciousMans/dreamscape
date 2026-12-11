# Dreamscape 2

A rebuild of Dreamscape on the Dust engine. You fall into dreams, collect lucidity shards, avoid or strike
the dream's inhabitants, and either wake up (keeping cards and dust) or go deeper. Every fifth depth is a
nightmare with a hunter.

## Open dreams
Dreams are small open worlds, sized by kind: a glimpse (one area), a dream (2x2 districts), a deep dream
(3x3) or an odyssey (4x3), around a beacon you can see from anywhere. In the bigger ones the shard is sealed
at the beacon until you find its pieces; memory caches roll random rewards; every dream has its own wish
(gather its pearls, umbrellas, lost shopping bags...); a fog-of-war map fills in as you look; quick pickups
build a lucid chain that multiplies dust; each dream ends with a rating. Several exits each lead to a named
next dream, so you choose where to fall. 55 dream types, six new mechanics (springs, ice, walkways, lanterns,
meteors, amber). Plan and research: `docs/OPEN_WORLD_PLAN.md`.

## Run
```
cargo run --release
```
Linux build deps: `libasound2-dev libudev-dev libgl1-mesa-dev libwayland-dev libxkbcommon-dev libdbus-1-dev`.

## Controls
WASD/arrows/stick move, Space/A jump (again in the air with Double Jump or Float), F/B strike,
Shift/E and X/Y abilities, F2 overhead camera, Esc pause, H look at your hands, P photo mode, 1-3 / arrows / Enter to pick, R reroll, X skip.

## Lucidity, postcards, journal
Lucidity replaces hearts: fear drains it (hits, nightmares, the dark), noticing raises it (notes, landmarks, H to look at
your hands). Above 80% you can jump once more in mid-air; at zero you wake up and the night is written in the morning
journal (kept in the save, leaf through it under MEMORIES > NIGHTS). P is photo mode: orbit, pick a look, Enter to keep a
postcard (a `Postcards` folder beside the save; in the browser it downloads). Reading a note first plays a short sepia
flashback through the place (Enter skips; reduced motion turns it off).
Debug env: `DREAMSCAPE_LUCID=0..1`, `DREAMSCAPE_HANDS=1`, `DREAMSCAPE_PHOTO=0..4`, `DREAMSCAPE_PHOTO_AT=frame`,
`DREAMSCAPE_PHOTO_SAVE=1`, `DREAMSCAPE_POSTCARDS=dir`, `DREAMSCAPE_SCREEN=journal` (`DREAMSCAPE_EARLY=1`),
`DREAMSCAPE_SCREEN=memories DREAMSCAPE_NIGHTS=1`.

## Features
55 dream themes in four sizes, 6 foe kinds, 9 dream mechanics, 12 twists, 8 abilities, 15 boons, 5 banes, combos,
nightmares with a boss, 11 ascension levels, daily dream, lucid store, 100-card booklet, codex,
24 achievements, settings, atomic saves with continue, procedural music and sound.

## Layout
`dream.rs` generation, `run.rs` run rules, `sim.rs` deterministic simulation, `bot.rs` autopilot used by tests,
`meta.rs` saves/cards/achievements, `flow.rs` screen state machine, `gfx/scene/ui/audio/main.rs` presentation.

## Testing
`cargo test` runs headless tests, including a bot that finishes every theme at several depths and a
nightmare, plus full-run flow and save round-trips. Visual checks under `xvfb-run` using
`DREAMSCAPE_SCREEN`, `DREAMSCAPE_THEME`, `DREAMSCAPE_DEPTH`, `DREAMSCAPE_SEED`, `DREAMSCAPE_NIGHTMARE`,
`DREAMSCAPE_SHOT=/path.png`, `DREAMSCAPE_SHOT_AT=frames`, `DREAMSCAPE_AUTOPILOT=1`, `DREAMSCAPE_MUTE=1`,
`DREAMSCAPE_SAVE=/path` (save file).

## Ported from the original
Twenty dream themes, twelve foe types, thirty abilities in five slots, the deck and hand scoring system, relics with pity-backed pulls, the lottery, tickets, daily fortune and streaks, the four-tab Lucid Store, pacts, forms, shareable `DS-XXXXX-XXXXX-XXXXX` dream codes, the lore (nine dreamers, notes found in dreams, a Memories screen), companions that ride along with a boon and a burden, and the ending. Twenty-five dreams in all: the original twenty, three of them seen in first person, plus five new ones (The Long Descent, The Tidal Atrium, Gale Terraces, The Hall of Doors, The Inverse Garden), with fourteen surface patterns and a per-dream texture warp, and sixteen twists including Upside Down and Echo.

## Not carried over yet
Co-op (skipped for now), Steam, the extra hard-mode rules (shard rules, tunnel vision, pressure, tactics), secret rooms and the moth shop, pack merge and fusion.

## Look per mood

Each dream mood borrows a render style from the engine (`src/mood.rs`): Uncanny is PSX (vertex snap, swimming
textures, fat texels), Playful is toon (cel bands, ink outline), Vast is lightmapped (half-lambert, Blinn, bloom),
nightmares are noir (greyscale, red kept, hard shadows, grain). Spirit and Trippy keep the game's own look. The
strength fades with the lore act (100/70/40/15%). Settings > DREAM LOOK: MOOD / OFF / PSX / TOON / NOIR / LIGHTMAP /
PIXEL. It is one `uStyle` uniform in the mesh shaders plus the composite grade, so no extra passes (web-cheap).
Debug: `DREAMSCAPE_STYLE=psx|toon|noir|lightmap|pixel|off`, `DREAMSCAPE_ACT=0..3`.
