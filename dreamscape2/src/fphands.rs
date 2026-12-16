//! Your clay hands at the bottom of the screen while you play: they bob as you walk,
//! fly up when you jump, punch when you strike, reach and close when you take or talk,
//! open towards a fear while you calm it, point when you shift, and spread wide to glide.
//! The pictures are pixel art rendered by tools/blender/render_hands.py; this only
//! animates and draws them (the "look at your hands" moment is moments::draw_hands).

use crate::moments::{hand_quad, load_hand_textures};
use crate::sim::{Input, Sim};
use crate::ui::Metrics;
use dust_engine::ui::egui::{Color32, Painter, Pos2, TextureId, Vec2};

const PNGS: [&[u8]; 20] = [
    include_bytes!("../assets/hands/rest.png"),
    include_bytes!("../assets/hands/half.png"),
    include_bytes!("../assets/hands/fist.png"),
    include_bytes!("../assets/hands/open.png"),
    include_bytes!("../assets/hands/point.png"),
    // Emote poses (the hand wheel, below).
    include_bytes!("../assets/hands/thumb.png"),
    include_bytes!("../assets/hands/peace.png"),
    include_bytes!("../assets/hands/rock.png"),
    include_bytes!("../assets/hands/three.png"),
    include_bytes!("../assets/hands/four.png"),
    include_bytes!("../assets/hands/flop.png"),
    include_bytes!("../assets/hands/wig_0.png"),
    include_bytes!("../assets/hands/wig_1.png"),
    include_bytes!("../assets/hands/wig_2.png"),
    include_bytes!("../assets/hands/wig_3.png"),
    include_bytes!("../assets/hands/beck_0.png"),
    include_bytes!("../assets/hands/beck_1.png"),
    include_bytes!("../assets/hands/beck_2.png"),
    include_bytes!("../assets/hands/five_0.png"),
    include_bytes!("../assets/hands/five_1.png"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pose {
    Rest = 0,
    Half = 1,
    Fist = 2,
    Open = 3,
    Point = 4,
    Thumb = 5,
    Peace = 6,
    Rock = 7,
    Three = 8,
    Four = 9,
    Flop = 10,
    Wig0 = 11,
    Beck0 = 15,
    Palm0 = 18,
}

impl Pose {
    /// The `n`th picture of a run of frames that starts at this pose.
    fn nth(self, n: usize) -> usize {
        self as usize + n
    }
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
    /// The emote playing (from the hand wheel) and seconds into it.
    emote: Option<(Emote, f32)>,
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

    /// Play an emote from the wheel (starting it again if it is already playing).
    pub fn play(&mut self, e: Emote) {
        self.emote = Some((e, 0.0));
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
        if let Some((e, t)) = &mut self.emote {
            *t += dt;
            if *t > e.secs() {
                self.emote = None;
            }
        }
        // Anything your hands are needed for ends an emote.
        if inp.strike || inp.talk || inp.shift || inp.calm || inp.hands {
            self.emote = None;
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
            let mut pic = pose as usize;
            if let Some((e, et)) = self.emote {
                if let Some(k) = e.hand(right, et) {
                    // Raised from where the hand was to the emote's place, and back down at the end.
                    let up = e.up(et);
                    x += (m.w * 0.5 + side * k.x * m.h - x) * up;
                    y += (m.h + h * (0.38 - k.lift) - y) * up;
                    roll += (k.roll * side - roll) * up;
                    // Held out at arm's length, a little smaller than the resting hands.
                    scale *= 1.0 + (k.scale * 0.82 - 1.0) * up;
                    if up > 0.3 {
                        pic = k.pic;
                    }
                }
            }
            // Coming in and out of view (looking at your palms, talking).
            y += (1.0 - self.shown) * h * 0.9;
            let (id, _): (TextureId, Vec2) = tex[pic];
            hand_quad(p, id, Pos2::new(x, y), w * scale, h * scale, roll, !right, Color32::WHITE);
        }
    }
}

// ------------------------------------------------------------------ emotes

/// The hand emotes on the wheel. The first five are James's own hand, from his photos and
/// video (thumbs up, pointing, the open palm, the finger wiggle and the clench); the rest
/// are made the same way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Emote {
    Wave,
    ThumbsUp,
    Point,
    Hello,
    Wiggle,
    Clench,
    Peace,
    RockOn,
    Beckon,
    Count,
}

/// Where one hand is during an emote: its picture, and its place as offsets from the
/// middle of the screen (`x`, in screen heights, towards that hand's side), how far it is
/// raised (`lift`, in picture heights), its tilt and size.
struct Place {
    pic: usize,
    x: f32,
    lift: f32,
    roll: f32,
    scale: f32,
}

fn place(pic: usize, x: f32, lift: f32, roll: f32, scale: f32) -> Place {
    Place { pic, x, lift, roll, scale }
}

impl Emote {
    /// Clockwise round the wheel from the top.
    pub const ALL: [Emote; 10] = [
        Emote::Wave,
        Emote::ThumbsUp,
        Emote::Point,
        Emote::Hello,
        Emote::Wiggle,
        Emote::Clench,
        Emote::Peace,
        Emote::RockOn,
        Emote::Beckon,
        Emote::Count,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Emote::Wave => "WAVE",
            Emote::ThumbsUp => "THUMBS UP",
            Emote::Point => "POINT",
            Emote::Hello => "HELLO",
            Emote::Wiggle => "WIGGLE",
            Emote::Clench => "CLENCH",
            Emote::Peace => "PEACE",
            Emote::RockOn => "ROCK ON",
            Emote::Beckon => "COME HERE",
            Emote::Count => "COUNT",
        }
    }

    pub fn parse(s: &str) -> Option<Emote> {
        let s = s.to_ascii_uppercase().replace(['_', '-'], " ");
        Emote::ALL.into_iter().find(|e| e.name() == s || format!("{:?}", e).to_ascii_uppercase() == s.replace(' ', ""))
    }

    /// The picture shown for it on the wheel.
    fn icon(self) -> usize {
        match self {
            Emote::Wave => Pose::Open as usize,
            Emote::ThumbsUp => Pose::Thumb as usize,
            Emote::Point => Pose::Point as usize,
            Emote::Hello => Pose::Palm0 as usize,
            Emote::Wiggle => Pose::Wig0.nth(1),
            Emote::Clench => Pose::Fist as usize,
            Emote::Peace => Pose::Peace as usize,
            Emote::RockOn => Pose::Rock as usize,
            Emote::Beckon => Pose::Beck0.nth(1),
            Emote::Count => Pose::Three as usize,
        }
    }

    pub fn secs(self) -> f32 {
        match self {
            Emote::Wave => 2.2,
            Emote::Wiggle | Emote::Beckon => 2.0,
            Emote::Clench => 2.0,
            Emote::Count => 3.2,
            _ => 1.6,
        }
    }

    /// 0..1: how far the hands are raised into the emote (up quickly, down at the end).
    fn up(self, t: f32) -> f32 {
        let a = (t / 0.16).min(1.0);
        let b = ((self.secs() - t) / 0.24).clamp(0.0, 1.0);
        let k = a.min(b);
        k * k * (3.0 - 2.0 * k)
    }

    /// Where the right (or left) hand is `t` seconds in, or None if that hand rests.
    fn hand(self, right: bool, t: f32) -> Option<Place> {
        // Stop-motion frames: a new picture twelve (or eight) times a second.
        let f12 = (t * 12.0) as usize;
        let f8 = (t * 8.0) as usize;
        Some(match (self, right) {
            // Up by your head, swinging side to side from the wrist; the fingers flop on each turn.
            (Emote::Wave, true) => {
                let sw = (t * 9.0).sin();
                let pic = if (t * 9.0).cos().abs() < 0.45 { Pose::Flop as usize } else { Pose::Open as usize };
                place(pic, 0.36 + 0.03 * sw, 0.62, -0.1 + 0.38 * sw, 0.95)
            }
            // Thumbs up: punched up into view with a little bounce, then held.
            (Emote::ThumbsUp, true) => {
                let bounce = (-(t - 0.16).max(0.0) * 7.0).exp() * ((t - 0.16).max(0.0) * 22.0).sin();
                place(Pose::Thumb as usize, 0.2, 0.55 + 0.06 * bounce, -0.08, 0.92)
            }
            // Pointing ahead, jabbing twice.
            (Emote::Point, true) => {
                let jab = ((t - 0.2).max(0.0) * 9.0).sin().max(0.0) * if t < 1.0 { 1.0 } else { 0.0 };
                place(Pose::Point as usize, 0.1, 0.58 + 0.05 * jab, 0.05, 0.85 - 0.12 * jab)
            }
            // Palm out to whoever you meet: a plain hello, the fingers barely breathing.
            (Emote::Hello, true) => place(Pose::Palm0.nth((t * 2.5) as usize % 2), 0.2, 0.58, 0.06, 0.9),
            // Both hands up, every finger going (the video's wiggle).
            (Emote::Wiggle, _) => {
                let n = (f12 + if right { 0 } else { 2 }) % 4;
                place(Pose::Wig0.nth(n), 0.3, 0.55, -0.12 + 0.05 * (t * 7.0).sin(), 0.9)
            }
            // Both fists clenched twice and opened, as in the video.
            (Emote::Clench, _) => {
                let k = (t * 2.2) % 1.0;
                let pic = if k < 0.3 { Pose::Open } else if k < 0.42 || k > 0.88 { Pose::Half } else { Pose::Fist };
                let shake = if pic == Pose::Fist { (t * 40.0).sin() * 0.008 } else { 0.0 };
                place(pic as usize, 0.3 + shake, 0.48, -0.15, 0.9)
            }
            (Emote::Peace, true) => place(Pose::Peace as usize, 0.22, 0.56, -0.18 + 0.04 * (t * 3.0).sin(), 0.9),
            // Rock on, nodding to a beat.
            (Emote::RockOn, true) => {
                let beat = ((t * 4.0).fract() * std::f32::consts::PI).sin();
                place(Pose::Rock as usize, 0.2, 0.55 + 0.05 * beat, -0.06, 0.92)
            }
            // Palm up towards you, the index finger curling in and out: come here.
            (Emote::Beckon, true) => {
                let n = [0usize, 1, 2, 2, 1, 0, 0, 0][f8 % 8];
                place(Pose::Beck0.nth(n), 0.12, 0.5, 0.2, 0.9)
            }
            // Counting up on your fingers: one, two, three, four, five.
            (Emote::Count, true) => {
                let step = ((t - 0.15).max(0.0) / 0.55) as usize;
                let pic = [Pose::Point, Pose::Peace, Pose::Three, Pose::Four, Pose::Open][step.min(4)];
                let pop = ((t - 0.15).max(0.0) % 0.55 / 0.55 * 9.0).min(1.0);
                place(pic as usize, 0.18, 0.55, -0.05, 0.9 + 0.05 * (1.0 - pop))
            }
            _ => return None,
        })
    }
}

