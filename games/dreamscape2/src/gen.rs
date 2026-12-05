//! Procedural dream generation.
//!
//! Every dream is a tile grid grown from one deterministic [`Rng`], so a run
//! seed plus a depth always reproduces the exact same place — the property
//! the run snapshot (and "today's dream") relies on. The grid is also exposed
//! as a real [`engine::tilemap::Tilemap`], so the newest engine data model is
//! the canonical description of a level, not a parallel invention.
//!
//! Layout is deliberately split from presentation: this module never touches
//! GPU resources, which keeps every rule (connectivity, marker placement,
//! rectangle merging) unit-testable with no window.

use serde::{Deserialize, Serialize};

use crate::rng::Rng;

use glam::Vec3;

/// World size of one grid cell.
pub const TILE: f32 = 2.0;
/// Height of a wall box (its top sits at `+WALL_HEIGHT`).
pub const WALL_HEIGHT: f32 = 2.8;

/// The only three states a cell can be in: nothing (a void to fall into), a
/// floor to run on, or a solid wall.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Tile {
    Void,
    Floor,
    Wall,
}

/// Dream types. Each one is a different generator, palette and mood — the
/// same shapes would make depth feel like a colour swap.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Theme {
    Grove,
    Tunnel,
    Cathedral,
    Lattice,
    Garden,
    Library,
    Arena,
}

impl Theme {
    /// Every atmospheric theme (Arena is the nightmare and is scheduled
    /// separately by [`theme_for`]).
    pub const ALL: [Theme; 7] = [
        Theme::Grove,
        Theme::Tunnel,
        Theme::Cathedral,
        Theme::Lattice,
        Theme::Garden,
        Theme::Library,
        Theme::Arena,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Theme::Grove => "Mycelium Grove",
            Theme::Tunnel => "The Tunnel",
            Theme::Cathedral => "Fractal Cathedral",
            Theme::Lattice => "The Lattice",
            Theme::Garden => "Sleeping Garden",
            Theme::Library => "Library of Rain",
            Theme::Arena => "Nightmare",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Theme::Grove => "Root bridges over a patient dark.",
            Theme::Tunnel => "One corridor. Something bright at the end.",
            Theme::Cathedral => "Rooms nested in rooms, each with one door.",
            Theme::Lattice => "A grid of rooms that forgets its own plan.",
            Theme::Garden => "Somebody tended this. Not lately.",
            Theme::Library => "Every shelf is the same shelf.",
            Theme::Arena => "It has been waiting for you to arrive.",
        }
    }

    /// Colours are authored here, not in the renderer, so a new theme is a
    /// pure data addition.
    pub fn palette(self) -> Palette {
        match self {
            Theme::Grove => Palette {
                floor: [0.17, 0.32, 0.23],
                wall: [0.09, 0.20, 0.16],
                accent: [0.42, 1.0, 0.58],
                fog: [0.04, 0.11, 0.09],
                sky_horizon: [0.05, 0.15, 0.13],
                sky_zenith: [0.01, 0.03, 0.05],
                darkness: [0.01, 0.03, 0.02],
                strangeness: 0.34,
                glow: 0.55,
            },
            Theme::Tunnel => Palette {
                floor: [0.30, 0.29, 0.33],
                wall: [0.13, 0.12, 0.16],
                accent: [0.96, 0.96, 1.0],
                fog: [0.11, 0.11, 0.14],
                sky_horizon: [0.20, 0.20, 0.24],
                sky_zenith: [0.02, 0.02, 0.04],
                darkness: [0.0, 0.0, 0.01],
                strangeness: 0.18,
                glow: 0.7,
            },
            Theme::Cathedral => Palette {
                floor: [0.24, 0.18, 0.34],
                wall: [0.14, 0.10, 0.22],
                accent: [1.0, 0.78, 0.36],
                fog: [0.07, 0.05, 0.13],
                sky_horizon: [0.14, 0.09, 0.24],
                sky_zenith: [0.02, 0.01, 0.06],
                darkness: [0.02, 0.01, 0.04],
                strangeness: 0.46,
                glow: 0.6,
            },
            Theme::Lattice => Palette {
                floor: [0.16, 0.26, 0.36],
                wall: [0.08, 0.15, 0.24],
                accent: [0.42, 0.86, 1.0],
                fog: [0.04, 0.09, 0.15],
                sky_horizon: [0.07, 0.17, 0.28],
                sky_zenith: [0.01, 0.03, 0.08],
                darkness: [0.0, 0.02, 0.05],
                strangeness: 0.38,
                glow: 0.65,
            },
            Theme::Garden => Palette {
                floor: [0.29, 0.22, 0.30],
                wall: [0.18, 0.12, 0.22],
                accent: [1.0, 0.62, 0.82],
                fog: [0.10, 0.06, 0.12],
                sky_horizon: [0.24, 0.15, 0.26],
                sky_zenith: [0.03, 0.02, 0.07],
                darkness: [0.03, 0.01, 0.04],
                strangeness: 0.30,
                glow: 0.55,
            },
            Theme::Library => Palette {
                floor: [0.30, 0.24, 0.16],
                wall: [0.17, 0.12, 0.08],
                accent: [1.0, 0.84, 0.45],
                fog: [0.09, 0.07, 0.05],
                sky_horizon: [0.20, 0.15, 0.10],
                sky_zenith: [0.02, 0.02, 0.01],
                darkness: [0.02, 0.01, 0.0],
                strangeness: 0.26,
                glow: 0.5,
            },
            Theme::Arena => Palette {
                floor: [0.33, 0.11, 0.14],
                wall: [0.14, 0.04, 0.06],
                accent: [1.0, 0.28, 0.24],
                fog: [0.09, 0.02, 0.03],
                sky_horizon: [0.24, 0.05, 0.06],
                sky_zenith: [0.05, 0.0, 0.01],
                darkness: [0.04, 0.0, 0.0],
                strangeness: 0.55,
                glow: 0.8,
            },
        }
    }
}

