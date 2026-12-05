//! The game itself: one session owns the run, the dream, the simulated
//! world and every rule. `main.rs` is only the window around it — events in,
//! frames out, pixels drawn.
//!
//! Nothing in here needs a renderer to run: `Session` can be built headless
//! (`Session::new_headless`), in which case no GPU meshes are created and
//! `update` still drives physics, enemies, pickups, doors, cards and payout.
//! That is the same `update` the windowed build calls every frame, which is
//! what `tests/descent.rs` drives for its whole simulated run.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use glam::{Mat4, Quat, Vec3};
use hecs::Entity;
use sdl2::keyboard::Keycode;

use engine::audio::AudioContext;
use engine::camera::{CameraShakeSpec, CameraShakeState};
use engine::ecs::{MeshRenderer, Transform};
use engine::glow;
use engine::input::Input;
use engine::material::{Material, MaterialVariant};
use engine::mesh::{primitives, GpuMesh};
use engine::physics::{self, Collider, ColliderShape, PhysicsParams, RigidBody};
use engine::profile::{self, LightingMode, RenderParams, ShaderProfile, TextureFilterMode};
use engine::renderer::Renderer;
use engine::screen_effect::{ScreenEffectSpec, ScreenEffectState};
use engine::shader::ShaderVariantCache;
use engine::texture::{GpuTexture, TextureFilter};
use engine::ui::egui;

use crate::booklet::{self, Booklet};
use crate::cards::{self, Ability, CardDef, Effect, Mods};
use crate::gen::{self, Dream, Palette, Tile, TILE};
use crate::rng::Rng;
use crate::run::{Run, RunEnd, Twist, NIGHTMARE_EVERY};

// ---------------------------------------------------------------------------
// 1. Components and small data types
// ---------------------------------------------------------------------------

/// A shard of lucidity.
pub struct Shard;

/// One of a nightmare's sigils; three open the way out.
pub struct Sigil;

/// The cyan way deeper.
pub struct Portal;

/// The white way out.
pub struct WakeDoor;

/// The dreamer.
pub struct PlayerBody;

/// Continuous motion for props, shards and the portal. Recomputed from the
/// base every frame, so the motion can never drift.
pub struct Spin {
    pub axis: Vec3,
    pub speed: f32,
    pub base_y: f32,
    pub bob: f32,
    pub phase: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EnemyKind {
    /// Walks at you, slowly. The baseline threat.
    Pacer,
    /// Only moves while you are not looking at it.
    Stalker,
    /// Follows the path you took a few seconds ago.
    Mimic,
    /// The nightmare's hunter: stalks, then lunges.
    Hunter,
}

pub struct Enemy {
    pub kind: EnemyKind,
    pub hp: f32,
    pub speed: f32,
    pub phase: f32,
    pub lunge_cd: f32,
    pub lunge: f32,
}

/// A one-shot slash drawn in front of the dreamer.
pub struct Slash {
    pub pos: Vec3,
    pub yaw: f32,
    pub age: f32,
}

/// A puff of dream debris.
pub struct Mote {
    pub position: Vec3,
    pub velocity: Vec3,
    pub color: [f32; 4],
    pub age: f32,
    pub life: f32,
    pub size: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Title,
    Playing,
    CardPick,
    Summary,
    Store,
    Codex,
}

/// What the summary screen shows about the run that just ended.
pub struct Summary {
    pub end: RunEnd,
    pub depth: u32,
    pub shards: u32,
    pub dreams: u32,
    pub nightmares: u32,
    pub catches: u32,
    pub chain: u32,
    pub time: f32,
    pub earned: u32,
    pub banked: u32,
    pub new_best: bool,
}

#[derive(Clone, Copy)]
pub enum PauseAction {
    Resume,
    Leave,
    Abandon,
}

/// GPU uniform locations for the mesh program. Anything the loaded shader
/// doesn't declare resolves to `None`, and every upload is a GL no-op, so a
/// simpler custom shader still works.


pub struct Session {
    /// GPU resources and the shader look. `None` in a headless session:
    /// every rule below still runs, nothing is uploaded.
    pub gfx: Option<Gfx>,

    pub world: hecs::World,
    pub asset_root: PathBuf,
    pub booklet_path: PathBuf,
    pub booklet: Booklet,

    pub mode: Mode,
    pub paused: bool,
    pub run: Option<Run>,
    pub dream: Option<Dream>,
    pub palette: Palette,
    pub player: Option<Entity>,
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub camera_target: Vec3,

    pub time: f32,
    pub melt: f32,
    pub physics: PhysicsParams,
    pub mods: Mods,
    pub abilities: [Option<Ability>; 2],
    pub ability_cd: [f32; 2],
    /// Last place the dreamer stood on solid ground — where a fall into the
    /// void puts them back. The mimic's trail is not safe for this: it can
    /// hold mid-air points over a pit.
    pub safe_spot: Vec3,
    pub invuln: f32,
    pub aegis: f32,
    pub strike_cd: f32,
    pub dash: f32,
    pub sigils_taken: usize,

    /// Recent player positions, for the mimic.
    pub trail: Vec<Vec3>,
    pub trail_timer: f32,

    pub motes: Vec<Mote>,
    pub slashes: Vec<Slash>,
    pub effects: ScreenEffectState,
    pub shake: CameraShakeState,
    pub toasts: Vec<(String, f32)>,

    pub audio: Option<AudioContext>,

    pub summary: Option<Summary>,
    pub offer: Vec<&'static CardDef>,
}

/// A frame's worth of intent, lifted out of SDL so the same update path can
/// be driven by a test. `main.rs` fills this from the keyboard every frame;
/// `tests/descent.rs` fills it directly.
#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub turn_left: bool,
    pub turn_right: bool,
    /// Edge-triggered: true only on the frame the key went down.
    pub jump: bool,
    pub strike: bool,
    pub ability: [bool; 2],
}

impl Controls {
    pub fn from_input(input: &Input) -> Self {
        Self {
            forward: input.is_key_down(Keycode::W),
            back: input.is_key_down(Keycode::S),
            left: input.is_key_down(Keycode::A),
            right: input.is_key_down(Keycode::D),
            turn_left: input.is_key_down(Keycode::Left),
            turn_right: input.is_key_down(Keycode::Right),
            jump: input.just_pressed(Keycode::Space),
            strike: input.just_pressed(Keycode::F),
            ability: [
                input.just_pressed(Keycode::E),
                input.just_pressed(Keycode::Q),
            ],
        }
    }
}

/// What a key press asks the window to do after the session has handled it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    None,
    Quit,
    CycleProfile,
}

const MAX_TOASTS: usize = 4;
const PLAYER_RADIUS: f32 = 0.42;

impl Session {
    /// A normal session: reads (and writes) the booklet next to the game.
    pub fn new() -> Self {
        Self::headless(default_booklet_path())
    }

    /// A session with no GPU resources. Everything that decides what happens
    /// — generation, physics, pickups, enemies, doors, cards, payout, saves —
    /// still runs; only meshes, textures and the composite pass are skipped.
    pub fn headless(booklet_path: PathBuf) -> Self {
        let asset_root = resolve_asset_root();
        let booklet = booklet::load(&booklet_path);
        Self {
            gfx: None,
            world: hecs::World::new(),
            asset_root,
            booklet_path,
            booklet,
            mode: Mode::Title,
            paused: false,
            run: None,
            dream: None,
            palette: gen::Theme::Grove.palette(),
            player: None,
            camera_yaw: 0.0,
            camera_pitch: 0.55,
            camera_target: Vec3::ZERO,
            time: 0.0,
            melt: 1.0,
            physics: PhysicsParams {
                gravity: 26.0,
                linear_damping: 6.0,
            },
            mods: Mods::default(),
            abilities: [None, None],
            ability_cd: [0.0, 0.0],
            safe_spot: Vec3::ZERO,
            invuln: 0.0,
            aegis: 0.0,
            strike_cd: 0.0,
            dash: 0.0,
            sigils_taken: 0,
            trail: Vec::new(),
            trail_timer: 0.0,
            motes: Vec::new(),
            slashes: Vec::new(),
            effects: ScreenEffectState::default(),
            shake: CameraShakeState::default(),
            toasts: Vec::new(),
            audio: None,
            summary: None,
            offer: Vec::new(),
        }
    }