/// The hand wheel: hold V (or the d-pad's right) and move the mouse or a stick towards an
/// emote, then let go to play it.
#[derive(Default)]
pub struct Wheel {
    /// Open, and how far it has faded in (0..1).
    pub open: bool,
    fade: f32,
    /// Where the pointer is on the wheel (unit circle and a little past it).
    aim: dust_engine::glam::Vec2,
    /// The emote picked last, so a quick tap plays it again.
    pub last: Option<Emote>,
}

impl Wheel {
    pub fn new() -> Self {
        Wheel::default()
    }

    /// The emote under the pointer, if it is far enough from the middle.
    pub fn chosen(&self) -> Option<Emote> {
        if self.aim.length() < 0.35 {
            return None;
        }
        // Clockwise from the top, screen y down.
        let a = self.aim.x.atan2(-self.aim.y).rem_euclid(std::f32::consts::TAU);
        let n = Emote::ALL.len();
        let i = ((a / std::f32::consts::TAU * n as f32) + 0.5) as usize % n;
        Some(Emote::ALL[i])
    }

    /// Held this frame or not; `mouse` is the pointer's movement in pixels and `stick` a
    /// stick's position. Returns the emote to play when the wheel is let go.
    pub fn step(&mut self, held: bool, mouse: (i32, i32), stick: (f32, f32), dt: f32) -> Option<Emote> {
        ease(&mut self.fade, held as i32 as f32, 16.0, dt);
        if held {
            if !self.open {
                self.open = true;
                self.aim = dust_engine::glam::Vec2::ZERO;
            }
            self.aim += dust_engine::glam::Vec2::new(mouse.0 as f32, mouse.1 as f32) / 140.0;
            let st = dust_engine::glam::Vec2::new(stick.0, stick.1);
            if st.length() > 0.4 {
                self.aim = st.normalize();
            }
            if self.aim.length() > 1.0 {
                self.aim = self.aim.normalize();
            }
            return None;
        }
        if !self.open {
            return None;
        }
        self.open = false;
        let pick = self.chosen().or(self.last);
        if pick.is_some() {
            self.last = pick;
        }
        pick
    }

