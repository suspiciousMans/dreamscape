//! Controllers, bindings and button glyphs.
//!
//! One table says which key and which pad button does what (`bind`). The game asks it whether an
//! action is held or was just pressed, and the HUD asks it what to draw: the player's last device
//! decides whether a prompt shows a keyboard key or a pad button, and the pad's name decides which
//! family of buttons (Xbox letters, PlayStation shapes, Switch letters).
//!
//! In play, prompts are drawn as lumps of modelling clay (`clay_button`): a squashed blob with a
//! thumbprint, boiling at 8 fps like the rest of the clay, which squashes flat when you press it.

use std::cell::Cell;
use std::collections::HashMap;

use dust_engine::input::{Device, Input as Raw};
use dust_engine::sdl2::controller::{Axis, Button as Pad, GameController};
use dust_engine::sdl2::event::Event;
use dust_engine::sdl2::keyboard::Keycode as K;
use dust_engine::sdl2::GameControllerSubsystem;
use dust_engine::ui::egui::{epaint::PathShape, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// Which buttons to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Family {
    #[default]
    Keys,
    Xbox,
    PlayStation,
    Switch,
}

impl Family {
    /// Guess a pad's family from the name SDL gives it.
    pub fn from_name(name: &str) -> Family {
        let n = name.to_ascii_lowercase();
        if ["ps3", "ps4", "ps5", "dualshock", "dualsense", "playstation", "sony", "ps controller"].iter().any(|k| n.contains(k)) {
            Family::PlayStation
        } else if ["nintendo", "switch", "joy-con", "joycon", "pro controller"].iter().any(|k| n.contains(k)) {
            Family::Switch
        } else {
            Family::Xbox
        }
    }

    pub fn is_pad(self) -> bool {
        self != Family::Keys
    }
}

/// Settings > BUTTON PROMPTS.
pub const PROMPT_CHOICES: [&str; 5] = ["follow what I touch", "keyboard", "xbox", "playstation", "switch"];

/// Every thing the player can do, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Move,
    Look,
    Jump,
    Strike,
    Talk,
    Shift,
    Hands,
    Calm,
    Ability(u8),
    Wheel,
    Photo,
    Effect,
    List,
    Pause,
    // Menus.
    Ok,
    Back,
    Choose,
    Change,
    PrevTab,
    NextTab,
    Help,
    Reroll,
    Skip,
}

/// Where an action sits on a pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadIn {
    B(Pad),
    LeftTrigger,
    RightTrigger,
    LeftStick,
    RightStick,
    DPad,
    None,
}

/// The keys and the pad input for one action.
pub struct Bind {
    pub keys: &'static [K],
    /// What the keyboard prompt says.
    pub key_label: &'static str,
    pub pad: PadIn,
}

/// The table. Keyboard keys are the game's long-standing ones; the pad follows the usual
/// first-person layout: south jumps, east strikes, west talks, north shifts plane, the bumpers
/// and right trigger are abilities, and the left trigger is held to calm a fear.
pub fn bind(a: Act) -> Bind {
    use PadIn::*;
    let b = |keys: &'static [K], key_label: &'static str, pad: PadIn| Bind { keys, key_label, pad };
    match a {
        Act::Move => b(&[K::W, K::A, K::S, K::D], "WASD", LeftStick),
        Act::Look => b(&[], "MOUSE", RightStick),
        Act::Jump => b(&[K::Space], "SPACE", B(Pad::A)),
        Act::Strike => b(&[K::F], "F", B(Pad::B)),
        Act::Talk => b(&[K::T, K::Return], "T", B(Pad::X)),
        Act::Shift => b(&[K::Q], "Q", B(Pad::Y)),
        Act::Hands => b(&[K::H], "H", B(Pad::LeftStick)),
        Act::Calm => b(&[K::L], "L", LeftTrigger),
        Act::Ability(0) => b(&[K::LShift, K::RShift, K::Num1], "SHIFT", B(Pad::LeftShoulder)),
        Act::Ability(1) => b(&[K::E, K::Num2], "E", B(Pad::RightShoulder)),
        Act::Ability(2) => b(&[K::Num3], "3", RightTrigger),
        Act::Ability(3) => b(&[K::Num4], "4", B(Pad::RightStick)),
        Act::Ability(_) => b(&[K::Num5], "5", B(Pad::DPadDown)),
        Act::Wheel => b(&[K::V], "V", B(Pad::DPadRight)),
        Act::Photo => b(&[K::P], "P", B(Pad::DPadUp)),
        Act::Effect => b(&[K::G], "G", B(Pad::DPadLeft)),
        Act::List => b(&[K::Tab], "TAB", B(Pad::Back)),
        Act::Pause => b(&[K::Escape], "ESC", B(Pad::Start)),
        Act::Ok => b(&[K::Return, K::KpEnter, K::Space], "ENTER", B(Pad::A)),
        Act::Back => b(&[K::Escape], "ESC", B(Pad::B)),
        Act::Choose => b(&[K::Up, K::Down], "\u{2191}\u{2193}", DPad),
        Act::Change => b(&[K::Left, K::Right], "\u{2190}\u{2192}", DPad),
        Act::PrevTab => b(&[K::Q], "Q", B(Pad::LeftShoulder)),
        Act::NextTab => b(&[K::E], "E", B(Pad::RightShoulder)),
        Act::Help => b(&[K::F1], "F1", B(Pad::Back)),
        Act::Reroll => b(&[K::R], "R", B(Pad::LeftShoulder)),
        Act::Skip => b(&[K::X], "X", B(Pad::Y)),
    }
}

