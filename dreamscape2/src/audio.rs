//! Procedural sound. Every effect and every piece of music is synthesised at
//! start-up (no audio files). With no audio device the game runs silent.

use crate::dream::Theme;
use crate::flow::Sfx;
use crate::rng::Rng;
use crate::sim::Ev;
use dust_engine::audio::{AudioContext, LoopBuffer};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const RATE: u32 = 22_050;
const TAU: f32 = std::f32::consts::TAU;

fn n(secs: f32) -> usize {
    (secs * RATE as f32) as usize
}

fn finish(mut v: Vec<f32>, peak: f32) -> Vec<f32> {
    let m = v.iter().fold(0.0f32, |a, b| a.max(b.abs())).max(1e-6);
    for s in v.iter_mut() {
        *s *= peak / m;
    }
    // A short fade so nothing clicks at the end.
    let tail = n(0.01).min(v.len());
    let len = v.len();
    for i in 0..tail {
        v[len - 1 - i] *= i as f32 / tail as f32;
    }
    v
}

fn noise(rng: &mut Rng) -> f32 {
    rng.f() * 2.0 - 1.0
}

/// A sine/square/tri blend with a glide from `f0` to `f1`, exponential decay.
fn blip(f0: f32, f1: f32, dur: f32, decay: f32, square: f32) -> Vec<f32> {
    let len = n(dur);
    let mut ph = 0.0f32;
    (0..len)
        .map(|i| {
            let u = i as f32 / len as f32;
            let f = f0 + (f1 - f0) * u;
            ph += f / RATE as f32;
            let s = (ph * TAU).sin();
            let q = if s >= 0.0 { 1.0 } else { -1.0 };
            let env = (-u * decay).exp() * (1.0 - u).min(1.0);
            (s * (1.0 - square) + q * square * 0.5) * env
        })
        .collect()
}

fn burst(dur: f32, decay: f32, lp: f32, seed: u64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let len = n(dur);
    let mut y = 0.0;
    (0..len)
        .map(|i| {
            let u = i as f32 / len as f32;
            y += (noise(&mut rng) - y) * lp;
            y * (-u * decay).exp()
        })
        .collect()
}

fn mix_into(a: &mut Vec<f32>, b: &[f32], at: f32, gain: f32) {
    let off = n(at);
    if a.len() < off + b.len() {
        a.resize(off + b.len(), 0.0);
    }
    for (i, s) in b.iter().enumerate() {
        a[off + i] += s * gain;
    }
}

fn chord(freqs: &[f32], dur: f32, decay: f32) -> Vec<f32> {
    let mut out = vec![0.0; n(dur)];
    for (k, &f) in freqs.iter().enumerate() {
        let b = blip(f, f, dur, decay, 0.0);
        mix_into(&mut out, &b, k as f32 * 0.04, 0.6);
    }
    out
}

pub struct Bank {
    sfx: HashMap<&'static str, Vec<f32>>,
}

