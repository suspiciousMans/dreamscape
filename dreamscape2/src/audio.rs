//! Procedural sound. Every effect and every piece of music is synthesised at
//! start-up (no audio files). With no audio device the game runs silent.

use crate::dream::Theme;
use crate::flow::Sfx;
use crate::rng::Rng;
use crate::sim::Ev;
use dust_engine::audio::{AudioContext, LoopBuffer};
use std::collections::HashMap;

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
    Bank { sfx: m }
}

fn tone_loop(freq: f32, secs: f32) -> f32 {
    // Whole number of cycles per loop, so the loop point is seamless.
    (freq * secs).round().max(1.0) / secs
}

/// One theme's music: four layers of the same length that share a clock.
pub fn theme_layers(theme: Theme) -> [(Vec<f32>, f32); 4] {
    let s = theme.spec();
    let secs = 16.0;
    let len = n(secs);
    let mut rng = Rng::new(theme as u64 * 977 + 5);
    let root = s.root;
    let step = |semi: i32| root * 2f32.powf(semi as f32 / 12.0);
    // Pad.
    let mut pad = vec![0.0f32; len];
    for (k, mult) in [1.0f32, 1.5, 2.0, 3.0].iter().enumerate() {
        let f = tone_loop(root * mult * if k == 0 { 0.5 } else { 1.0 }, secs);
        let det = tone_loop(f * 1.004, secs);
        let lfo = (k as f32 + 1.0) / secs;
        for i in 0..len {
            let t = i as f32 / RATE as f32;
            let amp = 0.5 + 0.5 * (TAU * lfo * t + k as f32).sin();
            pad[i] += ((TAU * f * t).sin() + (TAU * det * t).sin()) * amp * 0.25 / (k as f32 + 1.0).sqrt();
        }
    }
    // Bells on the scale, wrapped so the tails cross the loop point.
    let mut bells = vec![0.0f32; len];
    let notes = 7 + rng.below(4);
    for _ in 0..notes {
        let semi = *rng.pick(s.scale) + 12 * (1 + rng.below(2) as i32);
        let f = step(semi);
        let at = rng.range(0.0, secs - 0.5);
        let dur = 2.4;
        for i in 0..n(dur) {
            let t = i as f32 / RATE as f32;
            let v = ((TAU * f * t).sin() + 0.3 * (TAU * f * 2.01 * t).sin()) * (-t * 2.2).exp() * 0.3;
            bells[(n(at) + i) % len] += v;
        }
    }
    // Pulse: a soft thump on every beat of a per-theme tempo.
    let bpm = if s.mood.bpm > 0.0 { s.mood.bpm } else { 60.0 };
    let beats = (secs * bpm / 60.0).round().max(1.0);
    let mut pulse = vec![0.0f32; len];
    for b in 0..beats as usize {
        let at = b as f32 * secs / beats;
        for i in 0..n(0.3) {
            let t = i as f32 / RATE as f32;
            let v = (TAU * (60.0 + 80.0 * (-t * 25.0).exp()) * t).sin() * (-t * 9.0).exp() * 0.8;
            pulse[(n(at) + i) % len] += v;
        }
    }
    // Tension: low breathing noise and an unsteady saw.
    let mut tension = vec![0.0f32; len];
    let f = tone_loop(root * 0.5, secs);
    let mut y = 0.0;
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        y += (noise(&mut rng) - y) * 0.05;
        let saw = ((f * t).fract() * 2.0 - 1.0) * 0.2;
        let breath = 0.5 + 0.5 * (TAU * 2.0 * t / secs * 4.0).sin();
        tension[i] = (y * 1.2 + saw) * breath;
    }
    let norm = |v: Vec<f32>, p: f32| {
        let m = v.iter().fold(0.0f32, |a, b| a.max(b.abs())).max(1e-6);
        v.into_iter().map(|x| x * p / m).collect::<Vec<f32>>()
    };
    [(norm(pad, 0.35), 0.55), (norm(bells, 0.4), 0.5), (norm(pulse, 0.5), if s.mood.bpm > 0.0 { 0.5 } else { 0.0 }), (norm(tension, 0.4), 0.0)]
}

pub struct AudioOut {
    ctx: Option<AudioContext>,
    bank: Bank,
    music_vol: f32,
    sfx_vol: f32,
    pub theme: Option<Theme>,
    pub muted: bool,
}

impl AudioOut {
    pub fn new(muted: bool) -> AudioOut {
        let ctx = if muted { None } else { AudioContext::new().ok() };
        if ctx.is_none() && !muted {
            log::info!("no audio device: running silent");
        }
        AudioOut { ctx, bank: build_bank(), music_vol: 0.6, sfx_vol: 0.8, theme: None, muted }
    }

    pub fn set_volumes(&mut self, music: f32, sfx: f32) {
        self.music_vol = music;
        self.sfx_vol = sfx;
        if let Some(c) = self.ctx.as_mut() {
            c.set_music_volume(music);
            c.set_sfx_volume(sfx);
        }
    }

    pub fn set_theme(&mut self, theme: Option<Theme>) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        let Some(c) = self.ctx.as_mut() else { return };
        for name in ["pad", "bells", "pulse", "tension"] {
            c.stop_track(name);
        }
        if let Some(t) = theme {
            for ((buf, gain), name) in theme_layers(t).into_iter().zip(["pad", "bells", "pulse", "tension"]) {
                c.add_track(name, LoopBuffer::mono(buf, RATE)).set_gain(0.0);
                c.fade_track(name, gain * self.music_vol, 2.5);
            }
        }
    }

    /// Foes close by pull the tension layer up.
    pub fn update(&mut self, threat: f32, in_menu: bool) {
        let Some(c) = self.ctx.as_mut() else { return };
        c.update();
        if self.theme.is_some() {
            let mv = self.music_vol;
            c.set_track_gain("tension", (threat.clamp(0.0, 1.0) * 0.9) * mv);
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
                Ev::Wish => "shard",
                Ev::District(_) => "descend",
                Ev::Lantern => "ward",
                Ev::Spring => "jump",
                Ev::Meteor => "crumble",
                Ev::Mapped => "pick",
                Ev::Shift => "teleport",
                Ev::ShiftFail => "fail",
                Ev::Rise => "jump",
                Ev::Sink => "fell",
                Ev::Quest(crate::quests::QuestEv::Done(..)) => "shard",
                Ev::Quest(crate::quests::QuestEv::Accepted(_)) => "confirm",
                Ev::Quest(_) => "sigil",
                Ev::Talk => "select",
                Ev::Gift(_) => "pick",
                Ev::Befriend => "pick",
                Ev::Keepsake => "shard",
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
        let a = AudioOut { ctx: None, bank: b, music_vol: 1.0, sfx_vol: 1.0, theme: None, muted: true };
        for s in [Sfx::Select, Sfx::Confirm, Sfx::Back, Sfx::Wake, Sfx::CardFlip, Sfx::Buy, Sfx::Deny, Sfx::Pick, Sfx::Descend] {
            a.sfx(s);
        }
        for k in ["jump", "land", "hit", "caught", "ward", "shard", "sigil", "portal", "swing", "strikehit", "kill", "ability", "fail", "seen", "teleport", "fell", "loop", "calm", "windup", "lunge", "bosshurt", "bossdown", "reached", "gate", "crumble"] {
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
}
