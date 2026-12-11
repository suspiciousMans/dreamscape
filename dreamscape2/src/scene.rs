//! Draws a dream: floors, walls, props, the dreamer, the foes, the glow.

use crate::dream::*;
use crate::gfx::*;
use crate::meta::EYES;
use crate::sim::*;
use dust_engine::glam::{Mat4, Vec3};
use dust_engine::glow::{self, HasContext};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub struct Fx {
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub max: f32,
    pub size: f32,
    pub color: [f32; 3],
}

pub struct Camera {
    pub pos: Vec3,
    pub target: Vec3,
    pub overhead: bool,
    pub shake: f32,
    /// Seen through the dreamer's eyes.
    pub fp: bool,
    /// Turned round the dreamer (0 = looking north, -z), tilted up, and pulled back.
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

pub const PITCH_DEFAULT: f32 = 0.601;

impl Camera {
    pub fn new() -> Camera {
        Camera { pos: Vec3::new(0.0, 10.0, 10.0), target: Vec3::ZERO, overhead: false, shake: 0.0, fp: false, yaw: 0.0, pitch: PITCH_DEFAULT, zoom: 1.0 }
    }
    /// Look out of the dreamer's eyes, facing `yaw` (0 = north, -z).
    pub fn eyes(&mut self, p: Vec3, yaw: f32) {
        let fwd = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
        self.pos = p + Vec3::Y * 1.55;
        self.target = self.pos + fwd * 6.0 - Vec3::Y * 0.1;
    }

    /// Where the camera faces, flat on the ground.
    pub fn ground_fwd(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    /// Turn, tilt and pull back, within limits.
    pub fn orbit(&mut self, dyaw: f32, dpitch: f32, zoom_mul: f32) {
        self.yaw = (self.yaw + dyaw).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + dpitch).clamp(0.2, 1.4);
        self.zoom = (self.zoom * zoom_mul).clamp(0.45, 2.2);
    }

    /// Follow the dreamer from behind and above, turned by `yaw`.
    pub fn follow(&mut self, p: Vec3, tiny: bool, dt: f32, snap: bool) {
        let k = if tiny { 1.9 } else { 1.0 } * self.zoom;
        let f = self.ground_fwd();
        // A little flatter than straight down: enough to see the horizon and what walks there.
        let (off, aim) = if self.overhead {
            (Vec3::Y * 22.0 * k - f * 4.0, Vec3::Y * 0.8)
        } else {
            let d = 12.73 * k;
            (Vec3::Y * d * self.pitch.sin() - f * d * self.pitch.cos(), Vec3::Y * 1.8 + f * 2.2)
        };
        let a = if snap { 1.0 } else { 1.0 - (-dt * 7.0).exp() };
        self.target = self.target.lerp(p + aim, a);
        // The position hangs off the smoothed target, so turning has no lag.
        self.pos = self.target - aim + off;
    }
    pub fn view(&self, t: f32) -> Mat4 {
        let s = self.shake;
        let j = Vec3::new((t * 53.0).sin(), (t * 71.0).cos() * 0.6, (t * 47.0).sin()) * s * 0.25;
        Mat4::look_at_rh(self.pos + j, self.target + j, Vec3::Y)
    }
    pub fn proj(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(if self.fp { 75f32 } else { 55f32 }.to_radians(), aspect, 0.3, 260.0)
    }
}

/// Exit colours, so you can tell them apart across the dream.
/// Errand marks and the sign over someone with an errand.
pub const QUEST_COL: [f32; 3] = [0.75, 0.5, 1.0];
pub const EXIT_COLORS: [[f32; 3]; 3] = [[0.6, 0.95, 1.0], [1.0, 0.6, 0.95], [1.0, 0.9, 0.5]];

fn hash2(x: i32, z: i32) -> f32 {
    let h = (x.wrapping_mul(374_761_393) ^ z.wrapping_mul(668_265_263)) as u32;
    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) % 10_000) as f32 / 10_000.0
}

/// How tall a wall is in each style.
fn wall_h(style: Style, cx: i32, cz: i32) -> f32 {
    let k = hash2(cx * 3 + 1, cz * 7 + 2);
    match style {
        Style::Uncanny => 2.6 + k * 2.2,
        Style::Vast => 3.0 + k * k * 6.0,
        Style::Playful => 2.2 + k * 1.4,
        Style::Spirit => 3.0 + k * 1.2,
        Style::Trippy => 3.2,
    }
}

