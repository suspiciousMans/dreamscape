//! Procedural dreams: themes, layouts, validation and names.
//!
//! Everything here is pure data and geometry (no GL), so every dream can be
//! generated and walked in tests.

use crate::rng::Rng;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// World size of one grid cell.
pub const CELL: f32 = 2.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Cell {
    Void,
    Floor,
    Wall,
}

pub type Pos = (usize, usize);

#[derive(Clone, Debug)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
}

impl Grid {
    pub fn new(w: usize, h: usize, fill: Cell) -> Self {
        Grid { w, h, cells: vec![fill; w * h] }
    }
    pub fn idx(&self, x: usize, z: usize) -> usize {
        z * self.w + x
    }
    pub fn at(&self, x: i32, z: i32) -> Cell {
        if x < 0 || z < 0 || x >= self.w as i32 || z >= self.h as i32 {
            Cell::Void
        } else {
            self.cells[z as usize * self.w + x as usize]
        }
    }
    pub fn set(&mut self, x: usize, z: usize, c: Cell) {
        let i = self.idx(x, z);
        self.cells[i] = c;
    }
    pub fn floor(&self, x: i32, z: i32) -> bool {
        self.at(x, z) == Cell::Floor
    }
    /// Distances from `from` over floor, where a single void cell can be jumped.
    pub fn dists(&self, from: Pos) -> Vec<i32> {
        let mut d = vec![-1; self.w * self.h];
        let mut q = VecDeque::new();
        d[self.idx(from.0, from.1)] = 0;
        q.push_back(from);
        while let Some((x, z)) = q.pop_front() {
            let cur = d[self.idx(x, z)];
            for (dx, dz) in DIRS {
                let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                let mut step = None;
                match self.at(nx, nz) {
                    Cell::Floor => step = Some((nx, nz, 1)),
                    Cell::Void => {
                        if self.at(nx + dx, nz + dz) == Cell::Floor {
                            step = Some((nx + dx, nz + dz, 2));
                        }
                    }
                    Cell::Wall => {}
                }
                if let Some((sx, sz, c)) = step {
                    let i = self.idx(sx as usize, sz as usize);
                    if d[i] < 0 {
                        d[i] = cur + c;
                        q.push_back((sx as usize, sz as usize));
                    }
                }
            }
        }
        d
    }
    /// A shortest walk (cells) from `a` to `b`, using the same moves as `dists`.
    pub fn path(&self, a: Pos, b: Pos) -> Option<Vec<Pos>> {
        let d = self.dists(b);
        if d[self.idx(a.0, a.1)] < 0 {
            return None;
        }
        let mut out = vec![a];
        let mut cur = a;
        while cur != b {
            let here = d[self.idx(cur.0, cur.1)];
            let mut best = None;
            for (dx, dz) in DIRS {
                let (nx, nz) = (cur.0 as i32 + dx, cur.1 as i32 + dz);
                for k in [1, 2] {
                    let (tx, tz) = (cur.0 as i32 + dx * k, cur.1 as i32 + dz * k);
                    if k == 2 && self.at(nx, nz) != Cell::Void {
                        continue;
                    }
                    if self.at(tx, tz) != Cell::Floor {
                        continue;
                    }
                    let dd = d[self.idx(tx as usize, tz as usize)];
                    if dd >= 0 && dd < here && best.map_or(true, |(_, _, bd)| dd < bd) {
                        best = Some((tx as usize, tz as usize, dd));
                    }
                }
            }
            let (x, z, _) = best?;
            cur = (x, z);
            out.push(cur);
        }
        Some(out)
    }
}

pub const DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

// ---------------------------------------------------------------- themes

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Theme {
    Lobby,
    LiminalOffice,
    VoidPlatforms,
    Garden,
    CursedForest,
    DrownedLibrary,
    MirrorHall,
    MyceliumGrove,
    TheTunnel,
    FractalCathedral,
    Elfworks,
    MeltingClockworks,
    JellyfishSky,
    WhiteDissolve,
    NightmareFactory,
    SkyStairs,
    AfterimageFields,
    SynesthesiaHall,
    WatchingWallpaper,
    Awakening,
    TheLongDescent,
    TidalAtrium,
    GaleTerraces,
    HallOfDoors,
    InverseGarden,
}