// ------------------------------------------------------------------ the shown family

thread_local! {
    static SHOWN: Cell<Family> = Cell::new(Family::Keys);
    static PRESSED: Cell<u64> = Cell::new(0);
}

/// The family prompts are drawn in this frame.
pub fn shown() -> Family {
    SHOWN.with(|s| s.get())
}

pub fn set_shown(f: Family) {
    SHOWN.with(|s| s.set(f));
}

fn act_bit(a: Act) -> u64 {
    let i = match a {
        Act::Move => 0,
        Act::Look => 1,
        Act::Jump => 2,
        Act::Strike => 3,
        Act::Talk => 4,
        Act::Shift => 5,
        Act::Hands => 6,
        Act::Calm => 7,
        Act::Ability(n) => 8 + (n.min(4) as u32),
        Act::Wheel => 13,
        Act::Photo => 14,
        Act::Effect => 15,
        Act::List => 16,
        Act::Pause => 17,
        Act::Ok => 18,
        Act::Back => 19,
        Act::Choose => 20,
        Act::Change => 21,
        Act::PrevTab => 22,
        Act::NextTab => 23,
        Act::Help => 24,
        Act::Reroll => 25,
        Act::Skip => 26,
    };
    1u64 << i
}

/// Whether the action's button is held down this frame (for squashing its glyph).
pub fn held_now(a: Act) -> bool {
    PRESSED.with(|p| p.get() & act_bit(a) != 0)
}

const ALL: [Act; 27] = [
    Act::Move, Act::Look, Act::Jump, Act::Strike, Act::Talk, Act::Shift, Act::Hands, Act::Calm,
    Act::Ability(0), Act::Ability(1), Act::Ability(2), Act::Ability(3), Act::Ability(4),
    Act::Wheel, Act::Photo, Act::Effect, Act::List, Act::Pause, Act::Ok, Act::Back, Act::Choose,
    Act::Change, Act::PrevTab, Act::NextTab, Act::Help, Act::Reroll, Act::Skip,
];

// ------------------------------------------------------------------ pads

/// The game's own view of the pads: names (for the glyph family), trigger edges, and rumble.
#[derive(Default)]
pub struct Pads {
    open: Vec<GameController>,
    names: HashMap<u32, String>,
    lt: (bool, bool),
    rt: (bool, bool),
    /// The family of the pad touched last.
    pub family: Family,
    /// Settings: 0 auto, 1 keyboard, 2 Xbox, 3 PlayStation, 4 Switch.
    pub force: u8,
    pub rumble: bool,
}

impl Pads {
    pub fn new() -> Self {
        Pads { family: Family::Xbox, rumble: true, ..Default::default() }
    }