    /// Hold the wheel open pointing at `e` (debug, for screenshots).
    pub fn hold_at(&mut self, e: Emote) {
        let i = Emote::ALL.iter().position(|x| *x == e).unwrap_or(0) as f32;
        let a = i / Emote::ALL.len() as f32 * std::f32::consts::TAU;
        self.open = true;
        self.fade = 1.0;
        self.aim = dust_engine::glam::Vec2::new(a.sin(), -a.cos());
    }

    pub fn draw(&self, p: &Painter, m: &Metrics) {
        if self.fade < 0.02 {
            return;
        }
        use crate::ui::text;
        use dust_engine::ui::egui::{Align2, Stroke};
        let k = self.fade;
        let fa = |c: Color32, a: f32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * a * k) as u8);
        let u = m.u;
        let c = Pos2::new(m.w * 0.5, m.h * 0.5);
        let r_out = 250.0 * u * (0.9 + 0.1 * k);
        let r_in = 70.0 * u;
        let n = Emote::ALL.len();
        let pick = self.chosen();
        let paper = Color32::from_rgb(240, 234, 220);
        let shade = Color32::from_rgba_unmultiplied(10, 8, 20, 228);
        let clay = Color32::from_rgb(232, 128, 84);
        // A dark ring with one slice per emote.
        let tex = load_hand_textures(p, "fp", &PNGS);
        let size = tex[0].1;
        for (i, e) in Emote::ALL.into_iter().enumerate() {
            let a0 = (i as f32 - 0.5) / n as f32 * std::f32::consts::TAU;
            let a1 = (i as f32 + 0.5) / n as f32 * std::f32::consts::TAU;
            let on = pick == Some(e);
            let steps = 10;
            let mut pts = Vec::new();
            let gap = 0.012;
            for s in 0..=steps {
                let a = a0 + gap + (a1 - a0 - 2.0 * gap) * s as f32 / steps as f32;
                pts.push(c + Vec2::new(a.sin(), -a.cos()) * r_out);
            }
            for s in (0..=steps).rev() {
                let a = a0 + gap + (a1 - a0 - 2.0 * gap) * s as f32 / steps as f32;
                pts.push(c + Vec2::new(a.sin(), -a.cos()) * r_in);
            }
            let fill = if on { Color32::from_rgba_unmultiplied(70, 30, 30, 225) } else { shade };
            // egui fills convex shapes only: draw each slice as thin quads.
            for s in 0..steps {
                let q = vec![pts[s], pts[s + 1], pts[2 * steps + 1 - s - 1], pts[2 * steps + 1 - s]];
                p.add(dust_engine::ui::egui::Shape::convex_polygon(q, fa(fill, 1.0), Stroke::NONE));
            }
            let stroke = if on { Stroke::new(2.5 * u, fa(clay, 1.0)) } else { Stroke::new(1.0 * u, fa(paper, 0.25)) };
            p.add(dust_engine::ui::egui::Shape::closed_line(pts, stroke));
            // The clay hand itself, and its name under it.
            let am = (i as f32) / n as f32 * std::f32::consts::TAU;
            let mid = c + Vec2::new(am.sin(), -am.cos()) * (r_in + r_out) * 0.5;
            let ih = 92.0 * u * if on { 1.15 } else { 1.0 };
            let iw = ih * size.x / size.y;
            let tint = if on { Color32::WHITE } else { Color32::from_gray(200) };
            hand_quad(p, tex[e.icon()].0, mid + Vec2::new(0.0, ih * 0.42), iw, ih, 0.0, false, fa(tint, 1.0));
            text(p, mid + Vec2::new(0.0, ih * 0.42 + 4.0 * u), Align2::CENTER_TOP, e.name(), 11.0 * u, fa(if on { clay } else { paper }, if on { 1.0 } else { 0.8 }));
        }
        // The middle: what letting go will do.
        p.circle_filled(c, r_in - 6.0 * u, fa(shade, 1.0));
        let (title, sub) = match pick {
            Some(e) => (e.name(), "let go to play"),
            None => ("HANDS", "move to pick"),
        };
        text(p, c - Vec2::new(0.0, 6.0 * u), Align2::CENTER_BOTTOM, title, 15.0 * u, fa(paper, 1.0));
        text(p, c + Vec2::new(0.0, 2.0 * u), Align2::CENTER_TOP, sub, 10.0 * u, fa(paper, 0.6));
        // The pointer.
        let dot = c + Vec2::new(self.aim.x, self.aim.y) * (r_in - 14.0 * u);
        p.circle_filled(dot, 4.0 * u, fa(clay, 1.0));
    }
}