pub const ALL_THEMES: [Theme; 25] = [
    Theme::Lobby,
    Theme::LiminalOffice,
    Theme::VoidPlatforms,
    Theme::Garden,
    Theme::CursedForest,
    Theme::DrownedLibrary,
    Theme::MirrorHall,
    Theme::MyceliumGrove,
    Theme::TheTunnel,
    Theme::FractalCathedral,
    Theme::Elfworks,
    Theme::MeltingClockworks,
    Theme::JellyfishSky,
    Theme::WhiteDissolve,
    Theme::NightmareFactory,
    Theme::SkyStairs,
    Theme::AfterimageFields,
    Theme::SynesthesiaHall,
    Theme::WatchingWallpaper,
    Theme::Awakening,
    Theme::TheLongDescent,
    Theme::TidalAtrium,
    Theme::GaleTerraces,
    Theme::HallOfDoors,
    Theme::InverseGarden,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutKind {
    Hall,
    Maze,
    Platforms,
    Scatter,
    Corridor,
    Rings,
    Network,
    Mirrored,
    /// A square spiral winding in to the middle.
    Spiral,
    /// Switchback ledges over a void, joined by narrow bridges.
    Terraces,
    /// Rooms inside rooms, joined by doorways.
    Rooms,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FoeKind {
    Pacer,
    Stalker,
    Mimic,
    Sentry,
    Drifter,
    Jester,
    Tooth,
    Weeper,
    Lullaby,
    Moths,
    Mask,
    Leech,
}

pub const ALL_FOES: [FoeKind; 12] = [
    FoeKind::Pacer,
    FoeKind::Stalker,
    FoeKind::Mimic,
    FoeKind::Sentry,
    FoeKind::Drifter,
    FoeKind::Jester,
    FoeKind::Tooth,
    FoeKind::Weeper,
    FoeKind::Lullaby,
    FoeKind::Moths,
    FoeKind::Mask,
    FoeKind::Leech,
];

impl FoeKind {
    /// The first depth this foe can turn up on its own.
    pub fn min_depth(self) -> u32 {
        match self {
            FoeKind::Tooth => 2,
            FoeKind::Weeper => 3,
            FoeKind::Lullaby => 5,
            FoeKind::Moths => 6,
            FoeKind::Mask => 7,
            FoeKind::Leech => 8,
            _ => 0,
        }
    }
    pub fn is_extra(self) -> bool {
        self.min_depth() > 0
    }

    pub fn name(self) -> &'static str {
        match self {
            FoeKind::Pacer => "PACER",
            FoeKind::Stalker => "STALKER",
            FoeKind::Mimic => "MIMIC",
            FoeKind::Sentry => "SENTRY",
            FoeKind::Drifter => "DRIFTER",
            FoeKind::Jester => "JESTER",
            FoeKind::Tooth => "TOOTH",
            FoeKind::Weeper => "WEEPER",
            FoeKind::Lullaby => "LULLABY",
            FoeKind::Moths => "MOTHS",
            FoeKind::Mask => "MASK",
            FoeKind::Leech => "LEECH",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            FoeKind::Pacer => "Walks the same line forever. Time it, or go around.",
            FoeKind::Stalker => "Only moves while you are not looking at it.",
            FoeKind::Mimic => "Walks your own footsteps, three seconds behind.",
            FoeKind::Sentry => "Sweeps a beam. Being seen wakes the pacers.",
            FoeKind::Drifter => "Swings across the gaps you have to jump.",
            FoeKind::Jester => "Harmless. Its touch throws you somewhere else.",
            FoeKind::Tooth => "A fast, short lunge out of the dark. Watch it wind up.",
            FoeKind::Weeper => "Keeps its distance and spits slow tears.",
            FoeKind::Lullaby => "Slow, big, armoured in front. Its song rings the floor.",
            FoeKind::Moths => "Four pale flyers ring you and dive one at a time.",
            FoeKind::Mask => "A shield on its face. Strike it from behind, or after it slams.",
            FoeKind::Leech => "Latches on and drains your nerve. Jump to shake it off.",
        }
    }
    pub fn hp(self) -> i32 {
        match self {
            FoeKind::Pacer => 2,
            FoeKind::Stalker => 2,
            FoeKind::Mimic => 3,
            FoeKind::Sentry => 3,
            FoeKind::Drifter => 2,
            FoeKind::Jester => 1,
            FoeKind::Tooth => 2,
            FoeKind::Weeper => 2,
            FoeKind::Lullaby => 6,
            FoeKind::Moths => 1,
            FoeKind::Mask => 3,
            FoeKind::Leech => 2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feature {
    None,
    /// Glowing veins along the way; you run faster on them.
    Veins,
    /// Gates across the corridor open and close in a travelling wave.
    Gates,
    /// Floor tiles sink and rise.
    Sinking,
    /// Platforms crumble a moment after you step on them.
    Crumble,
    /// Every 20 s the dream resets; only what you collected stays.
    Loop,
    /// Purple fog patches slow you down.
    Fog,
    /// Ghosts of you trail behind as you move (Afterimage Fields).
    Echoes,
    /// Eyes set in the walls turn to look at the shard.
    Watchers,
    /// The floor dissolves behind you while you move.
    Dissolve,
    /// Low gravity, always.
    Drift,
    /// A tide sweeps across the dream and slows everything in it.
    Tide,
    /// Gusts shove you sideways, toward the edge.
    Gale,
    /// Glowing pads carry you to their twin.
    Warp,
    /// The whole picture hangs upside down.
    Upside,
    /// The floor pulses on the beat; hazard on the downbeat.
    Beat,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prop {
    Pillar,
    Orb,
    Spire,
    Crystal,
    Mushroom,
    Doorway,
    Clock,
    Book,
    Hoop,
    Desk,
    Partition,
    Tree,
    Hedge,
    Machine,
    Pipe,
    Bench,
    Lamp,
    Bookshelf,
    CloudPuff,
    Moon,
    FloatingStairs,
    RingGate,
}

#[derive(Clone, Copy, Debug)]
pub struct Mood {
    /// Breathing walls (0..1).
    pub breathe: f32,
    /// Emissive glow (0..1).
    pub glow: f32,
    /// Beat pulse per minute (0 = none).
    pub bpm: f32,
    /// Motion trails (0..0.9).
    pub trails: f32,
}

pub struct Spec {
    pub name: &'static str,
    pub blurb: &'static str,
    pub layout: LayoutKind,
    pub floor: [f32; 3],
    pub wall: [f32; 3],
    pub accent: [f32; 3],
    pub fog: [f32; 3],
    pub sky_top: [f32; 3],
    /// Texture pattern id understood by the mesh shader.
    pub pattern: i32,
    pub props: [Prop; 2],
    pub mood: Mood,
    pub foes: &'static [FoeKind],
    pub feature: Feature,
    pub nouns: &'static [&'static str],
    pub next: &'static [(Theme, u32)],
    /// Music: root note (Hz) and scale steps (semitones).
    pub root: f32,
    pub scale: &'static [i32],
    /// Is there a void under the floor (floating islands)?
    pub sky: bool,
}

const MAJ: &[i32] = &[0, 2, 4, 7, 9];
const MIN: &[i32] = &[0, 3, 5, 7, 10];
const ODD: &[i32] = &[0, 1, 5, 6, 10];
const WHOLE: &[i32] = &[0, 2, 4, 6, 8, 10];

const fn mood(breathe: f32, glow: f32, bpm: f32, trails: f32) -> Mood {
    Mood { breathe, glow, bpm, trails }
}

impl Theme {
    pub fn spec(self) -> Spec {
        use FoeKind::*;
        use LayoutKind as L;
        use Theme::*;
        match self {
            Lobby => Spec {
                name: "The Lobby",
                blurb: "Carpet, fluorescent hum, a reception desk with nobody behind it.",
                layout: L::Hall,
                floor: [0.55, 0.50, 0.62], wall: [0.72, 0.68, 0.80], accent: [1.0, 0.85, 0.5],
                fog: [0.62, 0.62, 0.82], sky_top: [0.3, 0.35, 0.6], pattern: 1,
                props: [Prop::Desk, Prop::Lamp], mood: mood(0.0, 0.2, 0.0, 0.0),
                foes: &[Pacer, Jester], feature: Feature::None,
                nouns: &["LOBBY", "RECEPTION", "ELEVATOR", "CARPET", "WAITING ROOM", "DESK", "LIFT", "HALLWAY"],
                next: &[(LiminalOffice, 3), (Garden, 3), (VoidPlatforms, 2), (MirrorHall, 2)],
                root: 196.0, scale: MAJ, sky: false,
            },
            LiminalOffice => Spec {
                name: "Liminal Office",
                blurb: "Cubicle maze under a ceiling that is not there.",
                layout: L::Maze,
                floor: [0.50, 0.55, 0.40], wall: [0.78, 0.76, 0.58], accent: [0.9, 1.0, 0.6],
                fog: [0.58, 0.60, 0.40], sky_top: [0.45, 0.48, 0.3], pattern: 2,
                props: [Prop::Partition, Prop::Desk], mood: mood(0.0, 0.1, 0.0, 0.0),
                foes: &[Stalker, Sentry], feature: Feature::None,
                nouns: &["OFFICE", "CUBICLE", "PRINTER", "STAIRWELL", "MEETING", "FILING CABINET", "BREAK ROOM", "SPREADSHEET"],
                next: &[(NightmareFactory, 1), (DrownedLibrary, 3), (Lobby, 2)],
                root: 174.6, scale: MIN, sky: false,
            },
            VoidPlatforms => Spec {
                name: "Void Platforms",
                blurb: "Islands of floor over nothing. The gaps are exactly jumpable.",
                layout: L::Platforms,
                floor: [0.40, 0.45, 0.75], wall: [0.5, 0.5, 0.8], accent: [0.6, 1.0, 1.0],
                fog: [0.12, 0.10, 0.28], sky_top: [0.05, 0.04, 0.15], pattern: 3,
                props: [Prop::Moon, Prop::Crystal], mood: mood(0.0, 0.5, 0.0, 0.1),
                foes: &[Drifter, Jester], feature: Feature::Crumble,
                nouns: &["VOID", "ISLAND", "STEPPING STONE", "EDGE", "CHASM", "LEDGE", "ABYSS", "PLATFORM"],
                next: &[(SkyStairs, 2), (JellyfishSky, 3), (Garden, 2), (MyceliumGrove, 2), (Lobby, 2)],
                root: 130.8, scale: WHOLE, sky: true,
            },
            Garden => Spec {
                name: "The Garden",
                blurb: "Hedges that rearranged themselves while you blinked.",
                layout: L::Scatter,
                floor: [0.30, 0.58, 0.35], wall: [0.16, 0.40, 0.24], accent: [1.0, 0.6, 0.8],
                fog: [0.40, 0.66, 0.52], sky_top: [0.3, 0.55, 0.65], pattern: 4,
                props: [Prop::Hedge, Prop::Bench], mood: mood(0.15, 0.2, 0.0, 0.0),
                foes: &[Pacer, Stalker], feature: Feature::Fog,
                nouns: &["GARDEN", "HEDGE", "FOUNTAIN", "ROSE", "TRELLIS", "POND", "ORCHARD", "GAZEBO"],
                next: &[(AfterimageFields, 2), (CursedForest, 3), (MyceliumGrove, 3), (Lobby, 1), (Elfworks, 1)],
                root: 220.0, scale: MAJ, sky: false,
            },
            CursedForest => Spec {
                name: "Cursed Forest",
                blurb: "Trees lean in to listen. Purple fog pools between the roots.",
                layout: L::Scatter,
                floor: [0.20, 0.26, 0.20], wall: [0.10, 0.14, 0.12], accent: [0.8, 0.4, 1.0],
                fog: [0.20, 0.10, 0.28], sky_top: [0.08, 0.04, 0.14], pattern: 5,
                props: [Prop::Tree, Prop::Spire], mood: mood(0.25, 0.3, 0.0, 0.0),
                foes: &[Stalker, Mimic, Pacer], feature: Feature::Fog,
                nouns: &["FOREST", "ROOT", "HOLLOW", "THICKET", "CLEARING", "OAK", "LANTERN", "TRAIL"],
                next: &[(DrownedLibrary, 3), (MyceliumGrove, 3), (Garden, 2)],
                root: 146.8, scale: MIN, sky: false,
            },
            DrownedLibrary => Spec {
                name: "Drowned Library",
                blurb: "Shelves to the ceiling, water to the knee, a page turning somewhere.",
                layout: L::Maze,
                floor: [0.25, 0.40, 0.45], wall: [0.35, 0.28, 0.22], accent: [1.0, 0.85, 0.4],
                fog: [0.12, 0.25, 0.30], sky_top: [0.06, 0.12, 0.18], pattern: 6,
                props: [Prop::Bookshelf, Prop::Book], mood: mood(0.1, 0.2, 0.0, 0.1),
                foes: &[Stalker, Sentry, Mimic], feature: Feature::Fog,
                nouns: &["LIBRARY", "SHELF", "CATALOGUE", "ARCHIVE", "READING ROOM", "MARGIN", "LEDGER", "INDEX"],
                next: &[(MeltingClockworks, 3), (LiminalOffice, 2), (MirrorHall, 2), (FractalCathedral, 2)],
                root: 164.8, scale: MIN, sky: false,
            },
            MirrorHall => Spec {
                name: "Mirror Hall",
                blurb: "The left half of the room is a rumour about the right.",
                layout: L::Mirrored,
                floor: [0.70, 0.75, 0.85], wall: [0.85, 0.9, 1.0], accent: [0.5, 0.9, 1.0],
                fog: [0.55, 0.62, 0.78], sky_top: [0.45, 0.55, 0.75], pattern: 7,
                props: [Prop::Pillar, Prop::Crystal], mood: mood(0.0, 0.35, 0.0, 0.2),
                foes: &[Mimic, Pacer], feature: Feature::None,
                nouns: &["MIRROR", "REFLECTION", "GLASS", "TWIN", "HALL OF MIRRORS", "SILVER", "FRAME", "ECHO"],
                next: &[(WatchingWallpaper, 2), (FractalCathedral, 3), (Lobby, 2), (Elfworks, 2)],
                root: 261.6, scale: MAJ, sky: false,
            },
            MyceliumGrove => Spec {
                name: "Mycelium Grove",
                blurb: "Clearings over the void, joined by root bridges. The veins know the way.",
                layout: L::Network,
                floor: [0.14, 0.16, 0.20], wall: [0.2, 0.3, 0.3], accent: [0.3, 1.0, 0.7],
                fog: [0.04, 0.10, 0.12], sky_top: [0.02, 0.06, 0.08], pattern: 8,
                props: [Prop::Mushroom, Prop::Orb], mood: mood(0.3, 0.8, 0.0, 0.0),
                foes: &[Stalker, Jester], feature: Feature::Veins,
                nouns: &["GROVE", "SPORE", "MYCELIUM", "TOADSTOOL", "VEIN", "COLONY", "BLOOM", "ROOT BRIDGE"],
                next: &[(TheTunnel, 3), (JellyfishSky, 2), (Elfworks, 2), (VoidPlatforms, 2)],
                root: 110.0, scale: WHOLE, sky: true,
            },
            TheTunnel => Spec {
                name: "The Tunnel",
                blurb: "One long corridor toward a white light. Gates breathe across it.",
                layout: L::Corridor,
                floor: [0.20, 0.18, 0.30], wall: [0.35, 0.28, 0.55], accent: [1.0, 1.0, 1.0],
                fog: [0.06, 0.04, 0.12], sky_top: [0.02, 0.02, 0.06], pattern: 9,
                props: [Prop::Hoop, Prop::Orb], mood: mood(0.5, 0.6, 0.0, 0.3),
                foes: &[Pacer, Sentry], feature: Feature::Gates,
                nouns: &["TUNNEL", "LIGHT", "CORRIDOR", "MEMBRANE", "THROAT", "APERTURE", "BIRTH", "RING"],
                next: &[(FractalCathedral, 3), (MeltingClockworks, 1)],
                root: 98.0, scale: ODD, sky: false,
            },
            FractalCathedral => Spec {
                name: "Fractal Cathedral",
                blurb: "A room that holds a smaller copy of itself, which holds a smaller copy.",
                layout: L::Rings,
                floor: [0.60, 0.40, 0.70], wall: [0.85, 0.55, 0.40], accent: [1.0, 0.9, 0.4],
                fog: [0.30, 0.18, 0.40], sky_top: [0.2, 0.1, 0.35], pattern: 10,
                props: [Prop::RingGate, Prop::Pillar], mood: mood(0.1, 0.5, 60.0, 0.0),
                foes: &[Sentry, Pacer], feature: Feature::None,
                nouns: &["CATHEDRAL", "NAVE", "MANDALA", "WINDOW", "ALTAR", "SPIRAL", "FRACTAL", "VAULT"],
                next: &[(Elfworks, 3), (MeltingClockworks, 2), (MirrorHall, 2)],
                root: 130.8, scale: MAJ, sky: false,
            },
            Elfworks => Spec {
                name: "Elfworks",
                blurb: "A jewelled toy workshop full of jesters. The floor tiles are not decided.",
                layout: L::Hall,
                floor: [0.20, 0.70, 0.55], wall: [0.85, 0.25, 0.55], accent: [1.0, 0.85, 0.2],
                fog: [0.20, 0.35, 0.45], sky_top: [0.25, 0.1, 0.45], pattern: 11,
                props: [Prop::Lamp, Prop::Machine], mood: mood(0.2, 0.7, 110.0, 0.1),
                foes: &[Jester, Pacer, Mimic], feature: Feature::Sinking,
                nouns: &["WORKSHOP", "JESTER", "TOY", "GEAR", "JEWEL", "BAUBLE", "AUTOMATON", "CARNIVAL"],
                next: &[(SynesthesiaHall, 2), (MeltingClockworks, 3), (VoidPlatforms, 2), (JellyfishSky, 2)],
                root: 233.1, scale: MAJ, sky: false,
            },
            MeltingClockworks => Spec {
                name: "Melting Clockworks",
                blurb: "Every twenty seconds the dream forgets where you were. Only what you hold stays.",
                layout: L::Maze,
                floor: [0.60, 0.45, 0.20], wall: [0.75, 0.55, 0.25], accent: [1.0, 0.8, 0.3],
                fog: [0.38, 0.26, 0.10], sky_top: [0.25, 0.15, 0.05], pattern: 12,
                props: [Prop::Clock, Prop::Hoop], mood: mood(0.4, 0.3, 72.0, 0.2),
                foes: &[Stalker, Sentry], feature: Feature::Loop,
                nouns: &["CLOCK", "PENDULUM", "HOUR", "GEARWORK", "TICK", "MINUTE", "SUNDIAL", "ALARM"],
                next: &[(SynesthesiaHall, 1), (JellyfishSky, 3), (Lobby, 2)],
                root: 123.5, scale: ODD, sky: false,
            },
            JellyfishSky => Spec {
                name: "Jellyfish Sky",
                blurb: "Low gravity and a deep blue sea overhead. Things with tendrils drift through.",
                layout: L::Platforms,
                floor: [0.20, 0.50, 0.80], wall: [0.3, 0.6, 0.9], accent: [0.9, 0.5, 1.0],
                fog: [0.04, 0.12, 0.30], sky_top: [0.02, 0.06, 0.2], pattern: 3,
                props: [Prop::CloudPuff, Prop::Hoop], mood: mood(0.2, 0.7, 0.0, 0.25),
                foes: &[Drifter, Jester], feature: Feature::Drift,
                nouns: &["JELLYFISH", "TIDE", "BLOOM", "CURRENT", "LANTERN", "DRIFT", "REEF", "SWELL"],
                next: &[(VoidPlatforms, 2), (TheTunnel, 2), (Garden, 2)],
                root: 146.8, scale: WHOLE, sky: true,
            },
            WhiteDissolve => Spec {
                name: "White Dissolve",
                blurb: "Almost nothing. The floor forgets you as you leave it.",
                layout: L::Hall,
                floor: [0.95, 0.95, 1.0], wall: [1.0, 1.0, 1.0], accent: [0.8, 0.9, 1.0],
                fog: [0.95, 0.95, 1.0], sky_top: [1.0, 1.0, 1.0], pattern: 0,
                props: [Prop::Orb, Prop::Orb], mood: mood(0.2, 1.0, 0.0, 0.5),
                foes: &[Jester], feature: Feature::Dissolve,
                nouns: &["NOTHING", "WHITE", "BLANK", "PAGE", "SILENCE", "HORIZON", "SNOW", "WAKING"],
                next: &[(Lobby, 1)],
                root: 261.6, scale: MAJ, sky: true,
            },
            NightmareFactory => Spec {
                name: "Nightmare Factory",
                blurb: "Pipes, presses and a shift that never ends. Something is being made.",
                layout: L::Maze,
                floor: [0.30, 0.25, 0.22], wall: [0.47, 0.24, 0.16], accent: [1.0, 0.47, 0.0],
                fog: [0.20, 0.08, 0.08], sky_top: [0.12, 0.04, 0.04], pattern: 3,
                props: [Prop::Machine, Prop::Pipe], mood: mood(0.1, 0.1, 96.0, 0.0),
                foes: &[Sentry, Sentry, Mimic, Stalker], feature: Feature::None,
                nouns: &["FACTORY", "ASSEMBLY LINE", "PRESS", "FURNACE", "BOILER", "CONVEYOR", "SHIFT", "RIVET"],
                next: &[(VoidPlatforms, 1), (LiminalOffice, 2), (Garden, 1), (CursedForest, 1), (DrownedLibrary, 1), (Elfworks, 1)],
                root: 110.0, scale: ODD, sky: false,
            },
            SkyStairs => Spec {
                name: "Sky Stairs",
                blurb: "Staircases of cloud climb in a spiral to nowhere in particular.",
                layout: L::Platforms,
                floor: [0.90, 0.92, 1.0], wall: [0.78, 0.82, 0.94], accent: [1.0, 0.78, 0.47],
                fog: [0.55, 0.70, 0.95], sky_top: [0.30, 0.50, 0.90], pattern: 8,
                props: [Prop::FloatingStairs, Prop::CloudPuff], mood: mood(0.0, 0.3, 0.0, 0.3),
                foes: &[Drifter, Drifter, Jester], feature: Feature::Drift,
                nouns: &["STAIRS", "CLOUD", "LANDING", "BALUSTRADE", "HEIGHT", "UPSTAIRS", "STEP", "SPIRAL"],
                next: &[(VoidPlatforms, 1), (MirrorHall, 2), (Garden, 1), (JellyfishSky, 1)],
                root: 261.6, scale: MAJ, sky: true,
            },
            AfterimageFields => Spec {
                name: "Afterimage Fields",
                blurb: "Pastel meadow. Everything you do is repeated a moment later, by someone else.",
                layout: L::Scatter,
                floor: [0.92, 0.84, 0.96], wall: [0.98, 0.78, 0.86], accent: [1.0, 0.59, 0.78],
                fog: [0.85, 0.80, 0.90], sky_top: [0.75, 0.70, 0.95], pattern: 8,
                props: [Prop::Orb, Prop::Mushroom], mood: mood(0.3, 0.2, 0.0, 0.9),
                foes: &[Mimic, Mimic, Mimic, Pacer], feature: Feature::Echoes,
                nouns: &["FIELD", "AFTERIMAGE", "ECHO", "MEADOW", "TRACE", "BLUR", "REPEAT", "GHOST"],
                next: &[(Garden, 2), (SynesthesiaHall, 1), (MirrorHall, 1), (JellyfishSky, 1)],
                root: 293.7, scale: WHOLE, sky: false,
            },
            SynesthesiaHall => Spec {
                name: "Synesthesia Hall",
                blurb: "You can hear the colours. The floor keeps the beat, and does not forgive.",
                layout: L::Hall,
                floor: [0.12, 0.08, 0.24], wall: [0.24, 0.12, 0.47], accent: [1.0, 0.24, 0.47],
                fog: [0.10, 0.05, 0.20], sky_top: [0.08, 0.03, 0.18], pattern: 5,
                props: [Prop::Pillar, Prop::Crystal], mood: mood(0.2, 0.6, 110.0, 0.3),
                foes: &[Sentry, Sentry, Jester], feature: Feature::Beat,
                nouns: &["HALL", "CHORD", "PULSE", "TONE", "BASS", "SPECTRUM", "BEAT", "HUM"],
                next: &[(AfterimageFields, 1), (Elfworks, 1), (LiminalOffice, 1), (MeltingClockworks, 1)],
                root: 164.8, scale: ODD, sky: false,
            },
            WatchingWallpaper => Spec {
                name: "The Watching Wallpaper",
                blurb: "Floral wallpaper. The flowers are eyes, and they follow what you want.",
                layout: L::Maze,
                floor: [0.31, 0.24, 0.20], wall: [0.67, 0.59, 0.43], accent: [1.0, 0.90, 0.78],
                fog: [0.20, 0.17, 0.12], sky_top: [0.15, 0.12, 0.08], pattern: 9,
                props: [Prop::Doorway, Prop::Bookshelf], mood: mood(0.5, 0.1, 0.0, 0.1),
                foes: &[Stalker, Stalker, Stalker, Sentry], feature: Feature::Watchers,
                nouns: &["WALLPAPER", "PARLOUR", "DOILY", "EYE", "CURTAIN", "SETTEE", "MANTEL", "GAZE"],
                next: &[(LiminalOffice, 1), (MirrorHall, 1), (MeltingClockworks, 1), (CursedForest, 1)],
                root: 207.7, scale: MIN, sky: false,
            },
            Awakening => Spec {
                name: "The Awakening",
                blurb: "Warm light on a bench. Nothing here wants anything from you.",
                layout: L::Hall,
                floor: [0.94, 0.86, 0.71], wall: [0.98, 0.92, 0.78], accent: [1.0, 0.94, 0.78],
                fog: [0.95, 0.85, 0.70], sky_top: [1.0, 0.92, 0.80], pattern: 0,
                props: [Prop::Bench, Prop::Lamp], mood: mood(0.0, 0.5, 0.0, 0.0),
                foes: &[], feature: Feature::None,
                nouns: &["MORNING", "WINDOW", "SHEET", "SUNLIGHT", "KETTLE", "ALARM", "BENCH", "WARMTH"],
                next: &[(Lobby, 1)],
                root: 261.6, scale: MAJ, sky: false,
            },
            TheLongDescent => Spec {
                name: "The Long Descent",
                blurb: "A stair that is also a corridor that is also a spiral. Down is the only direction.",
                layout: L::Spiral,
                floor: [0.45, 0.30, 0.22], wall: [0.62, 0.42, 0.30], accent: [1.0, 0.65, 0.25],
                fog: [0.28, 0.16, 0.12], sky_top: [0.15, 0.08, 0.06], pattern: 17,
                props: [Prop::Lamp, Prop::Pipe], mood: mood(0.3, 0.35, 0.0, 0.1),
                foes: &[Pacer, Sentry, Stalker], feature: Feature::None,
                nouns: &["STAIR", "LANDING", "SPIRAL", "BANISTER", "DESCENT", "COIL", "TURN", "SHAFT"],
                next: &[(TheTunnel, 2), (Lobby, 1), (DrownedLibrary, 2), (TidalAtrium, 1)],
                root: 130.8, scale: MIN, sky: false,
            },
            TidalAtrium => Spec {
                name: "The Tidal Atrium",
                blurb: "A glass hall where the sea comes in every few minutes, and goes out again, and takes your pace with it.",
                layout: L::Hall,
                floor: [0.30, 0.55, 0.62], wall: [0.55, 0.80, 0.85], accent: [0.5, 0.95, 1.0],
                fog: [0.35, 0.65, 0.75], sky_top: [0.25, 0.55, 0.70], pattern: 9,
                props: [Prop::Bench, Prop::Crystal], mood: mood(0.1, 0.4, 0.0, 0.15),
                foes: &[Drifter, Jester, Pacer], feature: Feature::Tide,
                nouns: &["ATRIUM", "TIDE", "SHORE", "FOUNTAIN", "AQUARIUM", "WAVE", "BASIN", "SALT"],
                next: &[(Garden, 2), (JellyfishSky, 2), (Lobby, 1), (InverseGarden, 1)],
                root: 174.6, scale: WHOLE, sky: false,
            },
            GaleTerraces => Spec {
                name: "Gale Terraces",
                blurb: "Ledges in a wind that keeps changing its mind. Lean into it. Do not trust the edge.",
                layout: L::Terraces,
                floor: [0.55, 0.62, 0.50], wall: [0.70, 0.78, 0.65], accent: [0.9, 1.0, 0.7],
                fog: [0.60, 0.72, 0.78], sky_top: [0.45, 0.62, 0.85], pattern: 7,
                props: [Prop::Orb, Prop::Spire], mood: mood(0.0, 0.3, 0.0, 0.2),
                foes: &[Drifter, Sentry], feature: Feature::Gale,
                nouns: &["TERRACE", "LEDGE", "GALE", "STEPPE", "BALCONY", "UPDRAFT", "CLIFF", "KITE"],
                next: &[(SkyStairs, 2), (VoidPlatforms, 2), (JellyfishSky, 1), (HallOfDoors, 1)],
                root: 220.0, scale: MAJ, sky: true,
            },
            HallOfDoors => Spec {
                name: "The Hall of Doors",
                blurb: "Rooms inside rooms. Some doors are only a way to somewhere else in the same room.",
                layout: L::Rooms,
                floor: [0.48, 0.38, 0.30], wall: [0.66, 0.52, 0.40], accent: [0.8, 0.55, 1.0],
                fog: [0.22, 0.16, 0.26], sky_top: [0.12, 0.08, 0.18], pattern: 16,
                props: [Prop::Doorway, Prop::Bookshelf], mood: mood(0.15, 0.3, 0.0, 0.0),
                foes: &[Stalker, Mimic, Pacer, Sentry], feature: Feature::Warp,
                nouns: &["DOOR", "HINGE", "THRESHOLD", "KEYHOLE", "LATCH", "ROOM", "FOYER", "VESTIBULE"],
                next: &[(LiminalOffice, 2), (MirrorHall, 2), (FractalCathedral, 1), (Lobby, 1)],
                root: 146.8, scale: ODD, sky: false,
            },
            InverseGarden => Spec {
                name: "The Inverse Garden",
                blurb: "The sky is underfoot and the roots are overhead. Your hands still know the way.",
                layout: L::Scatter,
                floor: [0.35, 0.62, 0.40], wall: [0.55, 0.80, 0.50], accent: [1.0, 0.55, 0.75],
                fog: [0.50, 0.75, 0.60], sky_top: [0.40, 0.70, 0.55], pattern: 14,
                props: [Prop::Tree, Prop::Mushroom], mood: mood(0.25, 0.45, 0.0, 0.0),
                foes: &[Jester, Moths, Pacer], feature: Feature::Upside,
                nouns: &["ROOT", "CANOPY", "BLOOM", "HEDGE", "SPROUT", "TRELLIS", "SOIL", "PETAL"],
                next: &[(Garden, 2), (MyceliumGrove, 2), (TidalAtrium, 1), (Lobby, 1)],
                root: 246.9, scale: MAJ, sky: false,
            },
        }
    }

    /// Dreams seen through your own eyes.
    pub fn first_person(self) -> bool {
        matches!(self, Theme::TheTunnel | Theme::MeltingClockworks | Theme::WatchingWallpaper)
    }

    pub fn is_secret(self) -> bool {
        self == Theme::WhiteDissolve
    }

    /// Dreams the director owns: never picked as an exit.
    pub fn is_special(self) -> bool {
        self == Theme::Awakening || self == Theme::WhiteDissolve
    }
}

/// The next dream, chosen from the current dream's exits (never the secret one).
pub fn next_theme(cur: Theme, rng: &mut Rng) -> Theme {
    let opts: Vec<(Theme, u32)> = cur.spec().next.iter().copied().filter(|(t, w)| *w > 0 && !t.is_special()).collect();
    if opts.is_empty() {
        Theme::Lobby
    } else {
        rng.weighted(&opts)
    }
}

// ---------------------------------------------------------------- twists

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Twist {
    LowGravity,
    Flooded,
    Blackout,
    Swarm,
    Frozen,
    Hasty,
    Gilded,
    NightShift,
    Tiny,
    Mirrored,
    Kaleidoscope,
    Breathing,
    /// The picture turns upside down; the controls do not.
    Inverted,
    /// A ghost of you, five seconds behind, can bank the shard.
    Echo,
}

pub const ALL_TWISTS: [Twist; 14] = [
    Twist::LowGravity,
    Twist::Flooded,
    Twist::Blackout,
    Twist::Swarm,
    Twist::Frozen,
    Twist::Hasty,
    Twist::Gilded,
    Twist::NightShift,
    Twist::Tiny,
    Twist::Mirrored,
    Twist::Kaleidoscope,
    Twist::Breathing,
    Twist::Inverted,
    Twist::Echo,
];

impl Twist {
    pub fn name(self) -> &'static str {
        match self {
            Twist::LowGravity => "WEIGHTLESS",
            Twist::Flooded => "FLOODED",
            Twist::Blackout => "BLACKOUT",
            Twist::Swarm => "SWARMING",
            Twist::Frozen => "STUTTERING",
            Twist::Hasty => "HURRIED",
            Twist::Gilded => "GILDED",
            Twist::NightShift => "FLICKERING",
            Twist::Tiny => "TINY",
            Twist::Mirrored => "MIRRORED",
            Twist::Kaleidoscope => "KALEIDOSCOPE",
            Twist::Breathing => "BREATHING",
            Twist::Inverted => "UPSIDE DOWN",
            Twist::Echo => "ECHOING",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            Twist::LowGravity => "Half gravity. Jumps go very high.",
            Twist::Flooded => "Knee-deep water slows every step.",
            Twist::Blackout => "You see less; the shard burns brighter.",
            Twist::Swarm => "Twice the foes, but slower ones.",
            Twist::Frozen => "Foes freeze for a second every few seconds.",
            Twist::Hasty => "Reach the portal before the timer ends for bonus dust.",
            Twist::Gilded => "A sure shard and double dust. The foes are quicker.",
            Twist::NightShift => "The lights cut out for a couple of seconds, over and over.",
            Twist::Tiny => "The camera pulls back. A small dreamer in a huge dream.",
            Twist::Mirrored => "Left is right and right is left.",
            Twist::Kaleidoscope => "The frame folds into four mirrored quadrants.",
            Twist::Breathing => "The walls swell and settle.",
            Twist::Inverted => "Everything is the wrong way up. Your hands know the right way.",
            Twist::Echo => "You are five seconds ago. Your ghost can take the shard for you.",
        }
    }
}

// ---------------------------------------------------------------- the dream

#[derive(Clone, Copy, Debug)]
pub struct Spawn {
    pub kind: FoeKind,
    pub cell: Pos,
    /// Pacers and drifters: the other end of the patrol.
    pub to: Pos,
    pub phase: f32,
}

#[derive(Clone, Debug)]
pub struct Gate {
    pub cells: Vec<Pos>,
    pub phase: f32,
}

#[derive(Clone, Debug)]
pub struct Dream {
    pub theme: Theme,
    pub depth: u32,
    pub seed: u64,
    pub grid: Grid,
    pub start: Pos,
    pub portal: Pos,
    pub shard: Pos,
    pub sigils: Vec<Pos>,
    pub spawns: Vec<Spawn>,
    pub props: Vec<(Pos, Prop)>,
    pub veins: Vec<bool>,
    pub fog: Vec<bool>,
    pub gates: Vec<Gate>,
    /// Warp pads, in twin pairs.
    pub pads: Vec<(Pos, Pos)>,
    pub route: Vec<Pos>,
    pub nightmare: bool,
    pub name: String,
    pub line: String,
}

impl Dream {
    pub fn center(c: Pos) -> (f32, f32) {
        ((c.0 as f32 + 0.5) * CELL, (c.1 as f32 + 0.5) * CELL)
    }
}

const ADJ: &[&str] = &[
    "QUIET", "SECOND", "UNFINISHED", "BORROWED", "SLOW", "HOLLOW", "LATE", "FORGOTTEN", "WARM", "UNDERLIT",
    "ENDLESS", "FOLDED", "SOFT", "BACKWARDS", "SLEEPING", "PAPER", "DISTANT", "LOANED", "TENDER", "LOST",
];
const LINES: &[&str] = &[
    "your footprint is falling with you.",
    "somebody left the light on for you.",
    "the floor remembers a different you.",
    "you have been here, but never this way.",
    "the exits are all marked, none of them are true.",
    "it smells like the inside of a word.",
    "something is humming in a key you almost know.",
    "everything is lit from the wrong side.",
    "the walls agree with whatever you think.",
    "you are carrying something you can't see.",
    "the sound of it is slightly late.",
    "the distance keeps changing its mind.",
    "someone has been moving the furniture.",
    "it feels like Sunday, forever.",
    "you left the door open behind you.",
    "the quiet has a texture.",
    "nothing here is in a hurry.",
    "the shadows are working on something.",
    "a clock somewhere is counting down gently.",
    "the dream is still deciding what you are.",
];

pub fn dream_name(theme: Theme, rng: &mut Rng) -> (String, String) {
    let s = theme.spec();
    let n = *rng.pick(s.nouns);
    let n2 = *rng.pick(s.nouns);
    let adj = *rng.pick(ADJ);
    let name = match rng.below(5) {
        0 => format!("THE {n} THAT ISN'T THERE"),
        1 => format!("{adj} {n}"),
        2 => format!("A {n} OF {n2}S"),
        3 => format!("WHERE THE {n} REMEMBERS"),
        _ => format!("THE {adj} {n}"),
    };
    (name, rng.pick(LINES).to_string())
}

// ---------------------------------------------------------------- layouts

fn odd(n: usize) -> usize {
    n | 1
}

fn border_walls(g: &mut Grid) {
    for x in 0..g.w {
        g.set(x, 0, Cell::Wall);
        g.set(x, g.h - 1, Cell::Wall);
    }
    for z in 0..g.h {
        g.set(0, z, Cell::Wall);
        g.set(g.w - 1, z, Cell::Wall);
    }
}

fn gen_hall(w: usize, h: usize, rng: &mut Rng, mirror: bool) -> Grid {
    let mut g = Grid::new(w, h, Cell::Floor);
    border_walls(&mut g);
    let half = if mirror { w / 2 + 1 } else { w };
    for z in 2..h - 2 {
        for x in 2..half.min(w - 2) {
            if z >= h - 5 && (x as i32 - (w / 2) as i32).abs() <= 2 {
                continue;
            }
            if rng.chance(0.07) {
                g.set(x, z, Cell::Wall);
                if mirror {
                    g.set(w - 1 - x, z, Cell::Wall);
                }
            }
        }
    }
    g
}

fn gen_maze(w: usize, h: usize, rng: &mut Rng) -> Grid {
    let (w, h) = (odd(w), odd(h));
    let mut g = Grid::new(w, h, Cell::Wall);
    let mut stack = vec![(1usize, h - 2)];
    g.set(1, h - 2, Cell::Floor);
    while let Some(&(x, z)) = stack.last() {
        let mut opts = Vec::new();
        for (dx, dz) in DIRS {
            let (nx, nz) = (x as i32 + dx * 2, z as i32 + dz * 2);
            if nx > 0 && nz > 0 && nx < w as i32 - 1 && nz < h as i32 - 1 && g.at(nx, nz) == Cell::Wall {
                opts.push((dx, dz));
            }
        }
        if opts.is_empty() {
            stack.pop();
            continue;
        }
        let (dx, dz) = opts[rng.below(opts.len())];
        g.set((x as i32 + dx) as usize, (z as i32 + dz) as usize, Cell::Floor);
        g.set((x as i32 + dx * 2) as usize, (z as i32 + dz * 2) as usize, Cell::Floor);
        stack.push(((x as i32 + dx * 2) as usize, (z as i32 + dz * 2) as usize));
    }
    // Loops, so a stalker is never the only way through.
    for z in 1..h - 1 {
        for x in 1..w - 1 {
            if g.at(x as i32, z as i32) == Cell::Wall && rng.chance(0.10) {
                let horiz = g.floor(x as i32 - 1, z as i32) && g.floor(x as i32 + 1, z as i32);
                let vert = g.floor(x as i32, z as i32 - 1) && g.floor(x as i32, z as i32 + 1);
                if horiz != vert {
                    g.set(x, z, Cell::Floor);
                }
            }
        }
    }
    // Wider halls: knock out a few pillars so it isn't all single file.
    g
}

fn gen_scatter(w: usize, h: usize, rng: &mut Rng) -> Grid {
    let mut g = Grid::new(w, h, Cell::Floor);
    border_walls(&mut g);
    for _ in 0..(w * h / 40) {
        let (x, z) = (2 + rng.below(w - 4), 2 + rng.below(h - 7));
        g.set(x, z, Cell::Wall);
        if rng.chance(0.5) {
            g.set((x + 1).min(w - 2), z, Cell::Wall);
        }
    }
    g
}

fn gen_corridor(w: usize, bands: usize, rng: &mut Rng) -> Grid {
    let h = bands * 4 + 1;
    let mut g = Grid::new(w, h, Cell::Wall);
    for k in 0..bands {
        let z0 = 1 + 4 * k;
        for z in z0..z0 + 3 {
            for x in 1..w - 1 {
                g.set(x, z, Cell::Floor);
            }
        }
        if k + 1 < bands {
            let wallz = z0 + 3;
            let left = k % 2 == 0;
            for x in 0..3 {
                let xx = if left { 1 + x } else { w - 4 + x };
                g.set(xx, wallz, Cell::Floor);
            }
        }
    }
    let _ = rng;
    g
}

fn gen_rings(rings: usize, rng: &mut Rng, void: bool) -> Grid {
    let n = 6 * rings + 5;
    let barrier = if void { Cell::Void } else { Cell::Wall };
    let mut g = Grid::new(n, n, barrier);
    for z in 0..n {
        for x in 0..n {
            let cheb = x.min(z).min(n - 1 - x).min(n - 1 - z);
            if cheb >= 3 * rings + 1 {
                g.set(x, z, Cell::Floor);
            } else if cheb % 3 != 0 {
                g.set(x, z, Cell::Floor);
            }
        }
    }
    border_walls(&mut g);
    for k in 1..rings + 1 {
        let side = (k + rng.below(2)) % 4;
        let off = 3 * k;
        let m = n / 2;
        let (x, z) = match side {
            0 => (m, off),
            1 => (n - 1 - off, m),
            2 => (m, n - 1 - off),
            _ => (off, m),
        };
        g.set(x, z, Cell::Floor);
    }
    g
}

/// A square spiral corridor, three cells wide, one wall between the arms.
fn gen_spiral(n: usize) -> (Grid, Pos) {
    let mut g = Grid::new(n, n, Cell::Wall);
    let carve = |g: &mut Grid, cx: i32, cz: i32| {
        for dz in -1..=1 {
            for dx in -1..=1 {
                let (x, z) = (cx + dx, cz + dz);
                if x > 0 && z > 0 && (x as usize) < g.w - 1 && (z as usize) < g.h - 1 {
                    g.set(x as usize, z as usize, Cell::Floor);
                }
            }
        }
    };
    let (mut x, mut z) = (2i32, n as i32 - 3);
    let start = (x as usize, z as usize);
    let dirs = [(1i32, 0i32), (0, -1), (-1, 0), (0, 1)];
    let l0 = n as i32 - 5;
    carve(&mut g, x, z);
    let mut i = 0usize;
    loop {
        let len = l0 - 4 * ((i.max(1) as i32 - 1) / 2);
        if len < 2 {
            break;
        }
        let dd = dirs[i % 4];
        for _ in 0..len {
            x += dd.0;
            z += dd.1;
            carve(&mut g, x, z);
        }
        i += 1;
    }
    (g, start)
}

/// Ledges of floor over a void, each joined to the next by a narrow bridge at alternating ends.
fn gen_terraces(w: usize, bands: usize, rng: &mut Rng) -> (Grid, Pos) {
    let h = bands * 5 + 1;
    let mut g = Grid::new(w, h, Cell::Void);
    for k in 0..bands {
        let z0 = 1 + 5 * k;
        for z in z0..z0 + 3 {
            for x in 1..w - 1 {
                g.set(x, z, Cell::Floor);
            }
        }
        // A few columns of void in a ledge, so it is not a plain road.
        for _ in 0..(w / 9) {
            let x = 4 + rng.below(w - 8);
            g.set(x, z0 + 1 - rng.below(2) * 0, Cell::Void);
            if rng.chance(0.4) {
                g.set(x + 1, z0 + 1, Cell::Void);
            }
        }
        if k + 1 < bands {
            let left = k % 2 == 0;
            let bx = if left { 2 } else { w - 4 };
            for z in z0 + 3..z0 + 5 {
                for x in bx..bx + 2 {
                    g.set(x, z, Cell::Floor);
                }
            }
        }
    }
    // The ledge edges stay solid enough to start on.
    let start = (2, h - 3);
    (g, start)
}

/// Rooms in rooms: split the hall again and again, carve a room in each piece, join neighbours.
fn gen_rooms(w: usize, h: usize, rng: &mut Rng) -> Grid {
    let mut g = Grid::new(w, h, Cell::Wall);
    let mut rooms: Vec<(usize, usize)> = Vec::new();
    fn split(g: &mut Grid, x0: usize, z0: usize, x1: usize, z1: usize, rng: &mut Rng, rooms: &mut Vec<(usize, usize)>) {
        let (sw, sh) = (x1 - x0, z1 - z0);
        if sw < 11 && sh < 11 || sw < 7 || sh < 7 {
            for z in z0 + 1..z1 - 1 {
                for x in x0 + 1..x1 - 1 {
                    g.set(x, z, Cell::Floor);
                }
            }
            rooms.push(((x0 + x1) / 2, (z0 + z1) / 2));
            return;
        }
        if sw >= sh {
            let cut = x0 + 5 + rng.below(sw - 9);
            split(g, x0, z0, cut + 1, z1, rng, rooms);
            split(g, cut, z0, x1, z1, rng, rooms);
        } else {
            let cut = z0 + 5 + rng.below(sh - 9);
            split(g, x0, z0, x1, cut + 1, rng, rooms);
            split(g, x0, cut, x1, z1, rng, rooms);
        }
    }
    split(&mut g, 0, 0, w, h, rng, &mut rooms);
    // Doorways: an L-shaped passage between rooms that follow each other.
    for pair in rooms.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (mut x, mut z) = (a.0 as i32, a.1 as i32);
        while x != b.0 as i32 {
            x += (b.0 as i32 - x).signum();
            if g.at(x, z) == Cell::Wall {
                g.set(x as usize, z as usize, Cell::Floor);
            }
        }
        while z != b.1 as i32 {
            z += (b.1 as i32 - z).signum();
            if g.at(x, z) == Cell::Wall {
                g.set(x as usize, z as usize, Cell::Floor);
            }
        }
    }
    // A few extra doors so it loops.
    for _ in 0..rooms.len() / 3 {
        let a = rooms[rng.below(rooms.len())];
        let b = rooms[rng.below(rooms.len())];
        let (mut x, mut z) = (a.0 as i32, a.1 as i32);
        while z != b.1 as i32 {
            z += (b.1 as i32 - z).signum();
            if g.at(x, z) == Cell::Wall {
                g.set(x as usize, z as usize, Cell::Floor);
            }
        }
        while x != b.0 as i32 {
            x += (b.0 as i32 - x).signum();
            if g.at(x, z) == Cell::Wall {
                g.set(x as usize, z as usize, Cell::Floor);
            }
        }
    }
    border_walls(&mut g);
    g
}

fn gen_islands(cols: usize, rows: usize, bridge: bool, rng: &mut Rng) -> (Grid, Pos) {
    let s = if bridge { 6 } else { 4 };
    let (w, h) = (cols * s + 2, rows * s + 2);
    let mut g = Grid::new(w, h, Cell::Void);
    let node = |c: usize, r: usize| (1 + c * s + 1, 1 + r * s + 1);
    // Random self-avoiding-ish walk from the bottom row to the top row.
    let mut cur = (rng.below(cols), rows - 1);
    let start_node = cur;
    let mut keep = vec![cur];
    let mut edges = Vec::new();
    let mut visited = vec![cur];
    let mut guard = 0;
    while cur.1 > 0 && guard < 200 {
        guard += 1;
        let mut opts = vec![(cur.0, cur.1 - 1), (cur.0, cur.1 - 1)];
        if cur.0 > 0 {
            opts.push((cur.0 - 1, cur.1));
        }
        if cur.0 + 1 < cols {
            opts.push((cur.0 + 1, cur.1));
        }
        let nx = opts[rng.below(opts.len())];
        if visited.contains(&nx) {
            continue;
        }
        edges.push((cur, nx));
        visited.push(nx);
        keep.push(nx);
        cur = nx;
    }
    // A couple of side islands hanging off the route.
    for _ in 0..(cols + rows) / 2 {
        let base = *rng.pick(&keep);
        let dirs = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)];
        let (dx, dz) = dirs[rng.below(4)];
        let (nx, nz) = (base.0 as i32 + dx, base.1 as i32 + dz);
        if nx >= 0 && nz >= 0 && (nx as usize) < cols && (nz as usize) < rows && !keep.contains(&(nx as usize, nz as usize)) {
            keep.push((nx as usize, nz as usize));
            edges.push((base, (nx as usize, nz as usize)));
        }
    }
    for &(c, r) in &keep {
        let (cx, cz) = node(c, r);
        for dz in 0..3 {
            for dx in 0..3 {
                g.set(cx + dx - 1, cz + dz - 1, Cell::Floor);
            }
        }
    }
    if bridge {
        for (a, b) in &edges {
            let (ax, az) = node(a.0, a.1);
            let (bx, bz) = node(b.0, b.1);
            let (mut x, mut z) = (ax as i32, az as i32);
            while (x, z) != (bx as i32, bz as i32) {
                x += (bx as i32 - x).signum();
                z += (bz as i32 - z).signum();
                if g.at(x, z) == Cell::Void {
                    g.set(x as usize, z as usize, Cell::Floor);
                }
            }
        }
    }
    let sn = node(start_node.0, start_node.1);
    (g, (sn.0, sn.1))
}