/// Everything the renderer needs to make one dream look like itself.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub floor: [f32; 3],
    pub wall: [f32; 3],
    pub accent: [f32; 3],
    pub fog: [f32; 3],
    pub sky_horizon: [f32; 3],
    pub sky_zenith: [f32; 3],
    /// Colour the world sinks into past the edge of sight.
    pub darkness: [f32; 3],
    /// 0..1 shader melt / hue-drift amount.
    pub strangeness: f32,
    /// 0..1 how much bright surfaces glow through the dark.
    pub glow: f32,
}

/// A generated dream. Positions are tile coordinates; the renderer and the
/// simulation convert them with [`tile_center`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dream {
    pub name: String,
    pub theme: Theme,
    pub depth: u32,
    pub width: usize,
    pub height: usize,
    /// Row-major: `index = y * width + x`.
    pub tiles: Vec<Tile>,
    pub start: (usize, usize),
    pub shards: Vec<(usize, usize)>,
    /// The cyan way deeper.
    pub portal: (usize, usize),
    /// The white way out.
    pub wake: (usize, usize),
    /// Only a nightmare has sigils; other dreams leave this empty.
    pub sigils: Vec<(usize, usize)>,
    pub enemy_spawns: Vec<(usize, usize)>,
    /// Decorative props, always on floor tiles.
    pub prop_spots: Vec<(usize, usize)>,
    pub seed: u64,
}

impl Dream {
    pub fn tile(&self, x: usize, y: usize) -> Tile {
        if x >= self.width || y >= self.height {
            Tile::Void
        } else {
            self.tiles[y * self.width + x]
        }
    }

    pub fn is_walkable(&self, x: usize, y: usize) -> bool {
        self.tile(x, y) == Tile::Floor
    }

    /// The newest-engine tile model, derived from the grid. Floor = tile 0,
    /// wall = tile 1, void = empty, so a dream can be round-tripped and
    /// inspected with the same tooling as any other tilemap.
    pub fn tilemap(&self) -> engine::tilemap::Tilemap {
        let tiles = self
            .tiles
            .iter()
            .map(|tile| match tile {
                Tile::Void => None,
                Tile::Floor => Some(0),
                Tile::Wall => Some(1),
            })
            .collect();
        engine::tilemap::Tilemap {
            name: self.name.clone(),
            tile_set: engine::tilemap::TileSet {
                tile_size: TILE,
                base_path: String::new(),
            },
            layers: vec![engine::tilemap::TileLayer {
                tiles,
                visible: true,
            }],
            origin: [0.0, 0.0],
            orientation: engine::tilemap::TileOrientation::Orthogonal,
        }
    }

    /// Plain RON of the dream's data (no GPU or navigation caches are kept
    /// on `Dream`, so this is a faithful snapshot).
    pub fn to_ron(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()).unwrap_or_else(|err| {
            log::error!("failed to serialize dream: {err}");
            String::new()
        })
    }

    pub fn from_ron(src: &str) -> anyhow::Result<Self> {
        Ok(ron::from_str(src)?)
    }

    /// Tile-space distance between two cells, in the same metric the
    /// placement rules use for "far away" / "close by".
    pub fn distance(a: (usize, usize), b: (usize, usize)) -> usize {
        a.0.abs_diff(b.0) + a.1.abs_diff(b.1)
    }
}