    /// Keep our own handle on each pad (SDL counts opens), for its name and its motors.
    pub fn handle_event(&mut self, ev: &Event, sys: &GameControllerSubsystem) {
        match ev {
            Event::ControllerDeviceAdded { which, .. } => {
                if let Ok(c) = sys.open(*which) {
                    let name = c.name();
                    log::info!("pad {}: {} -> {:?}", c.instance_id(), name, Family::from_name(&name));
                    self.family = Family::from_name(&name);
                    self.names.insert(c.instance_id(), name);
                    self.open.push(c);
                }
            }
            Event::ControllerDeviceRemoved { which, .. } => {
                self.open.retain(|c| c.instance_id() != *which);
                self.names.remove(which);
            }
            Event::ControllerButtonDown { which, .. } | Event::ControllerAxisMotion { which, .. } => {
                if let Some(n) = self.names.get(which) {
                    self.family = Family::from_name(n);
                }
            }
            _ => {}
        }
    }

    /// Once a frame, before reading input: trigger edges, and which glyphs to show.
    pub fn begin(&mut self, i: &Raw) {
        let l = i.pad_axis(Axis::TriggerLeft) > 0.45;
        let r = i.pad_axis(Axis::TriggerRight) > 0.45;
        self.lt = (l, l && !self.lt.0);
        self.rt = (r, r && !self.rt.0);
        let fam = match self.force {
            1 => Family::Keys,
            2 => Family::Xbox,
            3 => Family::PlayStation,
            4 => Family::Switch,
            _ => {
                if i.last_device() == Device::Controller {
                    self.family
                } else {
                    Family::Keys
                }
            }
        };
        set_shown(fam);
        let mut bits = 0;
        for a in ALL {
            if self.down(i, a) {
                bits |= act_bit(a);
            }
        }
        PRESSED.with(|p| p.set(bits));
    }

    fn pad_down(&self, i: &Raw, p: PadIn) -> bool {
        match p {
            PadIn::B(b) => i.controller_button_down(b),
            PadIn::LeftTrigger => self.lt.0,
            PadIn::RightTrigger => self.rt.0,
            _ => false,
        }
    }

    fn pad_pressed(&self, i: &Raw, p: PadIn) -> bool {
        match p {
            PadIn::B(b) => i.controller_just_pressed(b),
            PadIn::LeftTrigger => self.lt.1,
            PadIn::RightTrigger => self.rt.1,
            _ => false,
        }
    }

    /// The action's key or button is held.
    pub fn down(&self, i: &Raw, a: Act) -> bool {
        let b = bind(a);
        b.keys.iter().any(|k| i.is_key_down(*k)) || self.pad_down(i, b.pad)
    }

    /// The action's key or button went down this frame.
    pub fn pressed(&self, i: &Raw, a: Act) -> bool {
        let b = bind(a);
        b.keys.iter().any(|k| i.just_pressed(*k)) || self.pad_pressed(i, b.pad)
    }

    /// Only the pad half of an action (where the key is read elsewhere).
    pub fn pad_only(&self, i: &Raw, a: Act) -> bool {
        self.pad_pressed(i, bind(a).pad)
    }

    /// Shake every pad: `low` and `high` motor strength 0..1, for `ms`.
    pub fn buzz(&mut self, low: f32, high: f32, ms: u32) {
        if !self.rumble {
            return;
        }
        let l = (low.clamp(0.0, 1.0) * 65535.0) as u16;
        let h = (high.clamp(0.0, 1.0) * 65535.0) as u16;
        for c in self.open.iter_mut() {
            let _ = c.set_rumble(l, h, ms);
        }
    }
}

// ------------------------------------------------------------------ labels

/// What a glyph shows: a face button (by position), a word, or a stick/pad shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    South,
    East,
    West,
    North,
    Text(&'static str),
    Stick { right: bool, click: bool },
    DPad(Option<u8>),
}