fn make_grid(theme: Theme, depth: u32, rng: &mut Rng) -> (Grid, Option<Pos>) {
    let spec = theme.spec();
    let grow = (depth as usize / 2).min(7);
    let n = 17 + grow * 2;
    match spec.layout {
        LayoutKind::Hall => (gen_hall(n, n, rng, false), None),
        LayoutKind::Mirrored => (gen_hall(odd(n), n, rng, true), None),
        LayoutKind::Maze => (gen_maze(odd(n), odd(n), rng), None),
        LayoutKind::Scatter => (gen_scatter(n, n, rng), None),
        LayoutKind::Corridor => (gen_corridor(n + 6, 3 + grow / 2, rng), None),
        LayoutKind::Rings => (gen_rings(2 + grow / 3, rng, false), None),
        LayoutKind::Spiral => {
            let (g, s) = gen_spiral(odd(25 + grow * 2));
            (g, Some(s))
        }
        LayoutKind::Terraces => {
            let (g, s) = gen_terraces(31 + grow * 2, 4 + grow / 3, rng);
            (g, Some(s))
        }
        LayoutKind::Rooms => (gen_rooms(odd(27 + grow * 2), odd(27 + grow * 2), rng), None),
        LayoutKind::Platforms => {
            let (g, s) = gen_islands(3 + grow / 3, 3 + grow / 3, false, rng);
            (g, Some(s))
        }
        LayoutKind::Network => {
            let (g, s) = gen_islands(3 + grow / 4, 3 + grow / 4, true, rng);
            (g, Some(s))
        }
    }
}