/// Picks the dream a depth brings. Every fifth depth is a nightmare; the
/// others rotate through the atmospheric themes, offset by the seed so two
/// runs of the same length do not visit them in the same order.
pub fn theme_for(seed: u64, depth: u32) -> Theme {
    if depth > 0 && depth % 5 == 0 {
        return Theme::Arena;
    }
    const ATMOSPHERIC: [Theme; 6] = [
        Theme::Grove,
        Theme::Tunnel,
        Theme::Cathedral,
        Theme::Lattice,
        Theme::Garden,
        Theme::Library,
    ];
    // A plain `depth * 3` walk would only ever hit two of the six themes for
    // a given seed (3 and 6 share a factor), so mix the pair through
    // SplitMix64 first — cheap, deterministic, and well spread.
    let mixed = mix64(seed ^ (depth as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    ATMOSPHERIC[(mixed >> 32) as usize % ATMOSPHERIC.len()]
}

fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Generates the dream at `depth` for `theme`. Deterministic in `(seed,
/// depth, theme)`: the same inputs always produce an identical `Dream`.
pub fn generate(seed: u64, depth: u32, theme: Theme) -> Dream {
    let mut rng = Rng::new(seed ^ (depth as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let name = dream_name(&mut rng, theme);
    // Dreams grow with depth; the clamp keeps the merged collider count and
    // the walk to the portal from exploding (the generator stays O(tiles)).
    let side = 19 + (depth as usize).saturating_sub(1).min(20);
    let mut b = Builder::new(side, side);

    let start = match theme {
        Theme::Grove => build_grove(&mut b, &mut rng, depth),
        Theme::Tunnel => build_tunnel(&mut b, &mut rng),
        Theme::Cathedral => build_cathedral(&mut b, &mut rng),
        Theme::Lattice => build_lattice(&mut b, &mut rng),
        Theme::Garden => build_garden(&mut b, &mut rng),
        Theme::Library => build_library(&mut b, &mut rng),
        Theme::Arena => build_arena(&mut b, &mut rng),
    };
    b.seal_border();

    // A layout can, by accident, leave the suggested start on a wall (a
    // ring door carved elsewhere, a shelf dropped on it). Repair by walking
    // to the nearest floor so a dream is always enterable.
    let start = if b.get(start.0 as i32, start.1 as i32) == Tile::Floor {
        start
    } else {
        b.nearest_floor(start).unwrap_or_else(|| {
            // Absolutely nothing carved: give the dream one small room
            // rather than handing the game an unplayable grid.
            b.fill_rect(2, 2, 4, 4, Tile::Floor);
            (3, 3)
        })
    };

    let mut dream = Dream {
        name,
        theme,
        depth,
        width: b.w,
        height: b.h,
        tiles: b.tiles,
        start,
        shards: Vec::new(),
        portal: start,
        wake: start,
        sigils: Vec::new(),
        enemy_spawns: Vec::new(),
        prop_spots: Vec::new(),
        seed,
    };

    place_markers(&mut dream, &mut rng);
    dream
}

/// Greedy maximal-rectangle merge over one tile kind. Drawing (and
/// colliding) one box per merged slab instead of one box per tile keeps the
/// scene's entity and draw counts in the dozens, not the thousands.
pub fn merge_rects(dream: &Dream, wanted: Tile) -> Vec<(usize, usize, usize, usize)> {
    let (w, h) = (dream.width, dream.height);
    let mut covered = vec![false; w * h];
    let mut rects = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let index = y * w + x;
            if covered[index] || dream.tiles[index] != wanted {
                continue;
            }
            // Widen first, then grow downwards while the whole span stays
            // free — a simple run-length/vertical-merge pair that never
            // produces overlapping rectangles.
            let mut rect_w = 1;
            while x + rect_w < w
                && !covered[y * w + x + rect_w]
                && dream.tiles[y * w + x + rect_w] == wanted
            {
                rect_w += 1;
            }
            let mut rect_h = 1;
            'grow: while y + rect_h < h {
                for dx in 0..rect_w {
                    let i = (y + rect_h) * w + x + dx;
                    if covered[i] || dream.tiles[i] != wanted {
                        break 'grow;
                    }
                }
                rect_h += 1;
            }
            for dy in 0..rect_h {
                for dx in 0..rect_w {
                    covered[(y + dy) * w + x + dx] = true;
                }
            }
            rects.push((x, y, rect_w, rect_h));
        }
    }
    rects
}

/// Centre of a tile's top surface.
pub fn tile_center(x: usize, y: usize) -> Vec3 {
    Vec3::new((x as f32 + 0.5) * TILE, 0.0, (y as f32 + 0.5) * TILE)
}

/// World-space XZ to the tile it lands in.
pub fn world_to_tile(pos: Vec3) -> (i32, i32) {
    ((pos.x / TILE).floor() as i32, (pos.z / TILE).floor() as i32)
}

/// Flood fill over walkable cells (4-neighbour), used to guarantee every
/// marker is actually reachable and by the generator's repair pass.
pub fn reachable(dream: &Dream, from: (usize, usize)) -> Vec<Vec<bool>> {
    let mut seen = vec![vec![false; dream.width]; dream.height];
    if !dream.is_walkable(from.0, from.1) {
        return seen;
    }
    let mut stack = vec![from];
    seen[from.1][from.0] = true;
    while let Some((x, y)) = stack.pop() {
        let neighbours = [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ];
        for (nx, ny) in neighbours {
            if nx < dream.width && ny < dream.height && !seen[ny][nx] && dream.is_walkable(nx, ny) {
                seen[ny][nx] = true;
                stack.push((nx, ny));
            }
        }
    }
    seen
}

/// A dream's title from a word grammar — the flavour of the old game, kept
/// as pure data so it can be reused by the codex and summaries.
pub fn dream_name(rng: &mut Rng, theme: Theme) -> String {
    let nouns: &[&str] = match theme {
        Theme::Grove => &[
            "GROVE",
            "ORCHARD",
            "CLEARING",
            "ROOTWAY",
            "SPORE FIELD",
            "CANOPY",
        ],
        Theme::Tunnel => &["TUNNEL", "CORRIDOR", "PASSAGE", "DRAIN", "STAIR", "LIGHT"],
        Theme::Cathedral => &["CATHEDRAL", "NAVE", "CHOIR", "SPIRE", "ALTAR", "FRACTAL"],
        Theme::Lattice => &["LATTICE", "HALL", "GRID", "ATRIUM", "MAZE", "GALLERY"],
        Theme::Garden => &["GARDEN", "POND", "GREENHOUSE", "BOWER", "LAWN", "TRELLIS"],
        Theme::Library => &[
            "LIBRARY",
            "ARCHIVE",
            "SHELF",
            "READING ROOM",
            "MARGIN",
            "INDEX",
        ],
        Theme::Arena => &["ARENA", "PIT", "RING", "HUNT", "THRESHOLD", "CROWN"],
    };
    let articles = ["THE", "A", "THIS", "THAT"];
    let clauses = [
        "THAT REMEMBERS",
        "THAT ISN'T THERE",
        "NOBODY WATERED",
        "THAT DREAMS OF YOU",
        "WITH NO DOOR",
        "THAT HUMS",
        "APART FROM THE REST",
        "THAT FORGOT ITS NAME",
    ];
    let tails = [
        "",
        "",
        "",
        " AT THE EDGE OF SLEEP",
        " AND THE RAIN INSIDE IT",
        " (DO NOT LOOK UP)",
    ];

    let mut attempt = 0;
    loop {
        let noun = *rng.pick(nouns);
        let article = *rng.pick(&articles);
        let clause = *rng.pick(&clauses);
        let tail = *rng.pick(&tails);
        // Long names are atmospheric but have to fit a HUD line, so retry a
        // couple of times before accepting a long one.
        let candidate = format!("{article} {noun} {clause}{tail}");
        if candidate.len() <= 44 || attempt >= 4 {
            return candidate;
        }
        attempt += 1;
    }
}

// ---------------------------------------------------------------------------
// Generation internals
// ---------------------------------------------------------------------------

/// Mutable grid with clamped, border-safe helpers. Layout functions work in
/// `i32` so their arithmetic can wander off the edge without underflowing.
struct Builder {
    w: usize,
    h: usize,
    tiles: Vec<Tile>,
}

impl Builder {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            tiles: vec![Tile::Void; w * h],
        }
    }

    fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h
    }

    fn get(&self, x: i32, y: i32) -> Tile {
        if self.inside(x, y) {
            self.tiles[y as usize * self.w + x as usize]
        } else {
            Tile::Void
        }
    }

    fn set(&mut self, x: i32, y: i32, tile: Tile) {
        if self.inside(x, y) {
            self.tiles[y as usize * self.w + x as usize] = tile;
        }
    }

    /// Inclusive rectangle fill, clamped to the interior (the border is
    /// forced to wall later, so carving near it is harmless).
    fn fill_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, tile: Tile) {
        for y in y0.min(y1)..=y0.max(y1) {
            for x in x0.min(x1)..=x0.max(x1) {
                self.set(x, y, tile);
            }
        }
    }

    /// L-shaped floor path between two points, 1 tile wide. Narrow on
    /// purpose: root bridges are supposed to feel exposed.
    fn carve_path(&mut self, from: (i32, i32), to: (i32, i32), horizontal_first: bool) {
        if horizontal_first {
            for x in from.0.min(to.0)..=from.0.max(to.0) {
                self.set(x, from.1, Tile::Floor);
            }
            for y in from.1.min(to.1)..=from.1.max(to.1) {
                self.set(to.0, y, Tile::Floor);
            }
        } else {
            for y in from.1.min(to.1)..=from.1.max(to.1) {
                self.set(from.0, y, Tile::Floor);
            }
            for x in from.0.min(to.0)..=from.0.max(to.0) {
                self.set(x, to.1, Tile::Floor);
            }
        }
    }

    /// The outer ring is always solid wall: it stops the player from running
    /// off the merged floor slab into empty space, and gives the camera a
    /// clean box to frame.
    fn seal_border(&mut self) {
        for x in 0..self.w {
            self.set(x as i32, 0, Tile::Wall);
            self.set(x as i32, self.h as i32 - 1, Tile::Wall);
        }
        for y in 0..self.h {
            self.set(0, y as i32, Tile::Wall);
            self.set(self.w as i32 - 1, y as i32, Tile::Wall);
        }
    }

    /// Spiral out from `from` for the closest floor tile — the repair path
    /// when a layout's suggested start lands on a wall.
    fn nearest_floor(&self, from: (usize, usize)) -> Option<(usize, usize)> {
        for radius in 0..self.w.max(self.h) {
            let r = radius as i32;
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let x = from.0 as i32 + dx;
                    let y = from.1 as i32 + dy;
                    if self.get(x, y) == Tile::Floor {
                        return Some((x as usize, y as usize));
                    }
                }
            }
        }
        None
    }
}