    /// Brings up the windowed half: GPU sheets, the saved shader look, the
    /// grain tile and (if the machine has one) an audio device. The rules
    /// above never change based on whether this succeeds.
    pub fn init_windowed(
        &mut self,
        gl: Arc<glow::Context>,
        drawable: (u32, u32),
    ) -> Result<()> {
        self.asset_root = resolve_asset_root();
        self.booklet_path = self.asset_root.join("booklet.ron");
        self.gfx = Some(Gfx::new(gl, self.asset_root.clone(), drawable)?);
        match AudioContext::new() {
            Ok(audio) => self.audio = Some(audio),
            Err(err) => log::warn!("audio unavailable, running silent: {err}"),
        }
        self.load_dream(time_seed(), 1);
        self.mode = Mode::Title;
        Ok(())
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        self.toasts.push((message.into(), 3.0));
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    pub fn tone(&mut self, hz: f32, secs: f32) {
        if let Some(audio) = self.audio.as_ref() {
            audio.play_tone(hz, secs);
        }
    }

    // -- Progress ---------------------------------------------------------

    pub fn refresh_mods(&mut self) {
        let booklet = self.booklet.clone();
        let mods = match self.run.as_ref() {
            Some(run) => run.mods(&booklet),
            None => Mods::default(),
        };
        self.mods = mods;
        self.abilities = mods.abilities;

        let cap = self.run.as_ref().map(|run| run.max_nerve_for(&booklet));
        if let (Some(run), Some(cap)) = (self.run.as_mut(), cap) {
            run.nerve = run.nerve.min(cap);
        }
    }

    pub fn reset_session_state(&mut self) {
        self.summary = None;
        self.paused = false;
        self.sigils_taken = 0;
        self.trail.clear();
        self.motes.clear();
        self.slashes.clear();
        self.ability_cd = [0.0, 0.0];
        self.invuln = 0.0;
        self.aegis = 0.0;
        self.strike_cd = 0.0;
        self.dash = 0.0;
        self.camera_yaw = 0.0;
    }

    pub fn start_run(&mut self, seed: u64) {
        let run = Run::new(seed, &self.booklet);
        self.run = Some(run);
        self.booklet.snapshot = None;
        self.refresh_mods();
        self.reset_session_state();
        self.load_dream(seed, 1);
        self.mode = Mode::Playing;
        self.toast("You are asleep. Find the way out, or don't.");
        self.tone(330.0, 0.5);
    }

    pub fn continue_run(&mut self) {
        let Some(snapshot) = self.booklet.snapshot.clone() else {
            self.toast("No dream to continue.");
            return;
        };
        let run = Run::from_snapshot(&snapshot, &self.booklet);
        let seed = run.seed;
        let depth = run.depth;
        self.run = Some(run);
        self.refresh_mods();
        self.reset_session_state();
        self.load_dream(seed, depth);
        self.mode = Mode::Playing;
        self.toast("You fall back into the dream you left.");
    }

    /// Rebuilds the world for one dream. The only place that spawns level
    /// geometry, so colliders and visuals can never disagree.
    pub fn load_dream(&mut self, seed: u64, depth: u32) {
        if let Some(gfx) = self.gfx.as_mut() {
            if let Err(err) = gfx.ensure_meshes() {
                log::error!("could not prepare meshes: {err}");
                return;
            }
        }
        self.world = hecs::World::new();
        let theme = gen::theme_for(seed, depth);
        let dream = gen::generate(seed, depth, theme);
        self.palette = theme.palette();
        self.melt = 1.0;
        self.sigils_taken = 0;
        self.physics.gravity = 26.0 * self.twist().map(|t| t.gravity_mult()).unwrap_or(1.0);

        self.booklet
            .meet(&format!("{} — {}", theme.label(), theme.blurb()));

        if let Some(run) = self.run.as_mut() {
            if depth % NIGHTMARE_EVERY == 0 {
                run.stats.nightmares += 1;
            }
        }

        // Floors and walls are merged into rectangles before they become
        // colliders: the physics step is O(n^2) over colliders, so one box
        // per tile would be both slow and thousands of draw calls.
        let floor_rects = gen::merge_rects(&dream, Tile::Floor);
        for (x, y, w, h) in floor_rects {
            let center = Vec3::new(
                (x as f32 + w as f32 / 2.0) * TILE,
                -0.35,
                (y as f32 + h as f32 / 2.0) * TILE,
            );
            let size = Vec3::new(w as f32 * TILE, 0.7, h as f32 * TILE);
            let jitter = 0.92 + 0.16 * ((x * 7 + y * 13) % 5) as f32 / 4.0;
            let color = scale_rgb(self.palette.floor, jitter);
            self.spawn_solid(center, size, color);
        }
        let wall_rects = gen::merge_rects(&dream, Tile::Wall);
        for (x, y, w, h) in wall_rects {
            let center = Vec3::new(
                (x as f32 + w as f32 / 2.0) * TILE,
                gen::WALL_HEIGHT / 2.0,
                (y as f32 + h as f32 / 2.0) * TILE,
            );
            let size = Vec3::new(w as f32 * TILE, gen::WALL_HEIGHT, h as f32 * TILE);
            self.spawn_solid(center, size, self.palette.wall);
        }

        // Shards.
        for &(x, y) in &dream.shards {
            let pos = gen::tile_center(x, y) + Vec3::Y * 1.1;
            let entity = self.spawn_box(pos,
                Vec3::splat(0.5),
                Quat::IDENTITY,
                self.palette.accent,
                true,
            );
            self.world.insert_one(entity, Shard).ok();
            self.world
                .insert_one(
                    entity,
                    Spin {
                        axis: Vec3::Y,
                        speed: 1.6,
                        base_y: pos.y,
                        bob: 0.22,
                        phase: (x * 3 + y) as f32 * 0.7,
                    },
                )
                .ok();
        }

        // Sigils, present only in a nightmare.
        let sigils = dream.sigils.clone();
        for (i, &(x, y)) in sigils.iter().enumerate() {
            let pos = gen::tile_center(x, y) + Vec3::Y;
            let entity = self.spawn_box(pos,
                Vec3::splat(0.7),
                Quat::IDENTITY,
                [1.0, 0.82, 0.35],
                true,
            );
            self.world.insert_one(entity, Sigil).ok();
            self.world
                .insert_one(
                    entity,
                    Spin {
                        axis: Vec3::new(0.3, 1.0, 0.2).normalize(),
                        speed: 2.2 + i as f32 * 0.2,
                        base_y: pos.y,
                        bob: 0.15,
                        phase: i as f32,
                    },
                )
                .ok();
        }

        // The way out: a white door frame, readable from across the dream.
        let wake_pos = gen::tile_center(dream.wake.0, dream.wake.1);
        for px in [-1.0f32, 1.0] {
            self.spawn_box(wake_pos + Vec3::new(px, 1.2, 0.0),
                Vec3::new(0.3, 2.4, 0.3),
                Quat::IDENTITY,
                [0.95, 0.95, 1.0],
                true,
            );
        }
        self.spawn_box(wake_pos + Vec3::new(0.0, 2.45, 0.0),
            Vec3::new(2.3, 0.25, 0.3),
            Quat::IDENTITY,
            [0.95, 0.95, 1.0],
            true,
        );
        let door = self.spawn_box(wake_pos + Vec3::Y * 1.1,
            Vec3::new(1.8, 2.1, 0.2),
            Quat::IDENTITY,
            [0.9, 0.95, 1.0],
            true,
        );
        self.world.insert_one(door, WakeDoor).ok();

        // The way deeper: a cyan gate.
        let portal_pos = gen::tile_center(dream.portal.0, dream.portal.1);
        let portal = self.spawn_box(portal_pos + Vec3::Y * 1.1,
            Vec3::new(1.6, 2.2, 0.3),
            Quat::IDENTITY,
            self.palette.accent,
            true,
        );
        self.world.insert_one(portal, Portal).ok();
        self.world
            .insert_one(
                portal,
                Spin {
                    axis: Vec3::Z,
                    speed: 0.4,
                    base_y: portal_pos.y + 1.1,
                    bob: 0.12,
                    phase: 0.0,
                },
            )
            .ok();

        // Decorative floating geometry.
        let props = dream.prop_spots.clone();
        for (i, &(x, y)) in props.iter().enumerate() {
            let base = gen::tile_center(x, y);
            let height = 0.8 + ((i * 37) % 13) as f32 * 0.14;
            let size = 0.3 + ((i * 17) % 7) as f32 * 0.09;
            let pos = base + Vec3::Y * height;
            let color = scale_rgb(self.palette.accent, 0.55);
            let entity = self.spawn_box(pos,
                Vec3::new(size, size * 1.6, size),
                Quat::IDENTITY,
                color,
                true,
            );
            self.world
                .insert_one(
                    entity,
                    Spin {
                        axis: Vec3::new(0.4, 1.0, 0.2).normalize(),
                        speed: 0.5 + (i % 5) as f32 * 0.12,
                        base_y: pos.y,
                        bob: 0.18,
                        phase: i as f32 * 1.3,
                    },
                )
                .ok();
        }

        // Enemies.
        let mut rng = Rng::new(seed ^ (depth as u64) << 20);
        let nightmare = depth % NIGHTMARE_EVERY == 0;
        let extra = self.twist().map(|t| t.extra_enemies()).unwrap_or(0);
        let base_count = 2 + (depth as usize / 2).min(6);
        let spawns = dream.enemy_spawns.clone();
        if !spawns.is_empty() {
            for i in 0..base_count + extra {
                let (x, y) = spawns[i % spawns.len()];
                let kind = if nightmare && i == 0 {
                    EnemyKind::Hunter
                } else {
                    let roll = rng.unit();
                    if roll < 0.16 {
                        EnemyKind::Stalker
                    } else if roll < 0.28 {
                        EnemyKind::Mimic
                    } else {
                        EnemyKind::Pacer
                    }
                };
                let hp = match kind {
                    EnemyKind::Hunter => 70.0 + depth as f32 * 6.0,
                    EnemyKind::Pacer => 18.0,
                    EnemyKind::Stalker => 14.0,
                    EnemyKind::Mimic => 22.0,
                };
                let base_speed = match kind {
                    EnemyKind::Hunter => 3.1,
                    EnemyKind::Pacer => 2.0,
                    EnemyKind::Stalker => 2.6,
                    EnemyKind::Mimic => 2.2,
                } * (1.0 + depth as f32 * 0.02);
                let pos = gen::tile_center(x, y) + Vec3::Y * 0.6;
                let color = match kind {
                    EnemyKind::Hunter => [0.95, 0.2, 0.22],
                    EnemyKind::Pacer => [0.62, 0.28, 0.72],
                    EnemyKind::Stalker => [0.35, 0.25, 0.5],
                    EnemyKind::Mimic => [0.8, 0.55, 0.2],
                };
                let scale = if kind == EnemyKind::Hunter {
                    Vec3::new(1.4, 1.6, 1.4)
                } else {
                    Vec3::new(0.9, 1.0, 0.9)
                };
                let entity = self.spawn_box(pos, scale, Quat::IDENTITY, color, false);
                self.add_body(entity, 0.45, Vec3::ZERO);
                self.world
                    .insert_one(
                        entity,
                        Enemy {
                            kind,
                            hp,
                            speed: base_speed,
                            phase: rng.range_f32(0.0, 6.28),
                            lunge_cd: 3.0,
                            lunge: 0.0,
                        },
                    )
                    .ok();
            }
        }

        // The dreamer.
        let start =
            gen::tile_center(dream.start.0, dream.start.1) + Vec3::Y * (PLAYER_RADIUS + 0.3);
        let body = self.spawn_box(start,
            Vec3::splat(PLAYER_RADIUS * 2.0),
            Quat::IDENTITY,
            [0.85, 0.95, 1.0],
            true,
        );
        self.world.insert_one(body, PlayerBody).ok();
        self.add_body(body, PLAYER_RADIUS, Vec3::ZERO);
        self.player = Some(body);
        self.camera_target = start;
        self.safe_spot = start;
        self.trail.clear();
        self.trail.push(start);
        self.dream = Some(dream);
        if depth > 1 {
            self.toast(format!("DREAM {depth}"));
        }
        // Autosave at the top of every dream: quitting mid-descent keeps the
        // depth, the cards and the nerve the player arrived with.
        if self.run.is_some() {
            self.save_snapshot();
        }
    }

    /// Gives an entity a sphere body, replacing the box collider the mesh
    /// spawner added.
    fn add_body(&mut self, entity: Entity, radius: f32, velocity: Vec3) {
        self.world
            .insert_one(
                entity,
                Collider {
                    shape: ColliderShape::Sphere { radius },
                    is_trigger: false,
                },
            )
            .ok();
        self.world
            .insert_one(
                entity,
                RigidBody {
                    velocity,
                    grounded: false,
                },
            )
            .ok();
    }

    pub fn twist(&self) -> Option<Twist> {
        self.run.as_ref().and_then(|run| run.twist)
    }

    /// Visual-only box. With a GPU it gets a mesh, a flat-colour texture and
    /// a `Material`; headless it is just a transform, which is all the
    /// simulation ever reads.
    fn spawn_box(
        &mut self,
        position: Vec3,
        scale: Vec3,
        rotation: Quat,
        color: [f32; 3],
        unlit: bool,
    ) -> Entity {
        let entity = self.world.spawn((Transform {
            position,
            rotation,
            scale,
        },));
        if let Some(gfx) = self.gfx.as_mut() {
            let mesh = gfx.cube.clone().expect("cube mesh");
            let texture = gfx.color(color);
            self.world
                .insert(
                    entity,
                    (
                        MeshRenderer {
                            mesh,
                            texture: Some(texture),
                        },
                        Material {
                            base_color: Some(hex(color)),
                            normal_map: None,
                            roughness: 0.6,
                            metallic: 0.0,
                            variant: if unlit {
                                MaterialVariant::Unlit
                            } else {
                                MaterialVariant::Lit
                            },
                        },
                    ),
                )
                .ok();
        }
        entity
    }

    /// Box with a static AABB collider — floors and walls.
    fn spawn_solid(&mut self, position: Vec3, scale: Vec3, color: [f32; 3]) {
        let entity = self.spawn_box(position, scale, Quat::IDENTITY, color, false);
        self.world
            .insert_one(
                entity,
                Collider {
                    shape: ColliderShape::Aabb {
                        half_extents: scale * 0.5,
                    },
                    is_trigger: false,
                },
            )
            .ok();
    }

    // -- Update -----------------------------------------------------------

    pub fn animate_spins(&mut self, dt: f32) {
        let now = self.time;
        let _ = dt;
        for (_entity, (transform, spin)) in self.world.query::<(&mut Transform, &Spin)>().iter() {
            transform.position.y = spin.base_y + (now * spin.speed + spin.phase).sin() * spin.bob;
            transform.rotation =
                Quat::from_axis_angle(spin.axis, now * spin.speed * 1.8 + spin.phase);
        }
    }

    pub fn update_title(&mut self, dt: f32) {
        self.camera_yaw += dt * 0.06;
        // A slow orbit around the title dream, so the menu is a moving painting.
        if let Some(dream) = &self.dream {
            let center = gen::tile_center(dream.width / 2, dream.height / 2) + Vec3::Y * 2.0;
            self.camera_target += (center - self.camera_target) * (dt * 1.5).min(1.0);
        }
    }

    pub fn update_playing(&mut self, controls: &Controls, dt: f32) {
        let booklet = self.booklet.clone();
        let (mods, twist) = match self.run.as_ref() {
            Some(run) => (run.mods(&booklet), run.twist),
            None => return,
        };
        if let Some(run) = self.run.as_mut() {
            run.tick(dt, &mods);
        }
        self.mods = mods;
        self.abilities = mods.abilities;

        let speed = 7.2 * mods.move_speed.max(0.3) * twist.map(|t| t.move_mult()).unwrap_or(1.0);
        let jump = 9.4 * mods.jump.max(0.3);

        // --- look ---
        let input = controls;
        if input.turn_left {
            self.camera_yaw -= dt * 1.8;
        }
        if input.turn_right {
            self.camera_yaw += dt * 1.8;
        }
        let forward = Vec3::new(self.camera_yaw.sin(), 0.0, -self.camera_yaw.cos());
        let right = forward.cross(Vec3::Y).normalize();
        let mut wish = Vec3::ZERO;
        if input.forward {
            wish += forward;
        }
        if input.back {
            wish -= forward;
        }
        if input.right {
            wish += right;
        }
        if input.left {
            wish -= right;
        }
        if wish.length_squared() > 1.0 {
            wish = wish.normalize();
        }

        let Some(player) = self.player else {
            return;
        };
        let dash_active = self.dash > 0.0;
        let mut jumped = false;
        let mut player_pos = Vec3::ZERO;
        if let Ok(mut query) = self
            .world
            .query_one::<(&mut Transform, &mut RigidBody)>(player)
        {
            if let Some((transform, body)) = query.get() {
                let horizontal = wish * speed;
                let dash_boost = if dash_active {
                    forward * 16.0
                } else {
                    Vec3::ZERO
                };
                body.velocity.x = horizontal.x + dash_boost.x;
                body.velocity.z = horizontal.z + dash_boost.z;
                if input.jump && body.grounded {
                    body.velocity.y = jump;
                    jumped = true;
                }
                player_pos = transform.position;
                if wish.length_squared() > 0.01 && !dash_active {
                    let yaw = wish.x.atan2(wish.z);
                    transform.rotation = Quat::from_rotation_y(yaw);
                }
            }
        }
        if jumped {
            self.tone(420.0, 0.09);
        }

        // --- abilities ---
        for slot in 0..2 {
            self.ability_cd[slot] = (self.ability_cd[slot] - dt).max(0.0);
        }
        for slot in 0..2 {
            let pressed = input.ability[slot];
            if !pressed || self.ability_cd[slot] > 0.0 {
                continue;
            }
            match self.abilities[slot] {
                Some(Ability::Dash) => {
                    self.dash = 0.18;
                    self.ability_cd[slot] = Ability::Dash.cooldown();
                    self.tone(660.0, 0.12);
                    self.burst(player_pos, [0.7, 0.9, 1.0, 1.0], 10);
                }
                Some(Ability::Blink) => {
                    let to = player_pos + forward * 6.5 + Vec3::Y * 0.6;
                    self.teleport_player(player_pos, to);
                    self.ability_cd[slot] = Ability::Blink.cooldown();
                    self.tone(880.0, 0.1);
                }
                Some(Ability::Aegis) => {
                    self.aegis = Ability::Aegis.duration();
                    self.ability_cd[slot] = Ability::Aegis.cooldown();
                    self.tone(300.0, 0.3);
                    self.toast("AEGIS");
                }
                None => {}
            }
        }
        self.dash = (self.dash - dt).max(0.0);
        self.aegis = (self.aegis - dt).max(0.0);
        self.invuln = (self.invuln - dt).max(0.0);
        self.strike_cd = (self.strike_cd - dt).max(0.0);

        // --- strike ---
        if input.strike && self.strike_cd <= 0.0 {
            self.strike_cd = 0.42;
            self.slashes.push(Slash {
                pos: player_pos + forward * 1.2 + Vec3::Y * 0.2,
                yaw: self.camera_yaw,
                age: 0.0,
            });
            self.strike_enemies(player_pos, forward);
            self.tone(180.0, 0.08);
        }

        // --- physics ---
        let was_grounded = self
            .world
            .query_one::<&RigidBody>(player)
            .ok()
            .and_then(|mut q| q.get().map(|body| body.grounded))
            .unwrap_or(false);
        let fall_speed = self
            .world
            .query_one::<&RigidBody>(player)
            .ok()
            .and_then(|mut q| q.get().map(|body| body.velocity.y))
            .unwrap_or(0.0);
        physics::step(&mut self.world, dt, &self.physics);
        if !was_grounded {
            let landed = self
                .world
                .query_one::<&RigidBody>(player)
                .ok()
                .and_then(|mut q| q.get().map(|body| body.grounded))
                .unwrap_or(false);
            if landed && fall_speed < -6.0 {
                self.shake.trigger(CameraShakeSpec {
                    intensity: 0.10,
                    duration_secs: 0.25,
                });
            }
        }

        // --- camera follow ---
        if let Some(position) = self.current_player_position() {
            player_pos = position;
            let target = position + Vec3::Y * 1.1;
            self.camera_target += (target - self.camera_target) * (dt * 12.0).min(1.0);
            // Remember the last solid footing for pit recovery. `grounded` is
            // only true on a frame where a contact is resolved, so this keeps
            // the most recent safe point rather than the live position.
            let grounded = self
                .world
                .query_one::<&RigidBody>(player)
                .ok()
                .and_then(|mut query| query.get().map(|body| body.grounded))
                .unwrap_or(false);
            if grounded {
                self.safe_spot = position;
            }
        } else {
            return;
        }

        // --- trail for the mimic ---
        self.trail_timer += dt;
        if self.trail_timer >= 0.1 {
            self.trail_timer = 0.0;
            self.trail.push(player_pos);
            if self.trail.len() > 45 {
                self.trail.remove(0);
            }
        }

        // --- enemies ---
        let enemy_speed = self
            .run
            .as_ref()
            .map(|run| run.enemy_speed(&booklet))
            .unwrap_or(1.0);
        let trail = self.trail.clone();
        let look = forward;
        let mut contact = false;
        let mut slain: Vec<(Entity, Vec3)> = Vec::new();
        {
            for (_entity, (transform, body, enemy)) in self
                .world
                .query::<(&mut Transform, &mut RigidBody, &mut Enemy)>()
                .iter()
            {
                let to_player = player_pos - transform.position;
                let flat = Vec3::new(to_player.x, 0.0, to_player.z);
                let dist = flat.length();
                let dir = if dist > 1e-3 { flat / dist } else { Vec3::ZERO };

                enemy.phase += dt;
                enemy.lunge_cd = (enemy.lunge_cd - dt).max(0.0);
                enemy.lunge = (enemy.lunge - dt).max(0.0);

                let speed = enemy.speed * enemy_speed.max(0.2);
                let mut want = Vec3::ZERO;
                match enemy.kind {
                    EnemyKind::Pacer => {
                        if dist < 34.0 && dist > 0.8 {
                            want = dir * speed;
                        }
                    }
                    EnemyKind::Stalker => {
                        // It freezes while it is inside your view cone. A real
                        // line-of-sight test needs a ray query the physics
                        // step doesn't provide, so the cone stands in for
                        // "you're looking at it".
                        let facing = dir.dot(look);
                        let seen = facing > 0.45 && dist < 18.0;
                        if !seen && dist < 30.0 {
                            want = dir * speed;
                        }
                    }
                    EnemyKind::Mimic => {
                        if let Some(target) = trail.first() {
                            let to = *target - transform.position;
                            let flat = Vec3::new(to.x, 0.0, to.z);
                            if flat.length() > 0.6 {
                                want = flat.normalize() * speed;
                            }
                        }
                    }
                    EnemyKind::Hunter => {
                        if enemy.lunge_cd <= 0.0 && dist < 9.0 {
                            enemy.lunge = 0.35;
                            enemy.lunge_cd = 3.4;
                        }
                        let charge = if enemy.lunge > 0.0 { 3.1 } else { 1.0 };
                        if dist < 40.0 && dist > 1.0 {
                            want = dir * speed * charge;
                        }
                        if dir.length_squared() > 0.0 {
                            transform.rotation = Quat::from_rotation_y(dir.x.atan2(dir.z));
                        }
                    }
                }
                body.velocity.x = want.x;
                body.velocity.z = want.z;

                if dist < 1.3 && enemy.lunge < 0.01 {
                    contact = true;
                }
                if enemy.hp <= 0.0 {
                    slain.push((_entity, transform.position));
                }
            }
        }

        for (entity, position) in slain {
            self.world.despawn(entity).ok();
            self.burst(position, [1.0, 0.55, 0.9, 1.0], 22);
            self.tone(140.0, 0.18);
            if let Some(run) = self.run.as_mut() {
                run.stats.enemies_undone += 1;
                run.dust += 2;
            }
        }

        if contact && self.invuln <= 0.0 && self.aegis <= 0.0 {
            self.invuln = 1.3;
            self.effects.trigger(ScreenEffectSpec {
                color: [1.0, 0.2, 0.25],
                strength: 0.65,
                fade_in_secs: 0.05,
                hold_secs: 0.12,
                fade_out_secs: 0.45,
            });
            self.shake.trigger(CameraShakeSpec {
                intensity: 0.35,
                duration_secs: 0.5,
            });
            self.tone(90.0, 0.3);
            self.burst(player_pos, [1.0, 0.25, 0.3, 1.0], 20);
            let caught = self
                .run
                .as_mut()
                .map(|run| run.hit(&booklet))
                .unwrap_or(false);
            if caught {
                self.end_run(RunEnd::Caught);
                return;
            }
            if let Ok(mut query) = self.world.query_one::<&mut RigidBody>(player) {
                if let Some(body) = query.get() {
                    body.velocity += Vec3::Y * 3.0;
                }
            }
        }

        // Anything that walks off the dream is gone for good.
        let fallen: Vec<Entity> = self
            .world
            .query::<(&Transform, &Enemy)>()
            .iter()
            .filter(|(_, (transform, _))| transform.position.y < -20.0)
            .map(|(entity, _)| entity)
            .collect();
        for entity in fallen {
            self.world.despawn(entity).ok();
        }

        self.update_pickups(player_pos, &booklet);
        self.check_places(player_pos);

        if player_pos.y < -14.0 {
            self.respawn_player(player_pos);
        }
    }

    pub fn teleport_player(&mut self, from: Vec3, to: Vec3) {
        let Some(player) = self.player else {
            return;
        };
        if let Ok(mut query) = self.world.query_one::<&mut Transform>(player) {
            if let Some(transform) = query.get() {
                transform.position = to;
            }
        }
        self.burst(from, [0.9, 0.9, 1.0, 1.0], 12);
        self.burst(to, [0.9, 0.9, 1.0, 1.0], 12);
    }

    pub fn strike_enemies(&mut self, player_pos: Vec3, forward: Vec3) {
        let damage = 10.0 + self.mods.strike;
        let mut killed = Vec::new();
        for (entity, (transform, enemy)) in self.world.query::<(&Transform, &mut Enemy)>().iter() {
            let to = transform.position - player_pos;
            let flat = Vec3::new(to.x, 0.0, to.z);
            if flat.length() < 2.8 && flat.normalize_or_zero().dot(forward) > 0.05 {
                enemy.hp -= damage;
                if enemy.hp <= 0.0 {
                    killed.push((entity, transform.position));
                }
            }
        }
        for (entity, position) in killed {
            self.world.despawn(entity).ok();
            self.burst(position, [1.0, 0.55, 0.9, 1.0], 22);
            self.tone(150.0, 0.15);
            if let Some(run) = self.run.as_mut() {
                run.stats.enemies_undone += 1;
                run.dust += 2;
            }
        }
    }

    pub fn update_pickups(&mut self, player_pos: Vec3, booklet: &Booklet) {
        let pickup = 1.25 + self.mods.magnet.max(0.0);
        let mut taken: Vec<(Entity, Vec3)> = Vec::new();
        for (entity, (transform, _shard)) in self.world.query::<(&Transform, &Shard)>().iter() {
            if transform.position.distance(player_pos) < pickup + 0.5 {
                taken.push((entity, transform.position));
            }
        }
        for (entity, position) in taken {
            self.world.despawn(entity).ok();
            let value = self
                .run
                .as_mut()
                .map(|run| run.collect_shard(booklet))
                .unwrap_or(1);
            self.burst(position, [0.5, 1.0, 0.9, 1.0], 16);
            self.tone(740.0, 0.1);
            let chain = self.run.as_ref().map(|run| run.chain).unwrap_or(1);
            if value > 1 {
                self.toast(format!("LUCID +{value}"));
            } else if chain >= 2 {
                self.toast(format!("LUCID CHAIN x{chain}"));
            }
        }

        let mut sigils: Vec<(Entity, Vec3)> = Vec::new();
        for (entity, (transform, _sigil)) in self.world.query::<(&Transform, &Sigil)>().iter() {
            if transform.position.distance(player_pos) < 1.6 {
                sigils.push((entity, transform.position));
            }
        }
        for (entity, position) in sigils {
            self.world.despawn(entity).ok();
            self.sigils_taken += 1;
            self.burst(position, [1.0, 0.85, 0.4, 1.0], 18);
            self.tone(980.0, 0.12);
            let total = self.dream.as_ref().map(|d| d.sigils.len()).unwrap_or(0);
            self.toast(format!("SIGIL {}/{}", self.sigils_taken, total));
        }
    }

    pub fn check_places(&mut self, player_pos: Vec3) {
        let Some((wake, portal, sigil_total)) = self
            .dream
            .as_ref()
            .map(|dream| (dream.wake, dream.portal, dream.sigils.len()))
        else {
            return;
        };
        let (tx, ty) = gen::world_to_tile(player_pos);
        let here = (tx.max(0) as usize, ty.max(0) as usize);

        if here.0.abs_diff(wake.0) <= 1 && here.1.abs_diff(wake.1) <= 1 {
            let (shards, needed) = self
                .run
                .as_ref()
                .map(|run| (run.shards, run.shards_needed))
                .unwrap_or((0, 0));
            // Waking is a choice, not a tripwire: standing in the doorway
            // only offers the door, and ENTER (see `try_wake`) takes it.
            // Walking past the door on the way to a shard should never end
            // a run the player did not mean to end.
            if shards >= needed {
                if !self
                    .toasts
                    .iter()
                    .any(|(msg, _)| msg.starts_with("The door stands open"))
                {
                    self.toast("The door stands open. Press ENTER to wake.");
                    self.tone(660.0, 0.12);
                }
            } else if !self
                .toasts
                .iter()
                .any(|(msg, _)| msg.starts_with("The door"))
            {
                self.toast(format!(
                    "The door is shut. {} more lucidity.",
                    needed.saturating_sub(shards)
                ));
                self.tone(220.0, 0.15);
            }
            return;
        }

        let at_portal = here.0.abs_diff(portal.0) <= 1 && here.1.abs_diff(portal.1) <= 1;
        if at_portal {
            if sigil_total > 0 && self.sigils_taken < sigil_total {
                if !self
                    .toasts
                    .iter()
                    .any(|(msg, _)| msg.starts_with("The way needs"))
                {
                    self.toast(format!("The way needs all {sigil_total} sigils."));
                }
                return;
            }
            self.go_deeper();
        }
    }

    /// Whether the dreamer is standing in the wake door's threshold.
    pub fn at_wake(&self) -> bool {
        let (Some(dream), Some(position)) = (self.dream.as_ref(), self.current_player_position())
        else {
            return false;
        };
        let (tx, ty) = gen::world_to_tile(position);
        if tx < 0 || ty < 0 {
            return false;
        }
        let (tx, ty) = (tx as usize, ty as usize);
        tx.abs_diff(dream.wake.0) <= 1 && ty.abs_diff(dream.wake.1) <= 1
    }

    /// Takes the wake door, if there is one underfoot and it has enough
    /// lucidity behind it. Every refusal says why, so a player never presses
    /// ENTER and sees nothing happen.
    pub fn try_wake(&mut self) {
        if !self.at_wake() {
            return;
        }
        let Some(run) = self.run.as_ref() else {
            return;
        };
        if run.shards < run.shards_needed {
            self.toast(format!(
                "The door is shut. {} more lucidity.",
                run.shards_needed.saturating_sub(run.shards)
            ));
            self.tone(220.0, 0.15);
            return;
        }
        self.end_run(RunEnd::Woke);
    }

    pub fn go_deeper(&mut self) {
        let (offer, twist) = {
            let Some(run) = self.run.as_mut() else {
                return;
            };
            let now = self.time;
            let mut rng = Rng::new(run.seed ^ ((run.depth as u64) << 32) ^ now.to_bits() as u64);
            run.advance_dream(&mut rng);
            run.roll_offer(&mut rng);
            run.heal_one();
            (run.offer.clone(), run.twist)
        };
        self.offer = offer;
        self.refresh_mods();
        if self.offer.is_empty() {
            let (seed, depth) = self
                .run
                .as_ref()
                .map(|run| (run.seed, run.depth))
                .unwrap_or((0, 1));
            self.toast("The deck is quiet: nothing left to dream.");
            self.save_snapshot();
            self.load_dream(seed, depth);
            self.mode = Mode::Playing;
            return;
        }
        if let Some(twist) = twist {
            self.booklet
                .meet(&format!("{} — {}", twist.label(), twist.blurb()));
            self.toast(format!("{}: {}", twist.label(), twist.blurb()));
        }
        self.mode = Mode::CardPick;
        self.tone(560.0, 0.18);
    }

    pub fn choose_card(&mut self, index: usize) {
        let Some(card) = self.offer.get(index).copied() else {
            return;
        };
        let (seed, depth) = {
            let booklet = self.booklet.clone();
            let Some(run) = self.run.as_mut() else {
                return;
            };
            run.take_card(card, &booklet);
            (run.seed, run.depth)
        };
        self.booklet
            .meet(&format!("{} — {}", card.name, card.blurb));
        self.refresh_mods();
        self.save_snapshot();
        self.load_dream(seed, depth);
        self.mode = Mode::Playing;
        self.tone(600.0, 0.12);
    }

    pub fn skip_card(&mut self) {
        let (seed, depth) = {
            let Some(run) = self.run.as_mut() else {
                return;
            };
            run.skip_card();
            (run.seed, run.depth)
        };
        self.toast(format!("Skipped for {} dust.", 6 + depth * 2));
        self.save_snapshot();
        self.load_dream(seed, depth);
        self.mode = Mode::Playing;
    }

    pub fn reroll(&mut self) {
        let mut new_offer = None;
        {
            let Some(run) = self.run.as_mut() else {
                return;
            };
            let mut rng = Rng::new(run.seed ^ ((run.depth as u64) << 24) ^ 0x5eed);
            if run.reroll(&mut rng) {
                new_offer = Some(run.offer.clone());
            }
        }
        match new_offer {
            Some(offer) => {
                self.offer = offer;
                self.tone(520.0, 0.1);
            }
            None => self.toast("The cards will not turn again."),
        }
    }

    pub fn end_run(&mut self, end: RunEnd) {
        let Some(mut run) = self.run.take() else {
            return;
        };
        let before_best = self.booklet.best_depth;
        let earned = run.payout(&self.booklet);
        let banked = run.finish(end, &mut self.booklet);
        if let Err(err) = booklet::save(&self.booklet, &self.booklet_path) {
            log::warn!("could not save the booklet: {err}");
        }
        self.summary = Some(Summary {
            end,
            depth: run.depth,
            shards: run.shards,
            dreams: run.stats.dreams,
            nightmares: run.stats.nightmares,
            catches: run.stats.catches,
            chain: run.stats.best_chain,
            time: run.stats.time_secs,
            earned,
            banked,
            new_best: self.booklet.best_depth > before_best,
        });
        self.mode = Mode::Summary;
        self.paused = false;
        self.motes.clear();
        self.tone(if end == RunEnd::Woke { 660.0 } else { 120.0 }, 0.4);
    }

    pub fn save_snapshot(&mut self) {
        let snapshot = self.run.as_ref().map(|run| run.snapshot());
        if let Some(snapshot) = snapshot {
            self.booklet.snapshot = Some(snapshot);
            if let Err(err) = booklet::save(&self.booklet, &self.booklet_path) {
                log::warn!("could not save the booklet: {err}");
            }
        }
    }

    pub fn respawn_player(&mut self, from: Vec3) {
        // The last place the player was actually grounded. Falling back to
        // the dream's own start tile keeps a corrupted/empty trail from
        // dropping them into the same pit again and again, losing a nerve
        // each time.
        let fallback = self
            .dream
            .as_ref()
            .map(|dream| gen::tile_center(dream.start.0, dream.start.1))
            .unwrap_or(Vec3::ZERO);
        let safe = if self.safe_spot.y > -2.0 {
            self.safe_spot
        } else {
            fallback
        };
        self.teleport_player(from, safe + Vec3::Y * 1.2);
        let booklet = self.booklet.clone();
        let caught = self
            .run
            .as_mut()
            .map(|run| run.hit(&booklet))
            .unwrap_or(false);
        self.effects.trigger(ScreenEffectSpec {
            color: [0.2, 0.3, 1.0],
            strength: 0.5,
            fade_in_secs: 0.05,
            hold_secs: 0.1,
            fade_out_secs: 0.4,
        });
        if caught {
            self.end_run(RunEnd::Caught);
        } else {
            self.toast("You fall out of the dream and back into it.");
        }
    }

    pub fn current_player_position(&self) -> Option<Vec3> {
        let player = self.player?;
        let mut query = self.world.query_one::<&Transform>(player).ok()?;
        query.get().map(|transform| transform.position)
    }

    pub fn burst(&mut self, at: Vec3, color: [f32; 4], count: usize) {
        let mut rng = Rng::new(self.time.to_bits() as u64 ^ at.x.to_bits() as u64 ^ 0x9e37);
        for _ in 0..count {
            let dir =
                Vec3::new(rng.signed(), rng.unit() * 0.9 + 0.1, rng.signed()).normalize_or_zero();
            self.motes.push(Mote {
                position: at,
                velocity: dir * rng.range_f32(1.5, 5.5),
                color,
                age: 0.0,
                life: rng.range_f32(0.35, 0.9),
                size: rng.range_f32(0.06, 0.16),
            });
        }
    }

    pub fn motes_update(&mut self, dt: f32) {
        for mote in &mut self.motes {
            mote.age += dt;
            mote.velocity.y -= 7.0 * dt;
            mote.position += mote.velocity * dt;
        }
        self.motes.retain(|mote| mote.age < mote.life);
        for slash in &mut self.slashes {
            slash.age += dt;
        }
        self.slashes.retain(|slash| slash.age < 0.18);
    }
}



fn scale_rgb(rgb: [f32; 3], factor: f32) -> [f32; 3] {
    [
        (rgb[0] * factor).clamp(0.0, 1.0),
        (rgb[1] * factor).clamp(0.0, 1.0),
        (rgb[2] * factor).clamp(0.0, 1.0),
    ]
}

fn hex(rgb: [f32; 3]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (rgb[0].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0) as u8
    )
}

