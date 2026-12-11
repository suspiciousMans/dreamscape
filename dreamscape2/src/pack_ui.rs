//! Drawing the packs and their cards in the original game's pixel look: every
//! panel, wrapper, sprite and piece of art is built from whole cells on one
//! grid, with chipped corners, hard borders, chromatic-split titles and
//! scanlines. Card art is the dream's own colours and pattern, quantised to a
//! four-colour palette and seeded per card. Painter only.

use crate::dream::{Theme, ALL_THEMES};
use crate::flow::Flow;
use crate::meta::CardRarity;
use crate::packs::{CardKind, Pack, PackCard, PackSource, PACK_SIZE};
use crate::rng::Rng;
use crate::ui::Metrics;
use dust_engine::ui::egui::{epaint, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Vec2};

const PAPER: Color32 = Color32::from_rgb(240, 234, 220);
const DIM: Color32 = Color32::from_rgb(150, 146, 160);
const GOLD: Color32 = Color32::from_rgb(255, 215, 110);
const CHIP: Color32 = Color32::from_rgb(8, 4, 20);
const GHOST_A: Color32 = Color32::from_rgb(90, 255, 255);
const GHOST_B: Color32 = Color32::from_rgb(255, 70, 200);

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0].clamp(0.0, 1.0) * 255.0) as u8, (c[1].clamp(0.0, 1.0) * 255.0) as u8, (c[2].clamp(0.0, 1.0) * 255.0) as u8)
}
fn a(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}
fn mix(x: [f32; 3], y: [f32; 3], t: f32) -> [f32; 3] {
    [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t]
}

/// One cell, in pixels, at UI scale `u` (the original game's grid).
pub fn cell(u: f32) -> f32 {
    (3.0 * u).round().max(2.0)
}

pub fn rarity_color(r: CardRarity) -> Color32 {
    match r {
        CardRarity::Faint => Color32::from_rgb(190, 190, 205),
        CardRarity::Hazy => Color32::from_rgb(150, 210, 190),
        CardRarity::Vivid => Color32::from_rgb(110, 190, 255),
        CardRarity::Lucid => Color32::from_rgb(255, 120, 230),
        CardRarity::Prophetic => Color32::from_rgb(255, 170, 70),
        CardRarity::Fused => Color32::from_rgb(190, 150, 255),
        CardRarity::Resonant => Color32::from_rgb(255, 240, 150),
    }
}

/// Solid cells batched into one mesh: hard edges, nothing smoothed.
struct Cells {
    mesh: epaint::Mesh,
    origin: Pos2,
    c: f32,
}

impl Cells {
    fn new(origin: Pos2, c: f32) -> Self {
        Cells { mesh: epaint::Mesh::default(), origin: Pos2::new(origin.x.round(), origin.y.round()), c }
    }
    fn set(&mut self, x: i32, y: i32, col: Color32) {
        self.fill(x, y, 1, 1, col);
    }
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, col: Color32) {
        if col.a() == 0 || w <= 0 || h <= 0 {
            return;
        }
        let r = Rect::from_min_size(self.origin + Vec2::new(x as f32 * self.c, y as f32 * self.c), Vec2::new(w as f32 * self.c, h as f32 * self.c));
        self.mesh.add_colored_rect(r, col);
    }
    fn paint(self, p: &Painter) {
        if !self.mesh.is_empty() {
            p.add(Shape::mesh(self.mesh));
        }
    }
}

