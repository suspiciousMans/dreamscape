//! The window: SDL events into a `Session`, a frame out of it, and the pixels.
//!
//! Every rule of the game lives in `dreamscape2::session`; this file only
//! builds GPU resources, draws the world the session simulated, and paints the
//! egui UI. Keeping the split this sharp is what lets `tests/descent.rs` drive
//! the same `Session::update` the window drives, with no renderer present.

use std::collections::VecDeque;

use anyhow::Result;
use glam::{Mat4, Quat, Vec3};
use sdl2::event::Event;

use engine::app::{App, Context, Game};
use engine::ecs::{MeshRenderer, Transform};
use engine::glow::{self, HasContext};
use engine::material::{Material, MaterialVariant};
use engine::profile::{LightingMode, RenderParams};
use engine::renderer::{PostParams, ScreenOverlay, VIGNETTE_RINGS};
use engine::ui::egui;
use engine::ui::EguiState;

use dreamscape2::session::{Controls, Gfx, KeyOutcome, Mode, PauseAction, Session};

struct MeshUniforms {
    model: Option<glow::UniformLocation>,
    view: Option<glow::UniformLocation>,
    proj: Option<glow::UniformLocation>,
    light_dir: Option<glow::UniformLocation>,
    ambient: Option<glow::UniformLocation>,
    lighting_mode: Option<glow::UniformLocation>,
    snap: Option<glow::UniformLocation>,
    fog_start: Option<glow::UniformLocation>,
    fog_end: Option<glow::UniformLocation>,
    fog_color: Option<glow::UniformLocation>,
    tex: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
    strangeness: Option<glow::UniformLocation>,
    uv_scale: Option<glow::UniformLocation>,
    melt: Option<glow::UniformLocation>,
    hero: Option<glow::UniformLocation>,
    breathe: Option<glow::UniformLocation>,
    player: Option<glow::UniformLocation>,
    sight: Option<glow::UniformLocation>,
    sight_fade: Option<glow::UniformLocation>,
    lit: Option<glow::UniformLocation>,
    dark: Option<glow::UniformLocation>,
    ghost: Option<glow::UniformLocation>,
    outline: Option<glow::UniformLocation>,
    pulse: Option<glow::UniformLocation>,
    glow: Option<glow::UniformLocation>,
}

impl MeshUniforms {
    fn resolve(gl: &glow::Context, program: glow::Program) -> Self {
        unsafe {
            Self {
                model: gl.get_uniform_location(program, "uModel"),
                view: gl.get_uniform_location(program, "uView"),
                proj: gl.get_uniform_location(program, "uProj"),
                light_dir: gl.get_uniform_location(program, "uLightDir"),
                ambient: gl.get_uniform_location(program, "uAmbientColor"),
                lighting_mode: gl.get_uniform_location(program, "uLightingMode"),
                snap: gl.get_uniform_location(program, "uVertexSnapAmount"),
                fog_start: gl.get_uniform_location(program, "uFogStart"),
                fog_end: gl.get_uniform_location(program, "uFogEnd"),
                fog_color: gl.get_uniform_location(program, "uFogColor"),
                tex: gl.get_uniform_location(program, "uTex"),
                time: gl.get_uniform_location(program, "uTime"),
                strangeness: gl.get_uniform_location(program, "uStrangeness"),
                uv_scale: gl.get_uniform_location(program, "uUVScale"),
                melt: gl.get_uniform_location(program, "uMelt"),
                hero: gl.get_uniform_location(program, "uHero"),
                breathe: gl.get_uniform_location(program, "uBreathe"),
                player: gl.get_uniform_location(program, "uPlayer"),
                sight: gl.get_uniform_location(program, "uSight"),
                sight_fade: gl.get_uniform_location(program, "uSightFade"),
                lit: gl.get_uniform_location(program, "uLit"),
                dark: gl.get_uniform_location(program, "uDark"),
                ghost: gl.get_uniform_location(program, "uGhost"),
                outline: gl.get_uniform_location(program, "uOutline"),
                pulse: gl.get_uniform_location(program, "uPulse"),
                glow: gl.get_uniform_location(program, "uGlow"),
            }
        }
    }
}