fn describe(card: &CardDef) -> String {
    let mut parts = Vec::new();
    for effect in card.effects {
        parts.push(match effect {
            Effect::MoveSpeed(v) => format!("{:+.0}% move speed", v * 100.0),
            Effect::Jump(v) => format!("{:+.0}% jump", v * 100.0),
            Effect::Sight(v) => format!("{:+} sight", v),
            Effect::EnemySpeed(v) => format!("{:+.0}% enemy speed", v * 100.0),
            Effect::DustPct(v) => format!("{:+.0}% dust", v * 100.0),
            Effect::MaxNerve(v) => format!("{:+} nerve", v),
            Effect::Magnet(v) => format!("{:+} shard pull", v),
            Effect::Instability(v) => format!("{:+.0}% dream pressure", v * 100.0),
            Effect::StrikeDamage(v) => format!("{:+} strike damage", v),
            Effect::ShardValue(v) => format!("{:+} lucidity per shard", v),
            Effect::Ability(ability) => format!("teaches {}", ability.label()),
        });
    }
    parts.join(" / ")
}

impl Session {
    pub fn ui_style(ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(10, 12, 18);
        visuals.window_fill = egui::Color32::from_rgb(12, 14, 22);
        visuals.override_text_color = Some(egui::Color32::from_rgb(214, 222, 236));
        visuals.selection.bg_fill = egui::Color32::from_rgb(70, 110, 150);
        ctx.set_visuals(visuals);
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 8.0);
        ctx.set_style(style);
    }

    pub fn draw_title(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(34.0);
            ui.label(
                egui::RichText::new("DREAMSCAPE")
                    .size(64.0)
                    .strong()
                    .color(egui::Color32::from_rgb(226, 236, 255)),
            );
            ui.label(
                egui::RichText::new("R E F O R G E D")
                    .size(20.0)
                    .color(egui::Color32::from_rgb(120, 200, 220)),
            );
            let dream_name = self
                .dream
                .as_ref()
                .map(|dream| dream.name.clone())
                .unwrap_or_default();
            ui.label(
                egui::RichText::new(dream_name)
                    .size(17.0)
                    .italics()
                    .color(egui::Color32::from_rgb(160, 170, 200)),
            );
            ui.add_space(20.0);
        });

        egui::Frame::none()
            .fill(egui::Color32::from_rgba_unmultiplied(8, 10, 16, 210))
            .inner_margin(egui::Margin::symmetric(26.0, 20.0))
            .show(ui, |ui| {
                ui.set_min_width(420.0);
                let book = self.booklet.clone();
                let mut action: Option<&str> = None;
                if ui
                    .add_sized(
                        [420.0, 36.0],
                        egui::Button::new(egui::RichText::new("NEW RUN   [Enter]").size(17.0)),
                    )
                    .clicked()
                {
                    action = Some("new");
                }
                ui.add_enabled_ui(book.snapshot.is_some(), |ui| {
                    if ui
                        .add_sized(
                            [420.0, 34.0],
                            egui::Button::new(egui::RichText::new("CONTINUE   [C]").size(16.0)),
                        )
                        .clicked()
                    {
                        action = Some("continue");
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_sized(
                            [202.0, 32.0],
                            egui::Button::new(egui::RichText::new("LUCID STORE   [S]").size(15.0)),
                        )
                        .clicked()
                    {
                        action = Some("store");
                    }
                    if ui
                        .add_sized(
                            [202.0, 32.0],
                            egui::Button::new(egui::RichText::new("CODEX   [X]").size(15.0)),
                        )
                        .clicked()
                    {
                        action = Some("codex");
                    }
                });
                if ui
                    .add_sized(
                        [420.0, 32.0],
                        egui::Button::new(egui::RichText::new("TODAY'S DREAM   [T]").size(15.0)),
                    )
                    .clicked()
                {
                    action = Some("daily");
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(format!("DUST {}", book.dust));
                    ui.separator();
                    ui.label(format!("BEST DEPTH {}", book.best_depth));
                    ui.separator();
                    ui.label(format!("RUNS {}", book.runs));
                });
                ui.horizontal(|ui| {
                    ui.label("ASCENSION");
                    let mut ascension = book.ascension;
                    ui.add(egui::Slider::new(&mut ascension, 0..=9));
                    if ascension != book.ascension {
                        self.booklet.ascension = ascension;
                        let _ = booklet::save(&self.booklet, &self.booklet_path);
                    }
                });
                ui.label(
                    egui::RichText::new(
                        "WASD move / Space jump / F strike / E,Q abilities / ENTER wake / P or Esc pause",
                    )
                    .size(12.0)
                    .color(egui::Color32::from_rgb(130, 140, 160)),
                );

                if let Some(action) = action {
                    self.take_title_action(action);
                }
            });
    }

    pub fn take_title_action(&mut self, action: &str) {
        match action {
            "new" => {
                let seed = time_seed();
                self.start_run(seed);
            }
            "continue" => {
                self.continue_run();
            }
            "store" => self.mode = Mode::Store,
            "codex" => self.mode = Mode::Codex,
            "daily" => {
                let seed = daily_seed();
                self.start_run(seed);
                self.toast("Today's dream. The same one for everyone.");
            }
            _ => {}
        }
    }

    pub fn draw_hud(&mut self, ctx: &egui::Context) {
        let Some(run) = self.run.as_ref() else {
            return;
        };
        let palette = self.palette;
        let depth = run.depth;
        let shards = run.shards;
        let needed = run.shards_needed;
        let nerve = run.nerve;
        let max_nerve = run.max_nerve.max(1);
        let dust = run.dust;
        let instability = run.instability;
        let card_count = run.cards.len();
        let twist = run.twist;
        let chain = run.chain;
        let resonance = cards::resonance(&run.cards);
        let dream_name = self
            .dream
            .as_ref()
            .map(|dream| dream.name.clone())
            .unwrap_or_default();
        let theme = self
            .dream
            .as_ref()
            .map(|dream| dream.theme.label().to_string())
            .unwrap_or_default();
        let sigils = self
            .dream
            .as_ref()
            .map(|dream| (self.sigils_taken, dream.sigils.len()))
            .filter(|(_, total)| *total > 0);
        let abilities = self.abilities;
        let cooldowns = self.ability_cd;
        let toasts = self.toasts.clone();
        let at_wake = self.at_wake();

        egui::Area::new("hud_top".into())
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(18.0, 16.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(egui::Color32::from_rgba_unmultiplied(6, 8, 14, 190))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.label(
                            egui::RichText::new(format!("DREAM {depth}"))
                                .size(22.0)
                                .strong()
                                .color(egui::Color32::from_rgb(
                                    (palette.accent[0] * 255.0) as u8,
                                    (palette.accent[1] * 255.0) as u8,
                                    (palette.accent[2] * 255.0) as u8,
                                )),
                        );
                        ui.label(
                            egui::RichText::new(format!("{theme} — {dream_name}"))
                                .size(12.0)
                                .italics()
                                .color(egui::Color32::from_rgb(150, 160, 180)),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("NERVE")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(150, 160, 180)),
                            );
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(max_nerve as f32 * 18.0, 16.0),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter();
                            for i in 0..max_nerve {
                                let filled = i < nerve;
                                let color = if filled {
                                    egui::Color32::from_rgb(255, 110, 130)
                                } else {
                                    egui::Color32::from_rgb(60, 52, 64)
                                };
                                painter.rect_filled(
                                    egui::Rect::from_min_size(
                                        egui::pos2(rect.left() + i as f32 * 18.0, rect.top() + 2.0),
                                        egui::vec2(12.0, 12.0),
                                    ),
                                    2.0,
                                    color,
                                );
                            }
                        });
                        ui.add_space(3.0);
                        ui.label(format!("LUCIDITY {shards}/{needed}"));
                        if let Some((taken, total)) = sigils {
                            ui.label(format!("SIGILS {taken}/{total}"));
                        }
                        ui.label(
                            egui::RichText::new(format!(
                                "DUST {dust}   CARDS {card_count}   CHAIN x{chain}"
                            ))
                            .size(13.0),
                        );
                        ui.add_space(6.0);
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(276.0, 10.0), egui::Sense::hover());
                        let painter = ui.painter();
                        painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(28, 26, 34));
                        let fill_width = rect.width() * instability;
                        if fill_width > 0.5 {
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    rect.min,
                                    egui::vec2(fill_width, rect.height()),
                                ),
                                2.0_f32,
                                egui::Color32::from_rgb(
                                    (90.0 + instability * 165.0) as u8,
                                    (200.0 - instability * 150.0) as u8,
                                    210,
                                ),
                            );
                        }
                        ui.label(
                            egui::RichText::new("DREAM PRESSURE")
                                .size(10.0)
                                .color(egui::Color32::from_rgb(140, 150, 170)),
                        );
                    });
            });

        if let Some(twist) = twist {
            egui::Area::new("hud_twist".into())
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 16.0))
                .show(ctx, |ui| {
                    egui::Frame::none()
                        .fill(egui::Color32::from_rgba_unmultiplied(40, 12, 20, 200))
                        .inner_margin(egui::Margin::symmetric(14.0, 8.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(twist.label())
                                        .size(16.0)
                                        .strong()
                                        .color(egui::Color32::from_rgb(255, 170, 190)),
                                );
                                ui.label(
                                    egui::RichText::new(twist.blurb())
                                        .size(11.0)
                                        .color(egui::Color32::from_rgb(200, 170, 180)),
                                );
                            });
                        });
                });
        }

        egui::Area::new("hud_bottom".into())
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(18.0, -16.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(egui::Color32::from_rgba_unmultiplied(6, 8, 14, 190))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (suit, tier) in resonance {
                                let color = egui::Color32::from_rgb(
                                    (suit.color()[0] * 255.0) as u8,
                                    (suit.color()[1] * 255.0) as u8,
                                    (suit.color()[2] * 255.0) as u8,
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        suit.label(),
                                        ".".repeat(tier as usize)
                                    ))
                                    .size(11.0)
                                    .color(if tier > 0 {
                                        color
                                    } else {
                                        egui::Color32::from_rgb(90, 96, 110)
                                    }),
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            for (slot, ability) in abilities.iter().enumerate() {
                                let key = if slot == 0 { "E" } else { "Q" };
                                let text = match ability {
                                    Some(ability) => {
                                        let cd = cooldowns[slot];
                                        if cd > 0.0 {
                                            format!("{key} {} {cd:.1}s", ability.label())
                                        } else {
                                            format!("{key} {}", ability.label())
                                        }
                                    }
                                    None => format!("{key} —"),
                                };
                                let ready = ability.is_some() && cooldowns[slot] <= 0.0;
                                ui.label(egui::RichText::new(text).size(12.0).color(if ready {
                                    egui::Color32::from_rgb(150, 230, 255)
                                } else {
                                    egui::Color32::from_rgb(110, 118, 132)
                                }));
                            }
                        });
                    });
            });

        if at_wake {
            let (text, color) = if shards >= needed {
                (
                    "THE DOOR STANDS OPEN — ENTER TO WAKE".to_string(),
                    egui::Color32::from_rgb(255, 232, 170),
                )
            } else {
                (
                    format!(
                        "THE DOOR IS SHUT — {} MORE LUCIDITY",
                        needed.saturating_sub(shards)
                    ),
                    egui::Color32::from_rgb(170, 180, 200),
                )
            };
            egui::Area::new("hud_wake".into())
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -70.0))
                .show(ctx, |ui| {
                    egui::Frame::none()
                        .fill(egui::Color32::from_rgba_unmultiplied(8, 10, 16, 205))
                        .inner_margin(egui::Margin::symmetric(14.0, 7.0))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(text).size(15.0).strong().color(color));
                        });
                });
        }

        if !toasts.is_empty() {
            egui::Area::new("hud_toasts".into())
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -22.0))
                .show(ctx, |ui| {
                    for (message, remaining) in toasts {
                        let alpha = (remaining.min(1.0) * 255.0) as u8;
                        ui.label(
                            egui::RichText::new(message)
                                .size(15.0)
                                .color(egui::Color32::from_rgba_unmultiplied(230, 236, 255, alpha)),
                        );
                    }
                });
        }
    }

    pub fn draw_cards(&mut self, ui: &mut egui::Ui) {
        let Some(run) = self.run.as_ref() else {
            return;
        };
        let depth = run.depth;
        let reroll_used = run.reroll_used;
        let offered: Vec<&'static CardDef> = self.offer.clone();

        ui.vertical_centered(|ui| {
            ui.add_space(34.0);
            ui.label(
                egui::RichText::new(format!("DREAM {depth} PASSED"))
                    .size(34.0)
                    .strong(),
            );
            ui.label(
                egui::RichText::new("take one thing with you")
                    .size(14.0)
                    .italics()
                    .color(egui::Color32::from_rgb(150, 160, 185)),
            );
            ui.add_space(16.0);
        });

        let mut chosen: Option<usize> = None;
        let mut skip = false;
        let mut reroll = false;

        ui.horizontal(|ui| {
            for (index, card) in offered.iter().enumerate() {
                let suit = card.suit.color();
                let rarity = card.rarity.color();
                let stroke = egui::Stroke::new(
                    2.0_f32,
                    egui::Color32::from_rgb(
                        (suit[0] * 255.0) as u8,
                        (suit[1] * 255.0) as u8,
                        (suit[2] * 255.0) as u8,
                    ),
                );
                egui::Frame::none()
                    .fill(egui::Color32::from_rgba_unmultiplied(14, 16, 26, 235))
                    .stroke(stroke)
                    .inner_margin(egui::Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.set_width(250.0);
                        ui.set_min_height(230.0);
                        ui.label(
                            egui::RichText::new(format!("[{}]", index + 1))
                                .size(12.0)
                                .color(egui::Color32::from_rgb(120, 128, 145)),
                        );
                        ui.label(egui::RichText::new(card.suit.label()).size(11.0).color(
                            egui::Color32::from_rgb(
                                (suit[0] * 255.0) as u8,
                                (suit[1] * 255.0) as u8,
                                (suit[2] * 255.0) as u8,
                            ),
                        ));
                        ui.label(
                            egui::RichText::new(card.name)
                                .size(20.0)
                                .strong()
                                .color(egui::Color32::from_rgb(240, 244, 255)),
                        );
                        ui.label(egui::RichText::new(card.rarity.label()).size(11.0).color(
                            egui::Color32::from_rgb(
                                (rarity[0] * 255.0) as u8,
                                (rarity[1] * 255.0) as u8,
                                (rarity[2] * 255.0) as u8,
                            ),
                        ));
                        if card.cursed {
                            ui.label(
                                egui::RichText::new("CURSED")
                                    .size(11.0)
                                    .strong()
                                    .color(egui::Color32::from_rgb(235, 90, 110)),
                            );
                        }
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(card.blurb)
                                .size(13.0)
                                .color(egui::Color32::from_rgb(180, 188, 205)),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(describe(card))
                                .size(12.0)
                                .color(egui::Color32::from_rgb(150, 220, 190)),
                        );
                        ui.add_space(8.0);
                        if ui
                            .add_sized([220.0, 32.0], egui::Button::new("TAKE"))
                            .clicked()
                        {
                            chosen = Some(index);
                        }
                    });
            }
        });

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button("SKIP FOR DUST").clicked() {
                skip = true;
            }
            if ui
                .add_enabled(!reroll_used, egui::Button::new("REROLL (once a run)"))
                .clicked()
            {
                reroll = true;
            }
        });
        ui.label(
            egui::RichText::new("1 / 2 / 3 to take / R reroll / S skip")
                .size(12.0)
                .color(egui::Color32::from_rgb(120, 130, 150)),
        );

        if let Some(index) = chosen {
            self.choose_card(index);
        } else if skip {
            self.skip_card();
        } else if reroll {
            self.reroll();
        }
    }

    pub fn draw_summary(&mut self, ui: &mut egui::Ui) {
        let Some(summary) = self.summary.as_ref() else {
            return;
        };
        let title = match summary.end {
            RunEnd::Woke => "YOU WAKE UP",
            RunEnd::Caught => "THE DREAM KEEPS YOU",
            RunEnd::Abandoned => "YOU LET GO",
        };
        let mut back = false;
        let mut new_run = false;
        ui.vertical_centered(|ui| {
            ui.add_space(56.0);
            ui.label(egui::RichText::new(title).size(44.0).strong());
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(format!(
                    "depth {} / {} lucidity",
                    summary.depth, summary.shards
                ))
                .size(18.0),
            );
            ui.add_space(16.0);
            egui::Grid::new("summary_grid")
                .num_columns(2)
                .spacing(egui::vec2(28.0, 6.0))
                .show(ui, |ui| {
                    for (label, value) in [
                        ("Dreams passed", summary.dreams.to_string()),
                        ("Nightmares", summary.nightmares.to_string()),
                        ("Times caught", summary.catches.to_string()),
                        ("Best chain", summary.chain.to_string()),
                        ("Time asleep", format!("{:.0}s", summary.time)),
                        ("Dust earned", summary.earned.to_string()),
                        ("Dust banked", summary.banked.to_string()),
                    ] {
                        ui.label(
                            egui::RichText::new(label)
                                .color(egui::Color32::from_rgb(150, 160, 180)),
                        );
                        ui.label(egui::RichText::new(value).strong());
                        ui.end_row();
                    }
                });
            if summary.new_best {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("NEW DEEPEST DREAM")
                        .size(16.0)
                        .color(egui::Color32::from_rgb(255, 210, 120)),
                );
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if ui.button("BACK TO TITLE").clicked() {
                    back = true;
                }
                if ui.button("DREAM AGAIN").clicked() {
                    new_run = true;
                }
            });
        });
        if back {
            self.mode = Mode::Title;
            self.summary = None;
        }
        if new_run {
            self.start_run(time_seed());
        }
    }

    pub fn draw_store(&mut self, ui: &mut egui::Ui) {
        let mut buy: Option<&'static str> = None;
        let mut back = false;
        ui.vertical_centered(|ui| {
            ui.add_space(26.0);
            ui.label(egui::RichText::new("THE LUCID STORE").size(36.0).strong());
            ui.label(
                egui::RichText::new("a sleepy moth sells what survives waking")
                    .italics()
                    .color(egui::Color32::from_rgb(160, 170, 190)),
            );
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(format!("DUST {}", self.booklet.dust))
                    .size(20.0)
                    .color(egui::Color32::from_rgb(255, 220, 140)),
            );
            ui.add_space(12.0);
        });
        egui::ScrollArea::vertical()
            .max_height(400.0)
            .show(ui, |ui| {
                for perk in booklet::PERKS {
                    let owned = self.booklet.has_perk(perk.id);
                    let affordable = self.booklet.dust >= perk.cost;
                    egui::Frame::none()
                        .fill(egui::Color32::from_rgba_unmultiplied(16, 18, 28, 230))
                        .inner_margin(egui::Margin::symmetric(16.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(540.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(perk.name).size(18.0).strong());
                                    ui.label(
                                        egui::RichText::new(perk.blurb)
                                            .size(13.0)
                                            .color(egui::Color32::from_rgb(170, 180, 200)),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if owned {
                                            ui.label(
                                                egui::RichText::new("OWNED")
                                                    .color(egui::Color32::from_rgb(120, 210, 150)),
                                            );
                                        } else if ui
                                            .add_enabled(
                                                affordable,
                                                egui::Button::new(format!("{} dust", perk.cost)),
                                            )
                                            .clicked()
                                        {
                                            buy = Some(perk.id);
                                        }
                                    },
                                );
                            });
                        });
                }
            });
        ui.add_space(8.0);
        if ui.button("BACK").clicked() {
            back = true;
        }
        if let Some(id) = buy {
            if self.booklet.buy_perk(id) {
                let _ = booklet::save(&self.booklet, &self.booklet_path);
            }
        }
        if back {
            self.mode = Mode::Title;
        }
    }

    pub fn draw_codex(&mut self, ui: &mut egui::Ui) {
        let mut back = false;
        ui.vertical_centered(|ui| {
            ui.add_space(26.0);
            ui.label(egui::RichText::new("CODEX").size(36.0).strong());
            ui.label(
                egui::RichText::new(format!(
                    "{} dreams and things remembered",
                    self.booklet.codex.len()
                ))
                .italics()
                .color(egui::Color32::from_rgb(160, 170, 190)),
            );
            ui.add_space(12.0);
        });
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                if self.booklet.codex.is_empty() {
                    ui.label("Nothing yet. Sleep on it.");
                }
                for entry in &self.booklet.codex {
                    ui.label(
                        egui::RichText::new(entry)
                            .size(14.0)
                            .color(egui::Color32::from_rgb(190, 200, 220)),
                    );
                    ui.separator();
                }
            });
        if ui.button("BACK").clicked() {
            back = true;
        }
        if back {
            self.mode = Mode::Title;
        }
    }

    pub fn draw_pause(&mut self, ctx: &egui::Context) -> Option<PauseAction> {
        let mut action = None;
        egui::Area::new("pause_shade".into())
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(egui::Color32::from_rgba_unmultiplied(6, 8, 14, 235))
                    .inner_margin(egui::Margin::symmetric(30.0, 24.0))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new("PAUSED").size(30.0).strong());
                            ui.label(
                                egui::RichText::new("The dream waits. It is very good at waiting.")
                                    .italics()
                                    .color(egui::Color32::from_rgb(160, 170, 190)),
                            );
                            ui.add_space(10.0);
                            if ui.button("RESUME").clicked() {
                                action = Some(PauseAction::Resume);
                            }
                            if ui.button("SAVE AND LEAVE").clicked() {
                                action = Some(PauseAction::Leave);
                            }
                            if ui.button("LET GO (END RUN)").clicked() {
                                action = Some(PauseAction::Abandon);
                            }
                        });
                    });
            });
        action
    }
}


