//! The moment-to-moment game: the dreamer, the foes, the nightmare, the
//! rules that make each dream different. Pure and deterministic (no GL), so
//! the whole thing runs headless in tests and for the autopilot.

use crate::dream::*;
use crate::rng::Rng;
use crate::run::{Ability, Bane, Boon, Combo, Run};
use dust_engine::glam::{Vec2, Vec3};
use std::collections::VecDeque;

pub const RADIUS: f32 = 0.32;
pub const BASE_SPEED: f32 = 6.0;
pub const GRAVITY: f32 = 26.0;
pub const JUMP_V: f32 = 9.0;
const MIMIC_DELAY: f32 = 3.0;
const CRUMBLE_AT: f32 = 1.0;
const CRUMBLE_BACK: f32 = 4.5;

#[derive(Clone, Debug)]
pub struct Mods {
    pub speed: f32,
    pub jump: f32,
    pub gravity: f32,
    pub sight: f32,
    pub foe_speed: f32,
    pub nerve_max: i32,
    pub extra_jumps: u32,
    pub sharp: i32,
    pub reach: f32,
    pub cd_mul: f32,
    pub anchor: bool,
    pub abilities: [Option<Ability>; 2],
    pub ghost_step: bool,
    pub skyhop: bool,
    pub lull: bool,
    pub dowsing: bool,
    pub glaive: bool,
    pub sense: f32,
    pub twists: Vec<Twist>,
    pub boss_hp: i32,
}