pub struct Scene {
    pub gfx: Gfx,
    pub fx: Vec<Fx>,
    rise: f32,
    pub dark: f32,
    /// How dark the world is beyond your sight (0 = not at all).
    pub spot_k: f32,
    last_dream: u64,
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
fn scale3(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

impl Scene {
    pub fn new(gl: &glow::Context) -> anyhow::Result<Scene> {
        Ok(Scene { gfx: Gfx::new(gl)?, fx: vec![], rise: 0.0, dark: 0.0, spot_k: 0.0, last_dream: u64::MAX })
    }

    pub fn burst(&mut self, pos: Vec3, color: [f32; 3], n: usize, speed: f32, seed: u32) {
        for i in 0..n {
            let a = (i as f32 + seed as f32 * 0.37) * 2.399;
            let up = ((i * 7 + seed as usize) % 5) as f32 / 5.0;
            let v = Vec3::new(a.cos(), 0.6 + up, a.sin()) * speed * (0.4 + up);
            self.fx.push(Fx { pos, vel: v, life: 0.7, max: 0.7, size: 0.18, color });
        }
        if self.fx.len() > 600 {
            let n = self.fx.len() - 600;
            self.fx.drain(0..n);
        }
    }

    pub fn react(&mut self, sim: &Sim, ev: Ev) {
        let p = sim.p.pos + Vec3::Y * 0.8;
        let acc = sim.look_spec().accent;
        match ev {
            Ev::Hit => self.burst(p, [1.0, 0.3, 0.3], 14, 4.0, 1),
            Ev::Jump => self.burst(sim.p.pos + Vec3::Y * 0.1, [0.9, 0.9, 1.0], 5, 1.5, 2),
            Ev::Land => self.burst(sim.p.pos + Vec3::Y * 0.1, [0.8, 0.8, 0.9], 6, 2.0, 3),
            Ev::Shard => self.burst(p, [0.5, 1.0, 1.0], 28, 5.0, 4),
            Ev::Sigil => self.burst(p, [1.0, 0.4, 0.4], 22, 5.0, 5),
            Ev::Piece => self.burst(p, [0.6, 1.0, 1.0], 22, 5.0, 14),
            Ev::Unsealed => {
                if let Some(h) = sim.dream.hub {
                    let (x, z) = Dream::center(h);
                    self.burst(Vec3::new(x, 1.5, z), [0.8, 0.6, 1.0], 40, 7.0, 15);
                }
            }
            Ev::Cache(_) => self.burst(p, [1.0, 0.85, 0.3], 30, 5.5, 16),
            Ev::Token => self.burst(p, acc, 14, 3.5, 17),
            Ev::Wish => self.burst(p, acc, 40, 6.0, 18),
            Ev::Lantern => self.burst(p + Vec3::Y, [1.0, 0.8, 0.4], 18, 3.0, 19),
            Ev::Spring => self.burst(sim.p.pos, [1.0, 1.0, 1.0], 10, 3.0, 20),
            Ev::Kill => self.burst(p + Vec3::Z * -1.0, [0.8, 0.5, 1.0], 20, 4.5, 6),
            Ev::StrikeHit => self.burst(p, [1.0, 1.0, 0.6], 8, 4.0, 7),
            Ev::Ability(_) => self.burst(p, acc, 16, 3.5, 8),
            Ev::Calm => self.burst(p, [0.6, 0.9, 1.0], 12, 3.0, 9),
            Ev::Teleported => self.burst(p, [1.0, 0.6, 1.0], 20, 4.0, 10),
            Ev::Befriend => self.burst(p + Vec3::Y, [1.0, 0.75, 0.9], 12, 2.5, 34),
            Ev::Keepsake => self.burst(p, [0.75, 0.9, 1.0], 26, 4.5, 35),
            Ev::Gift(_) => self.burst(p + Vec3::Y, [1.0, 0.95, 0.7], 30, 4.0, 36),
            Ev::Shift => self.burst(p + Vec3::Y, acc, 36, 6.0, 31),
            Ev::Turn(_) => self.burst(p + Vec3::Y, acc, 60, 9.0, 37),
            Ev::Flee => self.burst(sim.shard_pos, [0.6, 1.0, 1.0], 26, 6.0, 38),
            Ev::Rise => self.burst(p, [0.8, 0.95, 1.0], 30, 5.0, 32),
            Ev::Sink => self.burst(p + Vec3::Y * 2.0, [0.5, 0.4, 0.8], 24, 4.0, 33),
            Ev::Quest(crate::quests::QuestEv::Done(..)) => self.burst(p + Vec3::Y, QUEST_COL, 40, 6.0, 34),
            Ev::Quest(_) => self.burst(p + Vec3::Y, QUEST_COL, 22, 4.5, 35),
            Ev::Reached => self.burst(sim.portal_pos() + Vec3::Y, [1.0, 1.0, 1.0], 30, 6.0, 11),
            Ev::Fell | Ev::Caught => self.burst(p, [0.7, 0.3, 0.9], 20, 4.0, 12),
            Ev::BossHurt | Ev::BossDown => {
                if let Some(b) = &sim.boss {
                    self.burst(b.pos + Vec3::Y, [1.0, 0.8, 0.4], 26, 5.0, 13)
                }
            }
            _ => {}
        }
    }

    pub fn render(&mut self, gl: &glow::Context, sim: &Sim, cam: &Camera, aspect: f32, internal: (f32, f32), t: f32, dt: f32, settings_motion: bool, dream_t: f32) {
        let spec = sim.look_spec();
        let id = sim.dream.seed ^ sim.dream.depth as u64;
        if id != self.last_dream {
            self.last_dream = id;
            let tiled = matches!(spec.feature, Feature::Crumble | Feature::Dissolve | Feature::Sinking);
            if tiled {
                self.gfx.set_grounds(gl, vec![]);
            } else {
                let wr = |st: Style| match st {
                    Style::Uncanny => (0.1, 0.04),
                    Style::Vast => (0.2, 0.16),
                    Style::Playful => (0.16, 0.12),
                    Style::Spirit => (0.18, 0.1),
                    Style::Trippy => (0.22, 0.14),
                };
                let seed = sim.dream.seed;
                let data = if sim.dream.planes.is_empty() {
                    let (wob, roll) = wr(sim.look().style());
                    vec![Some(crate::ground::build(&sim.dream.grid, seed, wob, roll))]
                } else {
                    sim.dream.planes.iter().enumerate().map(|(i, p)| {
                        let (wob, roll) = wr(p.look.style());
                        Some(crate::ground::build(&p.grid, seed + i as u64 * 31, wob, roll))
                    }).collect()
                };
                self.gfx.set_grounds(gl, data);
            }
            self.rise = if settings_motion { 1.0 } else { 0.0 };
            self.fx.clear();
        }
        self.rise = (self.rise + dt * 0.9).min(1.0);
        let rise = if settings_motion { 1.0 } else { smooth(self.rise) };

        let mood = spec.mood;
        let pulse = if mood.bpm > 0.0 { let ph = (t * mood.bpm / 60.0).fract(); (1.0 - ph * 4.0).max(0.0) } else { 0.0 };
        // Night shift: the lights cut out for a couple of seconds.
        let target_dark = if sim.mods.has_twist(Twist::NightShift) && (dream_t % 8.0) > 6.0 { 1.0 } else { 0.0 };
        self.dark += (target_dark - self.dark) * (1.0 - (-dt * 10.0).exp());
        let sight = sim.sight();
        let blackout = sim.mods.has_twist(Twist::Blackout);
        let dim = 1.0 - 0.9 * self.dark;
        let fog_end = (sight * 1.6).max(11.0) * (1.0 - 0.6 * self.dark);
        let fog_start = fog_end * if blackout { 0.2 } else { 0.35 };
        let fog = mix(spec.fog, [0.0, 0.0, 0.0], self.dark * 0.9);
        // Beyond your sight the dream is dark, as in the first one.
        let style = sim.look().style();
        // The pool of sight in the dark is the uncanny dreams' own; open skies stay open.
        let spot_k = self.spot_k * match style {
            Style::Uncanny | Style::Trippy => 1.0,
            Style::Spirit => 0.6,
            Style::Playful => 0.4,
            Style::Vast => 0.25,
        };
        let fog_end = fog_end * if style == Style::Vast { 1.6 } else { 1.0 };
        // Sight is measured from the dreamer, but the fog from the camera hanging behind
        // them: push the fog back by that gap, or short-sighted dreams drown the dreamer too.
        let cam_back = (cam.pos - sim.p.pos).length();
        let (fog_start, fog_end) = (fog_start + cam_back, fog_end + cam_back);
        let fog = scale3(fog, 1.0 - 0.9 * spot_k);

        let mut lights = vec![];
        lights.push((sim.p.pos + Vec3::new(0.0, 2.4, 0.0), 11.0, scale3([1.0, 0.85, 0.6], 0.9)));
        if !sim.shard_taken {
            lights.push((sim.shard_pos, if blackout { 24.0 } else { 9.0 }, if sim.shard_sealed() { [0.8, 0.6, 1.0] } else { [0.3, 0.9, 1.0] }));
        }
        for (i, c) in sim.dream.lanterns.iter().enumerate() {
            if sim.lit[i] {
                let (x, z) = Dream::center(*c);
                if (Vec3::new(x, 0.0, z) - sim.p.pos).length() < 30.0 {
                    lights.push((Vec3::new(x, 2.6, z), 12.0, [1.0, 0.8, 0.45]));
                }
            }
        }
        if sim.portal_open() {
            lights.push((sim.portal_pos() + Vec3::Y * 1.5, 10.0, if sim.dream.nightmare { [1.0, 0.8, 0.5] } else { [0.6, 0.9, 1.0] }));
        }
        for (i, s) in sim.dream.sigils.iter().enumerate() {
            if !sim.sigils_taken[i] {
                let c = Dream::center(*s);
                lights.push((Vec3::new(c.0, 1.5, c.1), 7.0, [1.0, 0.2, 0.2]));
            }
        }
        for m in &sim.motes {
            lights.push((m.pos + Vec3::Y, 4.0, [0.5, 0.8, 1.0]));
        }
        lights.truncate(12);

        // Every dream folds its own texture a little differently, and now and then wears a stranger one.
        let (pattern, warp, loud) = {
            let mut r = crate::rng::Rng::new(sim.dream.seed ^ 0x57A7_E0F1);
            let pat = if spec.pattern > 0 && r.chance(0.4) { if r.chance(0.35) { 20 } else { 1 + r.below(20) as i32 } } else { spec.pattern };
            let amt = if r.chance(0.7) { r.range(0.05, 0.32) } else { 0.0 };
            static FORCE: std::sync::OnceLock<Option<i32>> = std::sync::OnceLock::new();
            let force = *FORCE.get_or_init(|| std::env::var("DREAMSCAPE_PAT").ok().and_then(|v| v.parse().ok()));
            (force.unwrap_or(pat), [amt, r.range(0.6, 2.4), r.range(0.0, 6.28)], pat != spec.pattern && r.chance(0.6))
        };
        let mut view = cam.view(t);
        if sim.mods.has_twist(Twist::Inverted) || spec.feature == Feature::Upside {
            view = Mat4::from_rotation_z(std::f32::consts::PI) * view;
        }
        // A strange texture may take the opposite colour for its second tone.
        let accent = if loud { [0.8 * (1.0 - spec.floor[0]), 0.8 * (1.0 - spec.floor[1] * 0.8), 0.8 * (1.0 - spec.floor[2])] } else { spec.accent };
        let (pal, pal_n, bands, nk, waves) = {
            let mut r = crate::rng::Rng::new(sim.dream.seed ^ 0x7199_1CE5);
            let hue = |h: f32| -> [f32; 3] {
                let f = |n: f32| { let k = (n + h * 6.0) % 6.0; 0.25 + 0.75 * (k.min(4.0 - k)).clamp(0.0, 1.0) };
                [f(5.0), f(3.0), f(1.0)]
            };
            let mut p = [[0.0f32; 3]; 5];
            p[0] = spec.floor; p[1] = accent;
            let n = 3 + r.below(3);
            let h0 = r.f();
            for i in 2..5 {
                p[i] = if r.chance(0.4) { hue(r.f()) } else { hue((h0 + 0.17 * i as f32 + 0.5 * (i % 2) as f32) % 1.0) };
            }
            let mut w = [[0.0f32; 3]; 4];
            for k in 0..4 {
                let (mut a, mut b) = (r.below(7) as i32 - 3, r.below(7) as i32 - 3);
                if a == 0 && b == 0 { a = 1; b = 2; }
                w[k] = [a as f32 * 6.2832, b as f32 * 6.2832, r.range(0.0, 6.28)];
            }
            (p, n as i32, r.range(1.5, 4.5), [2.0 + r.below(3) as f32, 2.0 + r.below(3) as f32], w)
        };
        let frame = Frame {
            pal, pal_n, bands, nk, waves,
            view, proj: cam.proj(aspect), time: t, sun: Vec3::new(0.35, 1.0, 0.5),
            sun_color: scale3(mix(match style { Style::Spirit => [1.0, 0.8, 0.6], Style::Vast => [1.0, 0.95, 0.85], Style::Uncanny => [0.85, 0.85, 0.9], _ => [0.9, 0.9, 1.0] }, spec.accent, 0.2), 0.55 * dim * if style == Style::Vast { 1.1 } else { 1.0 }),
            ambient: scale3(mix(spec.fog, [0.5, 0.5, 0.6], 0.5), 0.52 * dim + 0.04),
            fog_color: fog, fog_start, fog_end, snap: [internal.0, internal.1], accent,
            pattern, warp, spot: [sim.p.pos.x, sim.p.pos.z, (sight * 1.05).max(8.0), spot_k], glow: mood.glow, breathe: if sim.mods.has_twist(Twist::Breathing) { 1.0 } else { mood.breathe }, rise,
            pulse, lights,
        };
        unsafe {
            gl.clear_color(fog[0], fog[1], fog[2], 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }
        let g = &self.gfx;
        let dk = 1.0 - 0.9 * spot_k;
        g.draw_sky(gl, &frame, scale3(mix(spec.fog, [1.0, 1.0, 1.0], 0.15), dk), scale3(spec.sky_top, dk), if spec.sky { 1.0 } else { 0.4 });
        g.begin_meshes(gl, &frame);
        self.draw_sky_pieces(gl, sim, &spec, t);
        self.draw_colossi(gl, sim, &spec, t);
        self.draw_fragments(gl, sim, &spec, t);
        // Draw everything the fog has not swallowed yet (the camera is within cam_back of the dreamer).
        let far = fog_end + cam_back;
        self.draw_cells(gl, sim, &spec, t, far, cam.ground_fwd());
        self.draw_props(gl, sim, &spec, t, far);
        self.draw_objects(gl, sim, &spec, t, dream_t, far);
        self.draw_foes(gl, sim, &spec, t);
        self.draw_beings(gl, sim, &spec, t, far);
        if !sim.dream.theme.first_person() {
            self.draw_player(gl, sim, t, settings_motion);
        }
        // The sea, the wind and the doors.
        {
            let spec = sim.look_spec();
            let w = sim.dream.grid.w as f32 * CELL;
            let h = sim.dream.grid.h as f32 * CELL;
            if spec.feature == Feature::Tide {
                let (c, hw) = sim.tide_band();
                self.gfx.set_blend(gl, true);
                self.gfx.draw(gl, Mesh::Cube, &xform(Vec3::new(w * 0.5, 0.45 + 0.05 * (t * 2.0).sin(), c), Vec3::new(w, 0.5, hw * 2.0)), &Look::glow([0.4, 0.8, 1.0], 0.7).alpha(0.38));
                self.gfx.set_blend(gl, false);
            }
            if spec.feature == Feature::Gale {
                let push = sim.gale_push();
                if push.abs() > 0.05 {
                    self.gfx.set_blend(gl, true);
                    let a = (push.abs() / 3.4).min(1.0);
                    for i in 0..24 {
                        let f = i as f32;
                        let x = (f * 7.31 + 3.0).rem_euclid(w);
                        let z0 = (f * 13.7).rem_euclid(h);
                        let z = (z0 + t * push.signum() * 14.0 * (0.6 + (f * 0.37).fract())).rem_euclid(h);
                        self.gfx.draw(gl, Mesh::Cube, &xform(Vec3::new(x, 0.8 + (f * 0.53).fract() * 2.5, z), Vec3::new(0.06, 0.06, 2.4)), &Look::glow([1.0, 1.0, 0.9], 1.2).alpha(0.5 * a));
                    }
                    self.gfx.set_blend(gl, false);
                }
            }
            if !sim.dream.pads.is_empty() {
                self.gfx.set_blend(gl, true);
                for (i, &(a, b)) in sim.dream.pads.iter().enumerate() {
                    let col = if i == 0 { [0.6, 0.9, 1.0] } else { [1.0, 0.7, 0.4] };
                    for c in [a, b] {
                        let (cx, cz) = Dream::center(c);
                        let pulse = 1.0 + 0.1 * (t * 3.0 + i as f32).sin();
                        self.gfx.draw(gl, Mesh::Torus, &xform_rot(Vec3::new(cx, 0.08, cz), Vec3::new(1.9 * pulse, 1.9 * pulse, 0.2), 0.0, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(col, 1.6).alpha(0.8));
                        self.gfx.draw(gl, Mesh::Cylinder, &xform(Vec3::new(cx, 1.2, cz), Vec3::new(1.1, 2.4, 1.1)), &Look::glow(col, 1.0).alpha(0.18));
                    }
                }
                self.gfx.set_blend(gl, false);
            }
        }
        if let Some(gp) = sim.echo_ghost() {
            self.gfx.set_blend(gl, true);
            self.gfx.draw(gl, Mesh::Octahedron, &xform_rot(gp + Vec3::Y * 1.0, Vec3::new(0.9, 1.25, 0.9), t * 1.2, 0.0, 0.0), &Look::glow([0.6, 0.8, 1.0], 1.4).alpha(0.4));
            self.gfx.set_blend(gl, false);
        }
        // Particles.
        g.set_blend(gl, true);
        let mut i = 0;
        while i < self.fx.len() {
            let f = &mut self.fx[i];
            f.life -= dt;
            f.pos += f.vel * dt;
            f.vel.y -= 6.0 * dt;
            if f.life <= 0.0 {
                self.fx.swap_remove(i);
                continue;
            }
            let a = (f.life / f.max).clamp(0.0, 1.0);
            let s = f.size * (0.4 + a);
            g.draw(gl, Mesh::Cube, &xform_rot(f.pos, Vec3::splat(s), t * 3.0 + i as f32, 0.6, 0.0), &Look::glow(f.color, 1.5).alpha(a));
            i += 1;
        }
        // Drifting motes of the dream's own colour.
        let n = (14.0 + 40.0 * mood.glow) as usize;
        let c0 = sim.p.pos;
        for k in 0..n {
            let kf = k as f32;
            let a = kf * 2.399 + t * 0.05 * (1.0 + (k % 3) as f32);
            let r = 3.0 + (kf * 1.7) % (sight * 0.8);
            let y = 0.5 + ((kf * 0.61 + t * (0.2 + 0.05 * (k % 4) as f32)) % 6.0);
            let p = Vec3::new(c0.x + a.cos() * r, y, c0.z + a.sin() * r);
            g.draw(gl, Mesh::Cube, &xform(p, Vec3::splat(0.07 + 0.05 * (k % 3) as f32)), &Look::glow(spec.accent, 1.2).alpha(0.7));
        }
        g.set_blend(gl, false);
    }

    fn draw_cells(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32, far: f32, cam_fwd: Vec3) {
        let g = &self.gfx;
        let grid = &sim.dream.grid;
        let pc = cell_of(sim.p.pos.x, sim.p.pos.z);
        let rad = (far / CELL).ceil() as i32 + 2;
        let breathing = true;
        let feature = spec.feature;
        let style = sim.look().style();
        // Seamless ground, except where the tiles are the point.
        let tile = if style == Style::Trippy { 0.985 } else { 1.004 };
        let soft = g.has_ground(sim.plane);
        if soft {
            let mut col = spec.floor;
            if feature == Feature::Ice {
                col = mix(col, [0.9, 0.97, 1.0], 0.35);
            }
            let pulse = if feature == Feature::Beat || spec.mood.bpm > 0.0 { let ph = (t * spec.mood.bpm.max(1.0) / 60.0).fract(); (1.0 - ph * 3.0).max(0.0) * 0.2 } else { 0.0 };
            g.draw_ground(gl, sim.plane, Vec3::ZERO, &Look { color: [col[0], col[1], col[2], 1.0], emissive: 0.03 + pulse, pattern: style.pattern(), breathe: false });
            self.draw_other_levels(gl, sim, t);
        }
        for cz in (pc.1 - rad).max(0)..=(pc.1 + rad).min(grid.h as i32 - 1) {
            for cx in (pc.0 - rad).max(0)..=(pc.0 + rad).min(grid.w as i32 - 1) {
                let (wx, wz) = Dream::center((cx as usize, cz as usize));
                let idx = grid.idx(cx as usize, cz as usize);
                match grid.cells[idx] {
                    Cell::Floor => {
                        if sim.gone(cx, cz) {
                            continue;
                        }
                        if soft {
                            // The soft ground is drawn whole; only marks on it are drawn per cell.
                            let k = hash2(cx, cz);
                            let at = Vec3::new(wx + (k - 0.5) * 0.6, 0.06, wz + (hash2(cz, cx) - 0.5) * 0.6);
                            if sim.dream.veins[idx] {
                                let e = 0.6 + 0.3 * (t * 2.0 + cx as f32).sin();
                                g.draw(gl, Mesh::Cylinder, &xform(at, Vec3::new(1.6, 0.05, 1.6)), &Look::glow(spec.accent, e));
                            }
                            if sim.dream.fog[idx] {
                                let c = if feature == Feature::Amber { [1.0, 0.65, 0.15] } else { [0.55, 0.2, 0.75] };
                                g.set_blend(gl, true);
                                g.draw(gl, Mesh::Sphere, &xform(at + Vec3::Y * 0.2, Vec3::new(2.8, 0.9 + 0.2 * (t + k * 5.0).sin(), 2.8)), &Look::glow(c, 0.6).alpha(0.35));
                                g.set_blend(gl, false);
                            }
                            self.underside(gl, grid, cx, cz, wx, wz, spec, style);
                            continue;
                        }
                        let mut col = spec.floor;
                        let mut emis = 0.0;
                        let mut drop = 0.0;
                        if sim.dream.veins[idx] {
                            col = mix(col, spec.accent, 0.35);
                            emis = 0.35 + 0.2 * (t * 2.0 + cx as f32).sin();
                        }
                        if sim.dream.fog[idx] {
                            col = if feature == Feature::Amber { mix(col, [1.0, 0.65, 0.15], 0.7) } else { mix(col, [0.55, 0.2, 0.75], 0.6) };
                            emis = if feature == Feature::Amber { 0.45 } else { 0.2 };
                        }
                        if feature == Feature::Ice {
                            col = mix(col, [0.9, 0.97, 1.0], 0.35);
                            emis += 0.08;
                        }
                        if feature == Feature::Beat || spec.mood.bpm > 0.0 {
                            let ph = (t * spec.mood.bpm.max(1.0) / 60.0 + (cx + cz) as f32 * 0.1).fract();
                            emis += (1.0 - ph * 3.0).max(0.0) * 0.25;
                        }
                        let tv = sim.tiles[idx];
                        if matches!(feature, Feature::Crumble | Feature::Dissolve) && tv >= 0.0 {
                            let k = (tv / 1.0).min(1.0);
                            col = mix(col, [1.0, 0.6, 0.4], k * 0.6);
                            drop = (t * 40.0).sin() * 0.03 * k;
                        }
                        if feature == Feature::Sinking {
                            let h = ((cx * 73 + cz * 151) % 97) as f32 * 0.13;
                            let s = ((sim.t * 0.55 + h).sin() - 0.7).max(0.0);
                            drop = -s * 1.5;
                        }
                        g.draw(gl, Mesh::Cube, &xform(Vec3::new(wx, -0.3 + drop, wz), Vec3::new(CELL * tile, 0.6, CELL * tile)), &Look { color: [col[0], col[1], col[2], 1.0], emissive: emis, pattern: style.pattern(), breathe: false });
                        self.underside(gl, grid, cx, cz, wx, wz, spec, style);
                    }
                    Cell::Wall => {
                        // Cut-away: walls between the camera and the dreamer sink low.
                        // Measured along the way back toward the camera, wherever it has turned.
                        let (bx, bz) = (-cam_fwd.x, -cam_fwd.z);
                        let (ox, oz) = ((cx - pc.0) as f32, (cz - pc.1) as f32);
                        let along = ox * bx + oz * bz;
                        let side = (ox * bz - oz * bx).abs();
                        let mut h = 3.2;
                        if along > 0.5 && along < 7.0 && side <= 2.0 + along / 3.0 {
                            h = 0.6;
                        }
                        let col = spec.wall;
                        if feature == Feature::Watchers && h > 1.0 && (cx * 31 + cz * 17) % 5 == 0 {
                            // An eye in the wall, turning toward the shard.
                            let to = Vec3::new(sim.shard_pos.x - wx, 0.0, sim.shard_pos.z - wz).normalize_or_zero();
                            let blink = ((t * 0.7 + (cx * 3 + cz) as f32).sin() > 0.93) as i32 as f32;
                            let e = Vec3::new(wx, 2.0, wz) + to * 1.02;
                            g.draw(gl, Mesh::Sphere, &xform(e, Vec3::new(0.8, 0.8 * (1.0 - blink * 0.85), 0.3)), &Look::glow([1.0, 0.97, 0.9], 0.7));
                            g.draw(gl, Mesh::Sphere, &xform(e + to * 0.14, Vec3::splat(0.32)), &Look::glow(spec.accent, 1.0));
                        }
                        let low = h < 1.0;
                        self.draw_wall(gl, style, cx, cz, wx, wz, if low { h } else { h * 0.0 + wall_h(style, cx, cz) }, col, spec, t, breathing);
                        self.underside(gl, grid, cx, cz, wx, wz, spec, style);
                    }
                    Cell::Void => {}
                }
            }
        }
        // Gates: translucent membranes.
        g.set_blend(gl, true);
        for gate in &sim.dream.gates {
            if !sim.gate_closed(gate) {
                continue;
            }
            for &(x, z) in &gate.cells {
                let (wx, wz) = Dream::center((x, z));
                g.draw(gl, Mesh::Cube, &xform(Vec3::new(wx, 1.6, wz), Vec3::new(0.35, 3.2, CELL)), &Look::glow(spec.accent, 0.9).alpha(0.55));
            }
        }
        g.set_blend(gl, false);
    }

    /// Rock, roots or foundations hanging under the edge of an island.
    fn underside(&self, gl: &glow::Context, grid: &Grid, cx: i32, cz: i32, wx: f32, wz: f32, spec: &Spec, style: Style) {
        let edge = DIRS.iter().any(|(dx, dz)| grid.at(cx + dx, cz + dz) == Cell::Void);
        let inner = (cx * 5 + cz * 3) % 4 == 0;
        if !edge && !inner {
            return;
        }
        let g = &self.gfx;
        let k = hash2(cx, cz);
        let h = if edge { 2.0 + k * 5.0 } else { 3.0 + k * 3.0 };
        let (wx, wz) = (wx + (hash2(cx + 5, cz) - 0.5) * 1.2, wz + (hash2(cx, cz + 5) - 0.5) * 1.2);
        let base = scale3(spec.floor, 0.42);
        let pi = std::f32::consts::PI;
        match style {
            Style::Playful => {
                g.draw(gl, Mesh::Sphere, &xform(Vec3::new(wx, -0.8 - h * 0.25, wz), Vec3::new(CELL * 1.1, h * 0.6, CELL * 1.1)), &Look::flat(mix(base, spec.accent, 0.25)));
            }
            Style::Uncanny => {
                // Square foundations that just stop.
                g.draw(gl, Mesh::Cube, &xform(Vec3::new(wx, -0.6 - h * 0.5, wz), Vec3::new(CELL * 0.9, h, CELL * 0.9)), &Look::flat(scale3(base, 0.8)));
            }
            Style::Spirit => {
                g.draw(gl, Mesh::Cone, &xform_rot(Vec3::new(wx, -0.6 - h * 0.5, wz), Vec3::new(CELL * 1.05, h, CELL * 1.05), k * 3.0, pi, 0.0), &Look::flat(mix(base, [0.2, 0.15, 0.1], 0.4)));
                if edge && k > 0.6 {
                    // A root, or a rope, trailing down.
                    g.draw(gl, Mesh::Cylinder, &xform(Vec3::new(wx + 0.4, -h - 1.5, wz), Vec3::new(0.08, h * 1.2, 0.08)), &Look::flat([0.25, 0.2, 0.15]));
                }
            }
            _ => {
                g.draw(gl, Mesh::Cone, &xform_rot(Vec3::new(wx, -0.6 - h * 0.5, wz), Vec3::new(CELL * 0.95, h, CELL * 0.95), k * 3.0, pi, 0.0), &Look::flat(base));
            }
        }
    }

    /// One wall cell, in the dream's style. Collision is the same cell whatever it looks like.
    fn draw_wall(&self, gl: &glow::Context, style: Style, cx: i32, cz: i32, wx: f32, wz: f32, h: f32, col: [f32; 3], spec: &Spec, t: f32, breathing: bool) {
        let g = &self.gfx;
        let k = hash2(cx, cz);
        // Nothing sits exactly on its cell: a nudge and a turn hide the grid.
        let (wx, wz) = if style == Style::Trippy { (wx, wz) } else { (wx + (hash2(cx + 3, cz + 9) - 0.5) * 0.7, wz + (hash2(cx + 9, cz + 3) - 0.5) * 0.7) };
        let yaw = (hash2(cx + 17, cz + 29) - 0.5) * std::f32::consts::PI;
        let look = |c: [f32; 3], e: f32| Look { color: [c[0], c[1], c[2], 1.0], emissive: e, pattern: style.pattern(), breathe: breathing };
        let base_e = 0.05 + spec.mood.glow * 0.1;
        if h < 1.0 {
            // Cut away near the camera: a low stump, whatever the style.
            if style == Style::Trippy {
                g.draw(gl, Mesh::Cube, &xform(Vec3::new(wx, h * 0.5 - 0.1, wz), Vec3::new(CELL * 0.99, h, CELL * 0.99)), &look(col, base_e));
            } else {
                g.draw(gl, Mesh::Sphere, &xform(Vec3::new(wx, 0.1, wz), Vec3::new(CELL * 1.0, h * 1.2, CELL * 1.0)), &look(col, base_e));
            }
            return;
        }
        match style {
            Style::Uncanny => {
                // Slabs of slightly wrong height; now and then one hangs off the floor.
                // Every piece hangs a little off the floor and bobs, like furniture in a dream.
                let lift = 0.25 + k * 0.6 + 0.08 * (t * 0.8 + k * 9.0).sin();
                let lean = (k - 0.5) * 0.06;
                let thin = if k > 0.5 { 0.35 } else { 0.86 };
                g.draw(gl, Mesh::Cube, &xform_rot(Vec3::new(wx, lift + h * 0.5, wz), Vec3::new(CELL * 1.1, h, CELL * thin), yaw, 0.0, lean), &look(col, base_e));
                g.set_blend(gl, true);
                g.draw(gl, Mesh::Cylinder, &xform(Vec3::new(wx, 0.02, wz), Vec3::new(CELL * 0.9, 0.02, CELL * 0.9)), &Look::flat([0.0, 0.0, 0.0]).alpha(0.45));
                g.set_blend(gl, false);
                if k < 0.14 {
                    // The panel's outline, slipped loose and hanging beside it.
                    g.draw(gl, Mesh::Frame, &xform_rot(Vec3::new(wx, lift + h * 0.5 + 0.4, wz), Vec3::new(CELL * 1.0, h * 0.8, 0.25), yaw + 0.3 + 0.1 * (t * 0.5 + k * 9.0).sin(), 0.0, lean * 3.0), &Look::flat(scale3(col, 0.6)));
                }
                if k > 0.82 && k <= 0.9 {
                    // A door in the wall that does not open.
                    g.draw(gl, Mesh::Cube, &xform(Vec3::new(wx, 1.1, wz + CELL * 0.5), Vec3::new(0.9, 2.1, 0.08)), &Look::flat(scale3(spec.accent, 0.6)));
                    g.draw(gl, Mesh::Sphere, &xform(Vec3::new(wx + 0.3, 1.05, wz + CELL * 0.52), Vec3::splat(0.09)), &Look::glow([1.0, 0.9, 0.6], 1.0));
                }
            }
            Style::Vast => {
                // Monoliths and broken columns.
                let r = CELL * (0.42 + 0.1 * k);
                g.draw(gl, Mesh::Cylinder, &xform(Vec3::new(wx, h * 0.5 - 0.1, wz), Vec3::new(r * 2.0, h, r * 2.0)), &look(col, base_e));
                g.draw(gl, Mesh::Cube, &xform_rot(Vec3::new(wx, h - 0.05, wz), Vec3::new(CELL * 0.95, 0.35, CELL * 0.95), yaw, (k - 0.5) * 0.3, 0.0), &look(scale3(col, 1.1), base_e));
                if k > 0.75 {
                    g.draw(gl, Mesh::Gem, &xform_rot(Vec3::new(wx, h + 1.0 + 0.15 * (t * 0.8 + k * 9.0).sin(), wz), Vec3::new(0.8, 1.6, 0.8), t * 0.3 + k * 6.0, 0.0, 0.0), &Look::glow(spec.accent, 0.5));
                    g.draw(gl, Mesh::Torus, &xform_rot(Vec3::new(wx, h + 1.0, wz), Vec3::new(1.8, 1.8, 0.12), t * 0.2, std::f32::consts::FRAC_PI_2 + 0.3, 0.0), &Look::glow(spec.accent, 0.6));
                } else if k > 0.55 {
                    // Carved spiral round the column.
                    g.draw(gl, Mesh::Helix, &xform_rot(Vec3::new(wx, h * 0.5, wz), Vec3::new(r * 2.6, h * 0.9, r * 2.6), yaw, 0.0, 0.0), &look(scale3(col, 0.8), base_e));
                }
            }
            Style::Playful => {
                // Soft round lumps that breathe.
                let bob = 0.08 * (t * 2.0 + k * 6.0).sin();
                g.draw(gl, Mesh::Sphere, &xform(Vec3::new(wx, h * 0.42, wz), Vec3::new(CELL * 1.12, h * 0.95 + bob, CELL * 1.12)), &look(col, base_e + 0.05));
                if k > 0.65 {
                    g.draw(gl, Mesh::Knot, &xform_rot(Vec3::new(wx, h * 0.95 + bob + 0.3, wz), Vec3::splat(CELL * 0.9), t * 0.4 + k * 6.0, 0.4, 0.0), &Look::glow(mix(spec.accent, [1.0, 1.0, 1.0], 0.2), 0.5));
                } else {
                    g.draw(gl, Mesh::Sphere, &xform(Vec3::new(wx, h * 0.92 + bob, wz), Vec3::splat(CELL * 0.45)), &Look::glow(mix(spec.accent, [1.0, 1.0, 1.0], 0.2), 0.5));
                }
            }
            Style::Spirit => {
                // Little wooden houses with roofs; some keep a light on.
                let body = h * 0.72;
                g.draw(gl, Mesh::Cube, &xform_rot(Vec3::new(wx, body * 0.5 - 0.1, wz), Vec3::new(CELL * 0.92, body, CELL * 0.92), yaw, 0.0, 0.0), &look(col, base_e));
                g.draw(gl, Mesh::Cone, &xform_rot(Vec3::new(wx, body + 0.55, wz), Vec3::new(CELL * 1.45, 1.2, CELL * 1.45), yaw + 0.785, 0.0, 0.0), &Look::flat(mix(scale3(spec.accent, 0.45), [0.35, 0.12, 0.08], 0.5)));
                if k > 0.7 {
                    g.draw(gl, Mesh::Cube, &xform(Vec3::new(wx, body * 0.55, wz + CELL * 0.47), Vec3::new(0.5, 0.5, 0.05)), &Look::glow([1.0, 0.75, 0.35], 1.4));
                }
                if k < 0.12 {
                    g.draw(gl, Mesh::Sphere, &xform(Vec3::new(wx + 0.7, body + 0.1, wz + 0.9), Vec3::new(0.35, 0.45, 0.35)), &Look::glow([1.0, 0.4, 0.25], 1.5));
                    g.draw(gl, Mesh::Frame, &xform_rot(Vec3::new(wx + 0.7, body + 0.1, wz + 0.9), Vec3::new(0.45, 0.55, 0.45), yaw, 0.0, 0.0), &Look::flat([0.25, 0.1, 0.06]));
                } else if k > 0.45 && k < 0.55 {
                    // A finial: rings stacked on the roof's tip.
                    for i in 0..3 {
                        let fi = i as f32;
                        g.draw(gl, Mesh::Torus, &xform_rot(Vec3::new(wx, body + 1.25 + fi * 0.22, wz), Vec3::new(0.6 - fi * 0.15, 0.6 - fi * 0.15, 0.4), yaw, std::f32::consts::FRAC_PI_2, 0.0), &Look::flat([0.75, 0.55, 0.2]));
                    }
                }
            }
            Style::Trippy => {
                // Twisted pillars, each turned a little further than the last.
                let twist = (t * 0.2 + k * 6.0).sin() * 0.25;
                g.draw(gl, Mesh::Cube, &xform_rot(Vec3::new(wx, h * 0.5 - 0.1, wz), Vec3::new(CELL * 0.9, h, CELL * 0.9), yaw * 0.5 + twist, 0.0, 0.0), &look(col, base_e));
                let top = if k > 0.5 { Mesh::Spiky } else { Mesh::Octahedron };
                g.draw(gl, top, &xform_rot(Vec3::new(wx, h + 0.6 + 0.2 * (t + k * 4.0).sin(), wz), Vec3::splat(if k > 0.5 { 0.9 } else { 0.6 }), t * 0.8 + k * 6.0, 0.0, 0.0), &Look::glow(spec.accent, 1.0));
                if k < 0.3 {
                    g.draw(gl, Mesh::Frame, &xform_rot(Vec3::new(wx, h * 0.5, wz), Vec3::new(CELL * 1.15, h * 1.05, CELL * 1.15), -yaw * 0.5 - twist * 2.0, 0.0, 0.0), &Look::glow(spec.accent, 0.6));
                }
            }
        }
    }

    /// Abstract fragments hanging in the air around you, fixed in the world.
    fn draw_fragments(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32) {
        let g = &self.gfx;
        let kit = crate::models::Kit { g, gl };
        let style = sim.look().style();
        let p = sim.p.pos;
        let cell = 14.0;
        let half = std::f32::consts::FRAC_PI_2;
        let (ci, cj) = ((p.x / cell).floor() as i32, (p.z / cell).floor() as i32);
        g.set_fog_cap(gl, 0.75);
        for j in cj - 2..=cj + 2 {
            for i in ci - 2..=ci + 2 {
                let k = hash2(i * 13 + sim.dream.seed as i32 % 97, j * 7);
                if k < 0.35 {
                    continue;
                }
                let k2 = hash2(i + 41, j - 19);
                let k3 = hash2(j + 3, i * 5);
                let at = Vec3::new((i as f32 + k2) * cell, 5.0 + k3 * 12.0 + (t * 0.3 + k * 9.0).sin() * 0.6, (j as f32 + k3) * cell);
                let spin = t * (0.05 + k * 0.15) + k2 * 6.0;
                let s = 1.0 + k * 2.5;
                let c = mix(spec.accent, spec.sky_top, k2 * 0.6);
                let variant = ((k2 * 7.0) as i32) % 3;
                match style {
                    Style::Uncanny => match variant {
                        0 => {
                            // A pane of colour inside a frame that does not quite fit it.
                            g.set_blend(gl, true);
                            g.draw(gl, Mesh::Cube, &xform_rot(at, Vec3::new(s * 1.6, s * 2.2, 0.05), spin * 0.3, 0.0, (k3 - 0.5) * 0.4), &Look::glow(c, 0.35).alpha(0.45));
                            g.set_blend(gl, false);
                            g.draw(gl, Mesh::Frame, &xform_rot(at, Vec3::new(s * 1.8, s * 2.0, 0.2), spin * 0.3 + 0.12, 0.0, (k3 - 0.5) * 0.4 + 0.1), &Look::flat(scale3(spec.wall, 0.5)));
                        }
                        1 => {
                            // A chair, a table and a lamp, falling slowly through each other.
                            g.draw(gl, Mesh::Cube, &xform_rot(at, Vec3::new(s * 0.9, s * 0.08, s * 0.9), spin, 0.4, 0.2), &Look::flat(scale3(spec.wall, 0.7)));
                            g.draw(gl, Mesh::Frame, &xform_rot(at + Vec3::Y * s * 0.4, Vec3::new(s * 0.5, s * 0.8, s * 0.5), -spin, 0.2, 0.5), &Look::flat(scale3(spec.wall, 0.5)));
                            g.draw(gl, Mesh::Sphere, &xform(at + Vec3::new(s * 0.4, s * 0.7, 0.0), Vec3::splat(s * 0.2)), &Look::glow([1.0, 0.9, 0.7], 1.0));
                        }
                        _ => {
                            // An eye inside nested rings.
                            g.draw(gl, Mesh::Sphere, &xform(at, Vec3::new(s * 0.8, s * 0.45, s * 0.3)), &Look::glow([0.95, 0.93, 0.9], 0.5));
                            g.draw(gl, Mesh::Sphere, &xform(at + (p - at).normalize() * s * 0.2, Vec3::splat(s * 0.24)), &Look::glow(spec.accent, 1.0));
                            kit.gimbal(at, s * 0.7, spin, &Look::flat(scale3(spec.wall, 0.6)), s * 0.1);
                        }
                    },
                    Style::Vast => match variant {
                        0 => kit.broken_column(at - Vec3::Y * s, s * 2.0, s * 0.2, t, k * 50.0, scale3(spec.wall, 0.9), c),
                        1 => {
                            // A shard of land with a ring orbiting it.
                            g.draw(gl, Mesh::Gem, &xform_rot(at, Vec3::new(s * 1.4, s * 0.7, s * 1.1), spin, 0.0, 0.2), &Look::flat(scale3(spec.floor, 0.7)));
                            g.draw(gl, Mesh::Cone, &xform_rot(at - Vec3::Y * s * 0.7, Vec3::new(s, s * 1.2, s), spin, std::f32::consts::PI, 0.0), &Look::flat(scale3(spec.floor, 0.5)));
                            g.draw(gl, Mesh::Torus, &xform_rot(at, Vec3::new(s * 3.0, s * 3.0, 0.15), spin * 0.5, half + 0.3, 0.0), &Look::glow(c, 0.5));
                        }
                        _ => {
                            g.draw(gl, Mesh::Octahedron, &xform_rot(at, Vec3::new(s * 0.6, s * 1.8, s * 0.6), spin, 0.2, 0.0), &Look::flat(scale3(spec.wall, 0.9)));
                            kit.orbit(at, s * 0.9, 4, spin, 0.4, Mesh::Gem, s * 0.18, &Look::glow(c, 0.8));
                        }
                    },
                    Style::Playful => match variant {
                        0 => {
                            g.draw(gl, Mesh::Knot, &xform_rot(at, Vec3::splat(s * 1.6), spin * 2.0, spin, 0.0), &Look::glow(c, 0.5));
                        }
                        1 => kit.bloom(at, s * 1.4, 6, t + k * 9.0, mix(c, [1.0, 1.0, 1.0], 0.3), [1.0, 0.85, 0.3]),
                        _ => {
                            g.set_blend(gl, true);
                            g.draw(gl, Mesh::Sphere, &xform(at, Vec3::splat(s * 0.8)), &Look::glow(c, 0.4).alpha(0.4));
                            g.set_blend(gl, false);
                            kit.orbit(at, s * 0.7, 5, spin * 3.0, 0.9, Mesh::Sphere, s * 0.15, &Look::glow([1.0, 1.0, 1.0], 0.7));
                        }
                    },
                    Style::Spirit => {
                        // Paper lanterns rising, some caged in a frame of sticks.
                        let up = at + Vec3::Y * ((t * 0.4 + k * 20.0) % 10.0);
                        let col = if variant == 2 { [0.6, 0.85, 1.0] } else { [1.0, 0.7, 0.35] };
                        g.draw(gl, Mesh::Sphere, &xform(up, Vec3::new(0.45, 0.6, 0.45)), &Look::glow(col, 1.5));
                        g.draw(gl, Mesh::Frame, &xform_rot(up, Vec3::new(0.6, 0.75, 0.6), spin, 0.0, 0.0), &Look::flat([0.25, 0.12, 0.08]));
                        if variant == 0 {
                            g.draw(gl, Mesh::Mobius, &xform_rot(up - Vec3::Y * 0.8, Vec3::splat(0.9), spin * 2.0, 0.3, 0.0), &Look::glow([1.0, 0.4, 0.3], 0.8));
                        }
                    }
                    Style::Trippy => match variant {
                        0 => {
                            g.draw(gl, Mesh::Torus, &xform_rot(at, Vec3::new(s * 1.4, s * 1.4, s * 0.4), spin * 3.0, spin * 2.0, 0.0), &Look::glow(c, 0.9));
                            g.draw(gl, Mesh::Spiky, &xform_rot(at, Vec3::splat(s * 0.6), -spin * 4.0, spin, 0.0), &Look::glow(mix(c, [1.0, 1.0, 1.0], 0.4), 1.2));
                        }
                        1 => {
                            g.draw(gl, Mesh::Mobius, &xform_rot(at, Vec3::splat(s * 1.8), spin * 2.0, spin * 1.3, 0.0), &Look::glow(c, 0.9));
                            g.draw(gl, Mesh::Gem, &xform_rot(at, Vec3::splat(s * 0.4), spin * 3.0, 0.0, 0.0), &Look::glow(spec.floor, 1.0));
                        }
                        _ => kit.cage(at, s * 1.2, spin * 3.0, &Look::glow(c, 0.7), Mesh::Knot, &Look::glow(mix(c, spec.floor, 0.5), 1.1)),
                    },
                }
            }
        }
        g.set_fog_cap(gl, 1.0);
    }

    /// Giant things floating far off in the sky, in the dream's style.
    fn draw_sky_pieces(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32) {
        let g = &self.gfx;
        let kit = crate::models::Kit { g, gl };
        let style = sim.look().style();
        let c = sim.p.pos;
        let mut r = crate::rng::Rng::new(sim.dream.seed ^ 0x5C1E5);
        g.set_fog_cap(gl, 0.55);
        let pi = std::f32::consts::PI;
        let half = std::f32::consts::FRAC_PI_2;
        for i in 0..11 {
            let a = r.f() * TAU + t * 0.004 * (1.0 + i as f32 * 0.1);
            let d = r.range(55.0, 95.0);
            let y = r.range(-25.0, 40.0) + (t * 0.15 + i as f32).sin() * 1.5;
            let s = r.range(4.0, 11.0);
            let spin = t * r.range(-0.05, 0.05) + r.f() * 6.0;
            let p = Vec3::new(c.x + a.cos() * d, y, c.z + a.sin() * d);
            let kind = r.below(5);
            let wallc = scale3(spec.wall, 0.8);
            match style {
                Style::Uncanny => match kind {
                    0 => {
                        // A door standing in the sky, its frame doubled.
                        g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::new(s * 0.5, s, s * 0.06), spin, 0.0, 0.0), &Look::flat(scale3(spec.accent, 0.5)));
                        g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::new(s * 0.36, s * 0.86, s * 0.08), spin, 0.0, 0.0), &Look::glow([1.0, 0.95, 0.8], 0.8));
                        g.draw(gl, Mesh::Frame, &xform_rot(p, Vec3::new(s * 0.7, s * 1.2, s * 0.2), spin + 0.2, 0.0, 0.08), &Look::flat(wallc));
                    }
                    1 => {
                        // A house, upside down.
                        g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::splat(s), spin, 0.0, pi), &Look::flat(wallc));
                        g.draw(gl, Mesh::Cone, &xform_rot(p - Vec3::Y * s * 0.9, Vec3::new(s * 1.3, s * 0.8, s * 1.3), spin + 0.785, 0.0, pi), &Look::flat(scale3(spec.accent, 0.4)));
                        g.draw(gl, Mesh::Frame, &xform_rot(p + Vec3::Y * s * 0.9, Vec3::splat(s * 0.9), spin, 0.0, 0.3), &Look::flat(scale3(wallc, 0.6)));
                    }
                    2 => kit.spiral_stair(p - Vec3::Y * s, s * 0.5, s * 2.0, 10, t * 0.3, wallc, spec.accent),
                    3 => {
                        // A room turned inside out: frames within frames.
                        for k in 0..3 {
                            let kf = k as f32;
                            g.draw(gl, Mesh::Frame, &xform_rot(p, Vec3::splat(s * (1.0 - kf * 0.28)), spin + kf * 0.3 + t * 0.02 * kf, kf * 0.2, 0.0), &Look::flat(mix(wallc, spec.accent, kf * 0.3)));
                        }
                    }
                    _ => {
                        // An eye.
                        g.draw(gl, Mesh::Sphere, &xform(p, Vec3::new(s, s * 0.55, s * 0.4)), &Look::glow([0.95, 0.93, 0.9], 0.5));
                        g.draw(gl, Mesh::Sphere, &xform(p + (c - p).normalize() * s * 0.25, Vec3::splat(s * 0.32)), &Look::glow(spec.accent, 0.9));
                    }
                },
                Style::Vast => match kind {
                    0 | 1 => {
                        // An island with a ruin on it, ringed.
                        g.draw(gl, Mesh::Cone, &xform_rot(p, Vec3::new(s * 1.6, s * 1.8, s * 1.6), spin, pi, 0.0), &Look::flat(scale3(spec.floor, 0.5)));
                        kit.broken_column(p + Vec3::Y * s * 0.1, s * 1.6, s * 0.12, t, i as f32, wallc, spec.accent);
                        g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::new(s * 0.5, s * 0.6, 0.0), Vec3::new(s * 0.2, s * 0.9, s * 0.2)), &Look::flat(wallc));
                    }
                    2 => kit.gimbal(p, s * 1.1, t * 0.05 + spin, &Look::glow(spec.accent, 0.3), s * 0.15),
                    3 => {
                        g.draw(gl, Mesh::Gem, &xform_rot(p, Vec3::new(s, s * 2.2, s), spin, 0.0, 0.0), &Look::flat(wallc));
                        kit.orbit(p, s * 1.6, 5, spin, 0.3, Mesh::Gem, s * 0.25, &Look::flat(scale3(spec.floor, 0.6)));
                    }
                    _ => {
                        g.draw(gl, Mesh::Cone, &xform(p, Vec3::new(s * 0.5, s * 3.0, s * 0.5)), &Look::flat(wallc));
                    }
                },
                Style::Playful => match kind {
                    0 | 1 => {
                        // A balloon on a curly string.
                        let hue = [[1.0, 0.4, 0.5], [0.4, 0.8, 1.0], [1.0, 0.85, 0.3], [0.6, 1.0, 0.5]][i % 4];
                        g.draw(gl, Mesh::Sphere, &xform(p, Vec3::new(s * 0.8, s, s * 0.8)), &Look::glow(hue, 0.35));
                        g.draw(gl, Mesh::Helix, &xform(p - Vec3::Y * s * 1.6, Vec3::new(s * 0.3, s * 1.3, s * 0.3)), &Look::flat([0.9, 0.9, 0.9]));
                    }
                    2 => {
                        g.draw(gl, Mesh::Knot, &xform_rot(p, Vec3::splat(s * 2.0), spin * 4.0, 0.6, spin * 2.0), &Look::glow(spec.accent, 0.4));
                    }
                    3 => kit.bloom(p, s * 1.5, 7, t * 0.3 + i as f32, mix(spec.accent, [1.0, 1.0, 1.0], 0.3), [1.0, 0.85, 0.3]),
                    _ => {
                        g.draw(gl, Mesh::Torus, &xform_rot(p, Vec3::new(s * 1.6, s * 1.6, s * 0.6), spin * 3.0, 1.0, 0.0), &Look::glow(mix(spec.accent, [1.0, 1.0, 1.0], 0.3), 0.5));
                    }
                },
                Style::Spirit => match kind {
                    0 | 1 => {
                        // A drifting lantern.
                        let lp = p + Vec3::Y * ((t * 0.6 + i as f32 * 3.0) % 30.0);
                        g.draw(gl, Mesh::Sphere, &xform(lp, Vec3::new(s * 0.25, s * 0.35, s * 0.25)), &Look::glow([1.0, 0.65, 0.3], 1.6));
                        g.draw(gl, Mesh::Frame, &xform_rot(lp, Vec3::new(s * 0.32, s * 0.42, s * 0.32), spin, 0.0, 0.0), &Look::flat([0.3, 0.12, 0.08]));
                    }
                    2 | 3 => {
                        // A floating bathhouse: tiers of roofs.
                        g.draw(gl, Mesh::Cone, &xform_rot(p, Vec3::new(s * 1.4, s * 1.5, s * 1.4), spin, pi, 0.0), &Look::flat(scale3(spec.floor, 0.4)));
                        for k in 0..3 {
                            let kf = k as f32;
                            let w = s * (1.2 - kf * 0.3);
                            g.draw(gl, Mesh::Cube, &xform(p + Vec3::Y * (0.6 + kf * 1.1) * s * 0.6, Vec3::new(w, s * 0.4, w)), &Look::flat(wallc));
                            g.draw(gl, Mesh::Cone, &xform_rot(p + Vec3::Y * (0.95 + kf * 1.1) * s * 0.6, Vec3::new(w * 1.5, s * 0.3, w * 1.5), 0.785, 0.0, 0.0), &Look::flat([0.45, 0.12, 0.1]));
                        }
                        g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * s * 0.5, Vec3::splat(s * 0.15)), &Look::glow([1.0, 0.7, 0.35], 1.5));
                    }
                    _ => {
                        // A spirit: a soft body trailing a twisted ribbon.
                        g.draw(gl, Mesh::Sphere, &xform(p, Vec3::new(s * 0.5, s * 0.7, s * 0.5)), &Look::glow(mix(spec.accent, [1.0, 0.8, 0.5], 0.5), 0.7));
                        g.draw(gl, Mesh::Mobius, &xform_rot(p - Vec3::Y * s * 0.5, Vec3::splat(s * 1.4), t * 0.2, half, 0.0), &Look::glow([1.0, 0.95, 0.9], 0.4));
                    }
                },
                Style::Trippy => match kind {
                    0 | 1 => {
                        g.draw(gl, Mesh::Torus, &xform_rot(p, Vec3::new(s * 2.0, s * 2.0, s * 0.5), spin * 6.0, spin * 3.0, 0.0), &Look::glow(spec.accent, 0.8));
                        g.draw(gl, Mesh::Knot, &xform_rot(p, Vec3::splat(s * 1.2), -spin * 5.0, spin, 0.0), &Look::glow(mix(spec.accent, spec.floor, 0.5), 0.9));
                    }
                    2 => {
                        g.draw(gl, Mesh::Mobius, &xform_rot(p, Vec3::splat(s * 2.4), spin * 3.0, spin * 2.0, 0.0), &Look::glow(spec.floor, 0.8));
                    }
                    3 => {
                        g.draw(gl, Mesh::Spiky, &xform_rot(p, Vec3::splat(s * 1.4), spin * 4.0, 0.3, 0.0), &Look::glow(spec.accent, 0.8));
                        g.draw(gl, Mesh::Frame, &xform_rot(p, Vec3::splat(s * 1.5), -spin * 2.0, 0.6, 0.0), &Look::glow(spec.floor, 0.7));
                    }
                    _ => {
                        g.draw(gl, Mesh::Octahedron, &xform_rot(p, Vec3::splat(s), spin * 5.0, 0.3, 0.0), &Look::glow(mix(spec.accent, spec.floor, 0.5), 0.8));
                    }
                },
            }
        }
        g.set_fog_cap(gl, 1.0);
    }

    fn draw_props(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32, far: f32) {
        let g = &self.gfx;
        let kit = crate::models::Kit { g, gl };
        let style = sim.look().style();
        let p = sim.p.pos;
        let half = std::f32::consts::FRAC_PI_2;
        for (cell, kind) in sim.dream.props.iter().filter(|_| sim.level() == 0) {
            let (wx, wz) = Dream::center(*cell);
            if (wx - p.x).abs() > far || (wz - p.z).abs() > far {
                continue;
            }
            let on_wall = sim.dream.grid.at(cell.0 as i32, cell.1 as i32) == Cell::Wall;
            let base = if on_wall { 3.1 } else { 0.0 };
            let c = spec.accent;
            let h = (cell.0 * 31 + cell.1 * 17) as f32;
            let k = hash2(cell.0 as i32, cell.1 as i32);
            let at = Vec3::new(wx, base, wz);
            let wall = spec.wall;
            let dark = scale3(wall, 0.6);
            match kind {
                Prop::Pillar => match style {
                    Style::Vast | Style::Uncanny => kit.broken_column(at, 3.0, 0.45, t, h, scale3(wall, 0.9), c),
                    _ => kit.totem(at, 3.2, 1.0, t, h, scale3(wall, 0.9), c),
                },
                Prop::Orb => {
                    let y = 1.6 + (t * 0.8 + h).sin() * 0.3;
                    kit.orrery(at + Vec3::Y * y, 0.7, t + h, c, mix(c, [1.0, 1.0, 1.0], 0.4), 0.9);
                }
                Prop::Spire => {
                    // Cones stacked tip to base with gaps, a ring round each joint.
                    for i in 0..3 {
                        let fi = i as f32;
                        let w = 1.2 - fi * 0.3;
                        let y = 0.8 + fi * 1.35 + 0.08 * (t + fi * 2.0).sin() * fi;
                        g.draw(gl, Mesh::Cone, &xform_rot(at + Vec3::Y * y, Vec3::new(w, 1.5, w), t * 0.1 * (fi + 1.0) + k * 6.0, 0.0, 0.0), &Look::flat(scale3(wall, 0.8 + fi * 0.1)));
                        g.draw(gl, Mesh::Torus, &xform_rot(at + Vec3::Y * (y + 0.45), Vec3::new(w * 1.1, w * 1.1, 0.12), t * 0.5 + fi, half + 0.2 * (t * 0.7 + fi).sin(), 0.0), &Look::glow(c, 0.8));
                    }
                    g.draw(gl, Mesh::Spiky, &xform_rot(at + Vec3::Y * (4.9 + 0.15 * (t * 1.4 + h).sin()), Vec3::splat(0.6), t * 0.7, 0.0, 0.0), &Look::glow(c, 1.4));
                }
                Prop::Crystal => kit.cluster(at, 1.5, 5, h, t + h, c, 0.9),
                Prop::Mushroom => {
                    let stem = if style == Style::Trippy { mix(c, [1.0, 1.0, 1.0], 0.5) } else { [0.85, 0.8, 0.7] };
                    g.draw(gl, Mesh::Helix, &xform_rot(at + Vec3::Y * 0.75, Vec3::new(0.7, 1.5, 0.7), t * 0.4 + h, 0.0, 0.0), &Look::flat(stem));
                    g.draw(gl, Mesh::Cylinder, &xform(at + Vec3::Y * 0.75, Vec3::new(0.22, 1.5, 0.22)), &Look::flat(stem));
                    let cap = at + Vec3::Y * (1.6 + 0.06 * (t * 1.5 + h).sin());
                    g.draw(gl, Mesh::Sphere, &xform(cap, Vec3::new(1.6, 0.6, 1.6)), &Look::glow(c, 0.6));
                    g.draw(gl, Mesh::Torus, &xform_rot(cap - Vec3::Y * 0.15, Vec3::new(1.7, 1.7, 0.35), t * 0.3, half, 0.0), &Look::glow(mix(c, [1.0, 1.0, 1.0], 0.4), 0.9));
                    kit.orbit(cap + Vec3::Y * 0.6, 1.0, 4, t * 0.6 + h, 0.25, Mesh::Sphere, 0.13, &Look::glow(mix(c, [1.0, 1.0, 0.8], 0.5), 1.5));
                }
                Prop::Doorway => {
                    // A door frame standing open on nothing; the space inside twists.
                    let tilt = (k - 0.5) * 0.25;
                    g.draw(gl, Mesh::Frame, &xform_rot(at + Vec3::Y * 1.5, Vec3::new(1.9, 2.9, 0.3), k * 3.0, 0.0, tilt), &Look::flat(scale3(wall, 0.7)));
                    g.draw(gl, Mesh::Frame, &xform_rot(at + Vec3::Y * 1.5, Vec3::new(1.5, 2.5, 0.2), k * 3.0 + 0.05 * (t * 0.8).sin(), 0.0, tilt), &Look::glow(c, 0.6));
                    g.set_blend(gl, true);
                    g.draw(gl, Mesh::Cube, &xform_rot(at + Vec3::Y * 1.5, Vec3::new(1.45, 2.45, 0.04), k * 3.0, 0.0, tilt), &Look::glow(mix(c, spec.sky_top, 0.5), 0.9).alpha(0.35));
                    g.set_blend(gl, false);
                    g.draw(gl, Mesh::Mobius, &xform_rot(at + Vec3::Y * 1.5, Vec3::splat(1.1), t * 0.5, t * 0.3, 0.0), &Look::glow(mix(c, [1.0, 1.0, 1.0], 0.5), 1.2));
                }
                Prop::Clock => {
                    // A clock unwound: rings for the face, ticks floating apart, gears behind.
                    let ctr = at + Vec3::Y * 1.9;
                    let yaw = k * 6.0;
                    let face = |o: Vec3| Vec3::new(o.x * yaw.cos() + o.z * yaw.sin(), o.y, -o.x * yaw.sin() + o.z * yaw.cos());
                    g.draw(gl, Mesh::Torus, &xform_rot(ctr, Vec3::new(3.0, 3.0, 0.5), yaw, 0.0, 0.0), &Look::flat(scale3(c, 0.8)));
                    g.draw(gl, Mesh::Torus, &xform_rot(ctr, Vec3::new(2.2, 2.2, 0.3), yaw, 0.0, t * 0.2), &Look::glow(c, 0.5));
                    for i in 0..12 {
                        let a = i as f32 / 12.0 * TAU;
                        let drift = 0.1 * (t * 1.3 + i as f32).sin();
                        let o = face(Vec3::new(a.cos() * (1.25 + drift), a.sin() * (1.25 + drift), 0.0));
                        g.draw(gl, Mesh::Cube, &xform_rot(ctr + o, Vec3::new(0.08, if i % 3 == 0 { 0.3 } else { 0.16 }, 0.08), yaw, 0.0, a - half), &Look::glow(mix(c, [1.0, 1.0, 1.0], 0.6), 1.0));
                    }
                    for (len, sp) in [(0.9, 0.5), (0.6, 0.04)] {
                        let a = t * sp + h;
                        g.draw(gl, Mesh::Cube, &xform_rot(ctr + face(Vec3::new(a.sin() * len * 0.5, a.cos() * len * 0.5, 0.06)), Vec3::new(0.07, len, 0.05), yaw, 0.0, -a), &Look::flat([0.08, 0.05, 0.05]));
                    }
                    for (dx, r, sp) in [(-0.9f32, 1.2f32, 0.8f32), (0.8, 0.9, -1.1)] {
                        g.draw(gl, Mesh::Torus, &xform_rot(ctr + face(Vec3::new(dx, -0.7, -0.35)), Vec3::new(r, r, 0.9), yaw, 0.0, t * sp), &Look::flat(scale3(wall, 0.55)));
                    }
                }
                Prop::Book => {
                    // Books fanned open and drifting apart, pages circling.
                    for i in 0..3 {
                        let fi = i as f32;
                        let y = 0.3 + fi * 0.55 + 0.1 * (t + fi).sin();
                        let col = mix(wall, c, 0.2 + 0.25 * fi);
                        let yaw = h + fi * 0.9 + t * 0.05;
                        for s in [-1.0f32, 1.0] {
                            g.draw(gl, Mesh::Cube, &xform_rot(at + Vec3::Y * y, Vec3::new(0.55, 0.08, 0.75), yaw, 0.0, s * (0.25 + 0.15 * (t * 0.8 + fi).sin())), &Look::flat(col));
                        }
                    }
                    kit.orbit(at + Vec3::Y * 1.6, 1.1, 5, t * 0.5 + h, 0.4, Mesh::Cube, 0.22, &Look::glow([0.95, 0.92, 0.85], 0.6));
                }
                Prop::Desk => {
                    // The top floats; the legs have become a staircase of cubes.
                    g.draw(gl, Mesh::Cube, &xform_rot(at + Vec3::Y * (1.0 + 0.06 * (t + h).sin()), Vec3::new(1.8, 0.12, 1.0), k * 0.6, 0.0, (k - 0.5) * 0.1), &Look::flat(scale3(wall, 0.8)));
                    for (i, (dx, dz)) in [(-0.8, -0.4), (0.8, -0.4), (-0.8, 0.4), (0.8, 0.4)].iter().enumerate() {
                        for j in 0..3 {
                            let y = 0.15 + j as f32 * 0.28 + 0.04 * (t * 2.0 + i as f32 + j as f32).sin();
                            g.draw(gl, Mesh::Cube, &xform_rot(at + Vec3::new(*dx, y, *dz), Vec3::splat(0.16 - j as f32 * 0.02), t * 0.4 + i as f32, 0.3, 0.0), &Look::flat(dark));
                        }
                    }
                    g.draw(gl, Mesh::Knot, &xform_rot(at + Vec3::Y * 1.45, Vec3::splat(0.6), t * 0.8, 0.4, 0.0), &Look::glow(c, 1.0));
                }
                Prop::Partition => {
                    // Slats like a blind, each one turned a little more.
                    for i in 0..6 {
                        let fi = i as f32;
                        let turn = (t * 0.6 + fi * 0.5 + h).sin() * 0.6;
                        g.draw(gl, Mesh::Cube, &xform_rot(at + Vec3::Y * (0.25 + fi * 0.38), Vec3::new(2.2, 0.26, 0.1), k * 3.0, turn, 0.0), &Look::flat(mix(scale3(wall, 0.85), c, fi / 12.0)));
                    }
                }
                Prop::Tree => match style {
                    Style::Spirit | Style::Vast => {
                        // Twisting trunk with tiers of floating canopy discs.
                        g.draw(gl, Mesh::Helix, &xform_rot(at + Vec3::Y * 1.4, Vec3::new(0.9, 2.8, 0.9), h, 0.0, 0.0), &Look::flat([0.3, 0.22, 0.17]));
                        g.draw(gl, Mesh::Cylinder, &xform(at + Vec3::Y * 1.4, Vec3::new(0.35, 2.8, 0.35)), &Look::flat([0.28, 0.2, 0.16]));
                        for i in 0..3 {
                            let fi = i as f32;
                            let w = 3.0 - fi * 0.8;
                            g.draw(gl, Mesh::Sphere, &xform_rot(at + Vec3::Y * (2.9 + fi * 0.75 + 0.05 * (t + fi).sin()), Vec3::new(w, 0.45, w), fi + h, 0.0, 0.0), &Look::flat(mix(scale3(spec.floor, 0.8), c, fi * 0.15)));
                        }
                        kit.orbit(at + Vec3::Y * 3.4, 1.8, 3, t * 0.3 + h, 0.2, Mesh::Sphere, 0.15, &Look::glow([1.0, 0.85, 0.5], 1.6));
                    }
                    Style::Trippy => {
                        g.draw(gl, Mesh::Helix, &xform_rot(at + Vec3::Y * 1.5, Vec3::new(0.8, 3.0, 0.8), t * 0.6, 0.0, 0.0), &Look::glow(c, 0.6));
                        g.draw(gl, Mesh::Knot, &xform_rot(at + Vec3::Y * 3.5, Vec3::splat(2.4), t * 0.5, t * 0.3, 0.0), &Look::glow(mix(c, spec.floor, 0.4), 0.8));
                    }
                    _ => {
                        // A trunk of stacked gems and a crown of leaf-planes.
                        g.draw(gl, Mesh::Cylinder, &xform(at + Vec3::Y * 1.3, Vec3::new(0.4, 2.6, 0.4)), &Look::flat([0.28, 0.2, 0.16]));
                        for i in 0..5 {
                            let a = i as f32 / 5.0 * TAU + h;
                            let o = Vec3::new(a.cos() * 0.8, 3.0 + (i % 2) as f32 * 0.5, a.sin() * 0.8);
                            g.draw(gl, Mesh::Gem, &xform_rot(at + o, Vec3::new(1.3, 1.0, 1.3), a + t * 0.1, 0.3, 0.0), &Look::flat(mix(scale3(spec.floor, 0.8), c, 0.1 * i as f32)));
                        }
                    }
                },
                Prop::Hedge => {
                    // A sinuous row of beads.
                    for i in 0..5 {
                        let fi = i as f32 - 2.0;
                        let y = 0.6 + 0.25 * (fi * 1.3 + t * 1.2 + h).sin();
                        let r = 0.55 - fi.abs() * 0.06;
                        g.draw(gl, Mesh::Gem, &xform_rot(at + Vec3::new(fi * 0.48, y, 0.0), Vec3::splat(r * 1.6), fi + t * 0.2, 0.0, 0.0), &Look::flat(mix(scale3(wall, 0.75), c, (fi + 2.0) / 10.0)));
                    }
                }
                Prop::Machine => {
                    kit.cage(at + Vec3::Y * 1.2, 2.0, t, &Look::flat(dark), Mesh::Knot, &Look::glow(c, 1.0));
                    for (o, r, sp) in [(Vec3::new(1.0, 1.9, 0.0), 1.1f32, 1.5f32), (Vec3::new(-0.9, 0.6, 0.6), 0.8, -2.0), (Vec3::new(0.2, 2.5, -0.8), 0.6, 2.6)] {
                        g.draw(gl, Mesh::Torus, &xform_rot(at + o, Vec3::new(r, r, 0.8), k * 3.0, 0.0, t * sp), &Look::flat(scale3(wall, 0.5)));
                    }
                }
                Prop::Pipe => {
                    g.draw(gl, Mesh::Helix, &xform_rot(at + Vec3::Y * 1.3, Vec3::new(1.3, 2.6, 1.3), h, 0.0, 0.0), &Look::flat(scale3(wall, 0.6)));
                    g.draw(gl, Mesh::Cylinder, &xform_rot(at + Vec3::Y * 2.6, Vec3::new(0.3, 2.6, 0.3), h, half, 0.0), &Look::flat(scale3(wall, 0.6)));
                    g.draw(gl, Mesh::Torus, &xform_rot(at + Vec3::Y * 2.6, Vec3::new(0.7, 0.7, 0.6), h + half, 0.0, t * 1.5), &Look::glow(c, 0.7));
                }
                Prop::Bench => {
                    for i in 0..4 {
                        let fi = i as f32;
                        g.draw(gl, Mesh::Cube, &xform_rot(at + Vec3::new(0.0, 0.5 + 0.03 * (t * 2.0 + fi).sin(), -0.27 + fi * 0.18), Vec3::new(2.0, 0.08, 0.14), k * 3.0, 0.0, 0.0), &Look::flat(scale3(wall, 0.8)));
                    }
                    for dx in [-0.8f32, 0.8] {
                        g.draw(gl, Mesh::Torus, &xform_rot(at + Vec3::new(dx * (k * 3.0).cos(), 0.3, -dx * (k * 3.0).sin()), Vec3::new(0.6, 0.6, 0.4), k * 3.0 + half, 0.0, 0.0), &Look::flat(dark));
                    }
                }
                Prop::Lamp => {
                    g.draw(gl, Mesh::Helix, &xform_rot(at + Vec3::Y * 1.2, Vec3::new(0.35, 2.4, 0.35), h, 0.0, 0.0), &Look::flat(scale3(wall, 0.5)));
                    g.draw(gl, Mesh::Cylinder, &xform(at + Vec3::Y * 1.2, Vec3::new(0.08, 2.4, 0.08)), &Look::flat(scale3(wall, 0.5)));
                    kit.cage(at + Vec3::Y * 2.7, 0.9, t + h, &Look::flat(scale3(wall, 0.4)), Mesh::Gem, &Look::glow(c, 1.6));
                }
                Prop::Bookshelf => {
                    g.draw(gl, Mesh::Frame, &xform_rot(at + Vec3::Y * 1.4, Vec3::new(1.8, 2.8, 0.6), k * 0.4, 0.0, 0.0), &Look::flat(scale3(wall, 0.55)));
                    for i in 0..7 {
                        let fi = i as f32;
                        let kk = hash2(i, cell.0 as i32 + cell.1 as i32);
                        let out = if kk > 0.7 { 0.6 + 0.3 * (t + fi).sin() } else { 0.0 };
                        g.draw(gl, Mesh::Cube, &xform_rot(at + Vec3::new((kk - 0.5) * 1.2, 0.4 + (i % 4) as f32 * 0.65 + out * 0.3, out), Vec3::new(0.18, 0.5, 0.45), k * 0.4 + out * 2.0, 0.0, (kk - 0.5) * 0.5), &Look::flat(mix(wall, c, 0.2 + 0.6 * kk)));
                    }
                }
                Prop::CloudPuff => {
                    let y = 2.6 + (t * 0.4 + h).sin() * 0.3;
                    for (dx, r) in [(-0.7, 0.9), (0.0, 1.2), (0.8, 0.9)] {
                        g.draw(gl, Mesh::Sphere, &xform(at + Vec3::new(dx, y, 0.0), Vec3::new(r * 1.4, r, r)), &Look::flat([0.95, 0.95, 1.0]));
                    }
                    g.draw(gl, Mesh::Mobius, &xform_rot(at + Vec3::Y * y, Vec3::splat(3.2), t * 0.2, 0.3, 0.0), &Look::glow(c, 0.7));
                }
                Prop::Moon => {
                    let mp = at + Vec3::Y * 4.5;
                    g.draw(gl, Mesh::Sphere, &xform(mp, Vec3::splat(2.2)), &Look::glow([0.95, 0.95, 0.85], 1.0));
                    g.draw(gl, Mesh::Sphere, &xform(mp + Vec3::new(0.55, 0.3, 0.6), Vec3::splat(1.9)), &Look::flat(scale3(spec.sky_top, 0.8)));
                    kit.gimbal(mp, 1.8, t * 0.3, &Look::glow(c, 0.6), 0.12);
                }
                Prop::FloatingStairs => kit.spiral_stair(at, 1.1, 3.0, 9, t + h, wall, c),
                Prop::RingGate => {
                    let gp = at + Vec3::Y * 1.8;
                    for i in 0..4 {
                        let fi = i as f32;
                        let s = 3.2 - fi * 0.55;
                        g.draw(gl, Mesh::Torus, &xform_rot(gp, Vec3::new(s, s, 0.5 - fi * 0.08), k * 3.0, 0.0, t * (0.3 + fi * 0.25) * if i % 2 == 0 { 1.0 } else { -1.0 }), &Look::glow(mix(c, [1.0, 1.0, 1.0], fi * 0.12), 0.8));
                    }
                    g.draw(gl, Mesh::Spiky, &xform_rot(gp, Vec3::splat(0.55), t, t * 0.6, 0.0), &Look::glow(mix(c, [1.0, 1.0, 1.0], 0.5), 1.6));
                }
                Prop::Hoop => {
                    for i in 0..10 {
                        let a = i as f32 / 10.0 * TAU + t * 0.4;
                        let rr = 1.4 + 0.15 * (t * 2.0 + i as f32).sin();
                        g.draw(gl, Mesh::Octahedron, &xform_rot(at + Vec3::new(a.cos() * rr, 1.8 + a.sin() * rr, 0.0), Vec3::splat(0.3), a, 0.0, a), &Look::glow(c, 1.0));
                    }
                    g.draw(gl, Mesh::Knot, &xform_rot(at + Vec3::Y * 1.8, Vec3::splat(1.2), t * 0.6, half, 0.0), &Look::glow(mix(c, [1.0, 1.0, 1.0], 0.4), 0.9));
                }
            }
        }
        // Distant spires on the horizon for sky themes.
        if spec.sky {
            g.set_fog_cap(gl, 0.7);
            for k in 0..14 {
                let a = k as f32 * 0.45 + 0.3;
                let r = 36.0 + (k % 3) as f32 * 8.0;
                let pos = Vec3::new(p.x + a.cos() * r, -6.0, p.z + a.sin() * r);
                g.draw(gl, Mesh::Cone, &xform_rot(pos + Vec3::Y * 5.0, Vec3::new(5.0, 14.0, 5.0), 0.0, std::f32::consts::PI, 0.0), &Look::flat(scale3(spec.floor, 0.5)));
                if k % 3 == 0 {
                    g.draw(gl, Mesh::Torus, &xform_rot(pos + Vec3::Y * 9.0, Vec3::new(9.0, 9.0, 0.6), t * 0.05 + k as f32, std::f32::consts::FRAC_PI_2 + 0.2, 0.0), &Look::glow(spec.accent, 0.4));
                }
            }
            g.set_fog_cap(gl, 1.0);
        }
    }

    /// How a thing on plane `pl` shows from where you are: (drawn at all, height offset, as a ghost from the side beside you).
    fn place(&self, sim: &Sim, pl: usize) -> (bool, f32, bool) {
        let planes = &sim.dream.planes;
        if planes.is_empty() || pl == sim.plane {
            return (true, 0.0, false);
        }
        let lv = planes[pl].level;
        let cur = sim.level();
        if lv == cur {
            return (true, 0.0, true);
        }
        // From above or below you see the dream itself, not its other sides.
        if lv == 0 && pl != 0 {
            return (false, 0.0, false);
        }
        (true, (lv - cur) as f32 * crate::planes::LEVEL_H, false)
    }

    /// A thing that waits on the other side: a faint outline you can see through the veil.
    fn ghost_marker(&self, gl: &glow::Context, p: Vec3, col: [f32; 3], t: f32, m: Mesh) {
        let g = &self.gfx;
        g.set_blend(gl, true);
        let flick = 0.25 + 0.12 * (t * 3.0).sin();
        g.draw(gl, m, &xform_rot(p + Vec3::Y * 0.6, Vec3::splat(1.0), t * 0.7, 0.3, 0.0), &Look::glow(col, 0.9).alpha(flick));
        g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 0.05, Vec3::new(1.8, 1.8, 0.15), t, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(col, 0.8).alpha(flick));
        g.set_blend(gl, false);
    }

    /// The levels above and below, and the lifts between them.
    fn draw_other_levels(&self, gl: &glow::Context, sim: &Sim, t: f32) {
        let planes = &sim.dream.planes;
        if planes.is_empty() {
            return;
        }
        let g = &self.gfx;
        let kit = crate::models::Kit { g, gl };
        let cur = sim.level();
        let lh = crate::planes::LEVEL_H;
        let half = std::f32::consts::FRAC_PI_2;
        g.set_fog_cap(gl, 0.7);
        for (i, p) in planes.iter().enumerate() {
            if p.level == cur || (p.level == 0 && i != 0) {
                continue;
            }
            let off = Vec3::Y * (p.level - cur) as f32 * lh;
            let l = p.look.spec();
            let k = if p.level < 0 { 0.45 } else { 0.95 };
            g.draw_ground(gl, i, off, &Look { color: [l.floor[0] * k, l.floor[1] * k, l.floor[2] * k, 1.0], emissive: 0.06, pattern: p.look.style().pattern() * 0.6, breathe: false });
            if p.level == 1 {
                // Sky islands hang on rock roots you can see from below.
                for c in &p.lifts {
                    let (x, z) = Dream::center(*c);
                    let ip = Vec3::new(x, 0.0, z) + off;
                    g.draw(gl, Mesh::Cone, &xform_rot(ip - Vec3::Y * 4.0, Vec3::new(9.0, 7.0, 9.0), 0.4, std::f32::consts::PI, 0.0), &Look::flat(scale3(l.floor, 0.55)));
                    g.draw(gl, Mesh::Gem, &xform_rot(ip - Vec3::Y * 8.5, Vec3::new(2.0, 3.0, 2.0), t * 0.2, 0.0, 0.0), &Look::glow(l.accent, 0.7));
                }
            }
        }
        g.set_fog_cap(gl, 1.0);
        // Lifts on the plane you stand on.
        let me = &planes[sim.plane];
        let up = crate::planes::lift_to(planes, sim.plane).map_or(0, |to| (planes[to].level - me.level) as i32);
        if up == 0 {
            return;
        }
        let col = if me.level < 0 { [0.55, 1.0, 0.6] } else if up > 0 { [0.75, 0.95, 1.0] } else { [1.0, 0.85, 0.6] };
        for (k, c) in me.lifts.iter().enumerate() {
            let (x, z) = Dream::center(*c);
            let base = Vec3::new(x, 0.0, z);
            let dir = up as f32;
            g.set_fog_cap(gl, 0.3);
            g.draw(gl, Mesh::Cylinder, &xform(base + Vec3::Y * 0.05, Vec3::new(2.4, 0.1, 2.4)), &Look::glow(col, 1.3));
            g.draw(gl, Mesh::Spiky, &xform_rot(base + Vec3::Y * (1.2 + 0.2 * (t * 2.0).sin()), Vec3::splat(0.6), t, 0.0, 0.0), &Look::glow(col, 1.5));
            if me.level < 0 {
                // Roots: spiral up out of the dark.
                for s in 0..2 {
                    g.draw(gl, Mesh::Helix, &xform_rot(base + Vec3::Y * lh * 0.5, Vec3::new(1.6 + s as f32 * 0.5, lh, 1.6 + s as f32 * 0.5), s as f32 * 2.0 + t * 0.1, 0.0, 0.0), &Look::flat([0.3, 0.24, 0.16]));
                }
            }
            g.set_blend(gl, true);
            g.draw(gl, Mesh::Cylinder, &xform(base + Vec3::Y * dir * lh * 0.5, Vec3::new(1.2, lh, 1.2)), &Look::glow(col, 1.0).alpha(0.22));
            g.set_blend(gl, false);
            // Rings riding the draft.
            for r in 0..4 {
                let f = ((t * 0.35 + r as f32 * 0.25 + k as f32 * 0.13) % 1.0) * dir;
                let f = if dir < 0.0 { 1.0 + f } else { f };
                let y = if dir > 0.0 { f * lh } else { -(1.0 - f) * lh };
                g.draw(gl, Mesh::Torus, &xform_rot(base + Vec3::Y * y, Vec3::new(2.0, 2.0, 0.25), t, half, 0.0), &Look::glow(col, 1.2));
            }
            kit.orbit(base + Vec3::Y * 1.2, 1.3, 4, t * 1.5, 0.2, Mesh::Gem, 0.18, &Look::glow(col, 1.4));
            g.set_fog_cap(gl, 1.0);
        }
    }

    /// Characters, wildlife and the lost keepsake.
    fn draw_beings(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32, far: f32) {
        use crate::beings::{CritterKind, NpcKind};
        let g = &self.gfx;
        let kit = crate::models::Kit { g, gl };
        let me = sim.p.pos;
        let half = std::f32::consts::FRAC_PI_2;
        let plane = sim.plane as u8;
        for (i, n) in sim.npcs.iter().enumerate() {
            if n.plane != plane || (n.pos - me).length() > far + 10.0 {
                continue;
            }
            let p = n.pos;
            let f = n.face;
            let fwd = Vec3::new(f.sin(), 0.0, f.cos());
            let side = Vec3::new(fwd.z, 0.0, -fwd.x);
            let breathe = 1.0 + 0.03 * (t * 1.6 + i as f32).sin();
            let robe = mix(scale3(spec.wall, 0.5), [0.2, 0.18, 0.25], 0.5);
            g.set_fog_cap(gl, 0.5);
            match n.kind {
                NpcKind::Keeper => {
                    // Tall, robed, a lantern of rings held out before it.
                    g.draw(gl, Mesh::Cone, &xform_rot(p + Vec3::Y * 1.5, Vec3::new(1.4, 3.0 * breathe, 1.4), f, 0.0, 0.0), &Look::flat(robe));
                    g.draw(gl, Mesh::Gem, &xform_rot(p + Vec3::Y * 3.25, Vec3::new(0.7, 0.9, 0.7), f, 0.0, 0.0), &Look::flat([0.85, 0.82, 0.75]));
                    g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 3.9, Vec3::new(1.0, 1.0, 0.25), t * 0.4, half, 0.0), &Look::glow([1.0, 0.9, 0.6], 1.4));
                    kit.limb(Mesh::Cylinder, p + Vec3::Y * 2.3 + side * 0.4, p + Vec3::Y * 2.0 + fwd * 1.1 + side * 0.5, 0.08, &Look::flat(robe));
                    kit.orrery(p + Vec3::Y * 1.6 + fwd * 1.2 + side * 0.5, 0.35, t, [1.0, 0.85, 0.5], [1.0, 0.95, 0.8], 1.2);
                    kit.limb(Mesh::Cylinder, p + Vec3::Y * 3.6 - side * 0.6, p - side * 0.7, 0.06, &Look::flat([0.4, 0.3, 0.2]));
                }
                NpcKind::Cartographer => {
                    g.draw(gl, Mesh::Cone, &xform_rot(p + Vec3::Y * 1.1, Vec3::new(1.2, 2.2 * breathe, 1.2), f, 0.0, 0.0), &Look::flat(mix(robe, [0.35, 0.28, 0.18], 0.6)));
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 2.45, Vec3::splat(0.6)), &Look::flat([0.85, 0.8, 0.7]));
                    // A wide hat and a magnifying ring for an eye.
                    g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 2.8, Vec3::new(1.6, 0.08, 1.6)), &Look::flat([0.3, 0.22, 0.15]));
                    g.draw(gl, Mesh::Cone, &xform(p + Vec3::Y * 3.15, Vec3::new(0.7, 0.7, 0.7)), &Look::flat([0.3, 0.22, 0.15]));
                    g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 2.5 + fwd * 0.3, Vec3::new(0.45, 0.45, 0.3), f, 0.0, 0.0), &Look::glow([0.9, 0.95, 1.0], 1.0));
                    // Maps orbiting like moths.
                    for k in 0..5 {
                        let a = k as f32 / 5.0 * std::f32::consts::TAU + t * 0.5;
                        let o = Vec3::new(a.cos() * 1.5, 1.6 + 0.4 * (t * 1.3 + k as f32).sin(), a.sin() * 1.5);
                        g.draw(gl, Mesh::Cube, &xform_rot(p + o, Vec3::new(0.55, 0.02, 0.4), -a, 0.3 * (t + k as f32).sin(), 0.2), &Look::glow([0.95, 0.9, 0.75], 0.4));
                    }
                }
                NpcKind::LostOne => {
                    // Small, hunched, see-through; one hand reaching.
                    g.set_blend(gl, true);
                    let sob = 0.04 * (t * 7.0).sin().abs();
                    g.draw(gl, Mesh::Sphere, &xform_rot(p + Vec3::Y * 0.7, Vec3::new(0.9, 1.3 + sob, 0.8), f, 0.25, 0.0), &Look::glow([0.75, 0.85, 1.0], 0.6).alpha(0.55));
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 1.45 + fwd * 0.2, Vec3::splat(0.6)), &Look::glow([0.8, 0.9, 1.0], 0.7).alpha(0.6));
                    g.set_blend(gl, false);
                    for s in [-1.0f32, 1.0] {
                        g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 1.5 + fwd * 0.48 + side * 0.13 * s, Vec3::splat(0.08)), &Look::flat([0.05, 0.05, 0.1]));
                    }
                    let tear = (t * 1.5 + i as f32) % 1.0;
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * (1.4 - tear * 1.2) + fwd * 0.5, Vec3::splat(0.07)), &Look::glow([0.6, 0.9, 1.0], 1.5));
                    kit.limb(Mesh::Cylinder, p + Vec3::Y * 1.0 + side * 0.3, p + Vec3::Y * 1.2 + fwd * 0.9 + side * 0.4, 0.06, &Look::glow([0.75, 0.85, 1.0], 0.5));
                }
                NpcKind::Sleeper => {
                    // Lying on the air, a blanket of rings, letters rising.
                    let bob = 0.15 * (t * 0.8).sin();
                    let body = p + Vec3::Y * (1.2 + bob);
                    g.draw(gl, Mesh::Sphere, &xform_rot(body, Vec3::new(0.8, 0.6, 2.2), f, 0.0, 0.0), &Look::flat(mix(spec.accent, [0.9, 0.85, 0.95], 0.6)));
                    g.draw(gl, Mesh::Sphere, &xform(body + fwd * 1.2 + Vec3::Y * 0.2, Vec3::splat(0.5)), &Look::flat([0.88, 0.8, 0.72]));
                    for k in 0..3 {
                        g.draw(gl, Mesh::Torus, &xform_rot(body - fwd * (0.5 * k as f32 - 0.4), Vec3::new(1.4, 1.1, 0.3), f, 0.0, 0.0), &Look::glow(spec.accent, 0.5));
                    }
                    for k in 0..3 {
                        let z = (t * 0.5 + k as f32 / 3.0) % 1.0;
                        g.draw(gl, Mesh::Octahedron, &xform_rot(body + fwd * 1.2 + Vec3::Y * (0.8 + z * 2.0) + side * z * 0.6, Vec3::splat(0.2 + z * 0.15), t, 0.0, 0.0), &Look::glow([0.9, 0.9, 1.0], 1.0 - z * 0.7));
                    }
                }
                NpcKind::Ferryman => {
                    // Hooded, very tall, with a long pole and a ribbon of the other side.
                    g.draw(gl, Mesh::Cone, &xform_rot(p + Vec3::Y * 1.8, Vec3::new(1.2, 3.6, 1.2), f, 0.0, 0.0), &Look::flat([0.12, 0.1, 0.16]));
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 3.4 + fwd * 0.1, Vec3::new(0.7, 0.8, 0.7)), &Look::flat([0.08, 0.06, 0.1]));
                    for s in [-1.0f32, 1.0] {
                        g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 3.45 + fwd * 0.42 + side * 0.15 * s, Vec3::splat(0.07)), &Look::glow([0.6, 1.0, 0.9], 2.0));
                    }
                    kit.limb(Mesh::Cylinder, p + side * 0.8 - Vec3::Y * 0.2, p + side * 0.9 + Vec3::Y * 4.6, 0.06, &Look::flat([0.35, 0.28, 0.2]));
                    g.draw(gl, Mesh::Mobius, &xform_rot(p + side * 0.9 + Vec3::Y * 4.8, Vec3::splat(1.0), t * 0.8, 0.4, 0.0), &Look::glow([0.6, 1.0, 0.9], 1.2));
                }
            }
            // A sign that they have something to say.
            let talkable = n.stage != 2 || n.kind == NpcKind::LostOne && n.stage == 1;
            let top = p + Vec3::Y * if n.kind == NpcKind::Sleeper { 3.2 } else if n.kind == NpcKind::LostOne { 2.4 } else { 4.6 };
            if talkable && sim.talk.as_ref().map_or(true, |tk| tk.npc != i) {
                let c = if n.kind == NpcKind::LostOne && n.stage == 1 && sim.keepsake_taken { [1.0, 0.85, 0.3] } else { [1.0, 1.0, 1.0] };
                for k in 0..3 {
                    g.draw(gl, Mesh::Sphere, &xform(top + Vec3::new((k as f32 - 1.0) * 0.32, 0.1 * (t * 4.0 + k as f32).sin(), 0.0), Vec3::splat(0.17)), &Look::glow(c, 1.4));
                }
            }
            g.set_fog_cap(gl, 1.0);
        }
        // The keepsake: a small bright thing on a pillow of light.
        if let Some((k, pl)) = sim.dream.keepsake {
            if !sim.keepsake_taken {
                let (show, dy, ghost) = self.place(sim, pl as usize);
                let (x, z) = Dream::center(k);
                let p = Vec3::new(x, dy, z);
                if show && ghost {
                    self.ghost_marker(gl, p, [0.7, 0.9, 1.0], t, Mesh::Gem);
                } else if show {
                    g.set_fog_cap(gl, 0.4);
                    g.draw(gl, Mesh::Gem, &xform_rot(p + Vec3::Y * (1.0 + 0.15 * (t * 2.0).sin()), Vec3::new(0.5, 0.7, 0.5), t, 0.0, 0.0), &Look::glow([0.75, 0.9, 1.0], 1.8));
                    kit.orbit(p + Vec3::Y * 1.0, 0.8, 4, t * 2.0, 0.4, Mesh::Sphere, 0.08, &Look::glow([1.0, 1.0, 1.0], 2.0));
                    g.set_blend(gl, true);
                    g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 8.0, Vec3::new(0.1, 16.0, 0.1)), &Look::glow([0.75, 0.9, 1.0], 1.2).alpha(0.3));
                    g.set_blend(gl, false);
                    g.set_fog_cap(gl, 1.0);
                }
            }
        }
        // Wildlife.
        for (i, c) in sim.critters.iter().enumerate() {
            if c.plane != plane || (c.pos - me).length() > far {
                continue;
            }
            let p = c.pos;
            let f = c.face;
            let fwd = Vec3::new(f.sin(), 0.0, f.cos());
            let side = Vec3::new(fwd.z, 0.0, -fwd.x);
            let ph = c.phase;
            let warm = if c.friend { 0.4 } else { 0.0 };
            match c.kind {
                CritterKind::Wisp => {
                    let at = p + Vec3::Y * (1.3 + 0.3 * (ph * 2.0).sin());
                    let col = mix(spec.accent, [1.0, 1.0, 0.9], 0.4 + warm);
                    g.draw(gl, Mesh::Gem, &xform_rot(at, Vec3::splat(0.35), ph * 2.0, ph, 0.0), &Look::glow(col, 1.8));
                    for k in 1..4 {
                        let back = at - fwd * 0.3 * k as f32 + Vec3::Y * 0.1 * (ph * 3.0 - k as f32).sin();
                        g.draw(gl, Mesh::Sphere, &xform(back, Vec3::splat(0.16 / k as f32 + 0.04)), &Look::glow(col, 1.4));
                    }
                }
                CritterKind::Hopper => {
                    let hop = if c.moving { (ph * 9.0).sin().abs() * 0.6 } else { (ph * 2.0).sin().abs() * 0.05 };
                    let sq = if c.moving { 1.0 + 0.15 * (ph * 18.0).cos() } else { 1.0 };
                    let at = p + Vec3::Y * (0.4 + hop);
                    let col = mix(spec.accent, [1.0, 0.95, 0.9], 0.5);
                    g.draw(gl, Mesh::Sphere, &xform_rot(at, Vec3::new(0.75, 0.7 / sq, 0.8) * sq, f, 0.0, 0.0), &Look::glow(col, 0.3 + warm));
                    for s in [-1.0f32, 1.0] {
                        g.draw(gl, Mesh::Cone, &xform_rot(at + Vec3::Y * 0.45 + side * 0.18 * s, Vec3::new(0.14, 0.6, 0.14), f, -0.3, 0.3 * s), &Look::flat(col));
                        g.draw(gl, Mesh::Sphere, &xform(at + fwd * 0.33 + side * 0.13 * s + Vec3::Y * 0.1, Vec3::splat(0.06)), &Look::flat([0.05, 0.05, 0.08]));
                    }
                }
                CritterKind::Grazer => {
                    // Long-legged and slow, a neck like a question mark, a gem for a head.
                    let col = mix(scale3(spec.wall, 0.8), [0.85, 0.8, 0.7], 0.3);
                    let body = p + Vec3::Y * 2.2;
                    g.draw(gl, Mesh::Sphere, &xform_rot(body, Vec3::new(1.2, 0.9, 2.0), f, 0.0, 0.0), &Look::flat(col));
                    for (k, (fx, sx)) in [(0.6f32, -1.0f32), (0.6, 1.0), (-0.6, -1.0), (-0.6, 1.0)].iter().enumerate() {
                        let swing = if c.moving { 0.35 * (ph * 3.0 + k as f32 * std::f32::consts::PI * 0.5).sin() } else { 0.0 };
                        let hip = body + fwd * *fx + side * 0.4 * sx - Vec3::Y * 0.3;
                        let foot = p + fwd * (*fx + swing) + side * 0.5 * sx;
                        kit.limb(Mesh::Cylinder, hip, foot, 0.08, &Look::flat(scale3(col, 0.7)));
                    }
                    let neck0 = body + fwd * 0.8 + Vec3::Y * 0.3;
                    let head = body + fwd * 1.6 + Vec3::Y * (1.5 + 0.1 * (ph * 0.7).sin());
                    kit.limb(Mesh::Cylinder, neck0, head, 0.12, &Look::flat(col));
                    g.draw(gl, Mesh::Gem, &xform_rot(head + fwd * 0.2, Vec3::new(0.45, 0.4, 0.7), f, 0.3, 0.0), &Look::glow(spec.accent, 0.5 + warm));
                    g.draw(gl, Mesh::Torus, &xform_rot(body + Vec3::Y * 0.9, Vec3::new(1.1, 1.1, 0.2), ph * 0.5, half, 0.0), &Look::glow(spec.accent, 0.6));
                }
                CritterKind::Flutter => {
                    // Three paper wings circling a point.
                    let at = p + Vec3::Y * (1.6 + 0.4 * (ph * 1.3).sin());
                    for k in 0..3 {
                        let a = ph * 3.0 + k as f32 * 2.09;
                        let o = Vec3::new(a.cos() * 0.6, 0.2 * (a * 2.0).sin(), a.sin() * 0.6);
                        let flap = (ph * 22.0 + k as f32).sin() * 0.7;
                        for s in [-1.0f32, 1.0] {
                            g.draw(gl, Mesh::Cube, &xform_rot(at + o, Vec3::new(0.32, 0.02, 0.22), -a, 0.0, flap * s), &Look::glow([0.95, 0.93, 0.88], 0.3 + warm));
                        }
                    }
                }
                CritterKind::Crawler => {
                    let col = mix(spec.accent, spec.floor, 0.4);
                    let stretch = if c.moving { 1.0 + 0.15 * (ph * 4.0).sin() } else { 1.0 };
                    g.draw(gl, Mesh::Sphere, &xform_rot(p + Vec3::Y * 0.2, Vec3::new(0.45, 0.3, 1.2 * stretch), f, 0.0, 0.0), &Look::flat(scale3(col, 0.8)));
                    g.draw(gl, Mesh::Helix, &xform_rot(p + Vec3::Y * 0.75 - fwd * 0.1, Vec3::new(0.9, 0.8, 0.9), f + ph * 0.2, half, 0.0), &Look::glow(col, 0.5 + warm));
                    g.draw(gl, Mesh::Gem, &xform_rot(p + Vec3::Y * 0.75 - fwd * 0.1, Vec3::splat(0.45), f, 0.0, 0.0), &Look::flat(scale3(col, 0.6)));
                    for s in [-1.0f32, 1.0] {
                        kit.limb(Mesh::Cylinder, p + Vec3::Y * 0.3 + fwd * 0.5, p + Vec3::Y * 0.8 + fwd * 0.75 + side * 0.15 * s, 0.03, &Look::flat(scale3(col, 0.8)));
                        g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 0.82 + fwd * 0.77 + side * 0.15 * s, Vec3::splat(0.07)), &Look::glow([1.0, 1.0, 0.9], 1.4));
                    }
                }
            }
            if c.friend {
                g.draw(gl, Mesh::Octahedron, &xform_rot(p + Vec3::Y * (2.6 + if c.kind == CritterKind::Grazer { 2.0 } else { 0.0 }), Vec3::splat(0.14), t * 2.0 + i as f32, 0.0, 0.0), &Look::glow([1.0, 0.8, 0.9], 1.4));
            }
        }
    }

    /// The giants: huge, slow shapes on the horizon. They never come closer.
    fn draw_colossi(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32) {
        let g = &self.gfx;
        let kit = crate::models::Kit { g, gl };
        let d = &sim.dream;
        let style = sim.look().style();
        let mut r = crate::rng::Rng::new(d.seed ^ 0xC0105);
        let n = if d.nightmare { 1 } else { match d.size { Size::Small => 1, Size::Medium => 2, _ => 3 } };
        // They live in the deep beyond the islands, ahead of where you look,
        // drifting slowly across from one side of the world to the other.
        let world_mid = Vec3::new(0.5 * CELL * d.grid.w as f32, 0.0, 0.5 * CELL * d.grid.h as f32);
        let lv = sim.level() as f32 * crate::planes::LEVEL_H;
        let dark = scale3(mix(spec.fog, [0.0, 0.0, 0.0], 0.6), 0.6);
        let eye = if d.nightmare { [1.0, 0.25, 0.2] } else { mix(spec.accent, [1.0, 0.95, 0.8], 0.5) };
        let half = std::f32::consts::FRAC_PI_2;
        let pick: &[u8] = if d.nightmare {
            &[1]
        } else if spec.sky {
            &[0, 4, 2]
        } else {
            match style {
                Style::Vast => &[1, 2, 0],
                Style::Uncanny => &[2, 3, 1],
                Style::Spirit => &[0, 1, 4],
                Style::Playful => &[4, 3, 0],
                Style::Trippy => &[3, 4, 2],
            }
        };
        g.set_fog_cap(gl, 0.62);
        for i in 0..n {
            let kind = pick[(i + r.below(2)) % pick.len()];
            let a0 = r.f() * std::f32::consts::TAU;
            let dir = if r.chance(0.5) { 1.0 } else { -1.0 };
            let depth = 120.0 + i as f32 * 22.0 + r.range(0.0, 14.0);
            let speed = r.range(0.9, 1.6);
            // Fixed in the world, circling the dream far out past its edge, so turning the
            // camera or walking shows them from new sides instead of dragging them along.
            let ring = depth + 0.5 * CELL * d.grid.w.max(d.grid.h) as f32;
            let th = a0 + dir * t * speed / ring;
            let out = Vec3::new(th.cos(), 0.0, th.sin());
            let at = world_mid + out * ring - Vec3::Y * lv;
            let tan = Vec3::new(-th.sin(), 0.0, th.cos()) * dir;
            let yaw = tan.x.atan2(tan.z);
            let s = r.range(0.9, 1.3);
            match kind {
                0 => {
                    // The leviathan: a whale-serpent swimming through the air.
                    let y0 = r.range(3.0, 9.0);
                    let segs = 24;
                    let mut prev = None;
                    for k in 0..segs {
                        let kf = k as f32;
                        let pk = at - tan * kf * 3.1 * s + out * 3.0 * (t * 0.2 - kf * 0.24).sin() + Vec3::Y * (y0 + 3.5 * (t * 0.25 - kf * 0.27).sin());
                        let girth = s * (5.5 - kf * 0.2).max(1.0) * if k == 0 { 0.85 } else { 1.0 };
                        g.draw(gl, Mesh::Sphere, &xform_rot(pk, Vec3::new(girth, girth * 0.8, girth * 1.6), yaw, 0.0, 0.0), &Look::flat(dark));
                        // A pale belly, a ridge of spines, and lights along its flanks.
                        g.draw(gl, Mesh::Sphere, &xform_rot(pk - Vec3::Y * girth * 0.35, Vec3::new(girth * 0.8, girth * 0.45, girth * 1.4), yaw, 0.0, 0.0), &Look::flat(scale3(dark, 1.6)));
                        if k % 2 == 0 && k > 1 {
                            kit.limb(Mesh::Cone, pk + Vec3::Y * girth * 0.6, pk + Vec3::Y * girth * (1.5 + 0.3 * (kf * 0.9).sin()) - tan * girth * 0.6, girth * 0.22, &Look::flat(scale3(dark, 0.8)));
                        }
                        for sd in [-1.0f32, 1.0] {
                            if k % 2 == 1 {
                                g.draw(gl, Mesh::Sphere, &xform(pk + out * sd * girth * 0.95, Vec3::splat(girth * 0.12)), &Look::glow(eye, 0.9 + 0.6 * (t * 1.3 - kf * 0.5).sin().max(0.0)));
                            }
                        }
                        if k % 3 == 1 {
                            g.draw(gl, Mesh::Torus, &xform_rot(pk, Vec3::new(girth * 1.9, girth * 1.6, 0.4), yaw, 0.0, 0.0), &Look::glow(scale3(eye, 0.5), 0.35));
                        }
                        if k == 3 {
                            for sd in [-1.0f32, 1.0] {
                                let fin = pk + out * sd * girth * 1.6 - Vec3::Y * girth * 0.3;
                                g.draw(gl, Mesh::Gem, &xform_rot(fin, Vec3::new(girth * 2.2, girth * 0.15, girth * 1.4), yaw, 0.0, sd * (0.4 + 0.25 * (t * 0.5).sin())), &Look::flat(dark));
                            }
                        }
                        if k == segs - 1 {
                            g.draw(gl, Mesh::Gem, &xform_rot(pk, Vec3::new(s * 8.0, s * 0.4, s * 3.0), yaw, 0.0, 0.35 * (t * 0.3).sin()), &Look::flat(dark));
                        }
                        if k == 0 {
                            for sd in [-1.0f32, 1.0] {
                                g.draw(gl, Mesh::Sphere, &xform(pk + tan * girth * 1.2 + out * sd * girth * 0.6 + Vec3::Y * girth * 0.2, Vec3::splat(s * 0.6)), &Look::glow(eye, 2.0));
                            }
                            // A slow jaw, opening and closing, and whiskers trailing back.
                            let gape = 0.15 + 0.15 * (t * 0.35).sin().max(0.0);
                            g.draw(gl, Mesh::Gem, &xform_rot(pk + tan * girth * 0.9 - Vec3::Y * girth * 0.45, Vec3::new(girth * 0.9, girth * 0.25, girth * 1.3), yaw, gape, 0.0), &Look::flat(scale3(dark, 1.2)));
                            for sd in [-1.0f32, 1.0] {
                                let root = pk + tan * girth * 1.3 + out * sd * girth * 0.5;
                                kit.limb(Mesh::Cylinder, root, root - tan * girth * 3.0 + out * sd * girth * 1.5 - Vec3::Y * girth * (1.0 + 0.4 * (t * 0.5 + sd).sin()), girth * 0.06, &Look::glow(scale3(eye, 0.6), 0.5));
                            }
                        }
                        let _ = prev.replace(pk);
                    }
                }
                1 => {
                    // The behemoth: a mountain that walks, ruins on its back, legs into the abyss.
                    let body = at + Vec3::Y * (-4.0 + 0.6 * (t * 0.3).sin());
                    g.draw(gl, Mesh::Sphere, &xform_rot(body, Vec3::new(18.0, 11.0, 32.0) * s, yaw, 0.0, 0.0), &Look::flat(dark));
                    for k in 0..4 {
                        let kf = k as f32;
                        let fx = if k < 2 { 10.0 } else { -10.0 } * s;
                        let sx = if k % 2 == 0 { 1.0 } else { -1.0 };
                        let swing = 4.0 * (t * 0.22 + kf * 1.6).sin() * s;
                        let hip = body + tan * fx + out * sx * 7.0 * s - Vec3::Y * 3.0;
                        let foot = at + tan * (fx + swing) + out * sx * 10.0 * s - Vec3::Y * 70.0;
                        let knee = hip.lerp(foot, 0.35) + out * sx * 3.0 * s + tan * 2.0 * s;
                        kit.limb(Mesh::Cylinder, hip, knee, 3.2 * s, &Look::flat(scale3(dark, 0.9)));
                        kit.limb(Mesh::Cylinder, knee, foot, 2.6 * s, &Look::flat(scale3(dark, 0.9)));
                        g.draw(gl, Mesh::Sphere, &xform(knee, Vec3::splat(4.2 * s)), &Look::flat(scale3(dark, 1.1)));
                        // Plates of rock down each leg, lit by glowing seams.
                        for q in 1..4 {
                            let at_q = knee.lerp(foot, q as f32 * 0.12);
                            g.draw(gl, Mesh::Torus, &xform_rot(at_q, Vec3::new(3.4, 3.4, 0.7) * s, yaw, half, 0.0), &Look::glow(scale3(eye, 0.35), 0.3));
                        }
                    }
                    // A ridge of broken spires down its spine.
                    for k in 0..9 {
                        let kf = k as f32;
                        let o = body + tan * (kf * 3.6 - 16.0) * s + Vec3::Y * (9.5 - (kf - 4.0).abs() * 0.6) * s;
                        kit.limb(Mesh::Cone, o, o + Vec3::Y * (3.0 + (kf * 1.3).sin().abs() * 3.0) * s - tan * 1.5 * s, 1.1 * s, &Look::flat(scale3(dark, 0.8)));
                    }
                    let head = body + tan * 18.0 * s - Vec3::Y * 3.0;
                    // Tusks curling forward.
                    for sd in [-1.0f32, 1.0] {
                        let r0 = head + tan * 5.0 * s + out * sd * 2.5 * s - Vec3::Y * 2.0 * s;
                        kit.limb(Mesh::Cone, r0, r0 + tan * 7.0 * s + out * sd * 2.0 * s + Vec3::Y * 3.0 * s, 0.9 * s, &Look::flat(scale3(dark, 2.2)));
                    }
                    g.draw(gl, Mesh::Sphere, &xform_rot(head, Vec3::new(7.0, 6.0, 8.0) * s, yaw, 0.0, 0.0), &Look::flat(dark));
                    for sd in [-1.0f32, 1.0] {
                        kit.limb(Mesh::Cone, head + out * sd * 4.0 * s + Vec3::Y * 2.0 * s, head + out * sd * 9.0 * s + Vec3::Y * 9.0 * s - tan * 3.0 * s, 1.2 * s, &Look::flat(scale3(dark, 1.2)));
                        g.draw(gl, Mesh::Sphere, &xform(head + tan * 3.8 * s + out * sd * 2.4 * s + Vec3::Y * 1.0 * s, Vec3::splat(0.9 * s)), &Look::glow(eye, 2.2));
                    }
                    // A small dead town riding its back.
                    for k in 0..6 {
                        let kf = k as f32;
                        let o = tan * (kf * 4.5 - 12.0) * s + out * ((kf * 1.7).sin() * 4.0) * s + Vec3::Y * 10.0 * s;
                        g.draw(gl, Mesh::Cone, &xform_rot(body + o, Vec3::new(2.0, 6.0 + (kf * 2.3).sin().abs() * 6.0, 2.0) * s, yaw + kf, 0.0, 0.0), &Look::flat(scale3(dark, 1.3)));
                        if k % 2 == 0 {
                            g.draw(gl, Mesh::Sphere, &xform(body + o + Vec3::Y * 2.0 * s, Vec3::splat(0.45 * s)), &Look::glow([1.0, 0.75, 0.4], 1.4));
                        }
                    }
                }
                2 => {
                    // The strider: a small body on legs far too long, stepping over the void.
                    let body = at + Vec3::Y * (12.0 + 1.5 * (t * 0.4).sin());
                    g.draw(gl, Mesh::Gem, &xform_rot(body, Vec3::new(6.0, 4.0, 6.0) * s, t * 0.05, 0.0, 0.0), &Look::flat(dark));
                    for k in 0..4 {
                        let la = k as f32 * half + t * 0.05;
                        let step = 6.0 * (t * 0.3 + k as f32 * 1.57).sin();
                        let knee = body + Vec3::new(la.cos(), 0.0, la.sin()) * 16.0 * s + Vec3::Y * 10.0 * s;
                        let foot = at + Vec3::new(la.cos(), 0.0, la.sin()) * 22.0 * s + tan * step - Vec3::Y * 60.0;
                        kit.limb(Mesh::Cylinder, body, knee, 0.5 * s, &Look::flat(dark));
                        kit.limb(Mesh::Cylinder, knee, foot, 0.4 * s, &Look::flat(dark));
                        g.draw(gl, Mesh::Sphere, &xform(knee, Vec3::splat(1.3 * s)), &Look::flat(scale3(dark, 1.3)));
                        g.draw(gl, Mesh::Sphere, &xform(knee + Vec3::Y * 0.9 * s, Vec3::splat(0.35 * s)), &Look::glow(eye, 1.2));
                        // Silk threads hanging from each knee, swaying.
                        let sway = out * (t * 0.5 + la).sin() * 1.5 * s;
                        kit.limb(Mesh::Cylinder, knee, knee - Vec3::Y * 14.0 * s + sway, 0.06 * s, &Look::glow(scale3(eye, 0.4), 0.3));
                    }
                    // A cluster of eyes hanging underneath.
                    for k in 0..7 {
                        let o = Vec3::new((k as f32 * 2.4).cos(), -(k as f32 * 0.7) - 2.0, (k as f32 * 2.4).sin()) * 1.6 * s;
                        g.draw(gl, Mesh::Sphere, &xform(body + o, Vec3::splat((0.5 + 0.2 * (k % 3) as f32) * s)), &Look::glow(eye, 1.6 + (t * 0.7 + k as f32).sin() * 0.5));
                    }
                }
                3 => {
                    // The coil: a serpent so long that only its arches break through the mist.
                    for hump in 0..3 {
                        let hf = hump as f32;
                        for k in 0..12 {
                            let th = k as f32 / 11.0 * std::f32::consts::PI;
                            let along = hf * 36.0 * s + th / std::f32::consts::PI * 26.0 * s;
                            let pk = at - tan * along + Vec3::Y * (-24.0 + th.sin() * 32.0 * s);
                            let girth = 3.2 * s * (1.0 - hf * 0.18);
                            g.draw(gl, Mesh::Sphere, &xform(pk, Vec3::splat(girth * 2.0)), &Look::flat(dark));
                            if k % 3 == 0 {
                                g.draw(gl, Mesh::Torus, &xform_rot(pk, Vec3::new(girth * 2.1, girth * 2.1, girth * 0.25), yaw, 0.0, 0.0), &Look::glow(scale3(eye, 0.45), 0.35));
                            }
                            if k % 2 == 0 {
                                kit.limb(Mesh::Cone, pk + Vec3::Y * girth * 0.8, pk + Vec3::Y * girth * 2.4 + out * girth * 0.4, girth * 0.35, &Look::flat(scale3(dark, 1.3)));
                            }
                        }
                    }
                    let head = at + tan * 6.0 + Vec3::Y * (2.0 + 2.0 * (t * 0.3).sin());
                    g.draw(gl, Mesh::Gem, &xform_rot(head, Vec3::new(5.0, 4.0, 8.0) * s, yaw, 0.2, 0.0), &Look::flat(dark));
                    // A frill fanned out behind the head.
                    for k in 0..7 {
                        let fa = (k as f32 / 6.0 - 0.5) * 2.4;
                        let tip = head - tan * 2.0 * s + (out * fa.sin() + Vec3::Y * fa.cos()) * (7.0 + 0.6 * (t * 0.8 + k as f32).sin()) * s;
                        kit.limb(Mesh::Cone, head - tan * 1.5 * s, tip, 0.7 * s, &Look::glow(mix(dark, eye, 0.3), 0.35));
                    }
                    for sd in [-1.0f32, 1.0] {
                        g.draw(gl, Mesh::Sphere, &xform(head + tan * 3.0 * s + out * sd * 2.0 * s + Vec3::Y * 1.0 * s, Vec3::splat(0.8 * s)), &Look::glow(eye, 2.0));
                    }
                }
                _ => {
                    // The drifting titan: a jellyfish the size of a district.
                    let pulse = 1.0 + 0.06 * (t * 0.6 + a0).sin();
                    let bell = at + Vec3::Y * (9.0 + 2.0 * (t * 0.2).sin());
                    g.set_blend(gl, true);
                    g.draw(gl, Mesh::Sphere, &xform(bell, Vec3::new(22.0 * pulse, 11.0, 22.0 * pulse) * s), &Look::glow(mix(dark, eye, 0.25), 0.25).alpha(0.75));
                    g.set_blend(gl, false);
                    g.draw(gl, Mesh::Torus, &xform_rot(bell - Vec3::Y * 4.0 * s, Vec3::new(22.0 * pulse, 22.0 * pulse, 2.0) * s, t * 0.05, half, 0.0), &Look::glow(scale3(eye, 0.6), 0.6));
                    kit.cluster(bell - Vec3::Y * 2.0 * s, 5.0 * s, 5, a0, t, eye, 0.9);
                    // Organs drifting inside the bell.
                    for k in 0..4 {
                        let ka = a0 + k as f32 * 1.57 + t * 0.1;
                        g.draw(gl, Mesh::Sphere, &xform(bell + Vec3::new(ka.cos() * 6.0, 1.0 + (t * 0.4 + k as f32).sin(), ka.sin() * 6.0) * s, Vec3::splat(2.2 * s)), &Look::glow(eye, 0.6 + 0.4 * (t + k as f32).sin().max(0.0)));
                    }
                    // A skirt of thin glowing threads with lights at their ends.
                    for k in 0..16 {
                        let ta = k as f32 / 16.0 * std::f32::consts::TAU + 0.2;
                        let top = bell + Vec3::new(ta.cos(), 0.0, ta.sin()) * 19.0 * s * pulse - Vec3::Y * 4.0 * s;
                        let end = top - Vec3::Y * (28.0 + 6.0 * (t * 0.3 + k as f32).sin()) * s + Vec3::new(ta.cos(), 0.0, ta.sin()) * 3.0 * s;
                        kit.limb(Mesh::Cylinder, top, end, 0.18 * s, &Look::glow(scale3(eye, 0.5), 0.4));
                        g.draw(gl, Mesh::Sphere, &xform(end, Vec3::splat(0.6 * s)), &Look::glow(eye, 1.5));
                    }
                    for k in 0..8 {
                        let ta = k as f32 / 8.0 * std::f32::consts::TAU;
                        let top = bell + Vec3::new(ta.cos(), 0.0, ta.sin()) * 8.0 * s - Vec3::Y * 4.0 * s;
                        g.draw(gl, Mesh::Helix, &xform_rot(top - Vec3::Y * 22.0 * s, Vec3::new(3.0 * s, 44.0 * s, 3.0 * s), t * 0.2 + k as f32, 0.08 * (t * 0.4 + k as f32).sin(), 0.0), &Look::flat(mix(dark, eye, 0.2)));
                    }
                }
            }
        }
        g.set_fog_cap(gl, 1.0);
    }

    fn draw_objects(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32, dream_t: f32, far: f32) {
        let g = &self.gfx;
        let ground = sim.level() == 0;
        // Shard: seen through the dark from afar.
        if !ground {
        } else if !sim.shard_taken && !sim.dream.nightmare && sim.shard_sealed() {
            // The sealed shard: dim, caged in turning rings.
            let p = sim.shard_pos + Vec3::Y * (1.2 + 0.15 * (t * 2.0).sin());
            g.set_fog_cap(gl, 0.35);
            g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::new(0.55, 0.9, 0.55), t * 0.5, 0.78, 0.0), &Look::glow([0.55, 0.45, 0.8], 0.6));
            for k in 0..3 {
                let a = t * (0.6 + k as f32 * 0.3);
                g.draw(gl, Mesh::Torus, &xform_rot(p, Vec3::new(2.0, 2.0, 0.25), a, 0.8 + k as f32, 0.0), &Look::glow([0.8, 0.6, 1.0], 1.0));
            }
            g.set_fog_cap(gl, 1.0);
        } else if !sim.shard_taken && !sim.dream.nightmare {
            let p = sim.shard_pos + Vec3::Y * (0.15 * (t * 2.0).sin());
            if sim.shard_visible_far() {
                g.set_fog_cap(gl, 0.25);
            }
            g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::new(0.55, 0.9, 0.55), t * 1.5, 0.78, t * 0.9), &Look::glow([0.5, 1.0, 1.0], 1.6));
            g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::new(0.55, 0.9, 0.55), t * 1.5 + 0.8, 0.78, -t * 0.9), &Look::glow([0.8, 1.0, 1.0], 1.6));
            g.draw(gl, Mesh::Knot, &xform_rot(p, Vec3::splat(2.2), t * 0.7, 0.5 * (t * 0.5).sin(), 0.0), &Look::glow([0.5, 0.9, 1.0], 1.2));
            crate::models::Kit { g, gl }.orbit(p, 1.7, 5, t * 1.2, 0.6, Mesh::Gem, 0.18, &Look::glow([0.9, 1.0, 1.0], 1.8));
            g.set_blend(gl, true);
            g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 8.0, Vec3::new(0.18, 18.0, 0.18)), &Look::glow([0.5, 1.0, 1.0], 1.4).alpha(0.35));
            g.set_blend(gl, false);
            g.set_fog_cap(gl, 1.0);
        }
        // Sigils.
        for (i, s) in sim.dream.sigils.iter().enumerate() {
            if sim.sigils_taken[i] {
                continue;
            }
            let c = Dream::center(*s);
            let p = Vec3::new(c.0, 1.2 + 0.2 * (t * 2.0 + i as f32).sin(), c.1);
            g.set_fog_cap(gl, 0.4);
            g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::new(0.7, 1.1, 0.7), t * 1.2, 0.78, 0.0), &Look::glow([1.0, 0.25, 0.25], 1.5));
            g.set_fog_cap(gl, 1.0);
        }
        self.draw_open_world(gl, sim, spec, t, far);
        // Portals: one for every exit.
        let open = sim.portal_open();
        let n_exits = sim.dream.exits.len().max(1);
        for ei in 0..if ground { n_exits } else { 0 } {
        let pp = if sim.dream.exits.is_empty() { sim.portal_pos() } else { sim.exit_pos(ei) };
        let col = if open { if sim.dream.nightmare { [1.0, 0.9, 0.6] } else { EXIT_COLORS[ei % 3] } } else { [0.35, 0.1, 0.12] };
        g.set_fog_cap(gl, if open { 0.5 } else { 0.9 });
        g.draw(gl, Mesh::Cylinder, &xform(pp + Vec3::Y * 0.06, Vec3::new(3.0, 0.12, 3.0)), &Look::glow(col, if open { 1.3 } else { 0.2 }));
        for k in 0..8 {
            let a = k as f32 / 8.0 * std::f32::consts::TAU + t * 0.6;
            let r = 1.3;
            g.draw(gl, Mesh::Sphere, &xform(pp + Vec3::new(a.cos() * r, 1.0 + (t * 2.0 + k as f32).sin() * 0.4, a.sin() * r), Vec3::splat(0.22)), &Look::glow(col, if open { 1.6 } else { 0.2 }));
        }
        // Ornaments float overhead, and step aside when you are standing in the portal.
        let close = (Vec3::new(pp.x, 0.0, pp.z) - Vec3::new(sim.p.pos.x, 0.0, sim.p.pos.z)).length() < 3.0;
        if !close {
            g.draw(gl, Mesh::Mobius, &xform_rot(pp + Vec3::Y * 3.4, Vec3::splat(2.4), t * 0.5 + ei as f32, 0.3 * (t * 0.7).sin(), 0.0), &Look::glow(col, if open { 0.7 } else { 0.15 }));
        }
        if open {
            if !close {
                g.draw(gl, Mesh::Knot, &xform_rot(pp + Vec3::Y * 3.4, Vec3::splat(1.1), -t * 1.2, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(col, 1.0));
            }
            g.set_blend(gl, true);
            g.draw(gl, Mesh::Cylinder, &xform(pp + Vec3::Y * 7.0, Vec3::new(1.3, 14.0, 1.3)), &Look::glow(col, 1.2).alpha(0.28));
            g.set_blend(gl, false);
        }
        g.set_fog_cap(gl, 1.0);
        }
        // Calm motes.
        for m in &sim.motes {
            let y = 0.9 + (t * 2.0 + m.pos.x).sin() * 0.2;
            g.draw(gl, Mesh::Sphere, &xform(Vec3::new(m.pos.x, y, m.pos.z), Vec3::splat(0.45)), &Look::glow([0.6, 0.85, 1.0], 1.4));
        }
        let _ = (spec, dream_t);
    }

    /// The beacon, pieces, caches, wish tokens, springs, walkways, lanterns and meteors.
    fn draw_open_world(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32, far: f32) {
        let g = &self.gfx;
        let pp = sim.p.pos;
        let near = |c: Pos, r: f32| {
            let (x, z) = Dream::center(c);
            (Vec3::new(x, 0.0, z) - pp).length() < r
        };
        let at = |c: Pos, y: f32| {
            let (x, z) = Dream::center(c);
            Vec3::new(x, y, z)
        };
        // The beacon: seen from anywhere in the dream.
        if let Some(h) = sim.dream.hub {
            let c = at(h, -(sim.level() as f32) * crate::planes::LEVEL_H);
            let col = if sim.shard_taken { [0.6, 0.6, 0.7] } else if sim.shard_sealed() { [0.85, 0.6, 1.0] } else { [0.5, 1.0, 1.0] };
            g.set_fog_cap(gl, 0.2);
            for k in 0..4 {
                let a = k as f32 * std::f32::consts::FRAC_PI_2 + 0.785;
                let o = Vec3::new(a.cos() * 4.2, 0.0, a.sin() * 4.2);
                g.draw(gl, Mesh::Cone, &xform(c + o + Vec3::Y * 3.0, Vec3::new(0.9, 6.0, 0.9)), &Look::glow(scale3(spec.wall, 1.1), 0.2 + spec.mood.glow * 0.3));
                g.draw(gl, Mesh::Sphere, &xform(c + o + Vec3::Y * (6.4 + 0.2 * (t * 2.0 + k as f32).sin()), Vec3::splat(0.5)), &Look::glow(col, 1.6));
            }
            g.set_blend(gl, true);
            g.draw(gl, Mesh::Cylinder, &xform(c + Vec3::Y * 20.0, Vec3::new(0.9, 40.0, 0.9)), &Look::glow(col, 1.5).alpha(0.32));
            g.draw(gl, Mesh::Torus, &xform_rot(c + Vec3::Y * 0.1, Vec3::new(7.0, 7.0, 0.3), t * 0.2, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(col, 1.2).alpha(0.6));
            g.set_blend(gl, false);
            for k in 0..4 {
                let kf = k as f32;
                let y = 9.0 + kf * 5.0 + ((t * 1.5 + kf * 1.3) % 5.0);
                let r = 3.0 - kf * 0.5;
                g.draw(gl, Mesh::Torus, &xform_rot(c + Vec3::Y * y, Vec3::new(r, r, 0.25), t * 0.6 + kf, std::f32::consts::FRAC_PI_2 + 0.2 * (t + kf).sin(), 0.0), &Look::glow(col, 1.4));
            }
            g.draw(gl, Mesh::Spiky, &xform_rot(c + Vec3::Y * (8.0 + 0.4 * (t * 1.5).sin()), Vec3::splat(2.0), t * 0.5, 0.3, 0.0), &Look::glow(col, 1.6));
            g.set_fog_cap(gl, 1.0);
        }
        // Shard pieces: small, bright, each with a thread of light.
        for (i, c) in sim.dream.pieces.iter().enumerate() {
            if sim.pieces_taken[i] || sim.level() != 0 {
                continue;
            }
            let p = at(*c, 1.0 + 0.2 * (t * 2.5 + i as f32).sin());
            g.set_fog_cap(gl, 0.35);
            g.draw(gl, Mesh::Octahedron, &xform_rot(p, Vec3::new(0.45, 0.7, 0.45), t * 2.0 + i as f32, 0.0, 0.0), &Look::glow([0.6, 1.0, 1.0], 1.7));
            crate::models::Kit { g, gl }.gimbal(p, 0.65, t * 1.4 + i as f32, &Look::glow([0.7, 1.0, 1.0], 1.3), 0.12);
            g.set_blend(gl, true);
            g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 10.0, Vec3::new(0.12, 20.0, 0.12)), &Look::glow([0.6, 1.0, 1.0], 1.4).alpha(0.3));
            g.set_blend(gl, false);
            g.set_fog_cap(gl, 1.0);
        }
        // Memory caches: a little chest that hums.
        for (i, c) in sim.dream.caches.iter().enumerate() {
            if !near(*c, far) {
                continue;
            }
            let (show, dy, ghost) = self.place(sim, sim.dream.cache_plane.get(i).copied().unwrap_or(0) as usize);
            if !show || (ghost && sim.caches_open[i]) {
                continue;
            }
            let p = at(*c, dy);
            if ghost {
                self.ghost_marker(gl, p, [1.0, 0.8, 0.35], t + i as f32, Mesh::Frame);
                continue;
            }
            if sim.caches_open[i] {
                g.draw(gl, Mesh::Cube, &xform(p + Vec3::Y * 0.25, Vec3::new(0.9, 0.5, 0.7)), &Look::flat([0.35, 0.3, 0.25]));
                continue;
            }
            let bob = 0.06 * (t * 3.0 + i as f32).sin();
            g.draw(gl, Mesh::Cube, &xform(p + Vec3::Y * (0.35 + bob), Vec3::new(1.0, 0.7, 0.8)), &Look::glow([0.95, 0.7, 0.25], 0.5));
            g.draw(gl, Mesh::Cube, &xform(p + Vec3::Y * (0.78 + bob), Vec3::new(1.06, 0.18, 0.86)), &Look::glow([1.0, 0.85, 0.4], 1.2));
            g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * (0.4 + bob) + Vec3::Z * 0.42, Vec3::splat(0.18)), &Look::glow([1.0, 1.0, 0.8], 1.6));
            g.draw(gl, Mesh::Frame, &xform_rot(p + Vec3::Y * (0.9 + bob * 2.0), Vec3::splat(1.6), t * 0.4, 0.62, 0.78), &Look::glow([1.0, 0.8, 0.35], 0.9));
            g.draw(gl, Mesh::Spiky, &xform_rot(p + Vec3::Y * (2.0 + bob * 3.0), Vec3::splat(0.45), t, 0.0, 0.0), &Look::glow([1.0, 0.9, 0.5], 1.6));
            g.set_blend(gl, true);
            g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 0.05, Vec3::new(2.0 + 0.2 * (t * 2.0).sin(), 2.0, 0.2), 0.0, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow([1.0, 0.8, 0.3], 1.2).alpha(0.6));
            g.set_blend(gl, false);
        }
        // The wish: the dream's own little things, in its accent colour.
        for (i, c) in sim.dream.tokens.iter().enumerate() {
            if sim.tokens_taken[i] || !near(*c, far) {
                continue;
            }
            let (show, dy, ghost) = self.place(sim, sim.dream.token_plane.get(i).copied().unwrap_or(0) as usize);
            if !show {
                continue;
            }
            let p = at(*c, dy + 1.0 + 0.25 * (t * 2.0 + i as f32 * 1.3).sin());
            if ghost {
                self.ghost_marker(gl, p, spec.accent, t + i as f32, Mesh::Knot);
                continue;
            }
            g.draw(gl, Mesh::Knot, &xform_rot(p, Vec3::splat(1.1), t * 1.6 + i as f32, 0.3 + 0.3 * (t + i as f32).sin(), 0.0), &Look::glow(spec.accent, 1.4));
            g.draw(gl, Mesh::Sphere, &xform(p, Vec3::splat(0.3)), &Look::glow(mix(spec.accent, [1.0, 1.0, 1.0], 0.5), 1.6));
        }
        // The dream's note: a folded page, glowing, floating over a ring of light.
        if let (Some(c), false) = (sim.note_at, sim.note_taken) {
            if near(c, far) && self.place(sim, 0).0 && sim.plane == 0 {
                let cream = [1.0, 0.93, 0.7];
                let bob = 0.12 * (t * 2.2).sin();
                let p = at(c, 1.15 + bob);
                g.draw(gl, Mesh::Cube, &xform_rot(p, Vec3::new(0.9, 0.06, 1.2), t * 0.6, 0.2, 0.1), &Look::glow([0.95, 0.86, 0.62], 0.45));
                g.draw(gl, Mesh::Cube, &xform_rot(p + Vec3::Y * 0.04, Vec3::new(0.84, 0.03, 0.55), t * 0.6, 0.2, 0.1), &Look::glow([0.85, 0.7, 0.4], 0.5));
                g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * (0.55 + 0.1 * (t * 3.0).sin()), Vec3::splat(0.14)), &Look::glow([1.0, 1.0, 0.85], 1.8));
                g.set_fog_cap(gl, 0.3);
                g.set_blend(gl, true);
                g.draw(gl, Mesh::Cylinder, &xform(at(c, 9.0), Vec3::new(0.3, 18.0, 0.3)), &Look::glow(cream, 1.0).alpha(0.35));
                g.draw(gl, Mesh::Torus, &xform_rot(at(c, 0.06), Vec3::new(1.7 + 0.15 * (t * 2.0).sin(), 1.7, 0.14), 0.0, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(cream, 1.1).alpha(0.7));
                g.set_blend(gl, false);
                g.set_fog_cap(gl, 1.0);
            }
        }
        // Errands: the next mark of each, and a sign over anyone with something to say.
        for (q, pl, c) in sim.quests.targets(&sim.givers) {
            let (show, dy, ghost) = self.place(sim, pl as usize);
            let is_giver = sim.quests.stage[q] == crate::quests::Stage::Return;
            if !show || is_giver {
                continue;
            }
            let p = at(c, dy);
            let tq = t + q as f32;
            if ghost {
                self.ghost_marker(gl, p, QUEST_COL, tq, Mesh::Octahedron);
                continue;
            }
            g.set_fog_cap(gl, 0.3);
            crate::models::Kit { g, gl }.gimbal(p + Vec3::Y * 1.4, 0.8, tq * 1.2, &Look::glow(QUEST_COL, 0.9), 0.1);
            g.draw(gl, Mesh::Octahedron, &xform_rot(p + Vec3::Y * (1.4 + 0.2 * (tq * 2.0).sin()), Vec3::new(0.35, 0.55, 0.35), tq * 2.0, 0.0, 0.0), &Look::glow([0.8, 0.55, 1.0], 1.2));
            g.set_blend(gl, true);
            g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 12.0, Vec3::new(0.3, 24.0, 0.3)), &Look::glow(QUEST_COL, 1.0).alpha(0.45));
            g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 0.05, Vec3::new(1.8 + 0.15 * (tq * 3.0).sin(), 1.8, 0.15), 0.0, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(QUEST_COL, 0.9).alpha(0.75));
            g.set_blend(gl, false);
            g.set_fog_cap(gl, 1.0);
        }
        for (gi, gv) in sim.givers.iter().enumerate() {
            let Some(q) = sim.quests.of_giver(gi) else { continue };
            let st = sim.quests.stage[q];
            if !matches!(st, crate::quests::Stage::Offered | crate::quests::Stage::Return) || !near(gv.cell, far) {
                continue;
            }
            let (show, dy, ghost) = self.place(sim, gv.plane as usize);
            if !show || ghost {
                continue;
            }
            let p = at(gv.cell, dy + 3.4 + 0.15 * (t * 2.5 + gi as f32).sin());
            let col = if st == crate::quests::Stage::Return { [1.0, 0.9, 0.5] } else { QUEST_COL };
            g.draw(gl, Mesh::Octahedron, &xform_rot(p, Vec3::new(0.3, 0.5, 0.3), t * 1.5, 0.0, 0.0), &Look::glow(col, 1.8));
        }
        // Springs.
        for (i, c) in sim.dream.springs.iter().enumerate() {
            if !near(*c, far) {
                continue;
            }
            let p = at(*c, 0.0);
            let squash = 1.0 + 0.15 * (t * 5.0 + i as f32).sin();
            g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 0.15, Vec3::new(1.5, 0.3 * squash, 1.5)), &Look::glow(spec.accent, 1.0));
            g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 0.35 * squash, Vec3::new(1.6, 1.6, 0.35), 0.0, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow([1.0, 1.0, 1.0], 1.2));
            g.draw(gl, Mesh::Helix, &xform_rot(p + Vec3::Y * (0.35 + 0.5 * squash), Vec3::new(2.2, 1.0 * squash, 2.2), t * 2.0, 0.0, 0.0), &Look::glow(mix(spec.accent, [1.0, 1.0, 1.0], 0.5), 1.1));
        }
        // Walkways: chevrons sliding along.
        if spec.feature == Feature::Conveyor {
            let grid = &sim.dream.grid;
            let pc = cell_of(pp.x, pp.z);
            let rad = (far / CELL) as i32;
            for cz in (pc.1 - rad).max(0)..=(pc.1 + rad).min(grid.h as i32 - 1) {
                for cx in (pc.0 - rad).max(0)..=(pc.0 + rad).min(grid.w as i32 - 1) {
                    let b = sim.belt_at(cx, cz);
                    if b == 0 {
                        continue;
                    }
                    let (dx, dz) = DIRS[b as usize - 1];
                    let d = Vec3::new(dx as f32, 0.0, dz as f32);
                    let (wx, wz) = Dream::center((cx as usize, cz as usize));
                    let yaw = (dx as f32).atan2(-(dz as f32));
                    for k in 0..2 {
                        let f = ((t * 1.2 + k as f32 * 0.5) % 1.0) - 0.5;
                        let p = Vec3::new(wx, 0.08, wz) + d * f * CELL;
                        g.draw(gl, Mesh::Cone, &xform_rot(p, Vec3::new(0.7, 0.5, 0.25), -yaw, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(spec.accent, 1.3));
                    }
                }
            }
        }
        // Lanterns.
        for (i, c) in sim.dream.lanterns.iter().enumerate() {
            if !near(*c, far + 10.0) {
                continue;
            }
            let p = at(*c, 0.0);
            let lit = sim.lit[i];
            g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 1.2, Vec3::new(0.16, 2.4, 0.16)), &Look::flat([0.2, 0.18, 0.16]));
            g.set_fog_cap(gl, if lit { 0.3 } else { 1.0 });
            g.draw(gl, Mesh::Gem, &xform_rot(p + Vec3::Y * 2.55, Vec3::new(0.55, 0.7, 0.55), t * 0.3, 0.0, 0.0), &if lit { Look::glow([1.0, 0.85, 0.45], 1.8) } else { Look::flat([0.3, 0.28, 0.25]) });
            g.draw(gl, Mesh::Frame, &xform_rot(p + Vec3::Y * 2.55, Vec3::new(0.75, 0.9, 0.75), -t * 0.2, 0.0, 0.0), &Look::flat([0.22, 0.18, 0.15]));
            g.set_fog_cap(gl, 1.0);
        }
        // Meteors: a shadow first, then fire from the sky.
        if !sim.meteors.is_empty() {
            g.set_blend(gl, true);
            for m in &sim.meteors {
                let k = 1.0 - m.t / 1.6;
                g.draw(gl, Mesh::Cylinder, &xform(Vec3::new(m.pos.x, 0.05, m.pos.z), Vec3::new(3.0 * (0.4 + 0.6 * k), 0.04, 3.0 * (0.4 + 0.6 * k))), &Look::glow([0.9, 0.2, 0.1], 0.6 + k).alpha(0.35 + 0.4 * k));
            }
            g.set_blend(gl, false);
            for m in &sim.meteors {
                let y = m.t / 1.6 * 16.0;
                g.draw(gl, Mesh::Sphere, &xform(Vec3::new(m.pos.x, y + 0.5, m.pos.z), Vec3::splat(0.9)), &Look::glow([1.0, 0.6, 0.2], 2.0));
            }
        }
    }

    fn draw_foes(&self, gl: &glow::Context, sim: &Sim, spec: &Spec, t: f32) {
        let g = &self.gfx;
        for f in &sim.foes {
            if f.dead && f.unravel <= 0.0 {
                continue;
            }
            let unravel = if f.dead { (f.unravel / 0.7).clamp(0.0, 1.0) } else { 1.0 };
            let stag = f.stagger > 0.0;
            let flash = if stag && ((t * 18.0) as i32 % 2 == 0) { 0.7 } else { 0.0 };
            let base = match f.kind {
                FoeKind::Pacer => [0.75, 0.15, 0.22],
                FoeKind::Stalker => [0.85, 0.85, 0.95],
                FoeKind::Mimic => [0.25, 0.2, 0.35],
                FoeKind::Sentry => [0.5, 0.55, 0.7],
                FoeKind::Drifter => [0.7, 0.4, 0.95],
                FoeKind::Jester => [1.0, 0.7, 0.2],
                FoeKind::Tooth => [0.92, 0.9, 0.8],
                FoeKind::Weeper => [0.35, 0.55, 0.85],
                FoeKind::Lullaby => [0.85, 0.6, 0.75],
                FoeKind::Moths => [0.9, 0.9, 1.0],
                FoeKind::Mask => [0.9, 0.85, 0.7],
                FoeKind::Leech => [0.45, 0.12, 0.2],
            };
            let tint = match f.elite {
                Elite::Fast => mix(base, [1.0, 0.9, 0.2], 0.5),
                Elite::Big => mix(base, [0.1, 0.0, 0.1], 0.4),
                Elite::None => base,
            };
            let col = mix(tint, [1.0, 1.0, 1.0], flash);
            let sc = unravel * if f.elite == Elite::Big { 1.45 } else { 1.0 };
            let p = f.pos;
            let frozen = sim.freeze > 0.0;
            let look = |c: [f32; 3], e: f32| Look { color: [c[0], c[1], c[2], if frozen { 0.75 } else { 1.0 }], emissive: e, pattern: 0.0, breathe: false };
            let bob = (t * 4.0 + f.spawn.phase).sin() * 0.06;
            let kit = crate::models::Kit { g, gl };
            let half = std::f32::consts::FRAC_PI_2;
            let fwd = Vec3::new(f.face.sin(), 0.0, f.face.cos());
            let ph = f.spawn.phase;
            match f.kind {
                FoeKind::Pacer => {
                    // A spinning top of stacked rings around a red core, one eye forward.
                    let c0 = p + Vec3::Y * (1.0 * sc + bob);
                    g.draw(gl, Mesh::Gem, &xform_rot(c0, Vec3::new(1.0, 1.4, 1.0) * sc, f.face + t, 0.0, 0.0), &look(col, 0.3));
                    for k in 0..3 {
                        let kf = k as f32 - 1.0;
                        g.draw(gl, Mesh::Torus, &xform_rot(c0 + Vec3::Y * kf * 0.45 * sc, Vec3::new(1.5 - kf.abs() * 0.4, 1.5 - kf.abs() * 0.4, 0.5) * sc, t * (2.0 + kf), half, 0.0), &look(mix(col, [0.1, 0.0, 0.05], 0.4), 0.2));
                    }
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 1.2 * sc + fwd * 0.5 * sc, Vec3::splat(0.25 * sc)), &Look::glow([1.0, 0.9, 0.3], 1.5));
                }
                FoeKind::Stalker => {
                    // A tall wire figure; it lights up when it moves.
                    let c = if f.moving { [1.0, 0.3, 0.4] } else { col };
                    g.draw(gl, Mesh::Frame, &xform_rot(p + Vec3::Y * 1.1 * sc, Vec3::new(0.7, 2.2, 0.7) * sc, f.face, 0.0, 0.0), &look(c, if f.moving { 0.8 } else { 0.2 }));
                    g.draw(gl, Mesh::Helix, &xform_rot(p + Vec3::Y * 1.1 * sc, Vec3::new(0.6, 2.0, 0.6) * sc, t * if f.moving { 3.0 } else { 0.2 }, 0.0, 0.0), &look(mix(c, [1.0, 1.0, 1.0], 0.3), 0.4));
                    g.draw(gl, Mesh::Spiky, &xform_rot(p + Vec3::Y * 2.45 * sc, Vec3::splat(0.85 * sc), f.face, 0.0, 0.0), &look(c, 0.3));
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 2.45 * sc + fwd * 0.3 * sc, Vec3::new(0.35, 0.12, 0.1) * sc), &Look::glow([0.0, 0.0, 0.0], 0.0));
                }
                FoeKind::Mimic => {
                    // A shape that cannot settle on one shape.
                    let m = [Mesh::Gem, Mesh::Cube, Mesh::Octahedron][((t * 0.8 + ph) as usize) % 3];
                    g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 0.7 * sc, Vec3::new(0.5, 1.2, 0.5) * sc), &look(col, 0.1));
                    g.draw(gl, m, &xform_rot(p + Vec3::Y * 1.55 * sc, Vec3::splat(0.85 * sc), t * 0.6, 0.3, 0.0), &look(col, 0.1));
                    g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 1.0 * sc, Vec3::new(1.2, 1.2, 0.3) * sc, t, half + 0.3 * (t + ph).sin(), 0.0), &look(scale3(col, 1.4), 0.2));
                    for s in [-1.0f32, 1.0] {
                        g.draw(gl, Mesh::Sphere, &xform(p + Vec3::new(0.0, 1.6 * sc, 0.0) + fwd * 0.3 + Vec3::new(fwd.z, 0.0, -fwd.x) * 0.13 * s, Vec3::splat(0.12)), &Look::glow([1.0, 0.2, 0.2], 1.5));
                    }
                }
                FoeKind::Sentry => {
                    g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 1.0, Vec3::new(0.35, 2.0, 0.35) * sc), &look(col, 0.2));
                    for k in 0..3 {
                        let kf = k as f32;
                        g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * (0.4 + kf * 0.7), Vec3::new(1.0 - kf * 0.2, 1.0 - kf * 0.2, 0.6) * sc, t * (1.0 + kf), half, 0.0), &look(scale3(col, 0.8), 0.2));
                    }
                    let eye = if f.seen { [1.0, 0.2, 0.2] } else { [1.0, 0.95, 0.6] };
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 2.8, Vec3::splat(0.75 * sc)), &Look::glow(eye, 1.2));
                    kit.gimbal(p + Vec3::Y * 2.8, 0.75 * sc, t * 1.5, &look(col, 0.3), 0.25);
                    // The beam.
                    let len = sim.sight() * 0.9;
                    let (s, c) = f.beam.sin_cos();
                    let mid = p + Vec3::new(c * len * 0.5, 2.8, s * len * 0.5);
                    g.set_blend(gl, true);
                    g.draw(gl, Mesh::Cube, &xform_rot(mid, Vec3::new(0.25, 0.25, len), std::f32::consts::FRAC_PI_2 - f.beam, 0.0, 0.0), &Look::glow(if f.seen { [1.0, 0.3, 0.3] } else { [1.0, 0.95, 0.5] }, 1.2).alpha(0.35));
                    g.set_blend(gl, false);
                }
                FoeKind::Drifter => {
                    // A jellyfish: a bell, a ring of light and spiral tendrils.
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 0.4, Vec3::new(1.5, 0.8, 1.5) * sc), &look(col, 0.9));
                    g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 0.15, Vec3::new(1.6, 1.6, 0.4) * sc, t, half, 0.0), &look(mix(col, [1.0, 1.0, 1.0], 0.4), 1.0));
                    for k in 0..4 {
                        let a = k as f32 * 1.57 + t * 0.5;
                        g.draw(gl, Mesh::Helix, &xform_rot(p + Vec3::new(a.cos() * 0.45, -0.5 + (a * 2.0).sin() * 0.1, a.sin() * 0.45), Vec3::new(0.25, 1.1, 0.25), t * 2.0 + k as f32, 0.0, 0.0), &look(mix(col, [1.0, 1.0, 1.0], 0.3), 0.6));
                    }
                }
                FoeKind::Tooth => {
                    let wind = if f.st == 1 { 1.0 + 0.2 * (t * 50.0).sin() } else { 1.0 };
                    let sq = if f.st == 3 { 0.6 } else { 1.0 };
                    let c = if f.st == 1 { [1.0, 0.3, 0.3] } else { col };
                    g.draw(gl, Mesh::Cone, &xform_rot(p + Vec3::Y * 0.9 * sq, Vec3::new(0.9, 1.8 * sq, 0.9) * sc * wind, f.face, 0.0, 0.0), &look(c, if f.st == 1 { 0.9 } else { 0.2 }));
                    // A crown of smaller teeth turning round its base.
                    for k in 0..5 {
                        let a = k as f32 / 5.0 * TAU + t * 0.6;
                        g.draw(gl, Mesh::Cone, &xform_rot(p + Vec3::new(a.cos() * 0.6, 0.3, a.sin() * 0.6) * sc, Vec3::new(0.3, 0.6 * sq, 0.3) * sc, 0.0, a.sin() * 0.4, -a.cos() * 0.4), &look(scale3(c, 0.9), 0.2));
                    }
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 0.5, Vec3::splat(0.2 * sc)), &Look::glow([0.1, 0.0, 0.0], 0.0));
                }
                FoeKind::Weeper => {
                    g.draw(gl, Mesh::Cone, &xform_rot(p + Vec3::Y * 0.9, Vec3::new(1.2, 1.8, 1.2) * sc, t * 0.1, 0.0, 0.0), &look(col, 0.3));
                    g.draw(gl, Mesh::Frame, &xform_rot(p + Vec3::Y * 0.9, Vec3::new(0.9, 1.6, 0.9) * sc, -t * 0.2, 0.0, 0.0), &look(scale3(col, 0.7), 0.2));
                    let head = 0.6 * sc * (1.0 + if f.st == 1 { 0.3 } else { 0.0 });
                    g.draw(gl, Mesh::Gem, &xform_rot(p + Vec3::Y * 2.0, Vec3::splat(head * 1.6), f.face, 0.0, 0.0), &look(mix(col, [1.0, 1.0, 1.0], 0.3), 0.5));
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::new(0.0, 1.7 - (t * 2.0).sin().abs() * 0.3, 0.0) + fwd * 0.35, Vec3::splat(0.12)), &Look::glow([0.6, 0.9, 1.0], 1.3));
                }
                FoeKind::Lullaby => {
                    // A swaying music box: a body, a spinning comb and a key.
                    let sway = (t * 1.2).sin() * 0.06;
                    g.draw(gl, Mesh::Sphere, &xform_rot(p + Vec3::Y * 1.5, Vec3::new(2.2, 2.8, 2.2) * sc, f.face, sway, 0.0), &look(col, 0.2));
                    g.draw(gl, Mesh::Cube, &xform_rot(p + Vec3::Y * 1.5 + fwd * 1.0, Vec3::new(1.6, 2.4, 0.4), f.face, 0.0, 0.0), &look([0.45, 0.4, 0.5], 0.0));
                    g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 1.5, Vec3::new(2.6, 2.6, 0.6) * sc, t * 0.8, half + sway * 3.0, 0.0), &look(mix(col, [1.0, 1.0, 1.0], 0.4), 0.6));
                    g.draw(gl, Mesh::Knot, &xform_rot(p + Vec3::Y * (3.3 * sc) - fwd * 0.3, Vec3::splat(1.1 * sc), t * 1.5, half, 0.0), &look(mix(col, [1.0, 0.9, 0.6], 0.5), 0.8));
                    if f.st == 2 {
                        g.set_blend(gl, true);
                        g.draw(gl, Mesh::Cylinder, &xform(Vec3::new(p.x, 0.06, p.z), Vec3::new(f.aim * 2.0, 0.08, f.aim * 2.0)), &Look::glow([1.0, 0.6, 0.9], 1.2).alpha(0.4));
                        g.set_blend(gl, false);
                    }
                }
                FoeKind::Moths => {
                    let flap = (t * 30.0 + ph + f.aim).sin() * 0.6;
                    let c = if f.st == 1 || f.st == 2 { [1.0, 0.4, 0.4] } else { col };
                    g.draw(gl, Mesh::Gem, &xform_rot(p, Vec3::new(0.25, 0.25, 0.55), f.face, 0.0, 0.0), &look(c, 0.8));
                    for sgn in [-1.0f32, 1.0] {
                        for (k, sz) in [(0.0f32, 0.45f32), (0.25, 0.3)] {
                            g.draw(gl, Mesh::Cube, &xform_rot(p + Vec3::new(sgn * (0.3 + k * 0.3), 0.0, -k), Vec3::new(sz, 0.03, sz * 0.9), 0.4 * sgn, 0.0, sgn * flap), &look(mix(c, spec.accent, k * 2.0), 0.6));
                        }
                    }
                }
                FoeKind::Mask => {
                    g.draw(gl, Mesh::Cylinder, &xform(p + Vec3::Y * 0.9, Vec3::new(0.6, 1.8, 0.6) * sc), &look([0.3, 0.25, 0.3], 0.1));
                    g.draw(gl, Mesh::Mobius, &xform_rot(p + Vec3::Y * 0.8, Vec3::new(1.5, 1.5, 1.5) * sc, t * 0.7, 0.2, 0.0), &look([0.5, 0.35, 0.45], 0.2));
                    let up = f.aim <= 0.0 && f.st != 2;
                    let mc = if up { col } else { mix(col, [0.4, 0.2, 0.2], 0.7) };
                    g.draw(gl, Mesh::Cube, &xform_rot(p + Vec3::Y * 1.3 + fwd * 0.7, Vec3::new(1.2, 1.5, 0.15), f.face, 0.0, 0.0), &look(mc, if f.st == 1 { 1.0 } else { 0.2 }));
                    // A halo of shards behind the mask.
                    for k in 0..6 {
                        let a = k as f32 / 6.0 * TAU + t * 0.4;
                        let o = Vec3::new(fwd.z, 0.0, -fwd.x) * a.cos() * 1.0 + Vec3::Y * (1.3 + a.sin() * 1.0) + fwd * 0.5;
                        g.draw(gl, Mesh::Octahedron, &xform_rot(p + o, Vec3::new(0.15, 0.45, 0.15), f.face, 0.0, -a + half), &look(scale3(mc, 0.9), 0.4));
                    }
                    g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 1.45 + fwd * 0.78, Vec3::splat(0.14)), &Look::glow([1.0, 0.2, 0.2], 1.0));
                }
                FoeKind::Leech => {
                    let latched = f.st == 2;
                    let wr = (t * 6.0 + ph).sin() * 0.1;
                    let y = if latched { 0.0 } else { 0.35 };
                    for k in 0..4 {
                        let kf = k as f32;
                        let o = -fwd * kf * 0.35 + Vec3::Y * (y + 0.06 * (t * 6.0 + kf).sin());
                        g.draw(gl, Mesh::Sphere, &xform(p + o, Vec3::new(0.6 - kf * 0.1 + wr, 0.35 - kf * 0.04, 0.6 - kf * 0.1 - wr) * sc), &look(col, if latched { 0.9 } else { 0.3 }));
                    }
                    g.draw(gl, Mesh::Spiky, &xform_rot(p + Vec3::Y * y + fwd * 0.3, Vec3::splat(0.4 * sc), t * 3.0, 0.0, 0.0), &look(mix(col, [1.0, 0.3, 0.3], 0.5), 0.8));
                }
                FoeKind::Jester => {
                    g.draw(gl, Mesh::Gem, &xform_rot(p + Vec3::Y * 0.9, Vec3::splat(1.5 * sc), t * 0.5, 0.0, 0.0), &look(col, 0.4));
                    g.draw(gl, Mesh::Torus, &xform_rot(p + Vec3::Y * 0.9, Vec3::new(1.8, 1.8, 0.5) * sc, t * 2.0, half + 0.4 * (t * 3.0).sin(), 0.0), &look([0.3, 0.9, 0.8], 0.6));
                    for (k, s) in [(0.0f32, -1.0f32), (1.0, 0.0), (2.0, 1.0)] {
                        let tip = p + Vec3::Y * (1.75 + 0.1 * (t * 4.0 + k).sin()) + Vec3::new(fwd.z, 0.0, -fwd.x) * s * 0.4;
                        g.draw(gl, Mesh::Cone, &xform_rot(tip, Vec3::new(0.35, 0.9, 0.35) * sc, 0.0, 0.0, s * 0.6 + 0.25 * (t * 3.0).sin()), &look(if k == 1.0 { [0.9, 0.2, 0.7] } else { [0.3, 0.3, 0.9] }, 0.5));
                        g.draw(gl, Mesh::Sphere, &xform(tip + Vec3::new(fwd.z, 0.0, -fwd.x) * s * 0.35 + Vec3::Y * 0.45, Vec3::splat(0.16)), &Look::glow([1.0, 1.0, 0.4], 1.3));
                    }
                }
            }
            let _ = spec;
        }
        if spec.feature == Feature::Echoes {
            // Afterimages: where you were 0.6, 1.2 and 1.8 seconds ago.
            g.set_blend(gl, true);
            for (k, back) in [0.6f32, 1.2, 1.8].iter().enumerate() {
                let want = sim.t - back;
                if let Some((_, pp)) = sim.trail.iter().find(|(ts, _)| *ts >= want) {
                    g.draw(gl, Mesh::Cylinder, &xform(*pp + Vec3::Y * 0.7, Vec3::new(0.6, 1.2, 0.6)), &Look::glow(spec.accent, 0.8).alpha(0.38 - k as f32 * 0.1));
                    g.draw(gl, Mesh::Sphere, &xform(*pp + Vec3::Y * 1.45, Vec3::splat(0.55)), &Look::glow(spec.accent, 0.8).alpha(0.38 - k as f32 * 0.1));
                }
            }
            g.set_blend(gl, false);
        }
        for tr in &sim.tears {
            g.draw(gl, Mesh::Sphere, &xform(tr.pos, Vec3::splat(0.4 + 0.05 * (t * 10.0).sin())), &Look::glow([0.4, 0.7, 1.0], 1.2));
        }
        // The hunter.
        if let Some(b) = &sim.boss {
            if b.dead {
                return;
            }
            let resting = b.state == BossState::Rest;
            let wind = b.state == BossState::Windup;
            let sc = if resting { 0.7 + 0.05 * (b.t * 6.0).sin() } else { 1.0 + if wind { 0.06 * (t * 40.0).sin() } else { 0.0 } };
            let col = if resting { [0.75, 0.65, 0.9] } else if wind { [1.0, 0.25, 0.2] } else { [0.18, 0.08, 0.25] };
            let p = b.pos;
            g.draw(gl, Mesh::Sphere, &xform(p + Vec3::Y * 1.7 * sc, Vec3::new(3.0, 3.2, 3.0) * sc), &Look::glow(col, if wind { 1.0 } else { 0.25 }));
            let kit = crate::models::Kit { g, gl };
            kit.gimbal(p + Vec3::Y * 1.7 * sc, 2.2 * sc, t * if wind { 3.0 } else { 0.6 }, &Look::glow(scale3(col, 1.5), 0.5), 0.5);
            g.draw(gl, Mesh::Spiky, &xform_rot(p + Vec3::Y * 3.6 * sc, Vec3::splat(1.6 * sc), t * 0.5, 0.0, 0.0), &Look::glow(mix(col, [1.0, 0.3, 0.3], 0.5), 0.6));
            kit.orbit(p + Vec3::Y * 1.7 * sc, 2.6 * sc, 6, t * 0.8, 0.2, Mesh::Octahedron, 0.4, &Look::glow([1.0, 0.5, 0.8], 1.2));
            for s in [-1.0, 1.0] {
                g.draw(gl, Mesh::Sphere, &xform(p + Vec3::new(0.6 * s, 2.1 * sc, 1.3 * sc) + Vec3::new(b.dir.x, 0.0, b.dir.y) * 0.2, Vec3::splat(0.5)), &Look::glow([1.0, 0.9, 0.4], 1.8));
            }
            if wind {
                // Telegraph: a lane across the floor toward where it will lunge.
                g.set_blend(gl, true);
                let mid = p + Vec3::new(b.dir.x, 0.0, b.dir.y) * 3.5 + Vec3::Y * 0.1;
                let yaw = b.dir.x.atan2(b.dir.y);
                g.draw(gl, Mesh::Cube, &xform_rot(mid, Vec3::new(2.2, 0.1, 7.0), yaw, 0.0, 0.0), &Look::glow([1.0, 0.2, 0.2], 1.4).alpha(0.4 + 0.3 * (t * 20.0).sin().abs()));
                g.set_blend(gl, false);
            }
        }
    }

    fn draw_player(&self, gl: &glow::Context, sim: &Sim, t: f32, reduced: bool) {
        use dust_engine::glow::HasContext;
        let g = &self.gfx;
        let p = &sim.p;
        let blink = p.iframes > 0.0 && ((t * 16.0) as i32 % 2 == 0);
        if blink && p.iframes < 1.1 {
            return;
        }
        let stretch = 1.0 + (p.vy.abs() * 0.025).min(0.25) * if p.grounded { 0.0 } else { 1.0 };
        let squash = 1.0 / stretch.sqrt();
        let yaw = p.dir.x.atan2(p.dir.y);
        let bob = if p.moving && p.grounded { (t * 14.0).sin().abs() * 0.12 } else { (t * 2.0).sin() * 0.05 };
        let base = p.pos + Vec3::Y * bob;
        let dash = p.dash > 0.0;
        let body = if p.phase > 0.0 { [0.6, 0.7, 1.0] } else { [1.0, 1.0, 1.0] };
        let eye = EYES[sim_eye(sim)];
        // The dreamer is a slowly turning crystal over a halo on the floor.
        let spin = t * 1.2;
        let centre = base + Vec3::Y * 1.0 * stretch;
        let size = Vec3::new(0.9 * squash, 1.25 * stretch, 0.9 * squash);
        let draw_body = |look: &Look, grow: f32| {
            g.draw(gl, Mesh::Octahedron, &xform_rot(centre, size * grow, spin, 0.0, 0.0), look);
        };
        // Silhouette through anything in front of the dreamer.
        unsafe {
            gl.depth_func(glow::GREATER);
        }
        g.set_blend(gl, true);
        draw_body(&Look::glow([0.9, 0.95, 1.0], 1.0).alpha(0.35), 1.0);
        g.set_blend(gl, false);
        unsafe {
            gl.depth_func(glow::LEQUAL);
            // Inverted-hull outline.
            gl.cull_face(glow::FRONT);
        }
        draw_body(&Look::flat([0.02, 0.02, 0.06]), 1.12);
        unsafe {
            gl.cull_face(glow::BACK);
        }
        let look = Look { color: [body[0], body[1], body[2], if dash { 0.7 } else { 1.0 }], emissive: 0.9, pattern: 0.0, breathe: false };
        draw_body(&look, 1.0);
        // The inner glow takes the eye colour you chose.
        g.draw(gl, Mesh::Octahedron, &xform_rot(centre, size * 0.42, -spin * 1.6, 0.0, 0.0), &Look::glow(eye, 2.2));
        // A dotted ring of tiny shards turns round the crystal, three brighter ones cross it.
        let kit = crate::models::Kit { g, gl };
        kit.orbit(centre, 1.15, 9, t * 0.9, 1.2, Mesh::Octahedron, 0.11, &Look::glow(mix(eye, [0.8, 0.85, 1.0], 0.5), 0.8));
        kit.orbit(centre, 0.95, 3, -t * 1.8, 0.2, Mesh::Gem, 0.15, &Look::glow(eye, 1.1));
        let fwd = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        // The halo lies on the floor beneath.
        g.set_blend(gl, true);
        g.draw(gl, Mesh::Torus, &xform_rot(Vec3::new(p.pos.x, 0.05, p.pos.z), Vec3::new(2.3, 2.3, 0.12), 0.0, std::f32::consts::FRAC_PI_2, 0.0), &Look::glow(body, 1.3).alpha(0.55));
        g.set_blend(gl, false);
        // The swing's flash: a fan of rays sweeps across the arc from the dreamer
        // (back the other way on the next swing), each ray dim violet at the root,
        // pink in the middle, white at the tip, narrowing away; sparks fly off its edge.
        if p.swing > 0.0 {
            let age = crate::sim::SWING_LIFE - p.swing;
            let flip = sim.stats.strikes % 2 == 0;
            // The strike lands where the facing's dot is at least 0.2 (see `do_strike`).
            let half_arc = 0.2f32.acos();
            let reach = sim.mods.reach;
            let heading = |a: f32| {
                let (s, c) = a.sin_cos();
                Vec3::new(fwd.x * c + fwd.z * s, 0.0, -fwd.x * s + fwd.z * c)
            };
            let root = Vec3::new(p.pos.x, p.pos.y + 0.25, p.pos.z);
            const COLS: [[f32; 3]; 3] = [[0.59, 0.43, 1.0], [1.0, 0.67, 0.94], [1.0, 1.0, 1.0]];
            g.set_blend(gl, true);
            for i in 0..SLASH_RAYS {
                let Some(r) = slash_ray(i, SLASH_RAYS, age, half_arc, flip, reduced) else { continue };
                let dir = heading(r.angle);
                let ry = dir.x.atan2(dir.z);
                let len = reach * r.length;
                for (j, (from, to, wide)) in SLASH_SEGMENTS.into_iter().enumerate() {
                    let at = root + dir * (len * (from + to) / 2.0);
                    let look = if j < 2 { Look::glow(COLS[j], 1.4).alpha(0.7) } else { Look::glow(COLS[j], 2.0) };
                    g.draw(gl, Mesh::Cube, &xform_rot(at, Vec3::new((0.1 + 0.4 * r.width) * wide, 0.012, len * (to - from)), ry, 0.0, 0.0), &look);
                }
            }
            if !reduced {
                for k in 0..SLASH_SPARKS {
                    if let Some((a, dist, size)) = slash_spark(k, age, half_arc, flip) {
                        let at = root + Vec3::Y * 0.15 + heading(a) * (reach * dist);
                        g.draw(gl, Mesh::Octahedron, &xform_rot(at, Vec3::splat(0.34 * size), t * 9.0, 0.0, 0.0), &Look::glow([1.0, 0.96, 0.78], 1.8).alpha(0.85));
                    }
                }
            }
            g.set_blend(gl, false);
        }
        // Ward and phase shells.
        if p.ward || p.phase > 0.0 {
            g.set_blend(gl, true);
            let c = if p.ward { [1.0, 0.85, 0.4] } else { [0.5, 0.7, 1.0] };
            g.draw(gl, Mesh::Sphere, &xform(base + Vec3::Y * 0.9, Vec3::splat(2.0 + 0.1 * (t * 6.0).sin())), &Look::glow(c, 1.0).alpha(0.25));
            g.set_blend(gl, false);
        }
        // Contact shadow.
        g.set_blend(gl, true);
        g.draw(gl, Mesh::Cylinder, &xform(Vec3::new(p.pos.x, 0.03, p.pos.z), Vec3::new(0.9, 0.02, 0.9)), &Look::flat([0.0, 0.0, 0.0]).alpha(0.4));
        g.set_blend(gl, false);
    }
}