/// The face of a pad input, in a family. SDL names face buttons by position (A south, B east,
/// X west, Y north), except on Nintendo pads, where SDL (by default) names them by their printed
/// letter, so the letters always match what is printed on the button.
pub fn pad_face(p: PadIn) -> Face {
    match p {
        PadIn::B(Pad::A) => Face::South,
        PadIn::B(Pad::B) => Face::East,
        PadIn::B(Pad::X) => Face::West,
        PadIn::B(Pad::Y) => Face::North,
        PadIn::B(Pad::LeftShoulder) => Face::Text("LB"),
        PadIn::B(Pad::RightShoulder) => Face::Text("RB"),
        PadIn::B(Pad::Back) => Face::Text("VIEW"),
        PadIn::B(Pad::Start) => Face::Text("MENU"),
        PadIn::B(Pad::LeftStick) => Face::Stick { right: false, click: true },
        PadIn::B(Pad::RightStick) => Face::Stick { right: true, click: true },
        PadIn::B(Pad::DPadUp) => Face::DPad(Some(0)),
        PadIn::B(Pad::DPadRight) => Face::DPad(Some(1)),
        PadIn::B(Pad::DPadDown) => Face::DPad(Some(2)),
        PadIn::B(Pad::DPadLeft) => Face::DPad(Some(3)),
        PadIn::B(_) => Face::Text("?"),
        PadIn::LeftTrigger => Face::Text("LT"),
        PadIn::RightTrigger => Face::Text("RT"),
        PadIn::LeftStick => Face::Stick { right: false, click: false },
        PadIn::RightStick => Face::Stick { right: true, click: false },
        PadIn::DPad => Face::DPad(None),
        PadIn::None => Face::Text(""),
    }
}

/// The face for an action in the shown family.
pub fn face(a: Act) -> Face {
    if shown().is_pad() {
        pad_face(bind(a).pad)
    } else {
        Face::Text(bind(a).key_label)
    }
}

/// Words printed on shoulder, trigger and menu buttons differ by family.
fn family_word(f: Family, w: &'static str) -> &'static str {
    match (f, w) {
        (Family::PlayStation, "LB") => "L1",
        (Family::PlayStation, "RB") => "R1",
        (Family::PlayStation, "LT") => "L2",
        (Family::PlayStation, "RT") => "R2",
        (Family::PlayStation, "VIEW") => "SHARE",
        (Family::PlayStation, "MENU") => "OPTIONS",
        (Family::Switch, "LB") => "L",
        (Family::Switch, "RB") => "R",
        (Family::Switch, "LT") => "ZL",
        (Family::Switch, "RT") => "ZR",
        (Family::Switch, "VIEW") => "\u{2212}",
        (Family::Switch, "MENU") => "+",
        _ => w,
    }
}

/// The letter a face button carries (PlayStation draws a shape instead).
fn face_letter(f: Family, face: Face) -> &'static str {
    match (f, face) {
        (_, Face::South) => "A",
        (_, Face::East) => "B",
        (_, Face::West) => "X",
        (_, Face::North) => "Y",
        _ => "",
    }
}

/// A plain-text name for an action's button, for sentences ("press A to talk").
pub fn word(a: Act) -> String {
    let f = shown();
    match face(a) {
        Face::Text(t) => family_word(f, t).to_string(),
        Face::Stick { right, click } => format!("{}{}", if right { "R" } else { "L" }, if click { "3" } else { " stick" }),
        Face::DPad(Some(d)) => format!("d-pad {}", ["up", "right", "down", "left"][d as usize]),
        Face::DPad(None) => "d-pad".into(),
        fc => match f {
            Family::PlayStation => ["cross", "circle", "square", "triangle"][face_index(fc)].into(),
            _ => face_letter(f, fc).into(),
        },
    }
}

fn face_index(f: Face) -> usize {
    match f {
        Face::South => 0,
        Face::East => 1,
        Face::West => 2,
        _ => 3,
    }
}

/// A menu keycap's label, translated for the pad when one is in use. The journal menus print
/// keys as labels ("ENTER", "ESC", "F1"); on a pad they print the button instead.
pub fn menu_label(key: &str) -> String {
    if !shown().is_pad() {
        return key.to_string();
    }
    match menu_act(key) {
        Some(a) => word(a).to_uppercase(),
        None => key.to_string(),
    }
}