/// A panel with a hard border and chipped corners, `w` x `h` cells.
fn chip_panel(q: &mut Cells, x: i32, y: i32, w: i32, h: i32, edge: Color32, fill: Color32) {
    q.fill(x + 1, y, w - 2, h, fill);
    q.fill(x, y + 1, 1, h - 2, fill);
    q.fill(x + w - 1, y + 1, 1, h - 2, fill);
    q.fill(x + 1, y, w - 2, 1, edge);
    q.fill(x + 1, y + h - 1, w - 2, 1, edge);
    q.fill(x, y + 1, 1, h - 2, edge);
    q.fill(x + w - 1, y + 1, 1, h - 2, edge);
    // The faint inner line.
    let inner = a(edge, 0.3);
    q.fill(x + 2, y + 2, w - 4, 1, inner);
    q.fill(x + 2, y + h - 3, w - 4, 1, inner);
    q.fill(x + 2, y + 3, 1, h - 6, inner);
    q.fill(x + w - 3, y + 3, 1, h - 6, inner);
}

/// Stepped glow around a panel: rings of cells, fading out.
fn cell_glow(q: &mut Cells, x: i32, y: i32, w: i32, h: i32, col: Color32, k: f32) {
    for i in 1..=3 {
        let c = a(col, k * 0.45 / i as f32);
        q.fill(x - i + 1, y - i, w + 2 * i - 2, 1, c);
        q.fill(x - i + 1, y + h + i - 1, w + 2 * i - 2, 1, c);
        q.fill(x - i, y - i + 1, 1, h + 2 * i - 2, c);
        q.fill(x + w + i - 1, y - i + 1, 1, h + 2 * i - 2, c);
    }
}

/// Text with the chromatic split: a cyan and a magenta ghost either side.
fn split_text(p: &Painter, at: Pos2, align: Align2, s: &str, size: f32, core: Color32, split: f32) {
    let font = FontId::monospace(size);
    for (dx, g) in [(-split, GHOST_A), (split, GHOST_B)] {
        p.text(at + Vec2::new(dx, 0.0), align, s, font.clone(), a(g, 0.55 * core.a() as f32 / 255.0));
    }
    p.text(at, align, s, font, core);
}

fn text(p: &Painter, at: Pos2, align: Align2, s: &str, size: f32, col: Color32) -> Rect {
    p.text(at, align, s, FontId::monospace(size), col)
}

fn wrap(p: &Painter, at: Pos2, width: f32, s: &str, size: f32, col: Color32) -> f32 {
    let g = p.layout(s.to_string(), FontId::monospace(size), col, width);
    let h = g.size().y;
    p.galley(at, g, col);
    h
}

fn scanlines(p: &Painter, r: Rect, c: f32, alpha: u8) {
    let mut mesh = epaint::Mesh::default();
    let mut y = r.top() + c * 0.65;
    while y < r.bottom() {
        mesh.add_colored_rect(Rect::from_min_size(Pos2::new(r.left(), y), Vec2::new(r.width(), c * 0.35)), Color32::from_black_alpha(alpha));
        y += c * 2.0;
    }
    p.add(Shape::mesh(mesh));
}

fn hash(x: i32, y: i32, s: u64) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (s as u32) ^ ((s >> 32) as u32);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

/// The four-colour palette of a dream: dark, base, light, accent.
fn palette(theme: Theme, tint: Option<[f32; 3]>) -> [Color32; 4] {
    let s = theme.spec();
    let acc = tint.map_or(s.accent, |t| mix(s.accent, t, 0.45));
    [
        rgb(mix(s.floor, [0.02, 0.01, 0.06], 0.55)),
        rgb(mix(s.wall, s.sky_top, 0.4)),
        rgb(mix(s.sky_top, [1.0, 1.0, 1.0], 0.25)),
        rgb(mix(acc, [1.0, 1.0, 1.0], 0.2)),
    ]
}