/// An irregular scatter of clearings joined by narrow root bridges.
fn build_grove(b: &mut Builder, rng: &mut Rng, depth: u32) -> (usize, usize) {
    let rooms = (4 + depth as usize / 4).clamp(4, 7);
    let mut centers = Vec::new();
    for _ in 0..rooms {
        let cx = rng.range_i32(4, b.w as i32 - 5);
        let cy = rng.range_i32(4, b.h as i32 - 5);
        let rw = rng.range_i32(2, 4);
        let rh = rng.range_i32(2, 4);
        b.fill_rect(cx - rw, cy - rh, cx + rw, cy + rh, Tile::Floor);
        centers.push((cx, cy));
    }
    for i in 1..centers.len() {
        let horizontal_first = rng.chance(0.5);
        b.carve_path(centers[i - 1], centers[i], horizontal_first);
    }
    // A couple of cross-links so the grove is a loop, not a single road —
    // being able to double back matters when something is chasing you.
    for _ in 0..2 {
        let a = *rng.pick(&centers);
        let c = *rng.pick(&centers);
        b.carve_path(a, c, rng.chance(0.5));
    }
    // Mushroom pillars inside clearings.
    for &(cx, cy) in &centers {
        if rng.chance(0.7) {
            let px = cx + rng.range_i32(-1, 1);
            let py = cy + rng.range_i32(-1, 1);
            b.set(px, py, Tile::Wall);
        }
    }
    let (cx, cy) = centers[0];
    (cx as usize, cy as usize)
}