fn sim_eye(_sim: &Sim) -> usize {
    EYE_CHOICE.load(std::sync::atomic::Ordering::Relaxed).min(EYES.len() - 1)
}

pub static EYE_CHOICE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

// ------------------------------------------------------------ the swing's flash
// Ported from the first Dreamscape's slash: same timings, pieces and sparks.

pub const SLASH_RAYS: usize = 21;
pub const SLASH_SWEEP: f32 = 0.14;
pub const SLASH_FADE: f32 = 0.16;
/// Each ray is three pieces end to end: (from, to) as fractions of its length, and width.
pub const SLASH_SEGMENTS: [(f32, f32, f32); 3] = [(0.0, 0.42, 0.55), (0.42, 0.80, 0.9), (0.80, 1.0, 1.5)];
pub const SLASH_SPARKS: usize = 9;
pub const SPARK_LIFE: f32 = 0.22;

pub struct Ray {
    pub angle: f32,
    pub width: f32,
    pub length: f32,
}

/// Ray `i` of `n` at `age` seconds into a swing: lit as the sweep reaches it, then narrowing away.
/// Reduced motion lights the whole fan at once.
pub fn slash_ray(i: usize, n: usize, age: f32, half_arc: f32, flip: bool, reduced: bool) -> Option<Ray> {
    let frac = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
    let since = age - if reduced { 0.0 } else { SLASH_SWEEP * frac };
    if !(0.0..SLASH_FADE).contains(&since) {
        return None;
    }
    let side = if flip { -1.0 } else { 1.0 };
    let width = (1.0 - since / SLASH_FADE).powf(1.5);
    Some(Ray { angle: side * (-half_arc + 2.0 * half_arc * frac), width, length: 0.85 + 0.15 * width })
}