/// Floor cells with room around them (for patrols).
/// A theme's own foes, now and then something stranger once the depth allows.
fn pick_foe_kind(own: &[FoeKind], depth: u32, theme: Theme, rng: &mut Rng, spawns: &[Spawn]) -> FoeKind {
    if theme != Theme::Lobby && rng.chance(0.28) {
        let have = |k: FoeKind| spawns.iter().filter(|s| s.kind == k).count();
        let pool: Vec<FoeKind> = ALL_FOES
            .iter()
            .copied()
            .filter(|k| k.is_extra() && depth >= k.min_depth())
            .filter(|k| !(matches!(k, FoeKind::Lullaby | FoeKind::Moths) && have(*k) >= 1))
            .filter(|k| !(*k == FoeKind::Weeper && have(*k) >= 2) && !(*k == FoeKind::Tooth && have(*k) >= 3) && !(*k == FoeKind::Mask && have(*k) >= 2) && !(*k == FoeKind::Leech && have(*k) >= 2))
            .collect();
        if !pool.is_empty() {
            return *rng.pick(&pool);
        }
    }
    *rng.pick(own)
}

fn open_cell(g: &Grid, c: Pos) -> bool {
    let mut n = 0;
    for dz in -2i32..=2 {
        for dx in -2i32..=2 {
            if g.floor(c.0 as i32 + dx, c.1 as i32 + dz) {
                n += 1;
            }
        }
    }
    n >= 20
}