// ---------------------------------------------------------------------------
// Frame stepping and input
// ---------------------------------------------------------------------------

impl Session {
    /// Advances one frame of the real game: effects, animation, then whatever
    /// the current mode simulates. This is the exact call `main.rs` makes every
    /// frame, and the one `tests/descent.rs` drives headlessly.
    /// The third-person view matrix the window feeds to the renderer. It lives
    /// here, next to the yaw/pitch/target it reads, so a headless run can check
    /// the camera follows the dreamer.
    pub fn camera_view(&self) -> Mat4 {
        let dir = Vec3::new(
            self.camera_yaw.sin() * self.camera_pitch.cos(),
            self.camera_pitch.sin(),
            -self.camera_yaw.cos() * self.camera_pitch.cos(),
        );
        let look_at = self.camera_target + Vec3::Y * 0.2;
        let eye = look_at - dir * 13.5;
        Mat4::look_at_rh(eye, look_at, Vec3::Y)
    }

    pub fn update(&mut self, dt: f32, controls: &Controls) {
        self.time += dt;
        self.melt = (self.melt - dt * 0.9).max(0.0);
        self.effects.tick(dt);
        self.shake.tick(dt);
        self.animate_spins(dt);
        self.motes_update(dt);
        for toast in &mut self.toasts {
            toast.1 -= dt;
        }
        self.toasts.retain(|(_, remaining)| *remaining > 0.0);

        match self.mode {
            Mode::Playing => {
                if !self.paused {
                    self.update_playing(controls, dt);
                }
            }
            Mode::Title | Mode::Store | Mode::Codex | Mode::Summary => self.update_title(dt),
            Mode::CardPick => {}
        }
    }

