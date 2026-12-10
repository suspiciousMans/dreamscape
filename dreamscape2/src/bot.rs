//! The autopilot: walks the generated route like a patient player. Used by
//! the tests (to prove every dream can be finished) and by
//! `DREAMSCAPE_AUTOPILOT=1` (an end-to-end run of the real game).

use crate::dream::*;
use crate::sim::*;
use dust_engine::glam::Vec2;

pub struct Bot {
    pub want_shard: bool,
    wait: f32,
    pub waited: f32,
    last_floor: Option<Pos>,
}

impl Bot {
    pub fn new(want_shard: bool) -> Self {
        Bot { want_shard, wait: 0.0, waited: 0.0, last_floor: None }
    }

    fn target(&self, s: &Sim) -> Pos {
        if s.dream.nightmare {
            for (i, taken) in s.sigils_taken.iter().enumerate() {
                if !taken {
                    return s.dream.sigils[i];
                }
            }
            return s.dream.portal;
        }
        if self.want_shard && !s.shard_taken {
            return s.dream.shard;
        }
        s.dream.portal
    }

    pub fn act(&mut self, s: &Sim, dt: f32) -> Input {
        let mut inp = Input::default();
        let p = s.p.pos;
        let (cx, cz) = cell_of(p.x, p.z);
        inp.view = Vec2::new(0.0, -1.0);
        let mut here = (cx.max(0) as usize, cz.max(0) as usize);
        if s.p.grounded && s.dream.grid.floor(cx, cz) {
            self.last_floor = Some(here);
        } else if let Some(l) = self.last_floor {
            // In the air (or over a gap): keep heading for the landing.
            here = l;
        }
        let airborne = !s.p.grounded;
        let target = self.target(s);
        let Some(path) = s.dream.grid.path(here, target).or_else(|| s.dream.grid.path(s.dream.start, target)) else {
            return inp;
        };
        // Strike anything harmful that is close and in front.
        for f in &s.foes {
            if f.dead || !f.harmful() && f.kind != FoeKind::Sentry {
                continue;
            }
            let to = Vec2::new(f.pos.x - p.x, f.pos.z - p.z);
            if to.length() < 2.0 && s.p.strike_cd <= 0.0 {
                inp.strike = true;
            }
        }
        // The stranger foes are fought, not waited out: face them and swing.
        let mut fight: Option<Vec2> = None;
        for f in &s.foes {
            if f.dead || !f.kind.is_extra() || f.kind == FoeKind::Moths && f.st != 2 {
                continue;
            }
            let to = Vec2::new(f.pos.x - p.x, f.pos.z - p.z);
            if to.length() < 2.8 && (f.stagger <= 0.0 || f.kind == FoeKind::Leech) {
                fight = Some(to);
                if f.kind != FoeKind::Mask || f.aim > 0.0 || f.st == 2 {
                    inp.strike = s.p.strike_cd <= 0.0;
                }
            }
        }
        if s.p.leech.is_some() {
            inp.jump = (s.t * 6.0) as i32 % 2 == 0;
        }

        if let Some(b) = &s.boss {
            let to = Vec2::new(b.pos.x - p.x, b.pos.z - p.z);
            if !b.dead && b.state == BossState::Rest && to.length() < 3.2 {
                // Close in on the resting hunter and swing.
                let d = to.normalize_or_zero();
                inp.mv = Vec2::new(d.x, -d.y);
                inp.strike = to.length() < 2.6;
                return inp;
            }
            if !b.dead && b.state != BossState::Rest && to.length() < 6.0 {
                // Keep away from a hunter that is not resting.
                let d = -to.normalize_or_zero();
                inp.mv = Vec2::new(d.x, -d.y);
                return inp;
            }
        }
        let next = if path.len() > 1 { path[1] } else { path[0] };
        let nc = Dream::center(next);
        let mut goal = Vec2::new(nc.0, nc.1);
        if path.len() == 1 {
            let c = Dream::center(target);
            goal = Vec2::new(c.0, c.1);
        }
        // A jump: the next cell is two away across a void.
        let jump_step = path.len() > 1 && (next.0 as i32 - here.0 as i32).abs() + (next.1 as i32 - here.1 as i32).abs() == 2;
        let to = goal - Vec2::new(p.x, p.z);
        let dir = to.normalize_or_zero();
        let mut mv = Vec2::new(dir.x, -dir.y);
        if jump_step && !airborne {
            // Run up to the edge, then jump.
            let center = Dream::center(here);
            let toward = Vec2::new((next.0 as i32 - here.0 as i32).signum() as f32, (next.1 as i32 - here.1 as i32).signum() as f32);
            let edge = Vec2::new(center.0, center.1) + toward * (CELL * 0.5 - 0.5);
            let along = (Vec2::new(p.x, p.z) - edge).dot(toward);
            if along >= 0.0 {
                inp.jump = true;
            }
        }
        // Patience: do not walk into a pacer or a drifter.
        let ahead = Vec2::new(p.x, p.z) + dir * 3.2;
        let mut blocked = false;
        for f in &s.foes {
            if f.dead || !f.harmful() || !matches!(f.kind, FoeKind::Pacer | FoeKind::Drifter | FoeKind::Stalker) {
                continue;
            }
            let fp = Vec2::new(f.pos.x, f.pos.z);
            if (fp - ahead).length() < f.radius() + 1.9 || (fp - Vec2::new(p.x, p.z)).length() < f.radius() + 1.4 {
                blocked = true;
            }
        }
        if let Some(b) = &s.boss {
            if !b.dead && Vec2::new(b.pos.x - p.x, b.pos.z - p.z).length() < 4.0 {
                blocked = false;
            }
        }
        if blocked && self.wait < 5.0 && !jump_step {
            self.wait += dt;
            self.waited += dt;
            mv = Vec2::ZERO;
        } else if !blocked {
            self.wait = 0.0;
        } else {
            self.wait = 0.0;
        }
        if s.p.nerve <= 1 {
            // Use abilities when in trouble.
            inp.ability = [true; SLOTS];
        }
        if s.dream.theme.spec().feature == crate::dream::Feature::Gale {
            // Lean into the wind.
            mv.y += s.gale_push() / (crate::sim::BASE_SPEED * s.mods.speed);
        }
        inp.mv = match fight {
            Some(to) if s.p.leech.is_none() && s.p.strike_cd > 0.1 => {
                let d = to.normalize_or_zero();
                Vec2::new(d.x, -d.y) * 0.35
            }
            _ => mv,
        };
        inp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::Run;

    /// Plays one dream with the bot; returns (seconds, hits, caught, falls).
    pub fn play(theme: Theme, depth: u32, seed: u64, nightmare: bool) -> (bool, f32, DreamStatsLite) {
        let run = {
            let mut r = Run::new(seed, true, 0, false, vec![]);
            r.depth = depth;
            r
        };
        let dream = generate(theme, depth, seed, false, nightmare);
        let mods = Mods::from_run(&run, &[]);
        let mut sim = Sim::new(dream, mods, 3, seed, true, depth / 5);
        let mut bot = Bot::new(true);
        let dt = 1.0 / 30.0;
        let mut t = 0.0;
        while !sim.reached && t < 240.0 {
            let inp = bot.act(&sim, dt);
            sim.step(&inp, dt);
            sim.take_events();
            t += dt;
        }
        (sim.reached, t, DreamStatsLite { hits: sim.stats.hits, caught: sim.stats.caught, falls: sim.stats.falls, shard: sim.shard_taken })
    }

    #[derive(Debug)]
    pub struct DreamStatsLite {
        pub hits: u32,
        pub caught: u32,
        pub falls: u32,
        pub shard: bool,
    }

    #[test]
    fn the_bot_finishes_every_dream() {
        let mut failures = vec![];
        for t in ALL_THEMES {
            for depth in [1u32, 4, 9] {
                for seed in 0..3u64 {
                    let (ok, secs, st) = play(t, depth, seed * 31 + 7, false);
                    if !ok {
                        failures.push(format!("{t:?} d{depth} s{seed}: not finished after {secs:.0}s {st:?}"));
                    } else if !st.shard {
                        failures.push(format!("{t:?} d{depth} s{seed}: finished without the shard"));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_bot_can_beat_a_nightmare() {
        let mut ok = 0;
        for seed in 0..6 {
            let (done, _, _) = play(Theme::Lobby, 5, seed, true);
            if done {
                ok += 1;
            }
        }
        assert!(ok >= 4, "only {ok}/6 nightmares finished");
    }
}


#[cfg(test)]
mod debug {
    use super::*;
    use crate::run::Run;
    #[test]
    #[ignore]
    fn dbg_platform() {
        let run = Run::new(7, true, 0, false, vec![]);
        let dream = generate(Theme::VoidPlatforms, 1, 7, false, false);
        let mut sim = Sim::new(dream, Mods::from_run(&run, &[]), 3, 7, true, 0);
        let mut bot = Bot::new(true);
        for i in 0..200 {
            let inp = bot.act(&sim, 1.0 / 30.0);
            sim.step(&inp, 1.0 / 30.0);
            if i % 3 == 0 {
                println!("i{i} pos ({:.2},{:.2},{:.2}) vy {:.1} g {} mv {:?} jump {} cell {:?}", sim.p.pos.x, sim.p.pos.y, sim.p.pos.z, sim.p.vy, sim.p.grounded, inp.mv, inp.jump, cell_of(sim.p.pos.x, sim.p.pos.z));
            }
        }
    }
}
