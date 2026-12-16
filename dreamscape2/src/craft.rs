//! The in-game HUD's craft box: everything you see while you play is made of the same goofy
//! stuff as your hands. Prompts are lumps of clay (controls.rs), bars and labels are strips of
//! masking tape written on in marker, news slaps on as stickers and peels off again, and things you
//! hold are a ball of clay stretched into a ring. The journal menus stay engraved (plate.rs).
//!
//! Everything here wobbles on eights (8 fps "boil"), like the clay dream, and is seeded so two
//! pieces of tape never tear the same way.

use dust_engine::ui::egui::{epaint::TextShape, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::controls::{self, Act, ClayLook};
use crate::plate as pl;

pub const TAPE: Color32 = Color32::from_rgb(226, 212, 168);
pub const TAPE_INK: Color32 = Color32::from_rgb(46, 34, 44);
pub const STICKER: Color32 = Color32::from_rgb(250, 246, 236);
pub const PINK: Color32 = Color32::from_rgb(242, 132, 170);
pub const MINT: Color32 = Color32::from_rgb(128, 214, 176);
pub const LEMON: Color32 = Color32::from_rgb(246, 220, 96);
pub const SKY: Color32 = Color32::from_rgb(122, 178, 240);

pub fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

pub fn seed_of(s: &str) -> u32 {
    s.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))
}

pub fn alpha(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * k.clamp(0.0, 1.0)) as u8)
}

pub fn shade(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied((c.r() as f32 * k).min(255.0) as u8, (c.g() as f32 * k).min(255.0) as u8, (c.b() as f32 * k).min(255.0) as u8, c.a())
}

/// The 8 fps tick everything boils on.
pub fn boil(t: f32) -> u32 {
    (t * 8.0) as u32
}

fn rot(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// A clay look at a size, in the clay font.
pub fn clay(size: f32, t: f32, alpha: f32) -> ClayLook {
    ClayLook { size, t, squash: 0.0, alpha, font: pl::clay }
}

/// Text drawn at an angle around its centre.
pub fn tilted(p: &Painter, c: Pos2, s: &str, font: FontId, col: Color32, angle: f32) -> Vec2 {
    let g = p.layout_no_wrap(s.to_string(), font, col);
    let sz = g.size();
    let off = rot(Vec2::new(-sz.x * 0.5, -sz.y * 0.5), angle);
    p.add(TextShape::new(c + off, g, col).with_angle(angle));
    sz
}

// ------------------------------------------------------------------ tape

/// A strip of masking tape over `r`, tilted by `tilt` radians, with torn zig-zag ends, a little
/// see-through, a lighter crease along it. Returns the strip's centre.
pub fn tape(p: &Painter, r: Rect, col: Color32, tilt: f32, seed: u32, k: f32) -> Pos2 {
    let c = r.center();
    let (hw, hh) = (r.width() * 0.5, r.height() * 0.5);
    let teeth = 5;
    let mut pts = Vec::new();
    // Top edge, right end (torn), bottom edge, left end (torn).
    pts.push(Vec2::new(-hw, -hh));
    pts.push(Vec2::new(hw, -hh));
    for i in 1..teeth {
        let y = -hh + 2.0 * hh * i as f32 / teeth as f32;
        let j = (hash(seed + i) - 0.3) * hh * 0.45;
        pts.push(Vec2::new(hw + j, y));
    }
    pts.push(Vec2::new(hw, hh));
    pts.push(Vec2::new(-hw, hh));
    for i in (1..teeth).rev() {
        let y = -hh + 2.0 * hh * i as f32 / teeth as f32;
        let j = (hash(seed + 40 + i) - 0.3) * hh * 0.45;
        pts.push(Vec2::new(-hw - j, y));
    }
    let shadow: Vec<Pos2> = pts.iter().map(|v| c + rot(*v, tilt) + Vec2::new(1.5, 2.5)).collect();
    let body: Vec<Pos2> = pts.iter().map(|v| c + rot(*v, tilt)).collect();
    // Concave ends: draw as a fan of thin quads so egui's convex fill stays honest.
    fan(p, &shadow, alpha(Color32::from_rgb(10, 6, 14), 0.35 * k));
    fan(p, &body, alpha(col, 0.92 * k));
    let crease = [c + rot(Vec2::new(-hw * 0.95, -hh * 0.35), tilt), c + rot(Vec2::new(hw * 0.95, -hh * 0.35), tilt)];
    p.line_segment(crease, Stroke::new(hh * 0.18, alpha(shade(col, 1.12), 0.5 * k)));
    c
}

/// Fill a star-shaped polygon from its centroid.
fn fan(p: &Painter, pts: &[Pos2], col: Color32) {
    if pts.len() < 3 {
        return;
    }
    let n = pts.len() as f32;
    let c = pts.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / n;
    let c = c.to_pos2();
    let mut mesh = dust_engine::ui::egui::epaint::Mesh::default();
    mesh.colored_vertex(c, col);
    for q in pts {
        mesh.colored_vertex(*q, col);
    }
    let m = pts.len() as u32;
    for i in 0..m {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % m);
    }
    p.add(Shape::mesh(mesh));
}