/// Pattern `n` at cell (x, y): true where the pattern's ink falls.
fn pat(n: i32, x: i32, y: i32, seed: u64, t: i32) -> bool {
    let ph = (seed % 7) as i32;
    match n.rem_euclid(5) {
        0 => (x + y + ph + t).rem_euclid(6) < 2,
        1 => x.rem_euclid(5) == 2 && y.rem_euclid(5) == 2 || (hash(x / 5, y / 5, seed) % 9 == 0 && (x.rem_euclid(5) - 2).abs() + (y.rem_euclid(5) - 2).abs() <= 1),
        2 => {
            let cx = 6 + (seed % 20) as i32;
            let cy = 4 + ((seed >> 8) % 12) as i32;
            let d = (((x - cx) * (x - cx) + (y - cy) * (y - cy)) as f32).sqrt() as i32;
            (d + t).rem_euclid(4) < 1
        }
        3 => {
            let wave = ((x as f32 * 0.55 + ph as f32 + t as f32 * 0.5).sin() * 1.6).round() as i32;
            (y + wave).rem_euclid(5) == 0
        }
        _ => hash(x, y, seed) % 11 == 0 || (hash(x / 3, y / 3, seed ^ 5) % 13 == 0 && (x + y).rem_euclid(2) == 0),
    }
}

/// Little sprites, one char a cell: '#' fill, 'o' dark, '+' glint.
const EYE: [&str; 7] = ["...#####...", ".##.....##.", "#...ooo...#", "#..oo+oo..#", "#...ooo...#", ".##.....##.", "...#####..."];
const MOTH: [&str; 7] = ["#.........#", "##.#.#.#.##", "###.o#o.###", ".####o####.", "..##.o.##..", "..#..o..#..", "....o.o...."];
const DOOR: [&str; 9] = ["...###...", "..#ooo#..", ".#ooooo#.", ".#ooooo#.", ".#ooooo#.", ".#oooo+#.", ".#ooooo#.", ".#ooooo#.", "#########"];
const SHARD: [&str; 9] = ["....#....", "...##o...", "...#oo#..", "..##o##..", "..#oo##..", ".##o###..", "..#o##...", "..##o#...", "...##...."];
const MOON: [&str; 9] = ["...####..", ".####....", ".###.....", "####.....", "####.....", "####.....", ".###....+", ".#####...", "...####.."];

fn sprite_of(e: usize) -> &'static [&'static str] {
    match e % 5 {
        0 => &EYE,
        1 => &MOTH,
        2 => &DOOR,
        3 => &SHARD,
        _ => &MOON,
    }
}

fn emblem_index(theme: Theme) -> usize {
    ALL_THEMES.iter().position(|x| *x == theme).unwrap_or(0)
}

fn kind_sprite(k: CardKind) -> usize {
    match k {
        CardKind::Being | CardKind::Shadow => 0,
        CardKind::Turn | CardKind::Look => 1,
        CardKind::Place | CardKind::PlaneKey => 2,
        CardKind::Keepsake | CardKind::Echo => 3,
        _ => 4,
    }
}

/// Draw a sprite centred on cell (cx, cy), with a one-cell drop shadow.
fn sprite(q: &mut Cells, s: &[&str], cx: i32, cy: i32, fill: Color32, dark: Color32) {
    let h = s.len() as i32;
    let w = s[0].len() as i32;
    let (x0, y0) = (cx - w / 2, cy - h / 2);
    for (pass, dy) in [(0, 1), (1, 0)] {
        for (j, row) in s.iter().enumerate() {
            for (i, ch) in row.chars().enumerate() {
                let col = match (pass, ch) {
                    (_, '.') => continue,
                    (0, _) => Color32::from_black_alpha(110),
                    (_, '#') => fill,
                    (_, 'o') => dark,
                    _ => Color32::WHITE,
                };
                q.set(x0 + i as i32, y0 + j as i32 + dy, col);
            }
        }
    }
}