fn build_bank() -> Bank {
    let mut m: HashMap<&'static str, Vec<f32>> = HashMap::new();
    let mut put = |k: &'static str, v: Vec<f32>, peak: f32| {
        m.insert(k, finish(v, peak));
    };
    put("jump", blip(260.0, 520.0, 0.14, 3.0, 0.2), 0.35);
    put("land", burst(0.12, 6.0, 0.15, 1), 0.4);
    let mut hit = burst(0.35, 4.0, 0.5, 2);
    mix_into(&mut hit, &blip(220.0, 70.0, 0.3, 4.0, 0.5), 0.0, 0.9);
    put("hit", hit, 0.7);
    let mut caught = blip(440.0, 55.0, 0.9, 2.5, 0.4);
    mix_into(&mut caught, &burst(0.6, 3.0, 0.2, 3), 0.0, 0.5);
    put("caught", caught, 0.7);
    let mut shard = vec![];
    for (i, f) in [659.0, 880.0, 1175.0, 1568.0].iter().enumerate() {
        mix_into(&mut shard, &blip(*f, *f, 0.5, 4.0, 0.0), i as f32 * 0.07, 0.6);
    }
    put("shard", shard, 0.6);
    put("sigil", chord(&[392.0, 587.0, 784.0], 0.7, 3.0), 0.55);
    put("portal", chord(&[261.6, 392.0, 523.3, 784.0], 1.2, 2.2), 0.55);
    put("swing", burst(0.16, 5.0, 0.35, 4), 0.45);
    put("strikehit", blip(900.0, 300.0, 0.1, 6.0, 0.6), 0.5);
    let mut kill = blip(660.0, 110.0, 0.5, 3.0, 0.2);
    mix_into(&mut kill, &burst(0.3, 5.0, 0.4, 5), 0.0, 0.5);
    put("kill", kill, 0.6);
    put("ability", blip(300.0, 1200.0, 0.3, 2.5, 0.1), 0.45);
    put("fail", blip(120.0, 90.0, 0.2, 4.0, 0.9), 0.4);
    put("seen", blip(880.0, 880.0, 0.25, 2.0, 0.6), 0.45);
    put("teleport", blip(500.0, 1500.0, 0.3, 3.0, 0.3), 0.5);
    put("fell", blip(900.0, 80.0, 0.8, 2.0, 0.0), 0.5);
    put("loop", blip(1000.0, 200.0, 0.8, 1.5, 0.0), 0.5);
    put("calm", chord(&[523.3, 659.3, 784.0], 0.6, 3.0), 0.4);
    put("windup", blip(70.0, 200.0, 0.8, 0.5, 0.7), 0.6);
    put("lunge", burst(0.5, 3.0, 0.2, 6), 0.7);
    let mut bh = blip(300.0, 100.0, 0.4, 3.0, 0.5);
    mix_into(&mut bh, &burst(0.3, 4.0, 0.5, 7), 0.0, 0.6);
    put("bosshurt", bh, 0.7);
    put("bossdown", chord(&[130.8, 196.0, 261.6, 392.0, 523.3], 1.8, 1.4), 0.7);
    put("reached", chord(&[392.0, 493.9, 587.3, 784.0], 0.9, 2.4), 0.55);
    put("ward", blip(1400.0, 500.0, 0.3, 4.0, 0.0), 0.5);
    put("gate", blip(200.0, 160.0, 0.2, 5.0, 0.3), 0.2);
    put("crumble", burst(0.25, 5.0, 0.12, 8), 0.3);
    put("select", blip(660.0, 660.0, 0.05, 6.0, 0.4), 0.3);
    put("confirm", blip(520.0, 880.0, 0.12, 4.0, 0.3), 0.4);
    put("back", blip(440.0, 300.0, 0.09, 5.0, 0.3), 0.3);
    put("wake", chord(&[261.6, 329.6, 392.0, 523.3, 659.3, 784.0], 2.8, 1.2), 0.6);
    put("flip", burst(0.07, 8.0, 0.6, 9), 0.4);
    let mut buy = blip(1200.0, 1200.0, 0.09, 6.0, 0.2);
    mix_into(&mut buy, &blip(1800.0, 1800.0, 0.2, 5.0, 0.2), 0.08, 1.0);
    put("buy", buy, 0.45);
    put("deny", blip(150.0, 120.0, 0.18, 4.0, 0.8), 0.4);
    put("pick", chord(&[440.0, 660.0, 880.0], 0.5, 3.5), 0.5);
    put("descend", blip(700.0, 120.0, 1.2, 1.4, 0.0), 0.45);
    // Planes: a reversed swell for a shift, a rush of wind up, a falling rumble down.
    let mut shift = burst(0.45, 0.0, 0.25, 10);
    let sl = shift.len();
    for (i, x) in shift.iter_mut().enumerate() {
        let u = i as f32 / sl as f32;
        *x *= u * u * u;
    }
    mix_into(&mut shift, &blip(330.0, 466.0, 0.45, 0.0, 0.0).into_iter().enumerate().map(|(i, x)| x * (i as f32 / n(0.45) as f32).powi(2)).collect::<Vec<_>>(), 0.0, 0.5);
    put("shift", shift, 0.5);
    let mut rise = burst(0.7, 2.5, 0.08, 11);
    mix_into(&mut rise, &blip(300.0, 900.0, 0.7, 2.0, 0.0), 0.0, 0.4);
    put("rise", rise, 0.5);
    let mut sink = blip(220.0, 45.0, 1.0, 1.8, 0.3);
    mix_into(&mut sink, &burst(0.9, 2.0, 0.03, 12), 0.0, 0.8);
    put("sink", sink, 0.55);
    Bank { sfx: m }
}

fn tone_loop(freq: f32, secs: f32) -> f32 {
    // Whole number of cycles per loop, so the loop point is seamless.
    (freq * secs).round().max(1.0) / secs
}