/// Debug: the wheel held and moved towards each emote in turn, then let go (frames at 30 fps
/// from `start`). Returns whether V is held and the mouse movement this frame.
pub fn demo_wheel(frame: u32, start: u32) -> (bool, (i32, i32)) {
    const PICK: u32 = 26;
    let mut f0 = start;
    for (i, e) in Emote::ALL.into_iter().enumerate() {
        let len = PICK + (e.secs() * 30.0) as u32 + 12;
        if frame >= f0 && frame < f0 + len {
            let lf = frame - f0;
            let a = i as f32 / Emote::ALL.len() as f32 * std::f32::consts::TAU;
            let mv = if (6..16).contains(&lf) { ((a.sin() * 17.0) as i32, (-a.cos() * 17.0) as i32) } else { (0, 0) };
            return (lf < PICK, mv);
        }
        f0 += len;
    }
    (false, (0, 0))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_picks_the_slice_under_the_pointer() {
        for e in Emote::ALL {
            let mut w = Wheel::new();
            w.hold_at(e);
            assert_eq!(w.chosen(), Some(e));
            assert_eq!(w.step(false, (0, 0), (0.0, 0.0), 0.016), Some(e));
            // A quick tap without moving plays it again.
            w.step(true, (0, 0), (0.0, 0.0), 0.016);
            assert_eq!(w.step(false, (0, 0), (0.0, 0.0), 0.016), Some(e));
        }
        let mut w = Wheel::new();
        w.step(true, (3, -2), (0.0, 0.0), 0.016);
        assert_eq!(w.step(false, (0, 0), (0.0, 0.0), 0.016), None, "a pointer near the middle picks nothing");
    }

    #[test]
    fn emote_names_parse_and_every_frame_exists() {
        for e in Emote::ALL {
            assert_eq!(Emote::parse(e.name()), Some(e));
            assert!(e.icon() < PNGS.len());
            let mut t = 0.0;
            while t < e.secs() {
                for right in [false, true] {
                    if let Some(p) = e.hand(right, t) {
                        assert!(p.pic < PNGS.len(), "{e:?} at {t}");
                    }
                }
                t += 1.0 / 60.0;
            }
        }
        assert_eq!(Emote::parse("thumbs_up"), Some(Emote::ThumbsUp));
        assert_eq!(Emote::parse("RockOn"), Some(Emote::RockOn));
    }
}