/// Paint a pixel-art window: the pattern in the palette, a seeded horizon and
/// a few floating shapes. `x, y, w, h` in cells.
#[allow(clippy::too_many_arguments)]
fn art(q: &mut Cells, x: i32, y: i32, w: i32, h: i32, pal: [Color32; 4], n: i32, seed: u64, tick: i32) {
    let mut rng = Rng::new(seed);
    let horizon = (h as f32 * rng.range(0.6, 0.8)) as i32;
    for j in 0..h {
        for i in 0..w {
            let below = j >= horizon;
            let on = pat(n, i, j, seed, if below { 0 } else { tick });
            let col = match (below, on) {
                (false, false) => {
                    if j < h / 3 {
                        pal[2]
                    } else {
                        pal[1]
                    }
                }
                (false, true) => a(pal[3], 0.75),
                // Dithered ground.
                (true, _) => {
                    if (i + j).rem_euclid(2) == 0 || j > horizon + 1 {
                        pal[0]
                    } else {
                        pal[1]
                    }
                }
            };
            q.set(x + i, y + j, col);
        }
    }
    for _ in 0..(2 + rng.below(3)) {
        let cx = (w as f32 * rng.range(0.15, 0.85)) as i32;
        let cy = (horizon as f32 * rng.range(0.2, 0.75)) as i32;
        let r = rng.range(1.5, 3.5) as i32;
        let shape = rng.below(3);
        for dj in -r..=r {
            for di in -r..=r {
                let inside = match shape {
                    0 => di * di + dj * dj <= r * r,
                    1 => true,
                    _ => di.abs() <= (dj + r) / 2,
                };
                let (px, py) = (cx + di, cy + dj);
                if inside && px >= 0 && py >= 0 && px < w && py < h {
                    q.set(x + px, y + py, if dj == -r || di == -r { Color32::from_white_alpha(230) } else { pal[3] });
                }
            }
        }
    }
}

/// A sealed pack, in pixels: crimped ends, the dream's pattern, an emblem
/// sprite, a stepped shine band, and five pips.
pub fn wrapper(p: &Painter, r: Rect, theme: Theme, seed: u64, found: bool, t: f32, still: bool) {
    let u = r.height() / 330.0;
    let c = cell(u);
    let w = (r.width() / c) as i32;
    let h = (r.height() / c) as i32;
    let mut q = Cells::new(r.min, c);
    let pal = palette(theme, None);
    let spec = theme.spec();
    let tick = if still { 0 } else { (t * 4.0) as i32 };
    let crimp = 4;
    let edge = rgb(mix(spec.accent, [0.12, 0.1, 0.18], 0.45));
    art(&mut q, 0, crimp, w, h - 2 * crimp, pal, spec.pattern, seed, tick);
    // Crimped ends: stepped teeth, a seam every fourth cell.
    for (band_y, toward_top) in [(0, true), (h - crimp, false)] {
        for i in 0..w {
            let tooth = (i.rem_euclid(4) - 2).abs();
            let depth = crimp - 1 - tooth.min(crimp - 1);
            let (y0, hh) = if toward_top { (band_y + crimp - 1 - depth, depth + 1) } else { (band_y, depth + 1) };
            q.fill(i, y0, 1, hh, if i.rem_euclid(4) == 0 { a(edge, 0.7) } else { edge });
        }
    }
    q.fill(0, crimp, 1, h - 2 * crimp, CHIP);
    q.fill(w - 1, crimp, 1, h - 2 * crimp, CHIP);
    // A dark disc for the emblem.
    let (ex, ey) = (w / 2, crimp + (h - 2 * crimp) * 2 / 5);
    let rr = (w / 4).max(6);
    for dj in -rr..=rr {
        for di in -rr..=rr {
            if di * di + dj * dj <= rr * rr {
                q.set(ex + di, ey + dj, Color32::from_rgba_unmultiplied(10, 8, 20, 150));
            }
        }
    }
    // Label band and pips.
    let by = h - crimp - 16;
    q.fill(1, by, w - 2, 9, Color32::from_rgba_unmultiplied(10, 8, 20, 200));
    q.fill(1, by, w - 2, 1, edge);
    q.fill(1, by + 8, w - 2, 1, edge);
    for i in 0..PACK_SIZE as i32 {
        q.fill(w / 2 - 9 + i * 4, by + 11, 2, 2, PAPER);
    }
    // The shine: a stepped diagonal band.
    let sweep = if still { w / 3 } else { ((t * 0.35 + (seed % 97) as f32 * 0.01) % 1.6 * w as f32) as i32 - w / 4 };
    for j in crimp..h - crimp {
        let x0 = sweep - (j - crimp) / 3;
        for i in x0..x0 + 5 {
            if i > 0 && i < w - 1 {
                q.set(i, j, Color32::from_white_alpha(if i == x0 + 2 { 60 } else { 34 }));
            }
        }
    }
    q.paint(p);
    // The emblem sprite, two cells a pixel.
    let mut big = Cells::new(r.min, c * 2.0);
    sprite(&mut big, sprite_of(emblem_index(theme)), ex / 2, ey / 2, rgb(mix(spec.accent, [1.0, 1.0, 1.0], 0.5)), CHIP);
    big.paint(p);
    let mid = r.left() + w as f32 * c * 0.5;
    split_text(p, Pos2::new(mid, r.top() + (by as f32 + 4.5) * c), Align2::CENTER_CENTER, &spec.name.to_uppercase(), 20.0 * u, PAPER, 1.0);
    text(p, Pos2::new(mid, r.top() + (crimp as f32 + 3.0) * c), Align2::CENTER_TOP, if found { "FOUND IN A DREAM" } else { "DREAMSCAPE" }, 16.0 * u, a(PAPER, 0.9));
}