/// A label written in marker on a strip of tape, sized to the words. Returns the tape's rect.
pub fn tape_label(p: &Painter, c: Pos2, s: &str, size: f32, col: Color32, ink: Color32, seed: u32, k: f32) -> Rect {
    let g = p.layout_no_wrap(s.to_string(), pl::marker(size), ink);
    let sz = g.size();
    let r = Rect::from_center_size(c, Vec2::new(sz.x + size * 1.3, sz.y * 1.05));
    let tilt = (hash(seed) - 0.5) * 0.05;
    tape(p, r, col, tilt, seed, k);
    tilted(p, c + Vec2::new(0.0, size * 0.04), s, pl::marker(size), alpha(ink, k), tilt);
    r
}

/// A tape gauge: a strip of tape with a marker fill scribbled along it (`v` 0..1).
pub fn tape_gauge(p: &Painter, r: Rect, v: f32, fill: Color32, seed: u32, t: f32, k: f32) {
    tape(p, r, TAPE, 0.0, seed, k);
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0 {
        return;
    }
    // Back-and-forth marker strokes, re-scribbled on eights.
    let b = boil(t);
    let inner = r.shrink2(Vec2::new(r.height() * 0.3, r.height() * 0.22));
    let x1 = inner.left() + inner.width() * v;
    let step = r.height() * 0.32;
    let mut x = inner.left();
    let mut i = 0u32;
    let mut pts = Vec::new();
    while x < x1 {
        let top = (i % 2 == 0) as i32 as f32;
        let y = inner.top() + inner.height() * (if top > 0.0 { 0.05 } else { 0.95 }) + (hash(seed + i * 3 + b * 17) - 0.5) * inner.height() * 0.2;
        pts.push(Pos2::new(x, y));
        x += step * (0.7 + 0.6 * hash(seed + i + b * 5));
        i += 1;
    }
    pts.push(Pos2::new(x1, inner.center().y));
    p.add(Shape::line(pts, Stroke::new(r.height() * 0.24, alpha(fill, 0.85 * k))));
}

// ------------------------------------------------------------------ stickers