/// Spark `k`: (angle, distance as a multiple of reach, size 0..1), or `None` before it leaves or after.
pub fn slash_spark(k: usize, age: f32, half_arc: f32, flip: bool) -> Option<(f32, f32, f32)> {
    let frac = k as f32 / (SLASH_SPARKS - 1) as f32;
    let since = age - SLASH_SWEEP * frac;
    if !(0.0..SPARK_LIFE).contains(&since) {
        return None;
    }
    let t = since / SPARK_LIFE;
    let side = if flip { -1.0 } else { 1.0 };
    Some((side * (-half_arc + 2.0 * half_arc * frac), 1.0 + 0.5 * t, 1.0 - t))
}

#[cfg(test)]
mod slash_tests {
    use super::*;

    #[test]
    fn the_fan_sweeps_across_then_fades() {
        let half = 1.0;
        // At the start only the first ray is lit; the last lights at the end of the sweep.
        assert!(slash_ray(0, SLASH_RAYS, 0.01, half, false, false).is_some());
        assert!(slash_ray(SLASH_RAYS - 1, SLASH_RAYS, 0.01, half, false, false).is_none());
        assert!(slash_ray(SLASH_RAYS - 1, SLASH_RAYS, SLASH_SWEEP + 0.01, half, false, false).is_some());
        // Flipped swings start on the other side.
        let a = slash_ray(0, SLASH_RAYS, 0.01, half, false, false).unwrap().angle;
        let b = slash_ray(0, SLASH_RAYS, 0.01, half, true, false).unwrap().angle;
        assert!(a < 0.0 && b > 0.0);
        // Everything is dark once the swing is over.
        let end = crate::sim::SWING_LIFE;
        assert!((0..SLASH_RAYS).all(|i| slash_ray(i, SLASH_RAYS, end, half, false, false).is_none()));
        assert!((0..SLASH_SPARKS).all(|k| slash_spark(k, end, half, false).is_none()));
        assert!((0..SLASH_RAYS).all(|i| slash_ray(i, SLASH_RAYS, 0.01, half, false, true).is_some()));
    }
}