/// A card's back: a dark chipped panel with the pixel eye.
pub fn card_back(p: &Painter, r: Rect, ink: Color32, t: f32) {
    let u = r.height() / 230.0;
    let c = cell(u);
    let (w, h) = ((r.width() / c) as i32, (r.height() / c) as i32);
    let mut q = Cells::new(r.min, c);
    chip_panel(&mut q, 0, 0, w, h, a(ink, 0.8), Color32::from_rgb(16, 12, 30));
    for j in (4..h - 4).step_by(4) {
        for i in (4..w - 4).step_by(4) {
            q.set(i + (j / 4) % 2 * 2, j, a(ink, 0.12));
        }
    }
    q.paint(p);
    let blink = (t * 0.5).fract() > 0.97;
    let mut big = Cells::new(r.min, c * 2.0);
    if !blink {
        sprite(&mut big, &EYE, w / 4, h / 4, a(ink, 0.9), Color32::from_rgb(120, 50, 210));
    }
    big.paint(p);
}

/// A card's face: chipped frame in its rarity colour, a pixel-art window, the
/// kind and rarity, its name and what it does.
pub fn card_face(p: &Painter, r: Rect, card: &PackCard, t: f32, glow: f32) {
    let u = r.height() / 230.0;
    let c = cell(u);
    let (w, h) = ((r.width() / c) as i32, (r.height() / c) as i32);
    let theme = card.theme();
    let spec = theme.spec();
    let kind = card.kind();
    let faded = matches!(card, PackCard::Faded { .. });
    let (name, body, seed): (String, String, u64) = match card {
        PackCard::Dream(d) => (d.name.clone(), format!("{}  depth {}", spec.name, d.depth), d.name.bytes().fold(d.depth as u64 + 1, |h, b| h.wrapping_mul(31).wrapping_add(b as u64))),
        PackCard::Faded { name, dust, .. } => (name.clone(), format!("faded into dust  +{dust}"), 1),
        PackCard::Extra(e) => (e.name.clone(), e.text.clone(), e.seed),
    };
    let edge = card.rarity().map_or(a(DIM, 0.5), rarity_color);
    let mut q = Cells::new(r.min, c);
    if glow > 0.0 {
        cell_glow(&mut q, 0, 0, w, h, edge, glow);
    }
    chip_panel(&mut q, 0, 0, w, h, edge, Color32::from_rgb(14, 11, 26));
    let (ax, ay, aw, ah) = (3, 9, w - 6, (h as f32 * 0.42) as i32);
    if faded {
        for j in 0..ah {
            for i in 0..aw {
                q.set(ax + i, ay + j, if hash(i, j, 3) % 7 == 0 { a(DIM, 0.25) } else { a(DIM, 0.08) });
            }
        }
    } else {
        let tint = if kind == CardKind::Dream { None } else { Some(kind.tint()) };
        art(&mut q, ax, ay, aw, ah, palette(theme, tint), spec.pattern + (seed % 5) as i32, seed, (t * 3.0) as i32);
    }
    let fr = a(edge, 0.7);
    q.fill(ax - 1, ay - 1, aw + 2, 1, fr);
    q.fill(ax - 1, ay + ah, aw + 2, 1, fr);
    q.fill(ax - 1, ay, 1, ah, fr);
    q.fill(ax + aw, ay, 1, ah, fr);
    q.paint(p);
    if !faded && kind != CardKind::Dream {
        let mut big = Cells::new(r.min, c * 2.0);
        sprite(&mut big, sprite_of(kind_sprite(kind)), (ax + aw / 2) / 2, (ay + ah / 2) / 2, rgb(mix(kind.tint(), [1.0, 1.0, 1.0], 0.2)), CHIP);
        big.paint(p);
    }
    let left = r.left() + 4.0 * c;
    let right = r.left() + (w as f32 - 4.0) * c;
    split_text(p, Pos2::new(left, r.top() + 2.5 * c), Align2::LEFT_TOP, kind.name(), 16.0 * u, rgb(kind.tint()), 0.8);
    if let Some(rar) = card.rarity() {
        text(p, Pos2::new(right, r.top() + 2.5 * c), Align2::RIGHT_TOP, rar.name(), 16.0 * u, edge);
    }
    let ty = r.top() + (ay + ah + 2) as f32 * c;
    let tw = (w - 8) as f32 * c;
    let nh = wrap(p, Pos2::new(left, ty), tw, &name, 18.0 * u, if faded { a(DIM, 0.8) } else { PAPER });
    wrap(p, Pos2::new(left, ty + nh + c), tw, &body, 15.0 * u, a(DIM, 0.95));
    if let PackCard::Dream(d) = card {
        let by = r.top() + (h as f32 - 3.0) * c;
        text(p, Pos2::new(left, by), Align2::LEFT_BOTTOM, &format!("DREAD {}", d.dread), 15.0 * u, Color32::from_rgb(255, 100, 110));
        text(p, Pos2::new(right, by), Align2::RIGHT_BOTTOM, &format!("DRIFT {}", d.drift), 15.0 * u, Color32::from_rgb(130, 235, 255));
    }
}

