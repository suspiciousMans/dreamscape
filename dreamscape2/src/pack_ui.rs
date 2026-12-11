//! Drawing the packs and their cards: foil wrappers with crimped ends, and card
//! faces whose art is made from the dream's own colours and pattern, seeded per
//! card so no two look alike. Painter only; nothing here changes game state.

use crate::dream::{Theme, ALL_THEMES};
use crate::flow::Flow;
use crate::meta::CardRarity;
use crate::packs::{CardKind, Pack, PackCard, PackSource, PACK_SIZE};
use crate::rng::Rng;
use crate::ui::{text, wrap, Metrics};
use dust_engine::ui::egui::{epaint, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

const PAPER: Color32 = Color32::from_rgb(240, 234, 220);
const DIM: Color32 = Color32::from_rgb(150, 146, 160);
const GOLD: Color32 = Color32::from_rgb(255, 215, 110);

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

/// A four-corner gradient quad (top colours, bottom colours).
fn quad(p: &Painter, pts: [Pos2; 4], cols: [Color32; 4]) {
    let mut m = epaint::Mesh::default();
    for i in 0..4 {
        m.colored_vertex(pts[i], cols[i]);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

fn vgrad(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    quad(p, [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], [top, top, bottom, bottom]);
}

/// The theme's procedural pattern, in `ink`, clipped to `r`.
fn pattern(p: &Painter, r: Rect, theme: Theme, seed: u64, ink: Color32, t: f32) {
    pattern_n(p, r, theme.spec().pattern, seed, ink, t)
}

/// Pattern `n` (any integer; five kinds), seeded.
fn pattern_n(p: &Painter, r: Rect, n: i32, seed: u64, ink: Color32, t: f32) {
    let p = p.with_clip_rect(r);
    let mut rng = Rng::new(seed ^ 0x7A77E2);
    let w = r.width();
    let h = r.height();
    let s = (w.min(h) / 60.0).max(0.5);
    match n.rem_euclid(5) {
        0 => {
            // Diagonal stripes.
            let n = 6 + rng.below(6);
            for i in 0..n * 2 {
                let x = r.left() + (i as f32 / n as f32) * w - w * 0.5;
                p.line_segment([Pos2::new(x, r.bottom()), Pos2::new(x + h * 0.7, r.top())], Stroke::new(2.0 * s, ink));
            }
        }
        1 => {
            // A grid of dots, some swollen.
            let n = 5 + rng.below(4);
            for i in 0..n {
                for j in 0..(n * 3 / 2) {
                    let c = Pos2::new(r.left() + (i as f32 + 0.5) * w / n as f32, r.top() + (j as f32 + 0.5) * h / (n * 3 / 2) as f32);
                    let big = rng.chance(0.18);
                    p.circle_filled(c, if big { 3.5 * s } else { 1.4 * s }, ink);
                }
            }
        }
        2 => {
            // Rings from a seeded centre.
            let c = Pos2::new(r.left() + w * rng.range(0.2, 0.8), r.top() + h * rng.range(0.2, 0.8));
            for k in 1..14 {
                p.circle_stroke(c, k as f32 * 6.0 * s + (t * 3.0).sin() * s, Stroke::new(1.3 * s, ink));
            }
        }
        3 => {
            // Waves.
            let n = 7 + rng.below(5);
            let ph = rng.range(0.0, 6.28);
            for k in 0..n {
                let y0 = r.top() + (k as f32 + 0.5) * h / n as f32;
                let pts: Vec<Pos2> = (0..=24).map(|i| {
                    let x = r.left() + i as f32 / 24.0 * w;
                    Pos2::new(x, y0 + (i as f32 * 0.6 + ph + k as f32).sin() * 3.0 * s)
                }).collect();
                p.add(Shape::line(pts, Stroke::new(1.5 * s, ink)));
            }
        }
        _ => {
            // Scattered shards.
            for _ in 0..18 {
                let c = Pos2::new(r.left() + w * rng.f(), r.top() + h * rng.f());
                let rr = rng.range(2.0, 7.0) * s;
                let pts = vec![c + Vec2::new(0.0, -rr), c + Vec2::new(rr * 0.6, 0.0), c + Vec2::new(0.0, rr), c + Vec2::new(-rr * 0.6, 0.0)];
                p.add(Shape::convex_polygon(pts, ink, Stroke::NONE));
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Emblem {
    Eye,
    Moth,
    Door,
    Shard,
    Crescent,
}

fn emblem_of(theme: Theme) -> Emblem {
    let i = ALL_THEMES.iter().position(|x| *x == theme).unwrap_or(0);
    [Emblem::Eye, Emblem::Moth, Emblem::Door, Emblem::Shard, Emblem::Crescent][i % 5]
}

fn emblem(p: &Painter, c: Pos2, r: f32, e: Emblem, fill: Color32, dark: Color32, t: f32) {
    match e {
        Emblem::Eye => {
            let pts: Vec<Pos2> = (0..32).map(|i| {
                let a = i as f32 / 32.0 * std::f32::consts::TAU;
                Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r * 0.48 * a.sin().abs().sqrt())
            }).collect();
            p.add(Shape::convex_polygon(pts, fill, Stroke::new(r * 0.06, dark)));
            let look = Vec2::new((t * 0.7).sin() * r * 0.18, 0.0);
            p.circle_filled(c + look, r * 0.34, dark);
            p.circle_filled(c + look, r * 0.14, fill);
        }
        Emblem::Moth => {
            for sx in [-1.0f32, 1.0] {
                let flap = 1.0 - 0.12 * (t * 3.0).sin().abs();
                p.add(Shape::convex_polygon(vec![c, c + Vec2::new(sx * r * flap, -r * 0.75), c + Vec2::new(sx * r * 0.9 * flap, r * 0.1)], fill, Stroke::new(r * 0.04, dark)));
                p.add(Shape::convex_polygon(vec![c, c + Vec2::new(sx * r * 0.7 * flap, r * 0.2), c + Vec2::new(sx * r * 0.35 * flap, r * 0.75)], fill, Stroke::new(r * 0.04, dark)));
                p.circle_filled(c + Vec2::new(sx * r * 0.55 * flap, -r * 0.32), r * 0.12, dark);
            }
            p.add(Shape::convex_polygon(vec![c + Vec2::new(0.0, -r * 0.45), c + Vec2::new(r * 0.08, 0.0), c + Vec2::new(0.0, r * 0.6), c + Vec2::new(-r * 0.08, 0.0)], dark, Stroke::NONE));
        }
        Emblem::Door => {
            let rect = Rect::from_center_size(c + Vec2::new(0.0, r * 0.15), Vec2::new(r * 0.9, r * 1.4));
            p.rect_filled(rect, r * 0.05, fill);
            p.circle_filled(Pos2::new(rect.center().x, rect.top()), r * 0.45, fill);
            let inner = rect.shrink(r * 0.12);
            let glow = 0.5 + 0.5 * (t * 1.5).sin();
            p.rect_filled(inner, 0.0, a(dark, 0.7 + 0.3 * glow));
            p.circle_filled(Pos2::new(inner.right() - r * 0.12, inner.center().y), r * 0.06, fill);
        }
        Emblem::Shard => {
            let s = 1.0 + 0.05 * (t * 2.0).sin();
            let pts = vec![c + Vec2::new(0.0, -r * s), c + Vec2::new(r * 0.55, -r * 0.1), c + Vec2::new(r * 0.2, r * s), c + Vec2::new(-r * 0.3, r * 0.7), c + Vec2::new(-r * 0.5, -r * 0.2)];
            p.add(Shape::convex_polygon(pts, fill, Stroke::new(r * 0.05, dark)));
            p.line_segment([c + Vec2::new(0.0, -r * s), c + Vec2::new(-r * 0.05, r * 0.4)], Stroke::new(r * 0.04, dark));
        }
        Emblem::Crescent => {
            p.circle_filled(c, r * 0.8, fill);
            p.circle_filled(c + Vec2::new(r * 0.35, -r * 0.2), r * 0.7, dark);
            for k in 0..3 {
                let a = t * 0.6 + k as f32 * 2.1;
                p.circle_filled(c + Vec2::new(a.cos() * r * 1.05, a.sin() * r * 1.05), r * 0.07, fill);
            }
        }
    }
}

/// A sealed pack: a foil wrapper with crimped ends, the dream's colours and pattern,
/// an emblem, a sweeping shine, and five pips for five cards.
pub fn wrapper(p: &Painter, r: Rect, pack_theme: Theme, seed: u64, found: bool, t: f32, still: bool) {
    let spec = pack_theme.spec();
    let crimp = r.height() * 0.06;
    let body = Rect::from_min_max(Pos2::new(r.left(), r.top() + crimp), Pos2::new(r.right(), r.bottom() - crimp));
    let top = mix(spec.sky_top, spec.accent, 0.35);
    let bottom = mix(spec.floor, [0.05, 0.04, 0.1], 0.35);
    vgrad(p, body, rgb(top), rgb(bottom));
    pattern(p, body, pack_theme, seed, a(rgb(mix(spec.accent, [1.0, 1.0, 1.0], 0.3)), 0.22), if still { 0.0 } else { t });
    // Crimped ends: a strip of teeth, darker foil.
    let teeth = 16;
    let tw = r.width() / teeth as f32;
    let edge = rgb(mix(spec.accent, [0.15, 0.12, 0.2], 0.45));
    for (y0, y1) in [(r.top() + crimp, r.top()), (r.bottom() - crimp, r.bottom())] {
        p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), y0.min(y1 + (y0 - y1) * 0.45)), Pos2::new(r.right(), y0.max(y1 + (y0 - y1) * 0.45))), 0.0, edge);
        for i in 0..teeth {
            let x = r.left() + i as f32 * tw;
            let mid = y1 + (y0 - y1) * 0.45;
            p.add(Shape::convex_polygon(vec![Pos2::new(x, mid), Pos2::new(x + tw * 0.5, y1), Pos2::new(x + tw, mid)], edge, Stroke::NONE));
        }
        for i in 0..teeth {
            let x = r.left() + (i as f32 + 0.5) * tw;
            p.line_segment([Pos2::new(x, y0), Pos2::new(x, y0 + (y1 - y0) * 0.5)], Stroke::new(1.0, a(Color32::BLACK, 0.25)));
        }
    }
    // Label band.
    let band = Rect::from_min_size(Pos2::new(body.left(), body.bottom() - body.height() * 0.22), Vec2::new(body.width(), body.height() * 0.15));
    p.rect_filled(band, 0.0, a(Color32::from_rgb(10, 8, 20), 0.72));
    let u = r.height() / 330.0;
    text(p, band.center(), Align2::CENTER_CENTER, &spec.name.to_uppercase(), 21.0 * u, PAPER);
    text(p, Pos2::new(body.center().x, body.top() + 14.0 * u), Align2::CENTER_TOP, if found { "FOUND IN A DREAM" } else { "DREAMSCAPE" }, 17.0 * u, a(PAPER, 0.85));
    // Emblem.
    let ec = Pos2::new(body.center().x, body.top() + body.height() * 0.42);
    let er = body.width() * 0.3;
    p.circle_filled(ec, er * 1.25, a(Color32::from_rgb(10, 8, 20), 0.35));
    emblem(p, ec, er, emblem_of(pack_theme), rgb(mix(spec.accent, [1.0, 1.0, 1.0], 0.5)), rgb(mix(spec.floor, [0.02, 0.02, 0.05], 0.6)), if still { 0.0 } else { t });
    // Pips: five cards.
    for i in 0..PACK_SIZE {
        let x = body.center().x + (i as f32 - 2.0) * 12.0 * u;
        p.circle_filled(Pos2::new(x, band.bottom() + 12.0 * u), 3.2 * u, a(PAPER, 0.8));
    }
    // The shine: a slanted band sweeping across the foil.
    let sweep = if still { 0.3 } else { ((t * 0.35 + (seed % 97) as f32 * 0.01) % 1.6) - 0.3 };
    let x0 = body.left() + sweep * body.width();
    let bw = body.width() * 0.18;
    let p2 = p.with_clip_rect(r);
    quad(&p2, [Pos2::new(x0, body.top()), Pos2::new(x0 + bw, body.top()), Pos2::new(x0 + bw - body.height() * 0.35, body.bottom()), Pos2::new(x0 - body.height() * 0.35, body.bottom())], [a(Color32::WHITE, 0.0), a(Color32::WHITE, 0.28), a(Color32::WHITE, 0.0), a(Color32::WHITE, 0.0)]);
    p.rect_stroke(body, 0.0, Stroke::new(1.5 * u, a(Color32::BLACK, 0.5)));
}

/// A card's back: dark, with the eye.
pub fn card_back(p: &Painter, r: Rect, ink: Color32, t: f32) {
    let u = r.height() / 230.0;
    p.rect_filled(r, 6.0 * u, Color32::from_rgb(16, 12, 30));
    p.rect_stroke(r.shrink(5.0 * u), 4.0 * u, Stroke::new(1.5 * u, a(ink, 0.6)));
    pattern(p, r.shrink(8.0 * u), Theme::Lobby, 7, a(ink, 0.12), t);
    emblem(p, r.center(), r.width() * 0.28, Emblem::Eye, a(ink, 0.8), Color32::from_rgb(16, 12, 30), t);
}

/// A card's face. Its art is the dream's colours and pattern, seeded by the card.
pub fn card_face(p: &Painter, r: Rect, c: &PackCard, t: f32, glow: f32) {
    let u = r.height() / 230.0;
    let theme = c.theme();
    let spec = theme.spec();
    let kind = c.kind();
    let (name, body, seed): (String, String, u64) = match c {
        PackCard::Dream(d) => (d.name.clone(), format!("{}  ·  depth {}", spec.name, d.depth), d.name.bytes().fold(d.depth as u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64))),
        PackCard::Faded { name, dust, .. } => (name.clone(), format!("faded into dust  +{dust}"), 1),
        PackCard::Extra(e) => (e.name.clone(), e.text.clone(), e.seed),
    };
    let edge = c.rarity().map_or(a(DIM, 0.5), rarity_color);
    if glow > 0.0 {
        for k in 1..6 {
            p.rect_stroke(r.expand(k as f32 * 3.0 * u), 8.0 * u, Stroke::new(2.0 * u, a(edge, glow * 0.22 / k as f32 * 2.0)));
        }
    }
    p.rect_filled(r, 6.0 * u, Color32::from_rgb(14, 11, 26));
    // The art window.
    let art = Rect::from_min_size(r.left_top() + Vec2::new(8.0 * u, 26.0 * u), Vec2::new(r.width() - 16.0 * u, r.height() * 0.46));
    if matches!(c, PackCard::Faded { .. }) {
        vgrad(p, art, a(DIM, 0.15), a(DIM, 0.04));
    } else {
        let tint = kind.tint();
        let top = mix(spec.sky_top, tint, if kind == CardKind::Dream { 0.1 } else { 0.4 });
        vgrad(p, art, rgb(top), rgb(mix(spec.floor, [0.03, 0.02, 0.06], 0.3)));
        // Each card picks its own of the five patterns, so a pack is never five of the same.
        pattern_n(p, art, spec.pattern + (seed % 5) as i32, seed, a(rgb(mix(spec.accent, [1.0, 1.0, 1.0], 0.3)), 0.3), t);
        let mut rng = Rng::new(seed);
        // A seeded horizon and a few floating shapes: each card its own small dream.
        let hy = art.top() + art.height() * rng.range(0.55, 0.8);
        p.rect_filled(Rect::from_min_max(Pos2::new(art.left(), hy), art.right_bottom()), 0.0, a(rgb(spec.floor), 0.75));
        for _ in 0..(2 + rng.below(3)) {
            let cx = art.left() + art.width() * rng.range(0.15, 0.85);
            let cy = art.top() + art.height() * rng.range(0.15, 0.6);
            let rr = art.width() * rng.range(0.05, 0.14);
            let bob = (t * 1.3 + cx).sin() * 2.0 * u;
            let col = a(rgb(mix(spec.accent, tint, 0.4)), 0.9);
            match rng.below(3) {
                0 => {
                    p.circle_filled(Pos2::new(cx, cy + bob), rr, col);
                }
                1 => {
                    p.rect_filled(Rect::from_center_size(Pos2::new(cx, cy + bob), Vec2::new(rr * 1.6, rr * 1.6)), 0.0, col);
                }
                _ => {
                    p.add(Shape::convex_polygon(vec![Pos2::new(cx, cy - rr + bob), Pos2::new(cx + rr, cy + rr + bob), Pos2::new(cx - rr, cy + rr + bob)], col, Stroke::NONE));
                }
            }
        }
        if kind != CardKind::Dream {
            emblem(p, art.center(), art.width() * 0.16, match kind {
                CardKind::Being | CardKind::Shadow => Emblem::Eye,
                CardKind::Keepsake | CardKind::Echo => Emblem::Shard,
                CardKind::Place | CardKind::PlaneKey => Emblem::Door,
                CardKind::Turn | CardKind::Look => Emblem::Moth,
                _ => Emblem::Crescent,
            }, a(rgb(tint), 0.95), Color32::from_rgb(14, 11, 26), t);
        }
    }
    p.rect_stroke(art, 0.0, Stroke::new(1.0 * u, a(edge, 0.6)));
    // Kind banner and rarity.
    text(p, r.left_top() + Vec2::new(10.0 * u, 6.0 * u), Align2::LEFT_TOP, kind.name(), 17.0 * u, rgb(kind.tint()));
    if let Some(rar) = c.rarity() {
        text(p, r.right_top() + Vec2::new(-10.0 * u, 6.0 * u), Align2::RIGHT_TOP, rar.name(), 17.0 * u, edge);
    }
    let ty = art.bottom() + 6.0 * u;
    let h = wrap(p, Pos2::new(r.left() + 10.0 * u, ty), r.width() - 20.0 * u, &name, 19.0 * u, if matches!(c, PackCard::Faded { .. }) { a(DIM, 0.8) } else { PAPER });
    wrap(p, Pos2::new(r.left() + 10.0 * u, ty + h + 2.0 * u), r.width() - 20.0 * u, &body, 16.0 * u, a(DIM, 0.95));
    if let PackCard::Dream(d) = c {
        text(p, r.left_bottom() + Vec2::new(10.0 * u, -6.0 * u), Align2::LEFT_BOTTOM, &format!("DREAD {}", d.dread), 16.0 * u, Color32::from_rgb(255, 100, 110));
        text(p, r.right_bottom() + Vec2::new(-10.0 * u, -6.0 * u), Align2::RIGHT_BOTTOM, &format!("DRIFT {}", d.drift), 16.0 * u, Color32::from_rgb(130, 235, 255));
    }
    p.rect_stroke(r, 6.0 * u, Stroke::new(2.5 * u, edge));
}

/// Waking: the night's sealed packs. Pick one; the others fade.
pub fn draw_packs(p: &Painter, m: &Metrics, f: &Flow, t: f32) {
    let u = m.u;
    let still = f.save.settings.reduced_motion;
    p.rect_filled(Rect::from_min_size(Pos2::ZERO, Vec2::new(m.w, m.h)), 0.0, a(Color32::BLACK, 0.82));
    text(p, Pos2::new(m.w * 0.5, 34.0 * u), Align2::CENTER_TOP, "THE NIGHT LEFT YOU SOME PACKS", 36.0 * u, crate::ui::ink(f));
    text(p, Pos2::new(m.w * 0.5, 72.0 * u), Align2::CENTER_TOP, "open one. the others fade with the dark.", 22.0 * u, a(DIM, 0.95));
    let n = f.offers.len().max(1);
    let pw = 210.0 * u;
    let ph = 330.0 * u;
    let gap = 70.0 * u;
    let total = n as f32 * pw + (n as f32 - 1.0) * gap;
    for (i, pack) in f.offers.iter().enumerate() {
        let on = i == f.cursor.min(n - 1);
        let lift = if on { 18.0 * u + if still { 0.0 } else { (t * 2.0).sin() * 4.0 * u } } else { 0.0 };
        let x = m.w * 0.5 - total * 0.5 + i as f32 * (pw + gap);
        let r = Rect::from_min_size(Pos2::new(x, 130.0 * u - lift), Vec2::new(pw, ph));
        if on {
            let accent = rgb(pack.theme.spec().accent);
            for k in 1..7 {
                p.rect_stroke(r.expand(k as f32 * 4.0 * u), 6.0 * u, Stroke::new(3.0 * u, a(accent, 0.5 / k as f32)));
            }
        }
        wrapper(p, r, pack.theme, pack.seed, pack.source == PackSource::Found, t + i as f32 * 0.7, still);
        if !on {
            p.rect_filled(r, 0.0, a(Color32::BLACK, 0.35));
        }
        info(p, Pos2::new(r.center().x, r.bottom() + 22.0 * u + lift), pack, f, u, on);
    }
    let pity = f.save.lottery.dry_packs;
    text(p, Pos2::new(40.0 * u, m.h - 28.0 * u), Align2::LEFT_BOTTOM, &format!("dry packs in a row: {pity} / {}  (the fifth holds a Lucid dream)", crate::retention::PACK_PITY + 1), 19.0 * u, a(DIM, 0.85));
    text(p, Pos2::new(m.w - 40.0 * u, m.h - 28.0 * u), Align2::RIGHT_BOTTOM, "LEFT / RIGHT choose    ENTER tear it open", 22.0 * u, a(PAPER, if (t * 2.0) as i32 % 2 == 0 { 0.95 } else { 0.65 }));
}

fn info(p: &Painter, at: Pos2, pack: &Pack, f: &Flow, u: f32, on: bool) {
    let alpha = if on { 1.0 } else { 0.6 };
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
    let still = f.save.settings.reduced_motion;
    p.rect_filled(Rect::from_min_size(Pos2::ZERO, Vec2::new(m.w, m.h)), 0.0, a(Color32::BLACK, 0.85));
    let n = f.opened.len();
    let theme = f.opened.first().map_or(Theme::Lobby, |c| c.theme());
    text(p, Pos2::new(m.w * 0.5, 30.0 * u), Align2::CENTER_TOP, &format!("{} · OPENED", theme.spec().name.to_uppercase()), 32.0 * u, crate::ui::ink(f));
    let cw = 176.0 * u;
    let ch = 252.0 * u;
    let gap = 22.0 * u;
    let total = n as f32 * cw + (n as f32 - 1.0).max(0.0) * gap;
    // The cards slide out of the torn wrapper in the first moment.
    let out = if still { 1.0 } else { (f.screen_t / 0.8).clamp(0.0, 1.0) };
    let ease = 1.0 - (1.0 - out).powi(3);
    let home = Pos2::new(m.w * 0.5 - cw * 0.5, 120.0 * u);
    for (i, c) in f.opened.iter().enumerate() {
        let x = m.w * 0.5 - total * 0.5 + i as f32 * (cw + gap);
        let pos = home + (Pos2::new(x, 120.0 * u) - home) * ease;
        let rare = i + 1 == n;
        let r = Rect::from_min_size(pos + Vec2::new(0.0, if rare && i < f.reveal { -10.0 * u } else { 0.0 }), Vec2::new(cw, ch));
        if i < f.reveal {
            let glow = match c.rarity() {
                Some(r) if r >= CardRarity::Lucid => 0.7 + if still { 0.0 } else { 0.3 * (t * 3.0).sin() },
                Some(r) if r >= CardRarity::Vivid => 0.35,
                _ => 0.0,
            };
            card_face(p, r, c, if still { 0.0 } else { t }, glow);
        } else {
            card_back(p, r, crate::ui::ink(f), if still { 0.0 } else { t });
            if i == f.reveal && f.screen_t > 0.9 {
                p.rect_stroke(r.expand(4.0 * u), 8.0 * u, Stroke::new(2.0 * u, a(PAPER, 0.5 + 0.4 * (t * 4.0).sin().abs())));
            }
        }
    }
    if out < 1.0 {
        // The torn wrapper, falling away.
        let r = Rect::from_min_size(home + Vec2::new(-16.0 * u, 40.0 * u + ease * 300.0 * u), Vec2::new(cw + 32.0 * u, 300.0 * u));
        wrapper(p, r, theme, 1, false, t, still);
    }
    let y = 120.0 * u + ch + 40.0 * u;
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
}