/// Which plane of an open dream you are hearing.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PlaneSound {
    /// 1 the sky, 0 the dream and its parallel sides, -1 the underworld.
    pub level: i8,
    /// On level 0: 0 the dream itself, 1.. its parallel sides.
    pub side: u8,
    /// Whose colours (and here, whose scale and tempo) the plane borrows.
    pub look: Theme,
}

/// What the dreamer should hear on the plane they stand on (None outside an open dream).
pub fn plane_sound(s: &crate::sim::Sim) -> Option<PlaneSound> {
    let pl = s.dream.planes.get(s.plane)?;
    let side = crate::planes::sides(&s.dream.planes).iter().position(|&k| k == s.plane).unwrap_or(0) as u8;
    Some(PlaneSound { level: pl.level, side: if pl.level == 0 { side } else { 0 }, look: pl.look })
}

/// The recipe for one plane's music.
struct Score {
    root: f32,
    scale: Vec<i32>,
    bpm: f32,
    seed: u64,
    /// Pad partials, as multiples of the root.
    pad: [f32; 4],
    /// Pad chorus spread (1.004 is a gentle shimmer; more is seasick).
    detune: f32,
    /// Bells: how many, starting how many octaves up.
    bells: (u32, u32),
    bell_oct: i32,
    /// Bells swell in and cut off, as if played backwards.
    swell: bool,
    /// The pulse is a double heartbeat thump.
    heartbeat: bool,
}

fn score_for(theme: Theme, plane: Option<PlaneSound>) -> Score {
    let s = theme.spec();
    let base = Score { root: s.root, scale: s.scale.to_vec(), bpm: s.mood.bpm, seed: theme as u64 * 977 + 5, pad: [0.5, 1.5, 2.0, 3.0], detune: 1.004, bells: (7, 4), bell_oct: 1, swell: false, heartbeat: false };
    let Some(p) = plane else { return base };
    let salt = (p.level as i64 + 1) as u64 * 131 + p.side as u64 * 17 + p.look as u64;
    match p.level {
        // The sky: an octave up, open fifths, many bells, no beat.
        1 => Score { root: s.root * 2.0, pad: [0.5, 1.0, 1.5, 2.0], detune: 1.002, bells: (12, 5), bell_oct: 1, bpm: 0.0, seed: base.seed ^ salt, ..base },
        // The underworld: two octaves down, darkened scale, a slow heartbeat.
        -1 => Score {
            root: s.root * 0.5,
            scale: s.scale.iter().map(|&d| match d { 4 => 3, 9 => 8, 11 => 10, x => x }).collect(),
            pad: [0.5, 1.0, 1.2, 1.5],
            detune: 1.009,
            bells: (3, 3),
            bell_oct: 1,
            bpm: 46.0,
            heartbeat: true,
            seed: base.seed ^ salt,
            ..base
        },
        // A parallel side: the same dream a strange interval away, in the
        // borrowed theme's scale and tempo, with bells running backwards.
        _ if p.side > 0 => {
            let l = p.look.spec();
            let shift = [6, 5, 3, 8][(p.side as usize - 1) % 4];
            Score {
                root: s.root * 2f32.powf(shift as f32 / 12.0),
                scale: l.scale.to_vec(),
                bpm: l.mood.bpm,
                detune: 1.013,
                swell: true,
                bells: (6, 3),
                seed: base.seed ^ salt,
                ..base
            }
        }
        _ => base,
    }
}

/// Copy the first `over` samples' worth of the tail onto the head, so a loop
/// built from continuous noise wraps without a seam. `v` is `len + over` long.
fn seamless(v: Vec<f32>, len: usize) -> Vec<f32> {
    let over = v.len() - len;
    let mut out = v[..len].to_vec();
    for i in 0..over {
        let a = i as f32 / over as f32;
        out[i] = v[i] * a + v[len + i] * (1.0 - a);
    }
    out
}

fn norm(v: Vec<f32>, p: f32) -> Vec<f32> {
    let m = v.iter().fold(0.0f32, |a, b| a.max(b.abs())).max(1e-6);
    v.into_iter().map(|x| x * p / m).collect()
}

const SECS: f32 = 16.0;