fn backdrop(p: &Painter, m: &Metrics) {
    p.rect_filled(Rect::from_min_size(Pos2::ZERO, Vec2::new(m.w, m.h)), 0.0, Color32::from_rgba_unmultiplied(8, 4, 20, 225));
}

/// Waking: the night's sealed packs. Pick one; the others fade.
pub fn draw_packs(p: &Painter, m: &Metrics, f: &Flow, t: f32) {
    let u = m.u;
    let c = cell(u);
    let still = f.save.settings.reduced_motion;
    backdrop(p, m);
    let ink = crate::ui::ink(f);
    split_text(p, Pos2::new(m.w * 0.5, 30.0 * u), Align2::CENTER_TOP, "THE NIGHT LEFT YOU SOME PACKS", 38.0 * u, ink, 2.0 * u);
    text(p, Pos2::new(m.w * 0.5, 72.0 * u), Align2::CENTER_TOP, "open one. the others fade with the dark.", 22.0 * u, a(DIM, 0.95));
    let n = f.offers.len().max(1);
    let pw = (210.0 * u / c).round() * c;
    let ph = (330.0 * u / c).round() * c;
    let gap = 70.0 * u;
    let total = n as f32 * pw + (n as f32 - 1.0) * gap;
    for (i, pack) in f.offers.iter().enumerate() {
        let on = i == f.cursor.min(n - 1);
        let bob = if on && !still { ((t * 2.0).sin() * 1.5).round() * c } else { 0.0 };
        let lift = if on { 6.0 * c + bob } else { 0.0 };
        let x = ((m.w * 0.5 - total * 0.5 + i as f32 * (pw + gap)) / c).round() * c;
        let r = Rect::from_min_size(Pos2::new(x, (128.0 * u / c).round() * c - lift), Vec2::new(pw, ph));
        if on {
            let mut q = Cells::new(r.min, c);
            cell_glow(&mut q, 0, 0, (pw / c) as i32, (ph / c) as i32, rgb(pack.theme.spec().accent), 1.0);
            q.paint(p);
        }
        wrapper(p, r, pack.theme, pack.seed, pack.source == PackSource::Found, t + i as f32 * 0.7, still);
        if !on {
            p.rect_filled(r, 0.0, a(Color32::BLACK, 0.4));
        } else {
            // The pointer: a pixel arrow over the chosen pack.
            let mut q = Cells::new(Pos2::new(r.center().x - 3.5 * c, r.top() - 6.0 * c), c);
            for j in 0..4 {
                q.fill(j, j, 7 - 2 * j, 1, ink);
            }
            q.paint(p);
        }
        info(p, Pos2::new(r.center().x, r.bottom() + 22.0 * u + lift), pack, f, u, on);
    }
    let pity = f.save.lottery.dry_packs;
    text(p, Pos2::new(40.0 * u, m.h - 28.0 * u), Align2::LEFT_BOTTOM, &format!("dry packs in a row: {pity} / {}  (the fifth holds a Lucid dream)", crate::retention::PACK_PITY + 1), 19.0 * u, a(DIM, 0.85));
    text(p, Pos2::new(m.w - 40.0 * u, m.h - 28.0 * u), Align2::RIGHT_BOTTOM, "LEFT / RIGHT choose    ENTER tear it open", 22.0 * u, a(PAPER, if (t * 2.0) as i32 % 2 == 0 { 0.95 } else { 0.65 }));
    scanlines(p, Rect::from_min_size(Pos2::ZERO, Vec2::new(m.w, m.h)), c, 26);
}