pub fn generate(theme: Theme, depth: u32, seed: u64, swarm: bool, nightmare: bool) -> Dream {
    let mut attempt = 0u64;
    loop {
        let mut rng = Rng::new(seed.wrapping_add(attempt.wrapping_mul(7919)));
        let d = if nightmare { build_nightmare(theme, depth, seed, &mut rng) } else { build(theme, depth, seed, swarm, &mut rng) };
        if let Some(d) = d {
            return d;
        }
        attempt += 1;
        if attempt > 40 {
            // Fall back to an empty hall; it always works.
            let mut rng = Rng::new(seed);
            return build_nightmare(Theme::Lobby, depth, seed, &mut rng).expect("fallback hall");
        }
    }
}

fn pick_start(g: &Grid, hint: Option<Pos>) -> Option<Pos> {
    if let Some(s) = hint {
        return Some(s);
    }
    let (x, z) = (g.w / 2, g.h - 2);
    for dz in 0..4i32 {
        for dx in 0..6i32 {
            for sx in [-1, 1] {
                let (cx, cz) = (x as i32 + dx * sx, z as i32 - dz);
                if g.floor(cx, cz) {
                    return Some((cx as usize, cz as usize));
                }
            }
        }
    }
    // Anywhere low in the dream will do.
    for z in (0..g.h as i32).rev() {
        for x in 0..g.w as i32 {
            if g.floor(x, z) {
                return Some((x as usize, z as usize));
            }
        }
    }
    None
}