/// One plane's music: four layers of the same length that share a clock.
fn score_layers(sc: &Score) -> [(Vec<f32>, f32); 4] {
    let secs = SECS;
    let len = n(secs);
    let mut rng = Rng::new(sc.seed);
    let root = sc.root;
    let step = |semi: i32| root * 2f32.powf(semi as f32 / 12.0);
    // Pad.
    let mut pad = vec![0.0f32; len];
    for (k, mult) in sc.pad.iter().enumerate() {
        let f = tone_loop(root * mult, secs);
        let det = tone_loop(f * sc.detune, secs);
        let lfo = (k as f32 + 1.0) / secs;
        for i in 0..len {
            let t = i as f32 / RATE as f32;
            let amp = 0.5 + 0.5 * (TAU * lfo * t + k as f32).sin();
            pad[i] += ((TAU * f * t).sin() + (TAU * det * t).sin()) * amp * 0.25 / (k as f32 + 1.0).sqrt();
        }
    }
    // Bells on the scale, wrapped so the tails cross the loop point.
    let mut bells = vec![0.0f32; len];
    let notes = sc.bells.0 + rng.below(sc.bells.1 as usize) as u32;
    for _ in 0..notes {
        let semi = *rng.pick(&sc.scale) + 12 * (sc.bell_oct + rng.below(2) as i32);
        let f = step(semi);
        let at = rng.range(0.0, secs - 0.5);
        let dur = 2.4;
        let m = n(dur);
        for i in 0..m {
            let t = i as f32 / RATE as f32;
            let env = if sc.swell {
                // Rises over the note, then stops dead (with a tiny release).
                let u = i as f32 / m as f32;
                u * u * (1.0 - u).min(0.02) / 0.02
            } else {
                (-t * 2.2).exp()
            };
            let v = ((TAU * f * t).sin() + 0.3 * (TAU * f * 2.01 * t).sin()) * env * 0.3;
            bells[(n(at) + i) % len] += v;
        }
    }
    // Pulse: a soft thump on every beat (or a lub-dub, underground).
    let bpm = if sc.bpm > 0.0 { sc.bpm } else { 60.0 };
    let beats = (secs * bpm / 60.0).round().max(1.0);
    let mut pulse = vec![0.0f32; len];
    let thumps: &[(f32, f32)] = if sc.heartbeat { &[(0.0, 1.0), (0.22, 0.6)] } else { &[(0.0, 1.0)] };
    for b in 0..beats as usize {
        for &(off, g) in thumps {
            let at = b as f32 * secs / beats + off;
            let lo = if sc.heartbeat { 40.0 } else { 60.0 };
            for i in 0..n(0.3) {
                let t = i as f32 / RATE as f32;
                let v = (TAU * (lo + 80.0 * (-t * 25.0).exp()) * t).sin() * (-t * 9.0).exp() * 0.8 * g;
                pulse[(n(at) + i) % len] += v;
            }
        }
    }
    // Tension: low breathing noise and an unsteady saw.
    let over = n(0.5);
    let mut tension = vec![0.0f32; len + over];
    let f = tone_loop(root * 0.5, secs);
    let mut y = 0.0;
    for i in 0..len + over {
        let t = i as f32 / RATE as f32;
        y += (noise(&mut rng) - y) * 0.05;
        let saw = ((f * t).fract() * 2.0 - 1.0) * 0.2;
        let breath = 0.5 + 0.5 * (TAU * 2.0 * t / secs * 4.0).sin();
        tension[i] = (y * 1.2 + saw) * breath;
    }
    let tension = seamless(tension, len);
    [(norm(pad, 0.35), 0.55), (norm(bells, 0.4), 0.5), (norm(pulse, 0.5), if sc.bpm > 0.0 { 0.5 } else { 0.0 }), (norm(tension, 0.4), 0.0)]
}

/// One theme's music (the dream itself, or a closed dream).
pub fn theme_layers(theme: Theme) -> [(Vec<f32>, f32); 4] {
    score_layers(&score_for(theme, None))
}