/// One long corridor with side pockets and gate posts, white light at the
/// far end.
fn build_tunnel(b: &mut Builder, rng: &mut Rng) -> (usize, usize) {
    let mid = (b.h / 2) as i32;
    b.fill_rect(2, mid - 1, b.w as i32 - 3, mid + 1, Tile::Floor);

    let mut x = 5;
    while x < b.w as i32 - 5 {
        let up = rng.chance(0.5);
        let py = if up { mid - 5 } else { mid + 3 };
        b.fill_rect(x - 1, py, x + 2, py + 2, Tile::Floor);
        // Connect the pocket to the corridor with a 1-tile neck.
        b.carve_path((x, mid), (x, if up { py + 2 } else { py }), false);
        x += rng.range_i32(5, 8);
    }

    // Gate posts: exactly one open tile at the corridor's walking row, so
    // the corridor still reads as a series of thresholds.
    let mut gx = 6;
    while gx < b.w as i32 - 6 {
        b.set(gx, mid - 1, Tile::Wall);
        b.set(gx, mid + 1, Tile::Wall);
        gx += 7;
    }
    (2, mid as usize)
}

/// Nested square rings, one door per ring, doors alternating sides.
fn build_cathedral(b: &mut Builder, rng: &mut Rng) -> (usize, usize) {
    let (w, h) = (b.w as i32, b.h as i32);
    b.fill_rect(1, 1, w - 2, h - 2, Tile::Floor);

    let mid = (b.w / 2) as i32;
    let mut ring = 4;
    let mut side = rng.below(4) as i32;
    while ring < b.w as i32 / 2 - 2 {
        for x in ring..=w - 1 - ring {
            b.set(x, ring, Tile::Wall);
            b.set(x, h - 1 - ring, Tile::Wall);
        }
        for y in ring..=h - 1 - ring {
            b.set(ring, y, Tile::Wall);
            b.set(w - 1 - ring, y, Tile::Wall);
        }
        // A two-tile door, on a different side each ring.
        let lo = mid - 1;
        let hi = mid;
        match side.rem_euclid(4) {
            0 => b.fill_rect(lo, ring, hi, ring, Tile::Floor),
            1 => b.fill_rect(w - 1 - ring, lo, w - 1 - ring, hi, Tile::Floor),
            2 => b.fill_rect(lo, h - 1 - ring, hi, h - 1 - ring, Tile::Floor),
            _ => b.fill_rect(ring, lo, ring, hi, Tile::Floor),
        }
        ring += 4;
        side += 1;
    }
    (mid as usize, 2)
}

/// A grid of square rooms joined by a spanning tree plus a few extra doors.
fn build_lattice(b: &mut Builder, rng: &mut Rng) -> (usize, usize) {
    let cell = 6i32;
    let cols = ((b.w as i32 - 4) / cell).max(2);
    let rows = ((b.h as i32 - 4) / cell).max(2);
    let mut rooms = Vec::new();
    for gy in 0..rows {
        for gx in 0..cols {
            let x0 = 3 + gx * cell;
            let y0 = 3 + gy * cell;
            if x0 + 3 >= b.w as i32 - 2 || y0 + 3 >= b.h as i32 - 2 {
                continue;
            }
            b.fill_rect(x0, y0, x0 + 3, y0 + 3, Tile::Floor);
            rooms.push((gx, gy, x0 + 1, y0 + 1));
        }
    }
    let center_of = |gx: i32, gy: i32| -> Option<(i32, i32)> {
        rooms
            .iter()
            .find(|r| r.0 == gx && r.1 == gy)
            .map(|r| (r.2, r.3))
    };

    // Randomized spanning tree over the room grid (nearest unvisited
    // neighbour), then a few extra links so the lattice has loops.
    let mut visited = vec![(0i32, 0i32)];
    let mut frontier = vec![(0i32, 0i32)];
    while let Some(&(gx, gy)) = frontier.first() {
        let mut neighbours = Vec::new();
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (gx + dx, gy + dy);
            if center_of(n.0, n.1).is_some() && !visited.contains(&n) {
                neighbours.push(n);
            }
        }
        if neighbours.is_empty() {
            frontier.remove(0);
            continue;
        }
        let next = *rng.pick(&neighbours);
        if let (Some(a), Some(c)) = (center_of(gx, gy), center_of(next.0, next.1)) {
            b.carve_path(a, c, rng.chance(0.5));
        }
        visited.push(next);
        frontier.push(next);
    }
    for _ in 0..(rooms.len() / 3).max(1) {
        let a = *rng.pick(&rooms);
        let c = *rng.pick(&rooms);
        b.carve_path((a.2, a.3), (c.2, c.3), rng.chance(0.5));
    }
    rooms
        .first()
        .map(|r| (r.2 as usize, r.3 as usize))
        .unwrap_or((3, 3))
}