/// The action a menu key label stands for.
fn menu_act(key: &str) -> Option<Act> {
    Some(match key {
        "ENTER" | "SPACE" => Act::Ok,
        "ESC" | "BACKSPACE" => Act::Back,
        "\u{2191}\u{2193}" => Act::Choose,
        "\u{2190}\u{2192}" => Act::Change,
        "F1" => Act::Help,
        "Q" => Act::PrevTab,
        "E" => Act::NextTab,
        "R" => Act::Reroll,
        "X" => Act::Skip,
        "F" => Act::Strike,
        "T" => Act::Talk,
        "H" => Act::Hands,
        "L" => Act::Calm,
        "P" => Act::Photo,
        "G" => Act::Effect,
        "V" => Act::Wheel,
        "TAB" => Act::List,
        "SHIFT" => Act::Ability(0),
        "3" => Act::Ability(2),
        "4" => Act::Ability(3),
        "5" => Act::Ability(4),
        _ => return None,
    })
}

/// The play action a `[KEY]` token in a hint means ("[L]", "[SPACE]", "[SHIFT / E]" takes the first).
pub fn token_act(tok: &str) -> Option<Act> {
    let first = tok.split('/').next().unwrap_or("").trim();
    Some(match first {
        "SPACE" => Act::Jump,
        "F" => Act::Strike,
        "T" => Act::Talk,
        "Q" => Act::Shift,
        "H" => Act::Hands,
        "L" => Act::Calm,
        "SHIFT" | "1" => Act::Ability(0),
        "E" | "2" => Act::Ability(1),
        "3" => Act::Ability(2),
        "4" => Act::Ability(3),
        "5" => Act::Ability(4),
        "V" => Act::Wheel,
        "P" => Act::Photo,
        "G" => Act::Effect,
        "TAB" => Act::List,
        "ESC" => Act::Pause,
        "WASD" => Act::Move,
        "MOUSE" => Act::Look,
        _ => return None,
    })
}

/// A sentence with its `[KEY]` tokens written out as the shown device's button names
/// ("[Q] to shift" reads "Q to shift" on a keyboard, "Y to shift" on an Xbox pad).
pub fn fill(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some(b) = rest[a..].find(']') else { break };
        out.push_str(&rest[..a]);
        match token_act(&rest[a + 1..a + b]) {
            Some(act) => out.push_str(&word(act)),
            None => out.push_str(&rest[a..a + b + 1]),
        }
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    out
}

/// With PlayStation prompts, a menu key that is a face button, to engrave as its shape.
pub fn menu_ps_face(key: &str) -> Option<Face> {
    if shown() != Family::PlayStation {
        return None;
    }
    match pad_face(bind(menu_act(key)?).pad) {
        f @ (Face::South | Face::East | Face::West | Face::North) => Some(f),
        _ => None,
    }
}

/// A PlayStation shape drawn as an engraved line (for the journal menus).
pub fn engrave_ps(p: &Painter, mid: Pos2, r: f32, fc: Face, col: Color32, u: f32) {
    let st = Stroke::new(1.2 * u, col);
    match fc {
        Face::South => {
            p.line_segment([Pos2::new(mid.x - r, mid.y - r), Pos2::new(mid.x + r, mid.y + r)], st);
            p.line_segment([Pos2::new(mid.x - r, mid.y + r), Pos2::new(mid.x + r, mid.y - r)], st);
        }
        Face::East => {
            p.circle_stroke(mid, r * 1.1, st);
        }
        Face::West => {
            p.rect_stroke(Rect::from_center_size(mid, Vec2::splat(r * 2.0)), 0.0, st);
        }
        _ => {
            p.add(Shape::closed_line(vec![Pos2::new(mid.x, mid.y - r * 1.2), Pos2::new(mid.x + r * 1.15, mid.y + r * 0.85), Pos2::new(mid.x - r * 1.15, mid.y + r * 0.85)], st));
        }
    }
}

// ------------------------------------------------------------------ clay glyphs

/// Plasticine colours: the family's own button colours, softened as if mixed with white clay.
fn clay_color(f: Family, face: Face, seed: u32) -> Color32 {
    let i = face_index(face);
    match (f, face) {
        (Family::Xbox, Face::South | Face::East | Face::West | Face::North) => [
            Color32::from_rgb(120, 186, 92),
            Color32::from_rgb(214, 96, 84),
            Color32::from_rgb(86, 140, 214),
            Color32::from_rgb(232, 196, 82),
        ][i],
        (Family::PlayStation, Face::South | Face::East | Face::West | Face::North) => Color32::from_rgb(66, 62, 74),
        (Family::Switch, Face::South | Face::East | Face::West | Face::North) => Color32::from_rgb(78, 76, 84),
        (Family::Keys, Face::Text("")) | (_, Face::Text("")) => Color32::from_rgb(214, 84, 76),
        (Family::Keys, _) => PLAYDOUGH[(seed as usize) % PLAYDOUGH.len()],
        _ => Color32::from_rgb(92, 90, 104),
    }
}