/// The room tone under the music: what the place itself sounds like.
fn ambience(theme: Theme, plane: Option<PlaneSound>) -> (Vec<f32>, f32) {
    let len = n(SECS);
    let over = n(1.0);
    let total = len + over;
    let p = plane.unwrap_or(PlaneSound { level: 0, side: 0, look: theme });
    let mut rng = Rng::new(theme as u64 * 31 + p.side as u64 * 7 + (p.level + 2) as u64 * 1009);
    let root = theme.spec().root;
    let mut v = vec![0.0f32; total];
    match (p.level, p.side) {
        // Sky: wind that gusts, and far-off chimes.
        (1, _) => {
            let (mut a, mut b) = (0.0f32, 0.0f32);
            let ph = rng.f() * TAU;
            for i in 0..total {
                let t = i as f32 / RATE as f32;
                let gust = 0.55 + 0.45 * (TAU * t / 5.3 + ph).sin() * (TAU * t / 2.9).sin();
                let x = noise(&mut rng);
                a += (x - a) * (0.02 + 0.06 * gust);
                b += (a - b) * 0.3;
                v[i] = (a - b * 0.5) * gust * 1.4;
            }
            let mut wind = seamless(v, len);
            for _ in 0..6 {
                let f = root * 8.0 * [1.0, 1.25, 1.5, 2.0][rng.below(4)];
                let at = n(rng.range(0.0, SECS));
                for i in 0..n(1.5) {
                    let t = i as f32 / RATE as f32;
                    wind[(at + i) % len] += (TAU * f * t).sin() * (-t * 3.0).exp() * 0.12;
                }
            }
            (norm(wind, 0.4), 0.45)
        }
        // Underworld: a deep beating drone, a rumble, and water dripping in the dark.
        (-1, _) => {
            let f1 = tone_loop(root * 0.25, SECS);
            let f2 = tone_loop(root * 0.25 * 1.012, SECS);
            let mut y = 0.0f32;
            for i in 0..total {
                let t = i as f32 / RATE as f32;
                y += (noise(&mut rng) - y) * 0.01;
                v[i] = ((TAU * f1 * t).sin() + (TAU * f2 * t).sin()) * 0.3 + y * 3.0;
            }
            let mut cave = seamless(v, len);
            for _ in 0..9 {
                let f = rng.range(900.0, 1700.0);
                let at = n(rng.range(0.0, SECS));
                // Each drip and two echoes off the walls.
                for (k, g) in [(0.0f32, 0.5f32), (0.23, 0.2), (0.51, 0.08)] {
                    let mut ph = 0.0;
                    for i in 0..n(0.12) {
                        let t = i as f32 / RATE as f32;
                        ph += (f * (1.0 + 2.0 * (-t * 60.0).exp())) / RATE as f32;
                        cave[(at + n(k) + i) % len] += (ph * TAU).sin() * (-t * 40.0).exp() * g;
                    }
                }
            }
            (norm(cave, 0.45), 0.5)
        }
        // A parallel side: air rushing backwards, and a warbling, wrong-pitched hum.
        (_, s) if s > 0 => {
            let wob = 0.3 + 0.2 * s as f32;
            let f = tone_loop(root * 2f32.powf(6.0 / 12.0), SECS);
            let mut ph = 0.0f32;
            let mut y = 0.0f32;
            let period = SECS / 4.0;
            for i in 0..total {
                let t = i as f32 / RATE as f32;
                ph += f * (1.0 + 0.02 * (TAU * wob * t).sin()) / RATE as f32;
                y += (noise(&mut rng) - y) * 0.08;
                // A swell that grows over each bar and cuts off: a whoosh run backwards.
                let u = (t % period) / period;
                let swell = u * u * u * (1.0 - u).min(0.03) / 0.03;
                v[i] = (ph * TAU).sin() * 0.18 + y * swell * 1.6;
            }
            (norm(seamless(v, len), 0.35), 0.4)
        }
        // The dream itself: a soft, breathing room tone.
        _ => {
            let mut y = 0.0f32;
            for i in 0..total {
                let t = i as f32 / RATE as f32;
                y += (noise(&mut rng) - y) * 0.03;
                v[i] = y * (0.7 + 0.3 * (TAU * t / 8.0).sin());
            }
            (norm(seamless(v, len), 0.25), 0.25)
        }
    }
}

/// Everything you hear in one place: pad, bells, pulse, tension, and the room tone.
pub fn plane_layers(theme: Theme, plane: Option<PlaneSound>) -> Vec<(Vec<f32>, f32)> {
    let mut v: Vec<(Vec<f32>, f32)> = score_layers(&score_for(theme, plane)).into_iter().collect();
    v.push(ambience(theme, plane));
    v
}

const LAYERS: [&str; 5] = ["pad", "bells", "pulse", "tension", "air"];
/// Crossfade when the dreamer shifts, rises or sinks.
const PLANE_FADE: f32 = 0.9;
/// Fade in when the music first starts or the dream changes.
const THEME_FADE: f32 = 2.5;

pub struct AudioOut {
    ctx: Option<AudioContext>,
    bank: Bank,
    music_vol: f32,
    sfx_vol: f32,
    pub theme: Option<Theme>,
    pub plane: Option<PlaneSound>,
    pub muted: bool,
    /// Bumped on every change of place; track names carry it so old and new can overlap.
    gen: u32,
    /// Older generations fading out, and when to drop them.
    retiring: Vec<(u32, Instant)>,
    /// Places already synthesised in this dream (shifting back and forth is free).
    cache: HashMap<(Theme, Option<PlaneSound>), Vec<(Vec<f32>, f32)>>,
}