    /// One key press, routed exactly as the window routes it. Returns what the
    /// window still has to do (quit, or rebuild the shader look).
    pub fn handle_key(&mut self, key: Keycode) -> KeyOutcome {
        match self.mode {
            Mode::Title => match key {
                Keycode::Return | Keycode::KpEnter => {
                    self.start_run(time_seed());
                }
                Keycode::C => self.continue_run(),
                Keycode::S => self.mode = Mode::Store,
                Keycode::X => self.mode = Mode::Codex,
                Keycode::T => {
                    self.start_run(daily_seed());
                    self.toast("Today's dream. The same one for everyone.");
                }
                Keycode::Escape | Keycode::Q => return KeyOutcome::Quit,
                Keycode::F2 => return KeyOutcome::CycleProfile,
                _ => {}
            },
            Mode::Playing => match key {
                // P as well as Escape: a browser window keeps Escape for
                // itself, and the original game learned that the hard way.
                Keycode::Escape | Keycode::P => {
                    if self.paused {
                        self.paused = false;
                    } else {
                        self.paused = true;
                        self.save_snapshot();
                    }
                }
                Keycode::Return | Keycode::KpEnter => self.try_wake(),
                Keycode::F2 => return KeyOutcome::CycleProfile,
                _ => {}
            },
            Mode::CardPick => match key {
                Keycode::Num1 => self.choose_card(0),
                Keycode::Num2 => self.choose_card(1),
                Keycode::Num3 => self.choose_card(2),
                Keycode::R => self.reroll(),
                Keycode::S => self.skip_card(),
                _ => {}
            },
            Mode::Summary => {
                if matches!(key, Keycode::Return | Keycode::KpEnter) {
                    self.mode = Mode::Title;
                    self.summary = None;
                }
            }
            Mode::Store | Mode::Codex => {
                if matches!(key, Keycode::Escape | Keycode::B) {
                    self.mode = Mode::Title;
                }
            }
        }
        KeyOutcome::None
    }