/// BSP rooms with wide doorways and a void pond in the middle room.
fn build_garden(b: &mut Builder, rng: &mut Rng) -> (usize, usize) {
    let mut rooms: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut pending = vec![(2, 2, b.w as i32 - 3, b.h as i32 - 3, 0)];
    while let Some((x0, y0, x1, y1, depth)) = pending.pop() {
        let w = x1 - x0;
        let h = y1 - y0;
        let splittable = w > 12 || h > 12;
        if depth < 3 && splittable {
            if w > h {
                let cut = x0 + rng.range_i32(6, w - 6);
                pending.push((x0, y0, cut, y1, depth + 1));
                pending.push((cut + 1, y0, x1, y1, depth + 1));
            } else {
                let cut = y0 + rng.range_i32(6, h - 6);
                pending.push((x0, y0, x1, cut, depth + 1));
                pending.push((x0, cut + 1, x1, y1, depth + 1));
            }
        } else {
            rooms.push((x0, y0, x1, y1));
        }
    }
    for &(x0, y0, x1, y1) in &rooms {
        b.fill_rect(x0 + 1, y0 + 1, x1 - 1, y1 - 1, Tile::Floor);
    }
    // Wide (2-tile) doorways between consecutive rooms keep the garden open
    // enough to run through, unlike the grove's single-file bridges.
    for i in 1..rooms.len() {
        let a = rooms[i - 1];
        let c = rooms[i];
        let a_center = ((a.0 + a.2) / 2, (a.1 + a.3) / 2);
        let c_center = ((c.0 + c.2) / 2, (c.1 + c.3) / 2);
        let horizontal_first = rng.chance(0.5);
        b.carve_path(a_center, c_center, horizontal_first);
        if horizontal_first {
            for y in a_center.1.min(c_center.1)..=a_center.1.max(c_center.1) {
                b.set(c_center.0 + 1, y, Tile::Floor);
            }
        } else {
            for x in a_center.0.min(c_center.0)..=a_center.0.max(c_center.0) {
                b.set(x, c_center.1 + 1, Tile::Floor);
            }
        }
    }
    // The pond: punch the middle room into void but keep a ring of walkway
    // around it, so the way through is a detour, never a dead end.
    let target = ((b.w as i32 / 2), (b.h as i32 / 2));
    if let Some(room) = rooms.iter().min_by_key(|r| {
        let cx = (r.0 + r.2) / 2;
        let cy = (r.1 + r.3) / 2;
        (cx - target.0).abs() + (cy - target.1).abs()
    }) {
        let cx = (room.0 + room.2) / 2;
        let cy = (room.1 + room.3) / 2;
        let radius = (((room.2 - room.0).min(room.3 - room.1)) / 2 - 1).clamp(1, 3);
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= radius * radius {
                    b.set(cx + dx, cy + dy, Tile::Void);
                }
            }
        }
    }
    // Hedges.
    for _ in 0..rooms.len() / 2 {
        let room = *rng.pick(&rooms);
        let hx = rng.range_i32(room.0 + 1, room.2 - 1);
        let hy = rng.range_i32(room.1 + 1, room.3 - 1);
        b.fill_rect(hx, hy, hx + 1, hy, Tile::Wall);
    }
    rooms
        .first()
        .map(|r| (((r.0 + r.2) / 2) as usize, ((r.1 + r.3) / 2) as usize))
        .unwrap_or((3, 3))
}

/// Dense shelves and cross-aisles: the dream you get lost in on purpose.
fn build_library(b: &mut Builder, rng: &mut Rng) -> (usize, usize) {
    let (w, h) = (b.w as i32, b.h as i32);
    b.fill_rect(1, 1, w - 2, h - 2, Tile::Floor);
    let aisle_every = 9;
    let start_x = rng.below(3) as i32;
    let mut y = 3;
    while y < h - 3 {
        for x in 2..w - 2 {
            // Leave regular gaps as aisles, and stagger the gap columns by
            // row so no straight lane runs the whole library.
            if (x + start_x) % aisle_every < 7 {
                b.set(x, y, Tile::Wall);
            }
        }
        y += 3;
    }
    // A few cross-shelves for the same reason.
    let mut x = 4;
    while x < w - 4 {
        for sy in 2..h - 2 {
            if (sy + 1) % 6 != 0 {
                b.set(x, sy, Tile::Wall);
            }
        }
        x += 10;
    }
    (2, 2)
}

/// One open arena with four pillars and an inner walled ring with entrances.
fn build_arena(b: &mut Builder, rng: &mut Rng) -> (usize, usize) {
    let (w, h) = (b.w as i32, b.h as i32);
    b.fill_rect(1, 1, w - 2, h - 2, Tile::Floor);
    for (dx, dy) in [(3, 3), (-3, -3), (3, -3), (-3, 3)] {
        let px = w / 2 + dx * 2;
        let py = h / 2 + dy * 2;
        b.fill_rect(px, py, px + 1, py + 1, Tile::Wall);
    }
    // Decorative inner ring: four entrances, one per side, so it never
    // traps anything inside.
    let inset = 4;
    for x in inset..=w - 1 - inset {
        if (x - w / 2).abs() > 1 {
            b.set(x, inset, Tile::Wall);
            b.set(x, h - 1 - inset, Tile::Wall);
        }
    }
    for y in inset..=h - 1 - inset {
        if (y - h / 2).abs() > 1 {
            b.set(inset, y, Tile::Wall);
            b.set(w - 1 - inset, y, Tile::Wall);
        }
    }
    let _ = rng;
    (w as usize / 2, h as usize / 2)
}