impl AudioOut {
    pub fn new(muted: bool) -> AudioOut {
        let ctx = if muted { None } else { AudioContext::new().ok() };
        if ctx.is_none() && !muted {
            log::info!("no audio device: running silent");
        }
        AudioOut { ctx, bank: build_bank(), music_vol: 0.6, sfx_vol: 0.8, theme: None, plane: None, muted, gen: 0, retiring: vec![], cache: HashMap::new() }
    }

    pub fn set_volumes(&mut self, music: f32, sfx: f32) {
        self.music_vol = music;
        self.sfx_vol = sfx;
        if let Some(c) = self.ctx.as_mut() {
            c.set_music_volume(music);
            c.set_sfx_volume(sfx);
        }
    }

    /// What should be playing: the dream's theme, and which of its planes you are on.
    pub fn set_place(&mut self, theme: Option<Theme>, plane: Option<PlaneSound>) {
        let plane = if theme.is_some() { plane } else { None };
        if self.theme == theme && self.plane == plane {
            return;
        }
        // Same dream, other plane: a quick crossfade. Anything else: the slow fade in.
        let shift = theme.is_some() && self.theme == theme;
        if !shift {
            self.cache.clear();
        }
        self.theme = theme;
        self.plane = plane;
        let Some(c) = self.ctx.as_mut() else { return };
        let fade = if shift { PLANE_FADE } else { THEME_FADE };
        let old = self.gen;
        for name in LAYERS {
            c.fade_track(&format!("{name}#{old}"), 0.0, fade);
        }
        self.retiring.push((old, Instant::now() + Duration::from_secs_f32(fade + 0.1)));
        self.gen += 1;
        let Some(t) = theme else { return };
        let layers = self.cache.entry((t, plane)).or_insert_with(|| plane_layers(t, plane));
        for ((buf, gain), name) in layers.iter().zip(LAYERS) {
            let key = format!("{name}#{}", self.gen);
            // Shifts keep the beat: the new plane starts where the old one was in its loop.
            c.add_track(&key, LoopBuffer::mono(buf.clone(), RATE)).set_gain(0.0);
            if name != "tension" {
                c.fade_track(&key, gain * self.music_vol, fade);
            }
        }
    }

    /// Foes close by pull the tension layer up. Underground it never quite lets go.
    pub fn update(&mut self, threat: f32, in_menu: bool) {
        let Some(c) = self.ctx.as_mut() else { return };
        c.update();
        let now = Instant::now();
        self.retiring.retain(|&(g, at)| {
            if now < at {
                return true;
            }
            for name in LAYERS {
                c.stop_track(&format!("{name}#{g}"));
            }
            false
        });
        if self.theme.is_some() {
            let mv = self.music_vol;
            let floor = match self.plane.map(|p| p.level) {
                Some(-1) => 0.25,
                _ => 0.0,
            };
            c.set_track_gain(&format!("tension#{}", self.gen), (threat.clamp(0.0, 1.0) * 0.9).max(floor) * mv);
            let _ = in_menu;
        }
    }

    fn play(&self, k: &str) {
        if let (Some(c), Some(s)) = (self.ctx.as_ref(), self.bank.sfx.get(k)) {
            c.play_samples(s, RATE);
        }
    }