fn build(theme: Theme, depth: u32, seed: u64, swarm: bool, rng: &mut Rng) -> Option<Dream> {
    let spec = theme.spec();
    let (mut grid, hint) = make_grid(theme, depth, rng);
    let mut start = if spec.layout == LayoutKind::Maze { (1, grid.h - 2) } else { pick_start(&grid, hint)? };
    if spec.layout == LayoutKind::Corridor {
        start = (2, grid.h - 3);
    }
    if spec.layout == LayoutKind::Rings {
        start = (grid.w / 2, grid.h - 2);
    }
    if !grid.floor(start.0 as i32, start.1 as i32) {
        return None;
    }
    let dist = grid.dists(start);
    let max = *dist.iter().max()?;
    if max < 12 {
        return None;
    }
    // Portal: the farthest cell; the shard: somewhere well off to the side.
    let mut cells: Vec<(Pos, i32)> = (0..grid.cells.len()).filter(|&i| dist[i] >= 0).map(|i| ((i % grid.w, i / grid.w), dist[i])).collect();
    let portal = cells.iter().max_by_key(|(p, d)| (*d, p.1, p.0))?.0;
    cells.retain(|(p, d)| *d as f32 >= max as f32 * 0.5 && *d as f32 <= max as f32 * 0.85 && *p != portal && *p != start);
    if cells.is_empty() {
        return None;
    }
    let shard = cells[rng.below(cells.len())].0;
    let route = grid.path(start, portal)?;
    let _ = grid.path(start, shard)?;

    // Veins follow the route (and a spur to the shard).
    let mut veins = vec![false; grid.w * grid.h];
    if spec.feature == Feature::Veins {
        for &(x, z) in route.iter().chain(grid.path(start, shard)?.iter()) {
            veins[grid.idx(x, z)] = true;
        }
    }
    // Fog patches.
    let mut fog = vec![false; grid.w * grid.h];
    if spec.feature == Feature::Fog {
        for _ in 0..6 {
            let (cx, cz) = (rng.below(grid.w) as i32, rng.below(grid.h) as i32);
            for dz in -2i32..=2 {
                for dx in -2i32..=2 {
                    if dx * dx + dz * dz <= 5 && grid.floor(cx + dx, cz + dz) {
                        let (px, pz) = ((cx + dx) as usize, (cz + dz) as usize);
                        if (px, pz) != start && (px, pz) != portal && (px, pz) != shard {
                            fog[grid.idx(px, pz)] = true;
                        }
                    }
                }
            }
        }
    }
    // Gates across the corridor.
    let mut gates = Vec::new();
    if spec.feature == Feature::Gates {
        let bands = (grid.h - 1) / 4;
        for k in 0..bands {
            let z0 = 1 + 4 * k;
            let mut x = 8;
            while x < grid.w - 8 {
                gates.push(Gate { cells: (z0..z0 + 3).map(|z| (x, z)).collect(), phase: x as f32 * 0.5 + k as f32 });
                x += 7;
            }
        }
    }

    // Warp pads: two pairs, one a shortcut and one a way back.
    let mut pads: Vec<(Pos, Pos)> = Vec::new();
    if spec.feature == Feature::Warp {
        let at = |frac: f32, rng: &mut Rng, used: &[Pos]| -> Option<Pos> {
            let want = (max as f32 * frac) as i32;
            let opts: Vec<Pos> = (0..grid.cells.len())
                .filter(|&i| dist[i] >= 0 && (dist[i] - want).abs() <= 2)
                .map(|i| (i % grid.w, i / grid.w))
                .filter(|p| *p != start && *p != portal && *p != shard && route.iter().all(|r| (r.0 as i32 - p.0 as i32).abs() + (r.1 as i32 - p.1 as i32).abs() > 2) && open_cell(&grid, *p) && used.iter().all(|u| (u.0 as i32 - p.0 as i32).abs() + (u.1 as i32 - p.1 as i32).abs() > 4))
                .collect();
            if opts.is_empty() { None } else { Some(opts[rng.below(opts.len())]) }
        };
        let mut used = vec![];
        for (a, b) in [(0.25f32, 0.7f32), (0.55, 0.12)] {
            if let (Some(pa), Some(pb)) = (at(a, rng, &used), at(b, rng, &used)) {
                used.push(pa);
                used.push(pb);
                pads.push((pa, pb));
            }
        }
    }
    // Foes.
    let want = if spec.foes.is_empty() { 0 } else { (1 + depth as usize / 2).min(9) * if swarm { 2 } else { 1 } };
    let mut spawns = Vec::new();
    let mut taken: Vec<Pos> = vec![start, portal, shard];
    let far_from = |a: Pos, b: Pos| (a.0 as i32 - b.0 as i32).abs() + (a.1 as i32 - b.1 as i32).abs();
    let mut tries = 0;
    while spawns.len() < want && tries < 400 {
        tries += 1;
        let kind = pick_foe_kind(spec.foes, depth, theme, rng, &spawns);
        let c = (1 + rng.below(grid.w - 2), 1 + rng.below(grid.h - 2));
        if !grid.floor(c.0 as i32, c.1 as i32) || taken.iter().any(|t| far_from(*t, c) < 5) {
            continue;
        }
        if dist[grid.idx(c.0, c.1)] < 6 {
            continue;
        }
        let mut to = c;
        match kind {
            FoeKind::Pacer => {
                if !open_cell(&grid, c) {
                    continue;
                }
                let dirs = [(1i32, 0i32), (0, 1)];
                let (dx, dz) = dirs[rng.below(2)];
                let len = 3 + rng.below(3) as i32;
                let t = (c.0 as i32 + dx * len, c.1 as i32 + dz * len);
                let ok = (0..=len).all(|k| grid.floor(c.0 as i32 + dx * k, c.1 as i32 + dz * k) && open_cell(&grid, ((c.0 as i32 + dx * k) as usize, (c.1 as i32 + dz * k) as usize)));
                if !ok {
                    continue;
                }
                to = (t.0 as usize, t.1 as usize);
            }
            FoeKind::Drifter => {
                // A void cell next to a floor cell: it swings across the gap.
                let mut found = None;
                for (dx, dz) in DIRS {
                    let (gx, gz) = (c.0 as i32 + dx, c.1 as i32 + dz);
                    if grid.at(gx, gz) == Cell::Void && grid.floor(gx + dx, gz + dz) {
                        found = Some((gx, gz, dx, dz));
                        break;
                    }
                }
                let Some((gx, gz, dx, dz)) = found else { continue };
                // Swing perpendicular to the jump.
                let (px, pz) = (dz.abs(), dx.abs());
                let a = (gx - px * 2, gz - pz * 2);
                let b = (gx + px * 2, gz + pz * 2);
                if a.0 < 0 || a.1 < 0 || b.0 < 0 || b.1 < 0 {
                    continue;
                }
                spawns.push(Spawn { kind, cell: (a.0 as usize, a.1 as usize), to: (b.0 as usize, b.1 as usize), phase: rng.f() * 6.28 });
                taken.push((gx as usize, gz as usize));
                continue;
            }
            k if k.is_extra() => {
                if !open_cell(&grid, c) || spec.layout == LayoutKind::Platforms && matches!(k, FoeKind::Lullaby | FoeKind::Mask) {
                    continue;
                }
            }
            _ => {}
        }
        taken.push(c);
        spawns.push(Spawn { kind, cell: c, to, phase: rng.f() * 6.28 });
    }
    // Mimics start behind you; a level with a mimic always has a start.
    // Props.
    let mut props = Vec::new();
    for _ in 0..(grid.w * grid.h / 30) {
        let c = (rng.below(grid.w), rng.below(grid.h));
        let ok = match spec.layout {
            LayoutKind::Hall | LayoutKind::Mirrored | LayoutKind::Scatter => grid.floor(c.0 as i32, c.1 as i32) && !taken.iter().any(|t| far_from(*t, c) < 3) && rng.chance(0.4),
            _ => grid.at(c.0 as i32, c.1 as i32) == Cell::Wall && rng.chance(0.25),
        };
        if ok {
            props.push((c, spec.props[rng.below(2)]));
        }
    }
    // Floor tiles that must stay are never made into hazards; marked via route.
    let (name, line) = dream_name(theme, rng);
    // Keep the grid self-consistent: walls never sit on special cells.
    for p in [start, portal, shard] {
        grid.set(p.0, p.1, Cell::Floor);
    }
    Some(Dream { theme, depth, seed, grid, start, portal, shard, sigils: vec![], spawns, props, veins, fog, gates, pads, route, nightmare: false, name, line })
}