/// Keyboard keys come in tub colours, one per action, so the same key always looks the same.
const PLAYDOUGH: [Color32; 6] = [
    Color32::from_rgb(246, 156, 176),
    Color32::from_rgb(140, 214, 178),
    Color32::from_rgb(248, 214, 104),
    Color32::from_rgb(136, 186, 242),
    Color32::from_rgb(246, 172, 112),
    Color32::from_rgb(196, 164, 236),
];

/// PlayStation shape colours.
fn ps_shape_color(face: Face) -> Color32 {
    [
        Color32::from_rgb(138, 170, 236),
        Color32::from_rgb(236, 120, 126),
        Color32::from_rgb(226, 150, 206),
        Color32::from_rgb(110, 210, 180),
    ][face_index(face)]
}

fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

fn mul(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied((c.r() as f32 * k).min(255.0) as u8, (c.g() as f32 * k).min(255.0) as u8, (c.b() as f32 * k).min(255.0) as u8, c.a())
}

fn alpha(c: Color32, k: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * k.clamp(0.0, 1.0)) as u8)
}

/// A lumpy closed outline: an ellipse (or a rounded slab when `w > h`) pushed in and out by a few
/// slow bumps, re-rolled 8 times a second so it boils like hand-animated clay.
fn blob(c: Pos2, w: f32, h: f32, seed: u32, t: f32, lump: f32) -> Vec<Pos2> {
    let boil = (t * 8.0) as u32;
    let n = 28;
    let ph: [f32; 3] = [hash(seed) * 6.28, hash(seed + 1) * 6.28, hash(seed.wrapping_add(boil * 7)) * 6.28];
    (0..n)
        .map(|k| {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let (s, co) = a.sin_cos();
            // A superellipse: rounder slabs for wide keys.
            let e = if w > h * 1.3 { 0.5 } else { 1.0 };
            let x = co.signum() * co.abs().powf(e);
            let y = s.signum() * s.abs().powf(e);
            let r = 1.0 + lump * (0.05 * (3.0 * a + ph[0]).sin() + 0.035 * (5.0 * a + ph[1]).sin() + 0.025 * (2.0 * a + ph[2]).sin());
            Pos2::new(c.x + x * w * 0.5 * r, c.y + y * h * 0.5 * r)
        })
        .collect()
}

fn fill_poly(p: &Painter, pts: Vec<Pos2>, col: Color32) {
    p.add(Shape::Path(PathShape::convex_polygon(pts, col, Stroke::NONE)));
}

/// The look of a clay glyph.
#[derive(Clone, Copy)]
pub struct ClayLook {
    pub size: f32,
    pub t: f32,
    /// 0..1: how flat it is squashed (pressed).
    pub squash: f32,
    /// 0..1 fade.
    pub alpha: f32,
    pub font: fn(f32) -> FontId,
}

/// Draw one clay button for an action, centred at `c`. Returns its rect.
pub fn clay_act(p: &Painter, c: Pos2, a: Act, look: ClayLook) -> Rect {
    let squash = if held_now(a) { look.squash.max(1.0) } else { look.squash };
    clay_face(p, c, face(a), ClayLook { squash, ..look }, act_bit(a) as u32)
}

/// Width a clay glyph will take.
pub fn clay_width(p: &Painter, a: Act, look: &ClayLook) -> f32 {
    let f = shown();
    match face(a) {
        Face::Text(t) => {
            let w = p.layout_no_wrap(family_word(f, t).to_string(), (look.font)(look.size * 0.62), Color32::WHITE).size().x;
            (w + look.size * 0.7).max(look.size * 1.05)
        }
        _ => look.size * 1.05,
    }
}