    /// Buys a Lucid Store perk through the one code path the UI and the
    /// headless harness share. Returns whether the purchase actually happened.
    pub fn buy_perk(&mut self, id: &str) -> bool {
        if !self.booklet.buy_perk(id) {
            return false;
        }
        if let Err(err) = booklet::save(&self.booklet, &self.booklet_path) {
            log::warn!("could not save the booklet after a purchase: {err}");
        }
        true
    }

    /// Sets the title screen's ascension dial, persisting it. Ascension is
    /// read live by enemy speed and payout, so a change applies to the very
    /// next frame of an in-progress run too.
    pub fn set_ascension(&mut self, value: u32) {
        self.booklet.ascension = value.min(9);
        if let Err(err) = booklet::save(&self.booklet, &self.booklet_path) {
            log::warn!("could not save the ascension: {err}");
        }
    }
}

// ---------------------------------------------------------------------------
// GPU resources — only ever constructed by the windowed build
// ---------------------------------------------------------------------------

/// Everything the renderer owns: the shared cube/quad meshes, the solid-colour
/// texture cache, the low-res renderer and the current shader look. A headless
/// `Session` has none of this and never touches it.
pub struct Gfx {
    gl: Arc<glow::Context>,
    pub cube: Option<Arc<GpuMesh>>,
    pub quad: Option<Arc<GpuMesh>>,
    pub white: Option<Arc<GpuTexture>>,
    colors: HashMap<[u8; 3], Arc<GpuTexture>>,
    pub renderer: Option<Renderer>,
    pub shader_cache: Option<ShaderVariantCache>,
    pub render_params: RenderParams,
    pub profile: ShaderProfile,
    pub asset_root: PathBuf,
}