fn info(p: &Painter, at: Pos2, pack: &Pack, f: &Flow, u: f32, on: bool) {
    let alpha = if on { 1.0 } else { 0.55 };
    let mut y = at.y;
    let mut line = |s: &str, col: Color32, size: f32| {
        text(p, Pos2::new(at.x, y), Align2::CENTER_TOP, s, size * u, a(col, alpha));
        y += (size + 4.0) * u;
    };
    line(if pack.source == PackSource::Found { "carried out of a dream" } else { "from last night" }, if pack.source == PackSource::Found { GOLD } else { DIM }, 19.0);
    let d = pack.dream_slots();
    line(&format!("{} dream{}  +  {} other cards", d, if d == 1 { "" } else { "s" }, PACK_SIZE - d), PAPER, 20.0);
    if let (Some(run), Some(rec)) = (f.waking_run.as_ref(), pack.dreams.first()) {
        let pc = (crate::packs::memory_chance(rec, run) * 100.0).round();
        line(&format!("each dream remembered: {pc}%"), DIM, 18.0);
    }
    if let Some(k) = pack.peek() {
        line(&format!("you felt its rare card: {}", k.name()), rgb(k.tint()), 19.0);
    }
}

/// Opening the chosen pack: the cards come out face down and turn over one by
/// one, the rare slot last.
pub fn draw_opening(p: &Painter, m: &Metrics, f: &Flow, t: f32) {
    let u = m.u;
    let c = cell(u);
    let still = f.save.settings.reduced_motion;
    backdrop(p, m);
    let ink = crate::ui::ink(f);
    let n = f.opened.len();
    let theme = f.opened.first().map_or(Theme::Lobby, |c| c.theme());
    split_text(p, Pos2::new(m.w * 0.5, 28.0 * u), Align2::CENTER_TOP, &format!("{} · OPENED", theme.spec().name.to_uppercase()), 34.0 * u, ink, 2.0 * u);
    let cw = (176.0 * u / c).round() * c;
    let ch = (252.0 * u / c).round() * c;
    let gap = (22.0 * u / c).round() * c;
    let total = n as f32 * cw + (n as f32 - 1.0).max(0.0) * gap;
    let out = if still { 1.0 } else { (f.screen_t / 0.8).clamp(0.0, 1.0) };
    let ease = 1.0 - (1.0 - out).powi(3);
    let top = (116.0 * u / c).round() * c;
    let home = Pos2::new(m.w * 0.5 - cw * 0.5, top);
    for (i, card) in f.opened.iter().enumerate() {
        let x = m.w * 0.5 - total * 0.5 + i as f32 * (cw + gap);
        let pos = home + (Pos2::new(x, top) - home) * ease;
        let pos = Pos2::new((pos.x / c).round() * c, (pos.y / c).round() * c);
        let rare = i + 1 == n;
        let r = Rect::from_min_size(pos - Vec2::new(0.0, if rare && i < f.reveal { 3.0 * c } else { 0.0 }), Vec2::new(cw, ch));
        if i < f.reveal {
            let glow = match card.rarity() {
                Some(r) if r >= CardRarity::Lucid => 0.8 + if still { 0.0 } else { 0.2 * (t * 3.0).sin() },
                Some(r) if r >= CardRarity::Vivid => 0.45,
                _ => 0.0,
            };
            card_face(p, r, card, if still { 0.0 } else { t }, glow);
        } else {
            card_back(p, r, ink, if still { 0.0 } else { t });
            if i == f.reveal && f.screen_t > 0.9 && (t * 3.0) as i32 % 2 == 0 {
                let mut q = Cells::new(r.min, c);
                cell_glow(&mut q, 0, 0, (cw / c) as i32, (ch / c) as i32, PAPER, 0.8);
                q.paint(p);
            }
        }
    }
    if out < 1.0 {
        let r = Rect::from_min_size(home + Vec2::new(-5.0 * c, 13.0 * c + (ease * 100.0).round() * c), Vec2::new(cw + 10.0 * c, (300.0 * u / c).round() * c));
        wrapper(p, r, theme, 1, false, t, still);
    }
    let y = top + ch + 40.0 * u;
    if f.reveal >= n && n > 0 {
        let dreams = f.opened.iter().filter(|c| matches!(c, PackCard::Dream(_))).count();
        let other = f.opened.iter().filter(|c| matches!(c, PackCard::Extra(_))).count();
        let dust: i32 = f.opened.iter().map(|c| if let PackCard::Faded { dust, .. } = c { *dust } else { 0 }).sum();
        let mut s = format!("{dreams} to the booklet   ·   {other} to the collection");
        if dust > 0 {
            s.push_str(&format!("   ·   +{dust} dust"));
        }
        text(p, Pos2::new(m.w * 0.5, y), Align2::CENTER_TOP, &s, 24.0 * u, PAPER);
        if let Some(PackCard::Extra(e)) = f.opened.last() {
            text(p, Pos2::new(m.w * 0.5, y + 32.0 * u), Align2::CENTER_TOP, &format!("the {} goes to {}", e.kind.name().to_lowercase(), e.kind.home()), 20.0 * u, a(DIM, 0.95));
        }
    }
    let msg = if f.reveal + 1 == n { "ENTER: the rare one" } else if f.reveal < n { "ENTER: turn over" } else { "ENTER: back to the menu" };
    text(p, Pos2::new(m.w * 0.5, m.h - 40.0 * u), Align2::CENTER_BOTTOM, msg, 26.0 * u, a(PAPER, if (t * 2.0) as i32 % 2 == 0 { 0.9 } else { 0.6 }));
    scanlines(p, Rect::from_min_size(Pos2::ZERO, Vec2::new(m.w, m.h)), c, 26);
}
