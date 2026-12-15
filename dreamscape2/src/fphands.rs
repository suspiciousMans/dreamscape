//! Your clay hands at the bottom of the screen while you play: they bob as you walk,
//! fly up when you jump, punch when you strike, reach and close when you take or talk,
//! open towards a fear while you calm it, point when you shift, and spread wide to glide.
//! The pictures are pixel art rendered by tools/blender/render_hands.py; this only
//! animates and draws them (the "look at your hands" moment is moments::draw_hands).

use crate::moments::{hand_quad, load_hand_textures};
use crate::sim::{Input, Sim};
use crate::ui::Metrics;
use dust_engine::ui::egui::{Color32, Painter, Pos2, TextureId, Vec2};

const PNGS: [&[u8]; 5] = [
    include_bytes!("../assets/hands/rest.png"),
    include_bytes!("../assets/hands/half.png"),
    include_bytes!("../assets/hands/fist.png"),
    include_bytes!("../assets/hands/open.png"),
    include_bytes!("../assets/hands/point.png"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pose {
    Rest = 0,
    Half = 1,
    Fist = 2,
    Open = 3,
    Point = 4,
}

/// How long each gesture plays, seconds.
const STRIKE: f32 = 0.42;
const GRAB: f32 = 0.7;
const POINT: f32 = 0.8;
const LAND: f32 = 0.3;

#[derive(Default)]
pub struct Hands {
    /// Walk cycle phase and how much you are walking (eased 0..1).
    step: f32,
    walk: f32,
    /// Seconds into each gesture, or < 0 when it is not playing.
    strike: f32,
    grab: f32,
    point: f32,
    land: f32,
    /// Eased 0..1: in the air, calming, gliding, and how far the hands are up at all.
    air: f32,
    calm: f32,
    glide: f32,
    shown: f32,
    /// Which hand strikes next: they take turns.
    left_next: bool,
    strike_left: bool,
    was_grounded: bool,
    /// On twos: time since the last pose, and presses waiting for the next.
    held: f32,
    pending: Input,
}

fn ease(cur: &mut f32, want: f32, rate: f32, dt: f32) {
    *cur += (want - *cur) * (1.0 - (-dt * rate).exp());
}

/// 0 -> 1 -> 0 over a gesture of `len` seconds, quick out and slower back.
fn arc(t: f32, len: f32, out: f32) -> f32 {
    if t < 0.0 || t > len {
        return 0.0;
    }
    let k = t / len;
    if k < out {
        let a = k / out;
        a * a * (3.0 - 2.0 * a)
    } else {
        let a = 1.0 - (k - out) / (1.0 - out);
        a * a * (3.0 - 2.0 * a)
    }
}

impl Hands {
    pub fn new() -> Self {
        Hands { strike: -1.0, grab: -1.0, point: -1.0, land: -1.0, was_grounded: true, ..Default::default() }
    }

    /// Point ahead now (the demo uses it without shifting sides).
    pub fn poke_point(&mut self) {
        self.point = 0.0;
    }

    /// Like `update`, but the hands only move twelve times a second (stop motion). Presses
    /// between poses are kept for the next one.
    pub fn update_on_twos(&mut self, inp: &Input, sim: &Sim, dt: f32) {
        self.held += dt;
        self.pending.strike |= inp.strike;
        self.pending.talk |= inp.talk;
        self.pending.shift |= inp.shift;
        if self.held < 1.0 / 12.0 {
            return;
        }
        let mut i = inp.clone();
        i.strike = self.pending.strike;
        i.talk = self.pending.talk;
        i.shift = self.pending.shift;
        self.pending = Default::default();
        let step = std::mem::take(&mut self.held);
        self.update(&i, sim, step);
    }

    pub fn update(&mut self, inp: &Input, sim: &Sim, dt: f32) {
        let p = &sim.p;
        for t in [&mut self.strike, &mut self.grab, &mut self.point, &mut self.land] {
            if *t >= 0.0 {
                *t += dt;
            }
        }
        if self.strike > STRIKE {
            self.strike = -1.0;
        }
        if self.grab > GRAB {
            self.grab = -1.0;
        }
        if self.point > POINT {
            self.point = -1.0;
        }
        if self.land > LAND {
            self.land = -1.0;
        }
        if inp.strike && (self.strike < 0.0 || self.strike > STRIKE * 0.6) {
            self.strike = 0.0;
            self.strike_left = self.left_next;
            self.left_next = !self.left_next;
        }
        if inp.talk && self.grab < 0.0 {
            self.grab = 0.0;
        }
        if inp.shift && self.point < 0.0 {
            self.point = 0.0;
        }
        if p.grounded && !self.was_grounded {
            self.land = 0.0;
        }
        self.was_grounded = p.grounded;
        let moving = p.moving && p.grounded;
        ease(&mut self.walk, moving as i32 as f32, 8.0, dt);
        self.step += dt * (7.0 + 3.0 * self.walk) * if moving { 1.0 } else { 0.25 };
        ease(&mut self.air, (!p.grounded) as i32 as f32, 10.0, dt);
        ease(&mut self.calm, inp.calm as i32 as f32, 7.0, dt);
        ease(&mut self.glide, (sim.glide_t > 0.0 && !p.grounded) as i32 as f32, 6.0, dt);
        // Hidden while you look at your hands (the palms take over) and while you talk.
        let hide = p.lucid.hands > 0.0 || sim.talk.is_some();
        ease(&mut self.shown, (!hide) as i32 as f32, 9.0, dt);
    }

    pub fn draw(&self, p: &Painter, m: &Metrics, t: f32) {
        // Debug: DREAMSCAPE_NOFP=1 hides them, for screenshots of what is in front of you.
        if self.shown < 0.01 || std::env::var_os("DREAMSCAPE_NOFP").is_some() {
            return;
        }
        let tex = load_hand_textures(p, "fp", &PNGS);
        let size = tex[0].1;
        let px = (m.h * 0.66 / size.y).round().max(1.0);
        let (w, h) = (size.x * px, size.y * px);
        let u = m.h / 720.0;
        let s = self.strike.max(0.0);
        let punch = arc(self.strike, STRIKE, 0.3);
        let grab = arc(self.grab, GRAB, 0.45);
        let point = arc(self.point, POINT, 0.25);
        let land = arc(self.land, LAND, 0.2);
        for side in [-1.0f32, 1.0] {
            let right = side > 0.0;
            // Resting low at either side, the cuffs off the bottom of the screen.
            let mut x = m.w * 0.5 + side * m.h * 0.5;
            let mut y = m.h + h * 0.38;
            let mut roll = side * 0.22;
            let mut scale = 1.0;
            let mut pose = Pose::Rest;
            // Walking: the hands swing in turn and bob with each step.
            let sw = (self.step + if right { 0.0 } else { std::f32::consts::PI }).sin();
            y += self.walk * (sw * 16.0 + (self.step * 2.0).sin().abs() * 8.0) * u;
            x += self.walk * sw * 6.0 * side * u;
            roll += self.walk * sw * 0.05;
            // Breathing when still.
            y += (1.0 - self.walk) * (t * 1.6 + side).sin() * 3.0 * u;
            // In the air: thrown up and open, then a dip as you land.
            y -= self.air * h * 0.16;
            x += self.air * side * 18.0 * u;
            roll += self.air * side * 0.12;
            if self.air > 0.5 {
                pose = Pose::Open;
            }
            y += land * 26.0 * u;
            // Gliding: arms out wide, fingers spread.
            x += self.glide * side * m.h * 0.12;
            y -= self.glide * h * 0.05;
            roll += self.glide * side * 0.35;
            if self.glide > 0.5 {
                pose = Pose::Open;
            }
            // Calming a fear: both hands up and open towards it, trembling a little.
            if self.calm > 0.01 {
                x += -side * self.calm * m.h * 0.18 + (t * 23.0 + side).sin() * 1.5 * u * self.calm;
                y -= self.calm * h * 0.42;
                roll -= side * self.calm * 0.14;
                scale *= 1.0 - 0.12 * self.calm;
                if self.calm > 0.3 {
                    pose = Pose::Open;
                }
            }
            // Striking: a fist driven up into the middle and away, the other hand pulled back.
            if self.strike >= 0.0 {
                let mine = right != self.strike_left;
                if mine {
                    x += (m.w * 0.5 - x) * 0.75 * punch;
                    y -= h * 0.52 * punch;
                    roll -= side * 0.2 * punch;
                    scale *= 1.0 - 0.32 * punch;
                    pose = if s < STRIKE * 0.12 { Pose::Half } else { Pose::Fist };
                } else {
                    y += 30.0 * u * punch;
                    x += side * 20.0 * u * punch;
                    pose = Pose::Half;
                }
            }
            // Taking or talking: the right hand reaches out open, closes, and comes back.
            if self.grab >= 0.0 && right {
                x += (m.w * 0.56 - x) * 0.6 * grab;
                y -= h * 0.45 * grab;
                scale *= 1.0 - 0.2 * grab;
                let k = self.grab / GRAB;
                pose = if k < 0.3 { Pose::Open } else if k < 0.42 { Pose::Half } else { Pose::Fist };
            }
            // Shifting sides: the right hand points ahead.
            if self.point >= 0.0 && right {
                x += (m.w * 0.55 - x) * 0.5 * point;
                y -= h * 0.4 * point;
                roll -= 0.15 * point;
                pose = if point > 0.35 { Pose::Point } else { Pose::Half };
            }
            // Coming in and out of view (looking at your palms, talking).
            y += (1.0 - self.shown) * h * 0.9;
            let (id, _): (TextureId, Vec2) = tex[pose as usize];
            hand_quad(p, id, Pos2::new(x, y), w * scale, h * scale, roll, !right, Color32::WHITE);
        }
    }
}

/// Debug: DREAMSCAPE_HANDS_DEMO=1 plays every gesture in turn (frame numbers at 30 fps),
/// for recording the hands with DREAMSCAPE_REC.
pub fn demo_input(frame: u32, view: dust_engine::glam::Vec2) -> Input {
    let f = frame;
    let walk = (20..45).contains(&f) || (330..350).contains(&f);
    Input {
        mv: if walk { dust_engine::glam::Vec2::new(view.x, -view.y) * 0.8 } else { dust_engine::glam::Vec2::ZERO },
        view,
        jump: f == 95,
        strike: f == 150 || f == 168 || f == 186,
        talk: f == 225,
        calm: (265..325).contains(&f),
        hands: f == 440,
        ..Input::default()
    }
}