impl Gfx {
    pub fn new(
        gl: Arc<glow::Context>,
        asset_root: PathBuf,
        drawable: (u32, u32),
    ) -> Result<Self> {
        let profiles = load_profiles(&asset_root);
        let profile = profiles
            .iter()
            .find(|candidate| candidate.name == "liminal")
            .cloned()
            .unwrap_or_else(|| profiles[0].clone());
        let mut gfx = Self {
            gl,
            cube: None,
            quad: None,
            white: None,
            colors: HashMap::new(),
            renderer: None,
            shader_cache: None,
            render_params: profile.render,
            profile,
            asset_root,
        };
        gfx.apply_profile(drawable)?;

        // A deterministic grain tile. The shader scrolls its sampling offset,
        // so the noise itself never needs regenerating.
        let mut rng = Rng::new(0xA11CE);
        let mut grain = Vec::with_capacity(64 * 64 * 4);
        for _ in 0..64 * 64 {
            let value = (rng.unit() * 255.0) as u8;
            grain.extend_from_slice(&[value, value, value, 255]);
        }
        if let Some(renderer) = gfx.renderer.as_mut() {
            renderer.set_grain_texture(&gfx.gl, 64, &grain);
        }
        Ok(gfx)
    }

    pub fn gl(&self) -> &glow::Context {
        &self.gl
    }