    pub fn sfx(&self, s: Sfx) {
        let k = match s {
            Sfx::Sim(e) => match e {
                Ev::Jump => "jump",
                Ev::Land => "land",
                Ev::Hit => "hit",
                Ev::Caught => "caught",
                Ev::Saved | Ev::WardBroke => "ward",
                Ev::Shard => "shard",
                Ev::Sigil => "sigil",
                Ev::PortalOpen => "portal",
                Ev::Swing => "swing",
                Ev::StrikeHit => "strikehit",
                Ev::Kill => "kill",
                Ev::Ability(_) => "ability",
                Ev::AbilityFail => "fail",
                Ev::Seen => "seen",
                Ev::Teleported => "teleport",
                Ev::Fell => "fell",
                Ev::LoopReset => "loop",
                Ev::Calm => "calm",
                Ev::BossWindup => "windup",
                Ev::BossLunge => "lunge",
                Ev::BossHurt => "bosshurt",
                Ev::BossDown => "bossdown",
                Ev::Reached => "reached",
                Ev::Gate => "gate",
                Ev::Crumble => "crumble",
                Ev::Latched => "seen",
                Ev::Shaken => "kill",
                Ev::Spit => "teleport",
                Ev::Slam => "windup",
                Ev::Lunge => "lunge",
                Ev::Clash => "fail",
                Ev::Played(_) => "gate",
                Ev::MulliganNow => "loop",
                Ev::WagerWon => "shard",
                Ev::WagerLost => "fail",
                Ev::Piece => "sigil",
                Ev::Unsealed => "portal",
                Ev::Cache(_) => "buy",
                Ev::Token => "calm",
                Ev::Note => "calm",
                Ev::Wish => "shard",
                Ev::District(_) => "descend",
                Ev::Lantern => "ward",
                Ev::Spring => "jump",
                Ev::Meteor => "crumble",
                Ev::Mapped => "pick",
                Ev::Shift => "shift",
                Ev::ShiftFail => "fail",
                Ev::Rise => "rise",
                Ev::Sink => "sink",
                Ev::Quest(crate::quests::QuestEv::Done(..)) => "shard",
                Ev::Quest(crate::quests::QuestEv::Accepted(_)) => "confirm",
                Ev::Quest(_) => "sigil",
                Ev::Talk => "select",
                Ev::Gift(_) => "pick",
                Ev::Befriend => "pick",
                Ev::Keepsake => "shard",
                Ev::Listen => "calm",
                Ev::Calmed(_) => "pick",
                Ev::ShadowSeen => "seen",
                Ev::ShadowGone => "teleport",
                Ev::ShadowTalk => "select",
                Ev::Turn(k) => match k {
                    crate::turns::TurnKind::Bloom => "shard",
                    crate::turns::TurnKind::Reshuffle | crate::turns::TurnKind::Bleed => "teleport",
                    _ => "windup",
                },
                Ev::Flee => "teleport",
                Ev::TurnEnd => "calm",
            },
            Sfx::Select => "select",
            Sfx::Confirm => "confirm",
            Sfx::Back => "back",
            Sfx::Wake => "wake",
            Sfx::CardFlip => "flip",
            Sfx::Buy => "buy",
            Sfx::Deny => "deny",
            Sfx::Pick => "pick",
            Sfx::Descend => "descend",
        };
        self.play(k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dream::ALL_THEMES;

    #[test]
    fn every_effect_is_finite_and_in_range() {
        let b = build_bank();
        assert!(b.sfx.len() > 30);
        for (k, v) in &b.sfx {
            assert!(!v.is_empty(), "{k}");
            assert!(v.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{k} has bad samples");
        }
    }

    #[test]
    fn every_ev_and_sfx_has_a_sound() {
        // The mapping is exhaustive by construction (a match); make sure each key exists.
        let b = build_bank();
        let a = AudioOut { ctx: None, bank: b, music_vol: 1.0, sfx_vol: 1.0, theme: None, plane: None, muted: true, gen: 0, retiring: vec![], cache: HashMap::new() };
        for s in [Sfx::Select, Sfx::Confirm, Sfx::Back, Sfx::Wake, Sfx::CardFlip, Sfx::Buy, Sfx::Deny, Sfx::Pick, Sfx::Descend] {
            a.sfx(s);
        }
        for k in ["jump", "land", "hit", "caught", "ward", "shard", "sigil", "portal", "swing", "strikehit", "kill", "ability", "fail", "seen", "teleport", "fell", "loop", "calm", "windup", "lunge", "bosshurt", "bossdown", "reached", "gate", "crumble", "shift", "rise", "sink"] {
            assert!(a.bank.sfx.contains_key(k), "missing {k}");
        }
    }

    #[test]
    fn music_layers_are_valid_and_equal_length() {
        for t in ALL_THEMES {
            let l = theme_layers(t);
            let len = l[0].0.len();
            for (buf, g) in &l {
                assert_eq!(buf.len(), len);
                assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
                assert!((0.0..=1.0).contains(g));
            }
        }
    }

    fn planes_of(t: Theme) -> Vec<Option<PlaneSound>> {
        let look = ALL_THEMES[(t as usize + 7) % ALL_THEMES.len()];
        vec![
            None,
            Some(PlaneSound { level: 0, side: 0, look: t }),
            Some(PlaneSound { level: 0, side: 1, look }),
            Some(PlaneSound { level: 0, side: 2, look }),
            Some(PlaneSound { level: 1, side: 0, look }),
            Some(PlaneSound { level: -1, side: 0, look }),
        ]
    }

    #[test]
    fn every_plane_layer_is_valid_and_loops_together() {
        for t in ALL_THEMES.iter().copied().step_by(5) {
            for p in planes_of(t) {
                let l = plane_layers(t, p);
                assert_eq!(l.len(), LAYERS.len());
                for (buf, g) in &l {
                    assert_eq!(buf.len(), n(SECS), "{t:?} {p:?}");
                    assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{t:?} {p:?}");
                    assert!((0.0..=1.0).contains(g));
                }
            }
        }
    }

    /// Rough brightness: the share of energy in sample-to-sample change.
    fn brightness(v: &[f32]) -> f32 {
        let e: f32 = v.iter().map(|x| x * x).sum::<f32>().max(1e-9);
        v.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f32>() / e
    }

    #[test]
    fn planes_sound_different() {
        for t in ALL_THEMES.iter().copied().step_by(9) {
            let ps = planes_of(t);
            // The dream itself keeps its old music exactly.
            assert_eq!(plane_layers(t, ps[1])[0].0, theme_layers(t)[0].0);
            let pads: Vec<Vec<f32>> = ps.iter().map(|p| plane_layers(t, *p).remove(0).0).collect();
            for (i, a) in pads.iter().enumerate().skip(1) {
                for b in pads.iter().skip(i + 1) {
                    assert_ne!(a, b, "{t:?}: two planes share a pad");
                }
            }
            // The sky is brighter than the underworld, in music and in air.
            let sky = plane_layers(t, ps[4]);
            let under = plane_layers(t, ps[5]);
            assert!(brightness(&sky[0].0) > brightness(&under[0].0) * 2.0, "{t:?} pad");
            assert!(brightness(&sky[4].0) > brightness(&under[4].0), "{t:?} air");
        }
    }

    #[test]
    fn loops_wrap_without_a_click() {
        for t in ALL_THEMES.iter().copied().step_by(11) {
            for p in planes_of(t) {
                for (k, (buf, _)) in plane_layers(t, p).iter().enumerate() {
                    // No bigger a step at the wrap than the layer takes anywhere inside the loop.
                    let jump = (buf[0] - buf[buf.len() - 1]).abs();
                    let inner = buf.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
                    assert!(jump <= inner + 1e-3, "{t:?} {p:?} layer {k} jumps {jump} (inner max {inner})");
                }
            }
        }
    }

    /// `DREAMSCAPE_AUDIO_DUMP=dir cargo test dump_planes -- --ignored` writes each plane's mix as a WAV.
    #[test]
    #[ignore]
    fn dump_planes() {
        let dir = std::env::var("DREAMSCAPE_AUDIO_DUMP").unwrap_or_else(|_| "plane-audio".into());
        std::fs::create_dir_all(&dir).unwrap();
        let t = std::env::var("DREAMSCAPE_THEME").ok().and_then(|n| ALL_THEMES.iter().copied().find(|t| format!("{t:?}") == n)).unwrap_or(ALL_THEMES[0]);
        let names = ["closed", "dream", "side1", "side2", "sky", "underworld"];
        for (p, name) in planes_of(t).into_iter().zip(names) {
            let l = plane_layers(t, p);
            let mut mix = vec![0.0f32; l[0].0.len()];
            for (k, (buf, g)) in l.iter().enumerate() {
                let g = if k == 3 { if p.map(|p| p.level) == Some(-1) { 0.25 } else { 0.0 } } else { *g };
                for (m, s) in mix.iter_mut().zip(buf) {
                    *m += s * g;
                }
            }
            let mix = norm(mix, 0.8);
            let mut w = Vec::new();
            let bytes = (mix.len() * 2) as u32;
            w.extend(b"RIFF");
            w.extend((36 + bytes).to_le_bytes());
            w.extend(b"WAVEfmt ");
            w.extend(16u32.to_le_bytes());
            w.extend(1u16.to_le_bytes());
            w.extend(1u16.to_le_bytes());
            w.extend(RATE.to_le_bytes());
            w.extend((RATE * 2).to_le_bytes());
            w.extend(2u16.to_le_bytes());
            w.extend(16u16.to_le_bytes());
            w.extend(b"data");
            w.extend(bytes.to_le_bytes());
            for s in mix {
                w.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
            }
            std::fs::write(format!("{dir}/{t:?}-{name}.wav"), w).unwrap();
        }
    }
}