/// Places every gameplay marker on genuinely reachable floor, honouring the
/// distance rules (shards spread out, portal far, wake near, enemies away
/// from the player's spawn).
fn place_markers(dream: &mut Dream, rng: &mut Rng) {
    let seen = reachable(dream, dream.start);
    let mut floors: Vec<(usize, usize)> = Vec::new();
    for y in 0..dream.height {
        for x in 0..dream.width {
            if seen[y][x] {
                floors.push((x, y));
            }
        }
    }
    if floors.is_empty() {
        // Only possible if the start repair also failed; keep the dream
        // consistent rather than indexing an empty list below.
        dream.portal = dream.start;
        dream.wake = dream.start;
        return;
    }

    // Wake door: close, but not on top of the player.
    let near: Vec<(usize, usize)> = floors
        .iter()
        .copied()
        .filter(|&t| {
            let d = Dream::distance(dream.start, t);
            (3..=8).contains(&d)
        })
        .collect();
    let wake_pool = if near.is_empty() { &floors } else { &near };
    dream.wake = *rng.pick(wake_pool);

    // Portal: as far from the start as the dream allows.
    let mut far = floors.clone();
    far.sort_by_key(|&t| std::cmp::Reverse(Dream::distance(dream.start, t)));
    let top = far.len().min(4);
    dream.portal = far[rng.below(top.max(1))];

    // Shards: farthest-point sampling, so they pull the player across the
    // whole layout instead of clustering in one clearing.
    let wanted = (3 + (dream.depth as usize) / 3).min(5);
    let mut taken: Vec<(usize, usize)> = vec![dream.start, dream.portal, dream.wake];
    for _ in 0..wanted {
        let mut best: Option<((usize, usize), usize)> = None;
        for &candidate in &floors {
            if taken.contains(&candidate) {
                continue;
            }
            let spread = taken
                .iter()
                .map(|&t| Dream::distance(t, candidate))
                .min()
                .unwrap_or(0);
            if best.map_or(true, |(_, best_spread)| spread > best_spread) {
                best = Some((candidate, spread));
            }
        }
        match best {
            Some((tile, _)) => {
                taken.push(tile);
                dream.shards.push(tile);
            }
            None => break,
        }
    }
    if dream.shards.is_empty() {
        dream.shards.push(dream.portal);
    }

    // Nightmare sigils: three, spread as far apart as the shards are.
    if dream.theme == Theme::Arena {
        let mut sigil_taken = taken.clone();
        for _ in 0..3 {
            let mut best: Option<((usize, usize), usize)> = None;
            for &candidate in &floors {
                if sigil_taken.contains(&candidate) {
                    continue;
                }
                let spread = sigil_taken
                    .iter()
                    .map(|&t| Dream::distance(t, candidate))
                    .min()
                    .unwrap_or(0);
                if best.map_or(true, |(_, best_spread)| spread > best_spread) {
                    best = Some((candidate, spread));
                }
            }
            match best {
                Some((tile, _)) => {
                    sigil_taken.push(tile);
                    dream.sigils.push(tile);
                }
                None => break,
            }
        }
    }

    // Enemies: never in the player's lap; prefer spread-out tiles.
    let count = if dream.theme == Theme::Arena {
        4
    } else {
        (2 + dream.depth as usize / 3).min(7)
    };
    let mut reserved = taken.clone();
    reserved.extend(dream.sigils.iter().copied());
    let mut spawn_pool: Vec<(usize, usize)> = floors
        .iter()
        .copied()
        .filter(|&t| Dream::distance(dream.start, t) >= 6 && !reserved.contains(&t))
        .collect();
    if spawn_pool.is_empty() {
        spawn_pool = floors
            .iter()
            .copied()
            .filter(|&t| Dream::distance(dream.start, t) >= 3 && !reserved.contains(&t))
            .collect();
    }
    rng.shuffle(&mut spawn_pool);
    for &candidate in &spawn_pool {
        if dream.enemy_spawns.len() >= count {
            break;
        }
        if dream
            .enemy_spawns
            .iter()
            .all(|&e| Dream::distance(e, candidate) >= 3)
        {
            dream.enemy_spawns.push(candidate);
        }
    }

    // Props hug edges (next to a wall, the border or a drop), which is where
    // scenery reads as deliberate rather than scattered.
    let mut props: Vec<(usize, usize)> = floors
        .iter()
        .copied()
        .filter(|&(x, y)| {
            if reserved.contains(&(x, y)) || dream.shards.contains(&(x, y)) {
                return false;
            }
            let mut edge = false;
            for dy in -1..=1i32 {
                for dx in -1..=1i32 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx as usize >= dream.width || ny as usize >= dream.height
                    {
                        edge = true;
                    } else if dream.tile(nx as usize, ny as usize) != Tile::Floor {
                        edge = true;
                    }
                }
            }
            edge
        })
        .collect();
    rng.shuffle(&mut props);
    props.truncate(28);
    dream.prop_spots = props;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilemaps_round_trip_through_ron() {
        let dream = generate(11, 3, Theme::Cathedral);
        let map = dream.tilemap();
        assert_eq!(map.name, dream.name);
        assert_eq!(map.tile_set.tile_size, TILE);
        assert_eq!(map.layers.len(), 1);
        assert_eq!(map.layers[0].tiles.len(), dream.width * dream.height);
        let ron = map.to_ron_string().expect("tilemap serializes");
        let loaded = engine::tilemap::Tilemap::from_ron_string(&ron).expect("tilemap parses");
        assert_eq!(loaded.layers[0].tiles, map.layers[0].tiles);
        for (index, tile) in dream.tiles.iter().enumerate() {
            let expected = match tile {
                Tile::Void => None,
                Tile::Floor => Some(0),
                Tile::Wall => Some(1),
            };
            assert_eq!(loaded.layers[0].tiles[index], expected);
        }
    }

    #[test]
    fn dreams_round_trip_through_ron() {
        let dream = generate(5, 6, Theme::Garden);
        let ron = dream.to_ron();
        let loaded = Dream::from_ron(&ron).expect("dream parses");
        assert_eq!(loaded, dream);
    }

    #[test]
    fn every_theme_is_playable_at_every_depth() {
        for theme in Theme::ALL {
            for depth in 1..=40u32 {
                let dream = generate(0xD00D, depth, theme);
                assert!(
                    dream.is_walkable(dream.start.0, dream.start.1),
                    "{theme:?} depth {depth}: start is not floor"
                );
                let seen = reachable(&dream, dream.start);
                let check = |tile: (usize, usize), what: &str| {
                    assert!(
                        seen[tile.1][tile.0],
                        "{theme:?} depth {depth}: {what} at {tile:?} unreachable"
                    );
                };
                check(dream.portal, "portal");
                check(dream.wake, "wake door");
                for &shard in &dream.shards {
                    check(shard, "shard");
                }
                for &sigil in &dream.sigils {
                    check(sigil, "sigil");
                }
                for &spawn in &dream.enemy_spawns {
                    check(spawn, "enemy spawn");
                }
                for &prop in &dream.prop_spots {
                    check(prop, "prop");
                }
                assert!(!dream.shards.is_empty(), "every dream has a shard");
                assert_eq!(dream.shards.len(), (3 + depth as usize / 3).min(5));
            }
        }
    }

    #[test]
    fn generation_is_deterministic() {
        for theme in Theme::ALL {
            let a = generate(0x5EED, 9, theme);
            let b = generate(0x5EED, 9, theme);
            assert_eq!(a, b, "{theme:?} is not deterministic");
        }
        // Depth and theme are part of the identity, not just the seed.
        assert_ne!(generate(1, 1, Theme::Grove), generate(1, 2, Theme::Grove));
        assert_ne!(generate(1, 1, Theme::Grove), generate(1, 1, Theme::Tunnel));
    }

    fn assert_covers_exactly(dream: &Dream, wanted: Tile) {
        let rects = merge_rects(dream, wanted);
        let mut hits = vec![0u32; dream.width * dream.height];
        for (x, y, w, h) in rects {
            assert!(w > 0 && h > 0);
            for dy in 0..h {
                for dx in 0..w {
                    assert!(x + dx < dream.width && y + dy < dream.height);
                    hits[(y + dy) * dream.width + x + dx] += 1;
                }
            }
        }
        for (index, tile) in dream.tiles.iter().enumerate() {
            if *tile == wanted {
                assert_eq!(
                    hits[index], 1,
                    "tile {index} of {wanted:?} not covered once"
                );
            } else {
                assert_eq!(hits[index], 0, "rectangle spilled over a {tile:?} tile");
            }
        }
    }

    #[test]
    fn merged_rectangles_are_exact_and_disjoint() {
        for theme in Theme::ALL {
            for depth in [1, 7, 15] {
                let dream = generate(0xBEEF, depth, theme);
                assert_covers_exactly(&dream, Tile::Floor);
                assert_covers_exactly(&dream, Tile::Wall);
            }
        }
    }

    #[test]
    fn borders_are_solid_walls() {
        for theme in Theme::ALL {
            let dream = generate(3, 4, theme);
            for x in 0..dream.width {
                assert_eq!(dream.tile(x, 0), Tile::Wall);
                assert_eq!(dream.tile(x, dream.height - 1), Tile::Wall);
            }
            for y in 0..dream.height {
                assert_eq!(dream.tile(0, y), Tile::Wall);
                assert_eq!(dream.tile(dream.width - 1, y), Tile::Wall);
            }
        }
    }

    #[test]
    fn dreams_grow_with_depth() {
        let shallow = generate(1, 1, Theme::Lattice);
        let deep = generate(1, 20, Theme::Lattice);
        assert!(deep.width > shallow.width);
        assert_eq!(generate(1, 40, Theme::Lattice).width, 39);
    }

    #[test]
    fn portal_is_away_from_the_start() {
        for theme in Theme::ALL {
            let dream = generate(0xABC, 5, theme);
            assert!(
                Dream::distance(dream.start, dream.portal) >= dream.width / 3,
                "{theme:?} portal is too close to the start"
            );
        }
    }

    #[test]
    fn the_fifth_depth_is_a_nightmare_with_three_sigils() {
        for seed in 0..12u64 {
            assert_eq!(theme_for(seed, 5), Theme::Arena);
            assert_eq!(theme_for(seed, 10), Theme::Arena);
        }
        let dream = generate(1, 5, Theme::Arena);
        assert_eq!(dream.theme, Theme::Arena);
        assert_eq!(dream.sigils.len(), 3);
        assert_eq!(dream.enemy_spawns.len(), 4);
    }

    #[test]
    fn atmospheric_themes_rotate() {
        let mut seen = std::collections::HashSet::new();
        for depth in 1..=12u32 {
            seen.insert(theme_for(99, depth));
        }
        assert!(seen.len() >= 4, "the depth rotation should feel varied");
    }

    #[test]
    fn names_are_varied_and_bounded() {
        let mut rng = Rng::new(77);
        let mut names = std::collections::HashSet::new();
        for _ in 0..500 {
            let name = dream_name(&mut rng, Theme::Library);
            assert!(!name.is_empty());
            assert!(name.len() <= 60);
            names.insert(name);
        }
        assert!(names.len() > 30, "the name grammar should stay fresh");
    }

    #[test]
    fn world_and_tile_coordinates_agree() {
        for (x, y) in [(0usize, 0usize), (3, 7), (12, 4)] {
            let center = tile_center(x, y);
            assert_eq!(world_to_tile(center), (x as i32, y as i32));
        }
    }

    #[test]
    fn reachability_ignores_void_and_walls() {
        let dream = generate(4, 2, Theme::Tunnel);
        let seen = reachable(&dream, dream.start);
        for y in 0..dream.height {
            for x in 0..dream.width {
                if seen[y][x] {
                    assert!(dream.is_walkable(x, y));
                }
            }
        }
        // A corner tile is always wall, so it must never be marked reachable.
        assert!(!seen[0][0]);
    }

    #[test]
    fn traits_are_serde_stable() {
        let dream = generate(8, 2, Theme::Grove);
        let ron = dream.to_ron();
        assert!(ron.contains("Grove"));
        let loaded = Dream::from_ron(&ron).unwrap();
        assert_eq!(loaded.theme, Theme::Grove);
        assert_eq!(loaded.tiles.len(), dream.width * dream.height);
    }
}