impl Mods {
    pub fn from_run(run: &Run, twists: &[Twist]) -> Mods {
        let combos = run.combos();
        let has = |c: Combo| combos.contains(&c);
        let banes = |b: Bane| run.banes.iter().filter(|x| **x == b).count() as i32;
        let mut speed = 1.0 + 0.10 * run.count(Boon::SwiftFeet) as f32;
        let mut jump = 1.0 + 0.12 * run.count(Boon::Spring) as f32;
        if has(Combo::Springheel) {
            speed += 0.05;
            jump += 0.05;
        }
        speed *= 0.9f32.powi(banes(Bane::Heavy));
        if run.perks.iter().any(|p| p == "long_stride") {
            speed *= 1.08;
        }
        let mut sight = 14.0 * 1.25f32.powi(run.count(Boon::WideEyes)) * 0.8f32.powi(banes(Bane::Dim));
        if twists.contains(&Twist::Blackout) {
            sight *= 0.55;
        }
        let mut foe = run.difficulty();
        if twists.contains(&Twist::Swarm) {
            foe *= 0.8;
        }
        if twists.contains(&Twist::Gilded) {
            foe *= 1.25;
        }
        let mut gravity = 1.0;
        let mut jmp = jump;
        if twists.contains(&Twist::LowGravity) {
            gravity *= 0.5;
            jmp *= 0.85;
        }
        Mods {
            speed,
            jump: jmp,
            gravity,
            sight,
            foe_speed: foe,
            nerve_max: run.nerve_max(),
            extra_jumps: run.count(Boon::DoubleJump) as u32,
            sharp: run.count(Boon::SharpEdge),
            reach: 2.4 + 0.5 * run.count(Boon::LongReach) as f32,
            cd_mul: 0.85f32.powi(run.count(Boon::Quicken)),
            anchor: run.has(Boon::DreamAnchor),
            abilities: run.abilities,
            ghost_step: has(Combo::GhostStep),
            skyhop: has(Combo::Skyhop),
            lull: has(Combo::Lull),
            dowsing: has(Combo::Dowsing),
            glaive: has(Combo::Glaive),
            sense: 12.0 * (1.0 + 0.5 * run.count(Boon::ShardSense) as f32),
            twists: twists.to_vec(),
            boss_hp: run.asc().boss_hp,
        }
    }
    pub fn plain() -> Mods {
        Mods::from_run(&Run::new(1, false, 0, false, vec![]), &[])
    }
    pub fn has_twist(&self, t: Twist) -> bool {
        self.twists.contains(&t)
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    /// Move intent in world axes: x right, y forward (-z). Unit length or less.
    pub mv: Vec2,
    /// Camera forward on the ground plane (for "seen" tests).
    pub view: Vec2,
    pub jump: bool,
    pub strike: bool,
    pub ability: [bool; 2],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ev {
    Jump,
    Land,
    Hit,
    Caught,
    Saved,
    Shard,
    Sigil,
    PortalOpen,
    Swing,
    StrikeHit,
    Kill,
    Ability(Ability),
    AbilityFail,
    Seen,
    Teleported,
    Fell,
    LoopReset,
    Calm,
    BossWindup,
    BossLunge,
    BossHurt,
    BossDown,
    Reached,
    WardBroke,
    Gate,
    Crumble,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Elite {
    None,
    Fast,
    Big,
}

#[derive(Clone, Debug)]
pub struct Foe {
    pub kind: FoeKind,
    pub pos: Vec3,
    pub home: Vec3,
    pub to: Vec3,
    pub spawn: Spawn,
    pub t: f32,
    pub hp: i32,
    pub stagger: f32,
    pub alert: f32,
    pub moving: bool,
    pub seen: bool,
    pub elite: Elite,
    pub dead: bool,
    pub unravel: f32,
    pub cool: f32,
    pub face: f32,
    pub beam: f32,
}

impl Foe {
    pub fn radius(&self) -> f32 {
        let r = match self.kind {
            FoeKind::Pacer => 0.75,
            FoeKind::Stalker => 0.7,
            FoeKind::Mimic => 0.6,
            FoeKind::Sentry => 0.6,
            FoeKind::Drifter => 0.75,
            FoeKind::Jester => 0.6,
        };
        if self.elite == Elite::Big {
            r * 1.45
        } else {
            r
        }
    }
    pub fn harmful(&self) -> bool {
        if self.dead || self.stagger > 0.0 {
            return false;
        }
        match self.kind {
            FoeKind::Pacer | FoeKind::Mimic | FoeKind::Drifter => true,
            FoeKind::Stalker => self.moving,
            FoeKind::Sentry | FoeKind::Jester => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BossState {
    Stalk,
    Windup,
    Lunge,
    Rest,
}

#[derive(Clone, Debug)]
pub struct Boss {
    pub pos: Vec3,
    pub hp: i32,
    pub hp_max: i32,
    pub state: BossState,
    pub t: f32,
    pub dir: Vec2,
    pub tier: u32,
    pub dead: bool,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub pos: Vec3,
    pub vy: f32,
    pub dir: Vec2,
    pub grounded: bool,
    pub coyote: f32,
    pub jumps_left: u32,
    pub iframes: f32,
    pub nerve: i32,
    pub dash: f32,
    pub phase: f32,
    pub float_t: f32,
    pub flare: f32,
    pub ward: bool,
    pub swing: f32,
    pub strike_cd: f32,
    pub cd: [f32; 2],
    pub last_safe: Vec3,
    safe_t: f32,
    pub anchor_used: bool,
    pub moving: bool,
    pub speed_now: f32,
    pub on_vein: bool,
    pub in_fog: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Mote {
    pub pos: Vec3,
    pub life: f32,
}

#[derive(Clone, Debug, Default)]
pub struct DreamStats {
    pub hits: u32,
    pub caught: u32,
    pub falls: u32,
    pub kills: u32,
    pub strikes: u32,
    pub abilities: u32,
    pub loops: u32,
    pub time_bonus: bool,
}

pub struct Sim {
    pub dream: Dream,
    pub mods: Mods,
    pub p: Player,
    pub foes: Vec<Foe>,
    pub boss: Option<Boss>,
    pub t: f32,
    pub shard_taken: bool,
    pub shard_pos: Vec3,
    pub sigils_taken: Vec<bool>,
    pub tiles: Vec<f32>,
    exempt: Vec<bool>,
    pub motes: Vec<Mote>,
    pub trail: VecDeque<(f32, Vec3)>,
    pub events: Vec<Ev>,
    pub stats: DreamStats,
    pub reached: bool,
    pub freeze: f32,
    pub call: f32,
    pub time_limit: Option<f32>,
    pub loop_t: f32,
    pub field: Vec<i32>,
    field_cell: Pos,
    field_age: f32,
    portal_was_open: bool,
    rng: Rng,
    stutter: f32,
    pub last_view: Vec2,
}

fn v3(c: (f32, f32), y: f32) -> Vec3 {
    Vec3::new(c.0, y, c.1)
}

pub fn cell_of(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (z / CELL).floor() as i32)
}

impl Sim {
    pub fn new(dream: Dream, mods: Mods, nerve: i32, seed: u64, long_run: bool, boss_tier: u32) -> Sim {
        let mut rng = Rng::new(seed ^ 0xA5A5);
        let start = v3(Dream::center(dream.start), 0.0);
        let mut foes = Vec::new();
        for s in &dream.spawns {
            let mut elite = Elite::None;
            if long_run && dream.depth >= 6 && s.kind == FoeKind::Pacer {
                let r = rng.f();
                elite = if r < 0.2 { Elite::Fast } else if r < 0.32 { Elite::Big } else { Elite::None };
            }
            foes.push(make_foe(*s, elite));
        }
        let boss = if dream.nightmare {
            let tier = boss_tier.max(1);
            let hp = 3 + tier as i32 + mods.boss_hp;
            Some(Boss { pos: v3(Dream::center((9, 8)), 0.0), hp, hp_max: hp, state: BossState::Stalk, t: 0.0, dir: Vec2::Y, tier, dead: false })
        } else {
            None
        };
        let n = dream.grid.w * dream.grid.h;
        let mut exempt = vec![false; n];
        let mut mark = |c: Pos, r: i32| {
            for dz in -r..=r {
                for dx in -r..=r {
                    let (x, z) = (c.0 as i32 + dx, c.1 as i32 + dz);
                    if x >= 0 && z >= 0 && (x as usize) < dream.grid.w && (z as usize) < dream.grid.h {
                        exempt[z as usize * dream.grid.w + x as usize] = true;
                    }
                }
            }
        };
        mark(dream.start, 1);
        mark(dream.portal, 1);
        mark(dream.shard, 1);
        for &c in &dream.route {
            if dream.theme.spec().feature == Feature::Sinking {
                mark(c, 0);
            }
        }
        let sigil_n = dream.sigils.len();
        let shard_pos = v3(Dream::center(dream.shard), 0.9);
        let hasty = mods.has_twist(Twist::Hasty);
        let limit = if hasty { Some(28.0 + dream.route.len() as f32 * 0.5) } else { None };
        let p = Player {
            pos: start, vy: 0.0, dir: Vec2::new(0.0, -1.0), grounded: true, coyote: 0.0, jumps_left: mods.extra_jumps,
            iframes: 1.0, nerve: nerve.clamp(1, mods.nerve_max), dash: 0.0, phase: 0.0, float_t: 0.0, flare: 0.0,
            ward: false, swing: 0.0, strike_cd: 0.0, cd: [0.0; 2], last_safe: start, safe_t: 0.0,
            anchor_used: false, moving: false, speed_now: 0.0, on_vein: false, in_fog: false,
        };
        let mut s = Sim {
            mods, p, foes, boss, t: 0.0, shard_taken: false, shard_pos, sigils_taken: vec![false; sigil_n],
            tiles: vec![-1.0; n], exempt, motes: vec![], trail: VecDeque::new(), events: vec![], stats: DreamStats::default(),
            reached: false, freeze: 0.0, call: 0.0, time_limit: limit, loop_t: 0.0, field: vec![], field_cell: (usize::MAX, 0),
            field_age: 9.0, portal_was_open: false, rng, dream, stutter: 0.0, last_view: Vec2::new(0.0, -1.0),
        };
        // Gilded dreams hand you the shard.
        if s.mods.has_twist(Twist::Gilded) {
            s.shard_taken = false;
        }
        s.refresh_field();
        s
    }

    // ------------------------------------------------------------ queries

    pub fn start_pos(&self) -> Vec3 {
        v3(Dream::center(self.dream.start), 0.0)
    }
    pub fn portal_pos(&self) -> Vec3 {
        v3(Dream::center(self.dream.portal), 0.0)
    }
    pub fn portal_open(&self) -> bool {
        if !self.dream.nightmare {
            return true;
        }
        self.sigils_taken.iter().all(|s| *s) || self.boss.as_ref().map_or(false, |b| b.dead)
    }
    pub fn sight(&self) -> f32 {
        self.mods.sight * if self.p.flare > 0.0 { 2.0 } else { 1.0 }
    }
    fn cell_idx(&self, cx: i32, cz: i32) -> Option<usize> {
        if cx < 0 || cz < 0 || cx >= self.dream.grid.w as i32 || cz >= self.dream.grid.h as i32 {
            None
        } else {
            Some(cz as usize * self.dream.grid.w + cx as usize)
        }
    }
    /// Is this floor cell currently gone (crumbled, sunk or dissolved)?
    pub fn gone(&self, cx: i32, cz: i32) -> bool {
        let Some(i) = self.cell_idx(cx, cz) else { return false };
        match self.dream.theme.spec().feature {
            Feature::Crumble => self.tiles[i] >= CRUMBLE_AT,
            Feature::Dissolve => self.tiles[i] >= 0.6,
            Feature::Sinking => {
                if self.exempt[i] {
                    return false;
                }
                let h = ((cx * 73 + cz * 151) % 97) as f32 * 0.13;
                (self.t * 0.55 + h).sin() > 0.86
            }
            _ => false,
        }
    }
    pub fn gate_closed(&self, g: &Gate) -> bool {
        (self.t * 1.1 + g.phase).sin() < -0.25
    }
    fn blocked(&self, cx: i32, cz: i32, cur: (i32, i32)) -> bool {
        match self.dream.grid.at(cx, cz) {
            Cell::Wall => return true,
            _ => {}
        }
        if (cx, cz) != cur {
            for g in &self.dream.gates {
                if self.gate_closed(g) && g.cells.contains(&(cx as usize, cz as usize)) {
                    return true;
                }
            }
        }
        false
    }
    pub fn supported(&self, x: f32, z: f32) -> bool {
        let (cx, cz) = cell_of(x, z);
        self.dream.grid.floor(cx, cz) && !self.gone(cx, cz)
    }
    fn solid_at(&self, x: f32, z: f32, cur: (i32, i32)) -> bool {
        for (ox, oz) in [(-RADIUS, -RADIUS), (RADIUS, -RADIUS), (-RADIUS, RADIUS), (RADIUS, RADIUS)] {
            let (cx, cz) = cell_of(x + ox, z + oz);
            if self.blocked(cx, cz, cur) {
                return true;
            }
        }
        false
    }

    fn refresh_field(&mut self) {
        let (cx, cz) = cell_of(self.p.pos.x, self.p.pos.z);
        if cx < 0 || cz < 0 {
            return;
        }
        let c = (cx as usize, cz as usize);
        if c.0 >= self.dream.grid.w || c.1 >= self.dream.grid.h || !self.dream.grid.floor(cx, cz) {
            return;
        }
        if c != self.field_cell || self.field_age > 0.6 {
            self.field = self.dream.grid.dists(c);
            self.field_cell = c;
            self.field_age = 0.0;
        }
    }

    // ------------------------------------------------------------ step

    pub fn take_events(&mut self) -> Vec<Ev> {
        std::mem::take(&mut self.events)
    }

    pub fn step(&mut self, inp: &Input, dt: f32) {
        // Keep the physics stable whatever the frame time.
        let mut left = dt.min(0.25);
        while left > 0.0 {
            let h = left.min(1.0 / 60.0);
            self.step_once(inp, h);
            left -= h;
        }
    }

    fn step_once(&mut self, inp: &Input, dt: f32) {
        if self.reached {
            return;
        }
        self.t += dt;
        self.field_age += dt;
        if inp.view.length() > 0.01 {
            self.last_view = inp.view;
        }
        let feature = self.dream.theme.spec().feature;
        // Timers.
        let p = &mut self.p;
        for c in p.cd.iter_mut() {
            *c = (*c - dt).max(0.0);
        }
        p.iframes = (p.iframes - dt).max(0.0);
        p.dash = (p.dash - dt).max(0.0);
        p.phase = (p.phase - dt).max(0.0);
        p.float_t = (p.float_t - dt).max(0.0);
        p.flare = (p.flare - dt).max(0.0);
        p.swing = (p.swing - dt).max(0.0);
        p.strike_cd = (p.strike_cd - dt).max(0.0);
        self.freeze = (self.freeze - dt).max(0.0);
        self.call = (self.call - dt).max(0.0);
        // Stuttering dreams freeze foes for a second every few seconds.
        if self.mods.has_twist(Twist::Frozen) {
            self.stutter += dt;
            if self.stutter > 5.0 {
                self.stutter = 0.0;
                self.freeze = self.freeze.max(1.0);
            }
        }
        self.refresh_field();

        // ---- abilities and strike
        for slot in 0..2 {
            if inp.ability[slot] {
                self.use_ability(slot);
            }
        }
        if inp.strike && self.p.strike_cd <= 0.0 {
            self.do_strike();
        }

        // ---- movement
        self.move_player(inp, dt, feature);

        // ---- tiles
        match feature {
            Feature::Crumble | Feature::Dissolve => {
                let (cx, cz) = cell_of(self.p.pos.x, self.p.pos.z);
                if self.p.grounded {
                    if let Some(i) = self.cell_idx(cx, cz) {
                        if !self.exempt[i] && self.tiles[i] < 0.0 {
                            self.tiles[i] = 0.0;
                            self.events.push(Ev::Crumble);
                        }
                    }
                }
                let back = if feature == Feature::Dissolve { 5.0 } else { CRUMBLE_BACK };
                for t in self.tiles.iter_mut() {
                    if *t >= 0.0 {
                        *t += dt;
                        if *t >= back {
                            *t = -1.0;
                        }
                    }
                }
            }
            _ => {}
        }

        // ---- trail for mimics and echo
        self.trail.push_back((self.t, self.p.pos));
        while self.trail.front().map_or(false, |f| f.0 < self.t - MIMIC_DELAY - 1.0) {
            self.trail.pop_front();
        }

        // ---- foes, boss
        self.update_foes(dt);
        self.update_boss(dt);

        // ---- pickups
        self.update_pickups(dt);

        // ---- loop feature
        if feature == Feature::Loop {
            self.loop_t += dt;
            if self.loop_t >= self.loop_period() {
                self.loop_t = 0.0;
                self.stats.loops += 1;
                self.events.push(Ev::LoopReset);
                self.reset_positions();
            }
        }

        // ---- portal
        let open = self.portal_open();
        if open && !self.portal_was_open && self.dream.nightmare {
            self.events.push(Ev::PortalOpen);
        }
        self.portal_was_open = open;
        if open {
            let d = (self.p.pos - self.portal_pos()).truncate_xz();
            if d.length() < 1.2 && self.p.pos.y < 1.2 {
                self.reached = true;
                if let Some(l) = self.time_limit {
                    self.stats.time_bonus = self.t <= l;
                }
                self.events.push(Ev::Reached);
            }
        }
    }

    /// Seconds between resets: long enough to walk the route and back out.
    pub fn loop_period(&self) -> f32 {
        (self.dream.route.len() as f32 * 0.6 + 12.0).max(20.0)
    }

    fn reset_positions(&mut self) {
        let s = self.start_pos();
        self.p.pos = s;
        self.p.vy = 0.0;
        self.p.last_safe = s;
        self.p.iframes = 1.2;
        let spawns: Vec<_> = self.foes.iter().filter(|f| !f.dead).map(|f| (f.spawn, f.elite, f.hp)).collect();
        self.foes.retain(|f| f.dead);
        for (s, e, hp) in spawns {
            let mut f = make_foe(s, e);
            f.hp = hp;
            self.foes.push(f);
        }
        for t in self.tiles.iter_mut() {
            *t = -1.0;
        }
        self.trail.clear();
        if let Some(b) = self.boss.as_mut() {
            if !b.dead {
                b.pos = v3(Dream::center((9, 8)), 0.0);
                b.state = BossState::Stalk;
                b.t = 0.0;
            }
        }
    }

    // ------------------------------------------------------------ player

    fn move_player(&mut self, inp: &Input, dt: f32, feature: Feature) {
        let cur = cell_of(self.p.pos.x, self.p.pos.z);
        let mut dir = inp.mv;
        if self.mods.has_twist(Twist::Mirrored) {
            dir.x = -dir.x;
        }
        if dir.length() > 1.0 {
            dir = dir.normalize();
        }
        let mut speed = BASE_SPEED * self.mods.speed;
        let mut mul = 1.0;
        if self.mods.has_twist(Twist::Flooded) {
            mul *= 0.7;
        }
        let ci = self.cell_idx(cur.0, cur.1);
        self.p.on_vein = ci.map_or(false, |i| self.dream.veins[i]);
        self.p.in_fog = ci.map_or(false, |i| self.dream.fog[i]);
        if self.p.on_vein {
            mul *= 1.35;
        }
        if self.p.in_fog {
            mul *= 0.6;
        }
        if feature == Feature::Drift {
            mul *= 1.0;
        }
        speed *= mul;
        if self.p.dash > 0.0 {
            let d = if self.p.dir.length() > 0.01 { self.p.dir } else { Vec2::new(0.0, -1.0) };
            dir = d;
            speed = BASE_SPEED * 3.4 * self.mods.speed;
        }
        let moving = dir.length() > 0.05;
        self.p.moving = moving;
        self.p.speed_now = if moving { speed * dir.length() } else { 0.0 };
        if moving {
            let d = dir.normalize();
            self.p.dir = Vec2::new(d.x, -d.y);
        }
        // Convert intent (x right, y forward = -z) to world.
        let wv = Vec2::new(dir.x, -dir.y) * speed;
        let mut nx = self.p.pos.x + wv.x * dt;
        let mut nz = self.p.pos.z + wv.y * dt;
        // Axis-separated collision against walls and closed gates.
        if self.solid_at(nx, self.p.pos.z, cur) {
            nx = self.p.pos.x;
        }
        if self.solid_at(nx, nz, cur) {
            nz = self.p.pos.z;
        }
        // Falling into the side of a floor tile you are below is not allowed.
        if self.p.pos.y < -0.45 && (self.supported(nx, nz)) && !self.supported(self.p.pos.x, self.p.pos.z) {
            nx = self.p.pos.x;
            nz = self.p.pos.z;
        }
        self.p.pos.x = nx;
        self.p.pos.z = nz;

        // Vertical.
        let was_grounded = self.p.grounded;
        let supported = self.supported(nx, nz);
        if was_grounded || self.p.coyote > 0.0 {
            self.p.coyote = if was_grounded { 0.1 } else { self.p.coyote - dt };
        }
        if inp.jump {
            let can_ground = was_grounded || self.p.coyote > 0.0;
            let air = self.p.float_t > 0.0 || self.p.jumps_left > 0;
            if can_ground {
                self.p.vy = JUMP_V * self.mods.jump;
                self.p.grounded = false;
                self.p.coyote = 0.0;
                self.events.push(Ev::Jump);
            } else if air {
                if self.p.float_t <= 0.0 {
                    self.p.jumps_left -= 1;
                }
                self.p.vy = JUMP_V * 0.85 * self.mods.jump;
                self.events.push(Ev::Jump);
            }
        }
        let mut g = GRAVITY * self.mods.gravity;
        if self.p.float_t > 0.0 {
            g *= 0.3;
        }
        self.p.vy -= g * dt;
        self.p.pos.y += self.p.vy * dt;
        if supported && self.p.pos.y <= 0.0 && self.p.vy <= 0.0 && self.p.pos.y > -0.45 {
            if !was_grounded && self.p.vy < -6.0 {
                self.events.push(Ev::Land);
            }
            self.p.pos.y = 0.0;
            self.p.vy = 0.0;
            self.p.grounded = true;
            self.p.jumps_left = self.mods.extra_jumps;
        } else {
            self.p.grounded = false;
        }
        // Remember the last solid ground.
        if self.p.grounded {
            self.p.safe_t += dt;
            let (cx, cz) = cell_of(nx, nz);
            let safe_cell = DIRS.iter().all(|(dx, dz)| self.dream.grid.at(cx + dx, cz + dz) != Cell::Void) && !self.gone(cx, cz);
            if self.p.safe_t > 0.3 && safe_cell {
                self.p.last_safe = self.p.pos;
                self.p.safe_t = 0.0;
            }
        }
        if self.p.pos.y < -10.0 {
            self.stats.falls += 1;
            self.events.push(Ev::Fell);
            self.p.pos = self.p.last_safe;
            self.p.vy = 0.0;
            self.p.iframes = 1.2;
        }
    }

    fn use_ability(&mut self, slot: usize) {
        let Some(a) = self.mods.abilities[slot] else { return };
        if self.p.cd[slot] > 0.0 {
            return;
        }
        let mut cd = a.cooldown() * self.mods.cd_mul;
        match a {
            Ability::Dash => {
                self.p.dash = 0.28;
                if self.mods.ghost_step {
                    self.p.phase = self.p.phase.max(0.6);
                }
            }
            Ability::Blink => {
                let d = if self.p.dir.length() > 0.01 { self.p.dir.normalize() } else { Vec2::new(0.0, -1.0) };
                let mut done = false;
                for dist in [3.0, 2.4, 1.8, 1.2] {
                    let n = self.p.pos + Vec3::new(d.x, 0.0, d.y) * dist;
                    let cur = cell_of(self.p.pos.x, self.p.pos.z);
                    if self.supported(n.x, n.z) && !self.solid_at(n.x, n.z, cur) {
                        self.p.pos.x = n.x;
                        self.p.pos.z = n.z;
                        done = true;
                        break;
                    }
                }
                if !done {
                    self.events.push(Ev::AbilityFail);
                    return;
                }
                if self.mods.skyhop {
                    cd *= 0.65;
                }
            }
            Ability::Stillness => {
                self.freeze = if self.mods.lull { 4.5 } else { 3.0 };
            }
            Ability::Phase => self.p.phase = 3.5,
            Ability::ShardCall => {
                self.call = 5.0;
            }
            Ability::Float => self.p.float_t = 4.0,
            Ability::Flare => self.p.flare = 6.0,
            Ability::Ward => self.p.ward = true,
        }
        self.p.cd[slot] = cd;
        self.stats.abilities += 1;
        self.events.push(Ev::Ability(a));
    }

    fn do_strike(&mut self) {
        self.p.strike_cd = 0.45;
        self.p.swing = 0.22;
        self.stats.strikes += 1;
        self.events.push(Ev::Swing);
        let origin = self.p.pos;
        let dir = if self.p.dir.length() > 0.01 { self.p.dir.normalize() } else { Vec2::new(0.0, -1.0) };
        let reach = self.mods.reach;
        let (sharp, glaive) = (self.mods.sharp, self.mods.glaive);
        let mut hit_any = false;
        for i in 0..self.foes.len() {
            let f = &mut self.foes[i];
            if f.dead {
                continue;
            }
            let to = Vec2::new(f.pos.x - origin.x, f.pos.z - origin.z);
            let d = to.length();
            if d > reach + f.radius() || (d > 0.4 && to.normalize().dot(dir) < 0.2) {
                continue;
            }
            let mut dmg = 1;
            if f.stagger > 0.0 {
                dmg += sharp.min(2);
            }
            if glaive {
                dmg += 1;
            }
            f.hp -= dmg;
            f.stagger = 1.3;
            let push = if d > 0.01 { to / d } else { dir };
            f.pos.x += push.x * 1.1;
            f.pos.z += push.y * 1.1;
            hit_any = true;
            if f.hp <= 0 {
                f.dead = true;
                f.unravel = 0.7;
                self.stats.kills += 1;
                self.events.push(Ev::Kill);
                if self.rng.chance(0.4) {
                    let pos = f.pos;
                    self.motes.push(Mote { pos, life: 14.0 });
                }
            }
        }
        if let Some(b) = self.boss.as_mut() {
            let to = Vec2::new(b.pos.x - origin.x, b.pos.z - origin.z);
            if !b.dead && b.state == BossState::Rest && to.length() < reach + 1.2 {
                b.hp -= 1 + if glaive { 1 } else { 0 };
                hit_any = true;
                self.events.push(Ev::BossHurt);
                if b.hp <= 0 {
                    b.dead = true;
                    self.events.push(Ev::BossDown);
                }
            }
        }
        if hit_any {
            self.events.push(Ev::StrikeHit);
        }
    }

    pub fn damage(&mut self, from: Vec3) {
        let p = &mut self.p;
        if p.iframes > 0.0 || p.phase > 0.0 || p.dash > 0.0 {
            return;
        }
        if p.ward {
            p.ward = false;
            p.iframes = 1.0;
            self.events.push(Ev::WardBroke);
            return;
        }
        p.nerve -= 1;
        p.iframes = 1.2;
        self.stats.hits += 1;
        // Knock back along the line from the foe.
        let away = Vec2::new(p.pos.x - from.x, p.pos.z - from.z);
        if away.length() > 0.01 {
            let a = away.normalize() * 1.0;
            let (nx, nz) = (p.pos.x + a.x, p.pos.z + a.y);
            let cur = cell_of(p.pos.x, p.pos.z);
            let snapshot = (nx, nz);
            if !self.solid_at(snapshot.0, snapshot.1, cur) && self.supported(snapshot.0, snapshot.1) {
                self.p.pos.x = snapshot.0;
                self.p.pos.z = snapshot.1;
            }
        }
        self.events.push(Ev::Hit);
        if self.p.nerve <= 0 {
            if self.mods.anchor && !self.p.anchor_used {
                self.p.anchor_used = true;
                self.p.nerve = 1;
                self.p.iframes = 2.0;
                self.events.push(Ev::Saved);
            } else {
                self.stats.caught += 1;
                self.events.push(Ev::Caught);
                self.p.nerve = self.mods.nerve_max.min(2).max(1);
                self.reset_positions();
            }
        }
    }

    // ------------------------------------------------------------ foes

    fn seen_by_player(&self, pos: Vec3, view: Vec2) -> bool {
        let to = Vec2::new(pos.x - self.p.pos.x, pos.z - self.p.pos.z);
        let d = to.length();
        if d > self.sight() {
            return false;
        }
        if d < 1.2 {
            return true;
        }
        view.normalize_or_zero().dot(to / d) > -0.1
    }

    fn update_foes(&mut self, dt: f32) {
        let frozen_all = self.freeze > 0.0;
        let diff = self.mods.foe_speed;
        let ppos = self.p.pos;
        let view = self.last_view;
        let grid_w = self.dream.grid.w;
        let t = self.t;
        let mut alerts: Vec<Vec3> = vec![];
        let mut touches: Vec<(usize, Vec3)> = vec![];
        let mut tele = false;
        for i in 0..self.foes.len() {
            if self.foes[i].dead {
                self.foes[i].unravel -= dt;
                continue;
            }
            self.foes[i].stagger = (self.foes[i].stagger - dt).max(0.0);
            self.foes[i].alert = (self.foes[i].alert - dt).max(0.0);
            self.foes[i].cool = (self.foes[i].cool - dt).max(0.0);
            self.foes[i].moving = false;
            if frozen_all || self.foes[i].stagger > 0.0 {
                continue;
            }
            let kind = self.foes[i].kind;
            let mut speed = diff * if self.foes[i].alert > 0.0 { 1.4 } else { 1.0 };
            if self.foes[i].elite == Elite::Fast {
                speed *= 1.6;
            }
            match kind {
                FoeKind::Pacer => {
                    let len = (self.foes[i].to - self.foes[i].home).length().max(0.5);
                    self.foes[i].t += dt * 2.0 * speed / len;
                    let ph = self.foes[i].t + self.foes[i].spawn.phase * 0.1;
                    let u = 0.5 - 0.5 * (ph * std::f32::consts::PI).cos();
                    let old = self.foes[i].pos;
                    self.foes[i].pos = self.foes[i].home.lerp(self.foes[i].to, u);
                    self.foes[i].moving = true;
                    let d = self.foes[i].pos - old;
                    if d.length() > 1e-4 {
                        self.foes[i].face = d.x.atan2(d.z);
                    }
                }
                FoeKind::Drifter => {
                    self.foes[i].t += dt * 0.8 * speed;
                    let u = 0.5 - 0.5 * (self.foes[i].t * std::f32::consts::PI + self.foes[i].spawn.phase).cos();
                    self.foes[i].pos = self.foes[i].home.lerp(self.foes[i].to, u);
                    self.foes[i].pos.y = 0.6 + 0.2 * (t * 2.0 + self.foes[i].spawn.phase).sin();
                    self.foes[i].moving = true;
                }
                FoeKind::Stalker => {
                    let seen = self.seen_by_player(self.foes[i].pos, view);
                    if seen != self.foes[i].seen {
                        self.foes[i].seen = seen;
                    }
                    let d = Vec2::new(self.foes[i].pos.x - ppos.x, self.foes[i].pos.z - ppos.z).length();
                    if !seen && d < self.sight() * 1.6 {
                        self.foes[i].moving = true;
                        let target = self.chase_target(self.foes[i].pos, ppos, grid_w);
                        let mv = Vec3::new(target.x - self.foes[i].pos.x, 0.0, target.z - self.foes[i].pos.z);
                        let step = (BASE_SPEED * 0.62 * speed * dt).min(mv.length());
                        if mv.length() > 1e-4 {
                            let m = mv.normalize() * step;
                            self.foes[i].pos += m;
                            self.foes[i].face = mv.x.atan2(mv.z);
                        }
                    }
                }
                FoeKind::Mimic => {
                    if t > MIMIC_DELAY {
                        let want = t - MIMIC_DELAY;
                        let mut pos = self.foes[i].pos;
                        for (ts, p) in self.trail.iter() {
                            if *ts >= want {
                                pos = *p;
                                break;
                            }
                        }
                        let from = self.foes[i].pos;
                        let mv = pos - from;
                        if mv.length() > 1e-4 {
                            self.foes[i].face = mv.x.atan2(mv.z);
                        }
                        self.foes[i].pos = Vec3::new(pos.x, 0.0, pos.z);
                        self.foes[i].moving = true;
                    }
                }
                FoeKind::Sentry => {
                    self.foes[i].beam = t * 0.9 * speed.min(1.5) + self.foes[i].spawn.phase;
                    let to = Vec2::new(ppos.x - self.foes[i].pos.x, ppos.z - self.foes[i].pos.z);
                    let d = to.length();
                    if d < self.sight() * 0.9 && d > 0.1 {
                        let ang = to.y.atan2(to.x);
                        let mut diff_a = (ang - self.foes[i].beam).rem_euclid(std::f32::consts::TAU);
                        if diff_a > std::f32::consts::PI {
                            diff_a -= std::f32::consts::TAU;
                        }
                        if diff_a.abs() < 0.3 && self.p.phase <= 0.0 {
                            self.foes[i].seen = true;
                            alerts.push(self.foes[i].pos);
                        } else {
                            self.foes[i].seen = false;
                        }
                    }
                }
                FoeKind::Jester => {
                    self.foes[i].t += dt;
                    let a = self.foes[i].t * 0.7 + self.foes[i].spawn.phase;
                    let home = self.foes[i].home;
                    self.foes[i].pos = home + Vec3::new(a.cos() * 1.4, 0.0, (a * 1.3).sin() * 1.4);
                    self.foes[i].moving = true;
                    // Keep it on floor.
                    if !self.dream.grid.floor(cell_of(self.foes[i].pos.x, self.foes[i].pos.z).0, cell_of(self.foes[i].pos.x, self.foes[i].pos.z).1) {
                        self.foes[i].pos = home;
                    }
                }
            }
            // Contact.
            let f = &self.foes[i];
            let d = Vec2::new(f.pos.x - ppos.x, f.pos.z - ppos.z).length();
            let dy = (f.pos.y - ppos.y).abs();
            if d < f.radius() + 0.32 && dy < 1.4 {
                if f.harmful() {
                    touches.push((i, f.pos));
                } else if f.kind == FoeKind::Jester && f.cool <= 0.0 && f.stagger <= 0.0 {
                    tele = true;
                    self.foes[i].cool = 3.0;
                }
            }
        }
        for a in alerts {
            self.events.push(Ev::Seen);
            for f in self.foes.iter_mut() {
                if f.kind == FoeKind::Pacer && (f.pos - a).length() < 14.0 {
                    f.alert = 4.0;
                }
            }
        }
        if tele {
            self.teleport_player();
        }
        if let Some((_, from)) = touches.first().copied() {
            self.damage(from);
        }
    }

    pub fn teleport_player(&mut self) {
        let (cx, cz) = cell_of(self.p.pos.x, self.p.pos.z);
        let mut options = vec![];
        for dz in -4i32..=4 {
            for dx in -4i32..=4 {
                let (x, z) = (cx + dx, cz + dz);
                let d = dx.abs() + dz.abs();
                if (3..=5).contains(&d) && self.dream.grid.floor(x, z) && !self.gone(x, z) && (x as usize, z as usize) != self.dream.portal {
                    options.push((x, z));
                }
            }
        }
        if options.is_empty() {
            return;
        }
        let (x, z) = options[self.rng.below(options.len())];
        let c = Dream::center((x as usize, z as usize));
        self.p.pos = Vec3::new(c.0, 0.0, c.1);
        self.p.last_safe = self.p.pos;
        self.p.iframes = 1.0;
        self.events.push(Ev::Teleported);
    }

    fn chase_target(&self, pos: Vec3, ppos: Vec3, _w: usize) -> Vec3 {
        let (cx, cz) = cell_of(pos.x, pos.z);
        let g = &self.dream.grid;
        if cx < 0 || cz < 0 || cx as usize >= g.w || cz as usize >= g.h || self.field.is_empty() {
            return ppos;
        }
        let here = self.field[g.idx(cx as usize, cz as usize)];
        if here <= 0 {
            return ppos;
        }
        let mut best = (here, None);
        for (dx, dz) in DIRS {
            let (nx, nz) = (cx + dx, cz + dz);
            if g.floor(nx, nz) {
                let d = self.field[g.idx(nx as usize, nz as usize)];
                if d >= 0 && d < best.0 {
                    best = (d, Some((nx as usize, nz as usize)));
                }
            }
        }
        match best.1 {
            Some(c) => v3(Dream::center(c), 0.0),
            None => pos,
        }
    }

    // ------------------------------------------------------------ boss

    fn update_boss(&mut self, dt: f32) {
        let ppos = self.p.pos;
        let freeze = self.freeze > 0.0;
        let diff = self.mods.foe_speed;
        let Some(mut b) = self.boss.take() else { return };
        if b.dead {
            self.boss = Some(b);
            return;
        }
        if !freeze {
            b.t += dt;
        }
        let to = Vec2::new(ppos.x - b.pos.x, ppos.z - b.pos.z);
        let d = to.length();
        let dir = if d > 0.01 { to / d } else { b.dir };
        let mut touch = false;
        if !freeze {
            match b.state {
                BossState::Stalk => {
                    let spd = BASE_SPEED * (0.55 + 0.08 * b.tier as f32).min(0.9) * diff.min(1.6);
                    b.dir = dir;
                    self.move_boss(&mut b, dir * spd * dt);
                    if b.t > 3.0 || d < 4.0 {
                        b.state = BossState::Windup;
                        b.t = 0.0;
                        self.events.push(Ev::BossWindup);
                    }
                    touch = d < 1.4;
                }
                BossState::Windup => {
                    b.dir = dir;
                    let wind = (0.9 - 0.05 * b.tier as f32).max(0.5);
                    if b.t >= wind {
                        b.state = BossState::Lunge;
                        b.t = 0.0;
                        self.events.push(Ev::BossLunge);
                    }
                }
                BossState::Lunge => {
                    let mv = b.dir * 12.0 * dt;
                    self.move_boss(&mut b, mv);
                    touch = d < 1.6;
                    if b.t >= 0.55 {
                        b.state = BossState::Rest;
                        b.t = 0.0;
                    }
                }
                BossState::Rest => {
                    if b.t >= 2.4 {
                        b.state = BossState::Stalk;
                        b.t = 0.0;
                    }
                }
            }
        }
        let bpos = b.pos;
        self.boss = Some(b);
        if touch {
            self.damage(bpos);
        }
    }

    fn move_boss(&self, b: &mut Boss, mv: Vec2) {
        let cur = cell_of(b.pos.x, b.pos.z);
        let nx = b.pos.x + mv.x;
        if !self.solid_at_r(nx, b.pos.z, cur, 0.7) {
            b.pos.x = nx;
        }
        let nz = b.pos.z + mv.y;
        if !self.solid_at_r(b.pos.x, nz, cur, 0.7) {
            b.pos.z = nz;
        }
    }

    fn solid_at_r(&self, x: f32, z: f32, cur: (i32, i32), r: f32) -> bool {
        for (ox, oz) in [(-r, -r), (r, -r), (-r, r), (r, r)] {
            let (cx, cz) = cell_of(x + ox, z + oz);
            if self.dream.grid.at(cx, cz) == Cell::Wall && (cx, cz) != cur {
                return true;
            }
        }
        false
    }

    // ------------------------------------------------------------ pickups

    fn update_pickups(&mut self, dt: f32) {
        // Shard call drags the shard toward you.
        if self.call > 0.0 && !self.shard_taken {
            let to = self.p.pos + Vec3::Y * 0.9 - self.shard_pos;
            if to.length() < 24.0 && to.length() > 0.05 {
                let step = (to.normalize() * 4.5 * dt).clamp_length_max(to.length());
                let np = self.shard_pos + step;
                let (cx, cz) = cell_of(np.x, np.z);
                if self.dream.grid.at(cx, cz) != Cell::Wall {
                    self.shard_pos = np;
                }
            }
        }
        if !self.shard_taken && !self.dream.nightmare && (self.p.pos + Vec3::Y * 0.9 - self.shard_pos).length() < 1.25 {
            self.shard_taken = true;
            self.events.push(Ev::Shard);
        }
        for i in 0..self.sigils_taken.len() {
            if !self.sigils_taken[i] {
                let c = Dream::center(self.dream.sigils[i]);
                if (self.p.pos - v3(c, 0.0)).truncate_xz().length() < 1.2 {
                    self.sigils_taken[i] = true;
                    self.events.push(Ev::Sigil);
                }
            }
        }
        let mut i = 0;
        while i < self.motes.len() {
            self.motes[i].life -= dt;
            let m = self.motes[i];
            if (m.pos - self.p.pos).truncate_xz().length() < 1.1 && self.p.nerve < self.mods.nerve_max {
                self.p.nerve += 1;
                self.events.push(Ev::Calm);
                self.motes.swap_remove(i);
            } else if m.life <= 0.0 {
                self.motes.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Is the shard worth drawing through the walls right now?
    pub fn shard_visible_far(&self) -> bool {
        if self.shard_taken {
            return false;
        }
        let d = (self.shard_pos - self.p.pos).length();
        d < self.mods.sense * if self.mods.dowsing { 3.0 } else { 1.0 } || self.mods.has_twist(Twist::Blackout)
    }
}

// Small helper for Vec3 -> ground plane distance.
trait TruncateXz {
    fn truncate_xz(self) -> Vec2;
}
impl TruncateXz for Vec3 {
    fn truncate_xz(self) -> Vec2 {
        Vec2::new(self.x, self.z)
    }
}

fn make_foe(s: Spawn, elite: Elite) -> Foe {
    let pos = v3(Dream::center(s.cell), if s.kind == FoeKind::Drifter { 0.6 } else { 0.0 });
    let to = v3(Dream::center(s.to), pos.y);
    Foe {
        kind: s.kind, pos, home: pos, to, spawn: s, t: 0.0, hp: s.kind.hp() + if elite == Elite::Big { 1 } else { 0 },
        stagger: 0.0, alert: 0.0, moving: false, seen: false, elite, dead: false, unravel: 0.0, cool: 0.0, face: 0.0, beam: s.phase,
    }
}