/// A die-cut sticker: a white border around a coloured blob, text on it, slapped on at an angle.
/// `inn` 0..1 is the slap (overshoots), `out` 0..1 the peel (it lifts and curls away).
pub fn sticker(p: &Painter, c: Pos2, head: &str, sub: &str, col: Color32, seed: u32, inn: f32, out: f32, u: f32) -> Rect {
    let hf = pl::clay(26.0 * u);
    let sf = pl::marker(19.0 * u);
    let hg = p.layout_no_wrap(head.to_string(), hf.clone(), TAPE_INK);
    let sg = (!sub.is_empty()).then(|| p.layout_no_wrap(sub.to_string(), sf.clone(), TAPE_INK));
    let w = hg.size().x.max(sg.as_ref().map_or(0.0, |g| g.size().x)) + 44.0 * u;
    let h = hg.size().y + sg.as_ref().map_or(0.0, |g| g.size().y) + 22.0 * u;
    // The slap: big and fast, then a squash, then settled.
    let s_in = if inn < 1.0 {
        let x = inn;
        1.0 + 0.5 * (1.0 - x) * (1.0 - x) - 0.12 * (x * std::f32::consts::PI * 2.0).sin() * (1.0 - x)
    } else {
        1.0
    };
    // The peel: lifts from one corner, shrinks in y and turns.
    let lift = out.clamp(0.0, 1.0);
    let sx = s_in * (1.0 - 0.15 * lift);
    let sy = s_in * (1.0 - 0.85 * lift);
    let tilt = (hash(seed) - 0.5) * 0.14 + lift * 0.5;
    let k = (inn * 4.0).clamp(0.0, 1.0) * (1.0 - lift * lift);
    if k <= 0.01 {
        return Rect::NOTHING;
    }
    let shape = |grow: f32| -> Vec<Pos2> {
        let n = 32;
        (0..n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                let (s, co) = a.sin_cos();
                // A rounded rectangle-ish superellipse with a few bumps: die-cut, not geometric.
                let x = co.signum() * co.abs().powf(0.4);
                let y = s.signum() * s.abs().powf(0.4);
                let bump = 1.0 + 0.04 * (a * 3.0 + hash(seed + 2) * 6.0).sin();
                let v = Vec2::new(x * (w * 0.5 + grow) * sx * bump, y * (h * 0.5 + grow) * sy * bump);
                c + rot(v, tilt)
            })
            .collect()
    };
    fan(p, &shape(4.0 * u).iter().map(|q| *q + Vec2::new(3.0 * u, 5.0 * u)).collect::<Vec<_>>(), alpha(Color32::from_rgb(12, 8, 18), 0.4 * k));
    fan(p, &shape(5.0 * u), alpha(STICKER, k));
    fan(p, &shape(-1.0 * u), alpha(col, k));
    // A gloss stripe.
    let gl0 = c + rot(Vec2::new(-w * 0.5 * sx + 10.0 * u, -h * 0.5 * sy + 7.0 * u), tilt);
    let gl1 = c + rot(Vec2::new(-w * 0.5 * sx + 30.0 * u, -h * 0.5 * sy + 4.0 * u), tilt);
    p.line_segment([gl0, gl1], Stroke::new(2.5 * u * sy, alpha(Color32::WHITE, 0.5 * k)));
    // Words, turned with it.
    let total = hg.size().y + sg.as_ref().map_or(0.0, |g| g.size().y);
    let hy = -total * 0.5 + hg.size().y * 0.5;
    if sy > 0.35 {
        tilted(p, c + rot(Vec2::new(0.0, hy * sy), tilt), head, hf, alpha(TAPE_INK, k), tilt);
        if let Some(g) = &sg {
            let sy2 = hy + hg.size().y * 0.5 + g.size().y * 0.5;
            tilted(p, c + rot(Vec2::new(0.0, sy2 * sy), tilt), sub, sf, alpha(TAPE_INK, 0.85 * k), tilt);
        }
    }
    Rect::from_center_size(c, Vec2::new(w, h))
}

// ------------------------------------------------------------------ prompts

/// A paper tag hanging from a bit of tape: a clay button and what it does, swinging gently.
pub fn tag(p: &Painter, c: Pos2, a: Act, what: &str, col: Color32, t: f32, u: f32, k: f32) -> Rect {
    let look = clay(30.0 * u, t, k);
    let cw = controls::clay_width(p, a, &look);
    let font = pl::marker(24.0 * u);
    let g = p.layout_no_wrap(what.to_string(), font.clone(), TAPE_INK);
    let w = cw + 14.0 * u + g.size().x + 30.0 * u;
    let h = 46.0 * u;
    let swing = (t * 1.7).sin() * 0.035;
    let r = Rect::from_center_size(c, Vec2::new(w, h));
    // The card: off-white, with a hole punched at the left and a dog-ear.
    let corners = [Vec2::new(-w * 0.5, -h * 0.5), Vec2::new(w * 0.5 - 10.0 * u, -h * 0.5), Vec2::new(w * 0.5, -h * 0.5 + 10.0 * u), Vec2::new(w * 0.5, h * 0.5), Vec2::new(-w * 0.5, h * 0.5)];
    let pivot = c + Vec2::new(0.0, -h * 0.5 - 14.0 * u);
    let place = |v: Vec2| pivot + rot(v + Vec2::new(0.0, h * 0.5 + 14.0 * u), swing);
    let shadow: Vec<Pos2> = corners.iter().map(|v| place(*v) + Vec2::new(3.0 * u, 4.0 * u)).collect();
    let card: Vec<Pos2> = corners.iter().map(|v| place(*v)).collect();
    p.add(Shape::convex_polygon(shadow, alpha(Color32::from_rgb(10, 6, 14), 0.35 * k), Stroke::NONE));
    p.add(Shape::convex_polygon(card, alpha(STICKER, 0.97 * k), Stroke::new(1.5 * u, alpha(col, 0.9 * k))));
    p.add(Shape::convex_polygon(vec![place(corners[1]), place(corners[2]), place(Vec2::new(w * 0.5 - 10.0 * u, -h * 0.5 + 10.0 * u))], alpha(shade(STICKER, 0.82), k), Stroke::NONE));
    // A bit of tape holding it up.
    tape(p, Rect::from_center_size(pivot + Vec2::new(0.0, 6.0 * u), Vec2::new(46.0 * u, 16.0 * u)), TAPE, -0.12 + swing, seed_of(what), k);
    let left = place(Vec2::new(-w * 0.5 + 15.0 * u + cw * 0.5, 0.0));
    controls::clay_act(p, left, a, look);
    tilted(p, place(Vec2::new(-w * 0.5 + 15.0 * u + cw + 10.0 * u + g.size().x * 0.5, 1.0 * u)), what, font, alpha(TAPE_INK, k), swing);
    r
}