fn build_nightmare(theme: Theme, depth: u32, seed: u64, rng: &mut Rng) -> Option<Dream> {
    let n = 19;
    let mut grid = Grid::new(n, n, Cell::Floor);
    border_walls(&mut grid);
    // A few pillars to run around.
    for (x, z) in [(6, 6), (12, 6), (6, 12), (12, 12), (9, 9)] {
        grid.set(x, z, Cell::Wall);
    }
    let start = (9, 16);
    let portal = (9, 2);
    let sigils = vec![(2, 2), (16, 2), (9, 9 + 3)];
    let _ = rng;
    let spec = theme.spec();
    let veins = vec![false; n * n];
    Some(Dream {
        theme, depth, seed, grid, start, portal, shard: (9, 4), sigils, spawns: vec![],
        props: vec![((1, 9), spec.props[0]), ((17, 9), spec.props[0])],
        veins, fog: vec![false; n * n], gates: vec![], pads: vec![], route: vec![start, portal], nightmare: true,
        name: "THE HUNTER'S ROOM".into(), line: "something that knows your name is waiting.".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_every_depth_is_solvable() {
        for t in ALL_THEMES {
            for depth in [1, 4, 8, 14, 22] {
                for seed in 0..6u64 {
                    let d = generate(t, depth, seed * 977 + depth as u64, seed % 2 == 0, false);
                    let g = &d.grid;
                    let dist = g.dists(d.start);
                    assert!(dist[g.idx(d.portal.0, d.portal.1)] > 0, "{t:?} d{depth} s{seed}: portal unreachable");
                    assert!(dist[g.idx(d.shard.0, d.shard.1)] > 0, "{t:?} d{depth} s{seed}: shard unreachable");
                    assert!(g.floor(d.start.0 as i32, d.start.1 as i32));
                    assert!(!d.name.is_empty());
                    for s in &d.spawns {
                        assert!(g.at(s.cell.0 as i32, s.cell.1 as i32) != Cell::Wall, "{t:?} foe in wall");
                    }
                }
            }
        }
    }

    #[test]
    fn same_seed_same_dream() {
        let a = generate(Theme::Garden, 5, 42, false, false);
        let b = generate(Theme::Garden, 5, 42, false, false);
        assert_eq!(a.grid.cells, b.grid.cells);
        assert_eq!(a.portal, b.portal);
        assert_eq!(a.name, b.name);
    }

    #[test]
    fn nightmare_is_solvable() {
        let d = generate(Theme::Lobby, 5, 1, false, true);
        let dist = d.grid.dists(d.start);
        for s in d.sigils.iter().chain([&d.portal]) {
            assert!(dist[d.grid.idx(s.0, s.1)] >= 0);
        }
    }

    #[test]
    fn exits_never_lead_to_the_secret_dream() {
        let mut rng = Rng::new(3);
        for t in ALL_THEMES {
            for _ in 0..30 {
                assert!(!next_theme(t, &mut rng).is_secret());
            }
        }
    }

    #[test]
    fn path_follows_dists() {
        let d = generate(Theme::VoidPlatforms, 6, 9, false, false);
        let p = d.grid.path(d.start, d.portal).unwrap();
        assert_eq!(*p.first().unwrap(), d.start);
        assert_eq!(*p.last().unwrap(), d.portal);
    }
}