fn vignette_rings() -> [f32; VIGNETTE_RINGS] {
    let mut rings = [0.0f32; VIGNETTE_RINGS];
    for (i, ring) in rings.iter_mut().enumerate() {
        let t = i as f32 / (VIGNETTE_RINGS - 1) as f32;
        *ring = 0.62 * t * t;
    }
    rings
}

fn player_position(session: &Session) -> Vec3 {
    session
        .current_player_position()
        .unwrap_or(Vec3::ZERO)
}

fn render_scene(session: &mut Session, ctx: &mut Context) -> Result<()> {
    let gl = ctx.gl();
    let drawable = ctx.drawable_size();
    let aspect = ctx.aspect_ratio();
    let twist = session.twist();
    let player_position = player_position(session);
    let view = session.camera_view();
    let proj = Mat4::perspective_rh_gl(58f32.to_radians(), aspect, 0.05, 240.0);

    let Session {
        gfx,
        world,
        palette,
        effects,
        run,
        player,
        mods,
        motes,
        slashes,
        time,
        melt,
        ..
    } = session;
    let gfx = gfx.as_mut().expect("windowed session has GPU resources");
    let Gfx {
        renderer,
        shader_cache,
        render_params,
        cube,
        quad,
        white,
        ..
    } = gfx;
    let params: RenderParams = *render_params;
    let palette = *palette;
    let melt = *melt;
    let now = *time;
    let (tint_color, tint_strength) = effects.current();
    let glimpse = run.as_ref().map(|run| run.instability).unwrap_or(0.0);
    let player_entity = *player;
    // The dream is lit a little further than the original's tunnel vision:
    // this is a fixed three-quarter camera, so the player needs to read the
    // layout and the pacing enemies a screen ahead.
    let sight = (20.0 + mods.sight * 0.6) * twist.map(|t| t.sight_mult()).unwrap_or(1.0);
    let trails = twist.map(|t| t.trails()).unwrap_or(0.0) + glimpse * 0.1;
    let beat = 0.5 + 0.5 * (*time * 1.7).sin();

    let renderer = renderer.as_mut().expect("renderer set up in init");
    renderer.resize_if_needed(gl, drawable)?;
    renderer.begin_scene(gl);

    let program = {
        let cache = shader_cache.as_mut().expect("shader cache");
        let flags = if params.affine_texture_mapping {
            engine::shader::AFFINE_UV_BIT
        } else {
            0
        };
        cache.get_or_compile(gl, flags)?
    };
    let uniforms = MeshUniforms::resolve(gl, program);

    unsafe {
        gl.clear_color(palette.fog[0], palette.fog[1], palette.fog[2], 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
    }

    let inv_view_proj = (proj * view).inverse();
    renderer.draw_skybox(
        gl,
        inv_view_proj.to_cols_array(),
        palette.sky_horizon,
        palette.sky_zenith,
    );

    unsafe {
        gl.use_program(Some(program));
        gl.uniform_matrix_4_f32_slice(uniforms.view.as_ref(), false, &view.to_cols_array());
        gl.uniform_matrix_4_f32_slice(uniforms.proj.as_ref(), false, &proj.to_cols_array());
        let light = Vec3::new(0.35, 0.85, 0.4).normalize();
        gl.uniform_3_f32(uniforms.light_dir.as_ref(), light.x, light.y, light.z);
        gl.uniform_3_f32(
            uniforms.ambient.as_ref(),
            params.ambient_color[0],
            params.ambient_color[1],
            params.ambient_color[2],
        );
        gl.uniform_1_i32(
            uniforms.lighting_mode.as_ref(),
            match params.lighting_mode {
                LightingMode::Unlit => 0,
                LightingMode::VertexLit => 1,
            },
        );
        gl.uniform_1_f32(uniforms.snap.as_ref(), params.vertex_snap_amount);
        gl.uniform_1_f32(uniforms.fog_start.as_ref(), params.fog_start);
        gl.uniform_1_f32(uniforms.fog_end.as_ref(), params.fog_end);
        gl.uniform_3_f32(
            uniforms.fog_color.as_ref(),
            palette.fog[0],
            palette.fog[1],
            palette.fog[2],
        );
        gl.uniform_1_f32(uniforms.time.as_ref(), now);
        gl.uniform_1_f32(
            uniforms.strangeness.as_ref(),
            palette.strangeness + glimpse * 0.25,
        );
        gl.uniform_1_f32(uniforms.uv_scale.as_ref(), 0.0);
        gl.uniform_1_f32(uniforms.melt.as_ref(), melt);
        gl.uniform_1_f32(uniforms.breathe.as_ref(), 0.12 + glimpse * 0.25);
        gl.uniform_3_f32(
            uniforms.player.as_ref(),
            player_position.x,
            player_position.y,
            player_position.z,
        );
        gl.uniform_1_f32(uniforms.sight.as_ref(), sight);
        gl.uniform_1_f32(uniforms.sight_fade.as_ref(), 0.4);
        gl.uniform_3_f32(
            uniforms.dark.as_ref(),
            palette.darkness[0],
            palette.darkness[1],
            palette.darkness[2],
        );
        gl.uniform_1_f32(uniforms.pulse.as_ref(), beat * 0.35);
        gl.uniform_1_f32(uniforms.glow.as_ref(), palette.glow);
        gl.uniform_1_i32(uniforms.tex.as_ref(), 0);
        gl.uniform_1_f32(uniforms.hero.as_ref(), 0.0);
        gl.uniform_1_f32(uniforms.lit.as_ref(), 0.0);
        gl.uniform_1_f32(uniforms.outline.as_ref(), 0.0);
        gl.uniform_1_f32(uniforms.ghost.as_ref(), 0.0);

        if params.backface_culling {
            gl.enable(glow::CULL_FACE);
            gl.cull_face(glow::BACK);
        } else {
            gl.disable(glow::CULL_FACE);
        }

        // The dreamer's rim: a slightly larger dark shell, then the self-lit
        // body drawn over it.
        if let (Some(player), Some(cube)) = (player_entity, cube.as_ref()) {
            let mut query = world.query_one::<&Transform>(player).ok();
            if let Some(transform) = query.as_mut().and_then(|q| q.get()) {
                let model = Mat4::from_scale_rotation_translation(
                    transform.scale * 1.28,
                    transform.rotation,
                    transform.position,
                );
                gl.uniform_matrix_4_f32_slice(
                    uniforms.model.as_ref(),
                    false,
                    &model.to_cols_array(),
                );
                gl.uniform_1_f32(uniforms.outline.as_ref(), 1.0);
                if let Some(white) = white.as_ref() {
                    white.bind(gl, 0);
                }
                cube.draw(gl);
                gl.uniform_1_f32(uniforms.outline.as_ref(), 0.0);
            }
        }

        for (entity, (transform, mesh_renderer, material)) in world
            .query::<(&Transform, &MeshRenderer, Option<&Material>)>()
            .iter()
        {
            let is_player = Some(entity) == player_entity;
            // `Material::variant` is the authored "does this glow" signal, so
            // props and doors stay readable in the dark. A mesh without one is
            // the plain lit surface.
            let unlit = material
                .map(|material| material.variant == MaterialVariant::Unlit)
                .unwrap_or(false);
            if let Some(texture) = mesh_renderer.texture.as_ref() {
                texture.bind(gl, 0);
            } else if let Some(white) = white.as_ref() {
                white.bind(gl, 0);
            }
            gl.uniform_matrix_4_f32_slice(
                uniforms.model.as_ref(),
                false,
                &transform.matrix().to_cols_array(),
            );
            gl.uniform_1_f32(
                uniforms.lit.as_ref(),
                if is_player {
                    1.0
                } else if unlit {
                    0.75
                } else {
                    0.4
                },
            );
            gl.uniform_1_f32(uniforms.hero.as_ref(), if is_player { 1.0 } else { 0.0 });
            mesh_renderer.mesh.draw(gl);
        }
        gl.uniform_1_f32(uniforms.lit.as_ref(), 0.0);
        gl.uniform_1_f32(uniforms.hero.as_ref(), 0.0);
        gl.disable(glow::CULL_FACE);

        // Slash arcs: flat glowing quads in front of the dreamer.
        if let Some(quad) = quad.as_ref() {
            for slash in slashes.iter() {
                let t = slash.age / 0.18;
                let scale = Vec3::new(2.8, 0.12 + t * 0.2, 1.0);
                let rotation = Quat::from_rotation_y(slash.yaw) * Quat::from_rotation_x(1.2);
                let model =
                    Mat4::from_scale_rotation_translation(scale, rotation, slash.pos + Vec3::Y * 0.4);
                gl.uniform_matrix_4_f32_slice(
                    uniforms.model.as_ref(),
                    false,
                    &model.to_cols_array(),
                );
                gl.uniform_1_f32(uniforms.lit.as_ref(), 1.0);
                gl.uniform_1_f32(uniforms.hero.as_ref(), 1.0);
                if let Some(white) = white.as_ref() {
                    white.bind(gl, 0);
                }
                quad.draw(gl);
            }
            gl.uniform_1_f32(uniforms.lit.as_ref(), 0.0);
            gl.uniform_1_f32(uniforms.hero.as_ref(), 0.0);
        }
    }

    // Camera-facing particles, composited over the scene.
    if let Some(quad) = quad.clone() {
        let (_, billboard, _) = view.inverse().to_scale_rotation_translation();
        let quads: Vec<(std::sync::Arc<engine::mesh::GpuMesh>, [f32; 16], [f32; 4])> = motes
            .iter()
            .map(|mote| {
                let t = (mote.age / mote.life).clamp(0.0, 1.0);
                let mut color = mote.color;
                color[3] *= 1.0 - t;
                color[0] *= 1.0 + (1.0 - t) * 0.6;
                color[1] *= 1.0 + (1.0 - t) * 0.6;
                color[2] *= 1.0 + (1.0 - t) * 0.6;
                let model = Mat4::from_scale_rotation_translation(
                    Vec3::splat(mote.size * (1.0 - t * 0.5)),
                    billboard,
                    mote.position,
                );
                (std::sync::Arc::clone(&quad), model.to_cols_array(), color)
            })
            .collect();
        renderer.draw_particles(
            gl,
            &view.to_cols_array(),
            &proj.to_cols_array(),
            quads.into_iter(),
        );
    }

    // Trails, vignette and grain are all engine-level effects: the STUTTERING
    // twist smears the frame, the instability raises the grain, and a damage
    // flash tints the finished image.
    renderer.set_trails(trails);
    renderer.set_overlay(Some(ScreenOverlay {
        centre_px: [drawable.0 as f32 * 0.5, drawable.1 as f32 * 0.5],
        half_diag_px: ((drawable.0 as f32 * 0.5).powi(2) + (drawable.1 as f32 * 0.5).powi(2)).sqrt(),
        inner: 0.34,
        outer: 1.02,
        ring_alpha: vignette_rings(),
        grain_offset: [now * 1.7 % 1.0, now * 2.3 % 1.0],
        grain_tile_px: 96.0,
        grain_strength: 0.055 + glimpse * 0.05,
    }));
    renderer.present(
        gl,
        drawable,
        &PostParams {
            color_levels: params.color_levels as f32,
            dither_strength: params.dither_strength,
            tint_color,
            tint_strength,
            mirror: 0.0,
        },
    );
    Ok(())
}

struct Windowed {
    session: Session,
    ui: Option<EguiState>,
    frame_times: VecDeque<f32>,
}

impl Game for Windowed {
    fn init(&mut self, ctx: &mut Context) -> Result<()> {
        unsafe {
            ctx.gl().enable(glow::DEPTH_TEST);
        }
        self.ui = Some(EguiState::new(ctx.gl_arc())?);
        self.session
            .init_windowed(ctx.gl_arc(), ctx.drawable_size())?;
        Ok(())
    }

    fn handle_event(&mut self, ctx: &mut Context, event: &Event) {
        if let Some(ui) = self.ui.as_mut() {
            ui.handle_event(event);
        }
        let key = match event {
            Event::KeyDown {
                keycode: Some(key),
                repeat: false,
                ..
            } => Some(*key),
            _ => None,
        };
        let Some(key) = key else {
            return;
        };
        match self.session.handle_key(key) {
            KeyOutcome::None => {}
            KeyOutcome::Quit => ctx.should_quit = true,
            KeyOutcome::CycleProfile => {
                let mut look = None;
                if let Some(gfx) = self.session.gfx.as_mut() {
                    if let Err(err) = gfx.cycle_profile(ctx.drawable_size()) {
                        log::error!("could not apply profile: {err}");
                    }
                    look = Some(gfx.profile.name.to_uppercase());
                }
                if let Some(look) = look {
                    self.session.toast(format!("LOOK: {look}"));
                }
            }
        }
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) -> Result<()> {
        let controls = Controls::from_input(&ctx.input);
        self.session.update(dt, &controls);
        self.frame_times.push_back(dt);
        while self.frame_times.len() > 30 {
            self.frame_times.pop_front();
        }
        Ok(())
    }

    fn render(&mut self, ctx: &mut Context) -> Result<()> {
        render_scene(&mut self.session, ctx)?;

        let drawable = ctx.drawable_size();
        let Windowed {
            session,
            ui,
            frame_times,
        } = self;
        let mut ui_state = ui.take().expect("ui set up in init");
        let mode = session.mode;
        let paused = session.paused;
        let mut pause_action: Option<PauseAction> = None;
        let stats = {
            let average = frame_times.iter().sum::<f32>() / frame_times.len().max(1) as f32;
            let fps = if average > 0.0 { 1.0 / average } else { 0.0 };
            format!(
                "{fps:.0} fps / {} entities / F2 look",
                session.world.len()
            )
        };

        let full = ui_state.run(drawable, |egui_ctx| {
            Session::ui_style(egui_ctx);
            match mode {
                Mode::Title => {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::none())
                        .show(egui_ctx, |ui| session.draw_title(ui));
                }
                Mode::Store => {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::none())
                        .show(egui_ctx, |ui| session.draw_store(ui));
                }
                Mode::Codex => {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::none())
                        .show(egui_ctx, |ui| session.draw_codex(ui));
                }
                Mode::Playing => {
                    session.draw_hud(egui_ctx);
                    if paused {
                        pause_action = session.draw_pause(egui_ctx);
                    }
                }
                Mode::CardPick => {
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::none()
                                .fill(egui::Color32::from_rgba_unmultiplied(4, 6, 12, 225)),
                        )
                        .show(egui_ctx, |ui| session.draw_cards(ui));
                }
                Mode::Summary => {
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::none()
                                .fill(egui::Color32::from_rgba_unmultiplied(4, 6, 12, 235)),
                        )
                        .show(egui_ctx, |ui| session.draw_summary(ui));
                }
            }

            egui::Area::new("profiler".into())
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, 14.0))
                .show(egui_ctx, |ui| {
                    ui.label(
                        egui::RichText::new(&stats)
                            .size(11.0)
                            .color(egui::Color32::from_rgb(110, 120, 135)),
                    );
                });
        });
        ui_state.paint(drawable, full);
        *ui = Some(ui_state);

        if let Some(action) = pause_action {
            match action {
                PauseAction::Resume => session.paused = false,
                PauseAction::Leave => {
                    session.paused = false;
                    session.save_snapshot();
                    session.run = None;
                    session.mode = Mode::Title;
                }
                PauseAction::Abandon => {
                    session.paused = false;
                    session.end_run(dreamscape2::run::RunEnd::Abandoned);
                }
            }
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    App::run(
        "Dreamscape: Reforged",
        1280,
        720,
        Windowed {
            session: Session::new(),
            ui: None,
            frame_times: VecDeque::new(),
        },
    )
}