/// A line of text with `[KEY]` tokens drawn as clay buttons, centred on `c`. Unknown tokens stay text.
pub fn rich_line(p: &Painter, c: Pos2, s: &str, font: FontId, col: Color32, t: f32, u: f32, k: f32) -> Rect {
    let size = font.size;
    let look = clay(size * 1.25, t, k);
    let mut parts: Vec<(Option<Act>, String)> = Vec::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some(b) = rest[a..].find(']') else { break };
        if a > 0 {
            parts.push((None, rest[..a].to_string()));
        }
        let tok = &rest[a + 1..a + b];
        match controls::token_act(tok) {
            Some(act) => parts.push((Some(act), String::new())),
            None => parts.push((None, rest[a..a + b + 1].to_string())),
        }
        rest = &rest[a + b + 1..];
    }
    if !rest.is_empty() {
        parts.push((None, rest.to_string()));
    }
    let gap = size * 0.2;
    let widths: Vec<f32> = parts
        .iter()
        .map(|(a, s)| match a {
            Some(a) => controls::clay_width(p, *a, &look) + gap * 2.0,
            None => p.layout_no_wrap(s.clone(), font.clone(), col).size().x,
        })
        .collect();
    let total: f32 = widths.iter().sum();
    let mut x = c.x - total * 0.5;
    for ((a, s), w) in parts.iter().zip(&widths) {
        match a {
            Some(a) => {
                controls::clay_act(p, Pos2::new(x + w * 0.5, c.y), *a, look);
            }
            None => {
                p.text(Pos2::new(x, c.y), Align2::LEFT_CENTER, s, font.clone(), alpha(col, k));
            }
        }
        x += w;
    }
    Rect::from_center_size(c, Vec2::new(total, size * 1.4))
}

/// Holding something: a ball of clay at the middle stretches out into a ring as `v` goes 0..1,
/// thinning as it goes round, and pops (a few flecks) when it closes.
pub fn stretch_ring(p: &Painter, c: Pos2, r: f32, v: f32, col: Color32, t: f32, u: f32) {
    let v = v.clamp(0.0, 1.0);
    let n = 48;
    let upto = ((n as f32) * v) as usize;
    let b = boil(t);
    // The groove it will fill.
    p.circle_stroke(c, r, Stroke::new(2.0 * u, alpha(Color32::from_rgb(10, 6, 14), 0.35)));
    for j in 0..=upto.min(n) {
        let ang = -std::f32::consts::FRAC_PI_2 + j as f32 / n as f32 * std::f32::consts::TAU;
        // Fat at the start, thin where it is being pulled.
        let pull = 1.0 - (j as f32 / upto.max(1) as f32);
        let wob = 1.0 + 0.12 * (hash(j as u32 * 7 + b * 13) - 0.5);
        let rad = (3.2 + 4.0 * pull) * u * wob;
        let q = c + Vec2::new(ang.cos(), ang.sin()) * r;
        p.circle_filled(q + Vec2::new(1.0 * u, 2.0 * u), rad, alpha(shade(col, 0.45), 0.6));
        p.circle_filled(q, rad, col);
        p.circle_filled(q - Vec2::new(rad * 0.3, rad * 0.35), rad * 0.38, alpha(shade(col, 1.3), 0.7));
    }
    if v >= 0.999 {
        for i in 0..8u32 {
            let ang = i as f32 / 8.0 * std::f32::consts::TAU + hash(b + i) * 0.4;
            let d = r * (1.25 + 0.2 * hash(i + b * 3));
            p.circle_filled(c + Vec2::new(ang.cos(), ang.sin()) * d, 2.4 * u, alpha(col, 0.8));
        }
    }
}