    pub fn ensure_meshes(&mut self) -> Result<()> {
        let gl = Arc::clone(&self.gl);
        if self.cube.is_none() {
            self.cube = Some(Arc::new(GpuMesh::upload(&gl, &primitives::cube())?));
        }
        if self.quad.is_none() {
            self.quad = Some(Arc::new(GpuMesh::upload(&gl, &primitives::quad())?));
        }
        if self.white.is_none() {
            let tex =
                GpuTexture::from_rgba8(&gl, &[255, 255, 255, 255], 1, 1, TextureFilter::Nearest)?;
            self.white = Some(Arc::new(tex));
        }
        Ok(())
    }

    /// Solid-colour texture cache. The shader samples `uTex` for every surface
    /// and multiplies by light, so a 1x1 texture is all a flat colour needs —
    /// and one shared texture per colour beats a shader variant per material.
    pub fn color(&mut self, rgb: [f32; 3]) -> Arc<GpuTexture> {
        let gl = Arc::clone(&self.gl);
        let key = [
            (rgb[0].clamp(0.0, 1.0) * 255.0) as u8,
            (rgb[1].clamp(0.0, 1.0) * 255.0) as u8,
            (rgb[2].clamp(0.0, 1.0) * 255.0) as u8,
        ];
        if let Some(existing) = self.colors.get(&key) {
            return Arc::clone(existing);
        }
        let made = GpuTexture::from_rgba8(
            &gl,
            &[key[0], key[1], key[2], 255],
            1,
            1,
            TextureFilter::Nearest,
        )
        .ok()
        .map(Arc::new);
        let tex = match made {
            Some(tex) => tex,
            None => Arc::clone(self.white.as_ref().expect("white texture")),
        };
        self.colors.insert(key, Arc::clone(&tex));
        tex
    }

    pub fn apply_profile(&mut self, drawable: (u32, u32)) -> Result<()> {
        let vertex = std::fs::read_to_string(self.asset_root.join(&self.profile.vertex_shader))?;
        let fragment =
            std::fs::read_to_string(self.asset_root.join(&self.profile.fragment_shader))?;
        self.shader_cache = Some(ShaderVariantCache::new(vertex, fragment));
        let post =
            std::fs::read_to_string(self.asset_root.join(&self.profile.post_fragment_shader))?;
        let gl = Arc::clone(&self.gl);
        match self.renderer.as_mut() {
            Some(renderer) => {
                renderer.set_composite_shader(&gl, &post)?;
                renderer.set_resolution_scale(self.profile.render.resolution_scale);
                renderer.resize_if_needed(&gl, drawable)?;
            }
            None => {
                self.renderer = Some(Renderer::new(
                    &gl,
                    drawable,
                    self.profile.render.resolution_scale,
                    &post,
                )?);
            }
        }
        self.render_params = self.profile.render;
        Ok(())
    }

    /// Swaps to the next saved shader look, rebuilding the composite pass and
    /// the mesh shader cache. F2 does this while playing.
    pub fn cycle_profile(&mut self, drawable: (u32, u32)) -> Result<()> {
        let profiles = load_profiles(&self.asset_root);
        let index = profiles
            .iter()
            .position(|candidate| candidate.name == self.profile.name)
            .unwrap_or(0);
        self.profile = profiles[(index + 1) % profiles.len()].clone();
        self.apply_profile(drawable)
    }
}

fn resolve_asset_root() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    if exe_dir.join("assets").is_dir() {
        return exe_dir;
    }
    // Debug builds (and `cargo run`) read straight from the crate directory,
    // so assets don't need copying next to the binary on every edit.
    if cfg!(debug_assertions) {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    }
    exe_dir
}

/// Where the meta save lives: beside the assets, so a packaged build keeps the
/// booklet next to its .exe.
pub fn default_booklet_path() -> PathBuf {
    resolve_asset_root().join("booklet.ron")
}

/// One seed per calendar day (UTC), so everyone sharing a build dreams the
/// same dream on the same day.
pub fn daily_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0);
    // Scramble the day count so consecutive days don't look related.
    days.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1CE
}

pub fn time_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

fn default_profiles() -> Vec<ShaderProfile> {
    let liminal = RenderParams {
        resolution_scale: 0.55,
        fixed_resolution: None,
        fog_color: [0.03, 0.05, 0.07],
        fog_start: 9.0,
        fog_end: 46.0,
        color_levels: 36,
        dither_strength: 0.35,
        lighting_mode: LightingMode::VertexLit,
        ambient_color: [0.18, 0.18, 0.26],
        vertex_snap_amount: 0.0,
        affine_texture_mapping: false,
        texture_filter: TextureFilterMode::Nearest,
        sky_horizon_color: [0.05, 0.10, 0.14],
        sky_zenith_color: [0.01, 0.02, 0.05],
        backface_culling: true,
        ..Default::default()
    };
    let wobble = RenderParams {
        resolution_scale: 0.4,
        color_levels: 20,
        dither_strength: 0.6,
        vertex_snap_amount: 0.004,
        affine_texture_mapping: true,
        ..liminal
    };
    let clean = RenderParams {
        resolution_scale: 0.85,
        color_levels: 64,
        dither_strength: 0.0,
        vertex_snap_amount: 0.0,
        affine_texture_mapping: false,
        texture_filter: TextureFilterMode::Bilinear,
        ..liminal
    };
    let profile = |name: &str, render: RenderParams| ShaderProfile {
        name: name.to_string(),
        vertex_shader: PathBuf::from("assets/shaders/mesh.vert"),
        fragment_shader: PathBuf::from("assets/shaders/mesh.frag"),
        post_fragment_shader: PathBuf::from("assets/shaders/post_composite.frag"),
        render,
    };
    vec![
        profile("liminal", liminal),
        profile("wobble", wobble),
        profile("clean", clean),
    ]
}

fn load_profiles(asset_root: &std::path::Path) -> Vec<ShaderProfile> {
    let dir = asset_root.join("profiles");
    if let Err(err) = std::fs::create_dir_all(&dir) {
        log::warn!("could not create the profiles folder: {err}");
        return default_profiles();
    }
    let mut profiles = profile::load_dir(&dir).unwrap_or_default();
    if profiles.is_empty() {
        profiles = default_profiles();
        for saved in &profiles {
            let path = dir.join(format!("{}.ron", saved.name));
            if let Err(err) = profile::save_to_file(saved, &path) {
                log::warn!("could not write profile {path:?}: {err}");
            }
        }
    }
    profiles
}