/// Draw a clay button with a given face.
pub fn clay_face(p: &Painter, c: Pos2, fc: Face, look: ClayLook, seed: u32) -> Rect {
    let f = shown();
    let s = look.size;
    let k = look.alpha;
    let sq = look.squash.clamp(0.0, 1.0);
    // Pressed clay spreads out and sits lower.
    let (sx, sy) = (1.0 + 0.16 * sq, 1.0 - 0.24 * sq);
    let text = match fc {
        Face::Text(t) => Some(family_word(f, t)),
        _ => None,
    };
    let tw = text.map(|t| p.layout_no_wrap(t.to_string(), (look.font)(s * 0.62), Color32::WHITE).size().x).unwrap_or(0.0);
    let w = (tw + s * 0.7).max(s * 1.05) * sx;
    let h = s * sy;
    let c = Pos2::new(c.x, c.y + s * 0.12 * sq);
    let base = clay_color(f, fc, seed.trailing_zeros());
    let lump = 1.0;
    // A soft contact shadow, a darker underside, the lump, and a lit top.
    fill_poly(p, blob(Pos2::new(c.x + s * 0.06, c.y + s * 0.16), w * 1.02, h * 0.98, seed + 11, look.t, lump), alpha(Color32::from_rgb(20, 14, 24), 0.45 * k));
    fill_poly(p, blob(c, w, h, seed, look.t, lump), alpha(mul(base, 0.62), k));
    fill_poly(p, blob(Pos2::new(c.x - s * 0.02, c.y - s * 0.07), w * 0.9, h * 0.8, seed + 3, look.t, lump), alpha(base, k));
    fill_poly(p, blob(Pos2::new(c.x - w * 0.16, c.y - h * 0.22), w * 0.34, h * 0.2, seed + 5, look.t, lump * 1.5), alpha(mul(base, 1.28), 0.75 * k));
    // A thumbprint: a few arcs pressed into the top.
    let tp = Pos2::new(c.x + w * 0.2, c.y - h * 0.05);
    for r in 1..=3 {
        let rr = s * 0.07 * r as f32;
        let pts: Vec<Pos2> = (0..9).map(|j| {
            let a = -2.4 + j as f32 * 0.3;
            Pos2::new(tp.x + a.cos() * rr * 1.2, tp.y + a.sin() * rr)
        }).collect();
        p.add(Shape::line(pts, Stroke::new(s * 0.022, alpha(mul(base, 0.8), 0.6 * k))));
    }
    let ink = match (f, fc) {
        (Family::Keys, _) => Color32::from_rgb(52, 40, 46),
        (Family::Xbox, Face::North) => Color32::from_rgb(70, 52, 20),
        _ => Color32::from_rgb(250, 244, 232),
    };
    let ink = alpha(ink, k);
    let mid = Pos2::new(c.x - s * 0.02, c.y - s * 0.07);
    match fc {
        Face::Text(_) => {
            p.text(mid, Align2::CENTER_CENTER, text.unwrap_or(""), (look.font)(s * 0.62), ink);
        }
        Face::South | Face::East | Face::West | Face::North if f == Family::PlayStation => {
            let col = alpha(ps_shape_color(fc), k);
            let r = s * 0.2;
            let st = Stroke::new(s * 0.075, col);
            match fc {
                Face::South => {
                    p.line_segment([Pos2::new(mid.x - r, mid.y - r), Pos2::new(mid.x + r, mid.y + r)], st);
                    p.line_segment([Pos2::new(mid.x - r, mid.y + r), Pos2::new(mid.x + r, mid.y - r)], st);
                }
                Face::East => {
                    p.circle_stroke(mid, r * 1.05, st);
                }
                Face::West => {
                    p.rect_stroke(Rect::from_center_size(mid, Vec2::splat(r * 1.9)), 0.0, st);
                }
                _ => {
                    let pts = vec![Pos2::new(mid.x, mid.y - r * 1.15), Pos2::new(mid.x + r * 1.1, mid.y + r * 0.8), Pos2::new(mid.x - r * 1.1, mid.y + r * 0.8)];
                    p.add(Shape::closed_line(pts, st));
                }
            }
        }
        Face::South | Face::East | Face::West | Face::North => {
            p.text(mid, Align2::CENTER_CENTER, face_letter(f, fc), (look.font)(s * 0.62), ink);
        }
        Face::Stick { right, click } => {
            // A clay stick: a dimpled cap, an L or R, and a dent ring when it is pressed in.
            p.circle_stroke(mid, s * 0.26, Stroke::new(s * 0.05, alpha(mul(base, 1.35), k)));
            p.text(mid, Align2::CENTER_CENTER, if right { "R" } else { "L" }, (look.font)(s * 0.4), ink);
            if click {
                p.circle_stroke(mid, s * 0.36, Stroke::new(s * 0.025, alpha(ink, 0.6)));
            }
        }
        Face::DPad(dir) => {
            let arm = s * 0.26;
            let th = s * 0.15;
            let cross_col = alpha(Color32::from_rgb(236, 228, 210), k);
            p.rect_filled(Rect::from_center_size(mid, Vec2::new(arm * 2.0, th)), th * 0.3, cross_col);
            p.rect_filled(Rect::from_center_size(mid, Vec2::new(th, arm * 2.0)), th * 0.3, cross_col);
            if let Some(d) = dir {
                let off = [Vec2::new(0.0, -1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(-1.0, 0.0)][d as usize] * arm * 0.62;
                p.rect_filled(Rect::from_center_size(mid + off, Vec2::splat(th * 1.05)), th * 0.3, alpha(Color32::from_rgb(232, 96, 84), k));
            }
        }
    }
    Rect::from_center_size(c, Vec2::new(w, h))
}

/// A row of clay prompts with a word after each, laid from `left` (or centred on it when `center`).
pub fn clay_hints(p: &Painter, at: Pos2, center: bool, hints: &[(Act, &str)], look: ClayLook, word_font: FontId, col: Color32) -> f32 {
    let gap = look.size * 0.7;
    let widths: Vec<f32> = hints
        .iter()
        .map(|(a, w)| clay_width(p, *a, &look) + look.size * 0.3 + p.layout_no_wrap(w.to_string(), word_font.clone(), col).size().x)
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + gap * hints.len().saturating_sub(1) as f32;
    let mut x = if center { at.x - total * 0.5 } else { at.x };
    for ((a, w), wd) in hints.iter().zip(widths) {
        let cw = clay_width(p, *a, &look);
        clay_act(p, Pos2::new(x + cw * 0.5, at.y), *a, look);
        p.text(Pos2::new(x + cw + look.size * 0.3, at.y), Align2::LEFT_CENTER, *w, word_font.clone(), col);
        x += wd + gap;
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_from_names() {
        assert_eq!(Family::from_name("PS5 Controller"), Family::PlayStation);
        assert_eq!(Family::from_name("Sony DualSense Wireless Controller"), Family::PlayStation);
        assert_eq!(Family::from_name("Nintendo Switch Pro Controller"), Family::Switch);
        assert_eq!(Family::from_name("Xbox Series X Controller"), Family::Xbox);
        assert_eq!(Family::from_name("8BitDo SN30 Pro"), Family::Xbox);
    }

    #[test]
    fn every_action_has_a_pad_button_and_no_two_play_actions_share_one() {
        let play = [
            Act::Jump, Act::Strike, Act::Talk, Act::Shift, Act::Hands, Act::Calm, Act::Ability(0), Act::Ability(1),
            Act::Ability(2), Act::Ability(3), Act::Ability(4), Act::Wheel, Act::Photo, Act::Effect, Act::List, Act::Pause,
        ];
        for (i, a) in play.iter().enumerate() {
            assert_ne!(bind(*a).pad, PadIn::None, "{a:?}");
            for b in &play[i + 1..] {
                assert_ne!(bind(*a).pad, bind(*b).pad, "{a:?} and {b:?} share a button");
            }
        }
    }

    #[test]
    fn words_follow_the_family() {
        set_shown(Family::Keys);
        assert_eq!(word(Act::Strike), "F");
        set_shown(Family::Xbox);
        assert_eq!(word(Act::Jump), "A");
        assert_eq!(word(Act::Calm), "LT");
        set_shown(Family::PlayStation);
        assert_eq!(word(Act::Jump), "cross");
        assert_eq!(word(Act::Calm), "L2");
        set_shown(Family::Switch);
        assert_eq!(word(Act::Jump), "A");
        assert_eq!(word(Act::Calm), "ZL");
        assert_eq!(menu_label("ENTER"), "A");
        set_shown(Family::Keys);
        assert_eq!(menu_label("ENTER"), "ENTER");
    }
}
