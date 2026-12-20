//! Accreto — Real-time 3D Solar System Formation Simulator in Rust, WebAssembly, and WebGPU.

#![forbid(unsafe_code)]

pub mod analysis;
pub mod camera;
mod cinema;
pub mod diagnostics;
pub mod disk;
pub mod environment;
pub mod error;
pub mod graphics;
pub mod history;
pub mod physics;
mod playback;
pub mod population;
pub mod postprocess;
pub mod renderer;
pub mod resonance;
pub mod satellites;
pub mod scenarios;
mod shaders;
pub mod units;
pub mod utils;

use crate::camera::{Camera, CameraPreset};
use crate::error::AppError;
use crate::graphics::Graphics;
use crate::physics::Simulation;
use crate::renderer::{COMPACT_PARTICLE_COUNT, DEFAULT_PARTICLE_COUNT, Renderer, VisualSettings};
use crate::scenarios::{FormationModel, PhysicsVersion, ScenarioId, SimConfig, StarArchitecture};
use crate::units::{PlanetScaleMode, adaptive_zoom_scale};
use glam::Vec2;
use wasm_bindgen::prelude::*;

fn seeded_config(scenario_id: &str, seed_str: &str) -> Result<SimConfig, AppError> {
    let scenario = ScenarioId::from_str_id(scenario_id)
        .ok_or_else(|| AppError::Config(format!("Unknown scenario: {scenario_id}")))?;
    let mut cfg = SimConfig::for_scenario(scenario);
    let trimmed = seed_str.trim();
    if !trimmed.is_empty() {
        let seed = trimmed.parse::<u64>().map_err(|_| {
            AppError::Config("Seed must be an integer between 0 and 18446744073709551615".into())
        })?;
        if scenario == ScenarioId::Discovery {
            cfg = population::discovery_draw(seed);
        } else {
            cfg.seed = seed;
        }
    }
    Ok(cfg)
}

fn apply_disk_overrides(
    sim: &mut Simulation,
    metallicity: Option<f64>,
    lifetime_myr: Option<f64>,
    alpha_visc: Option<f64>,
    sigma_slope: Option<f64>,
) -> Result<(), AppError> {
    if sim.age_myr != 0. {
        return Err(AppError::Config("Expected an unstarted run".into()));
    }
    if [metallicity, lifetime_myr, alpha_visc, sigma_slope]
        .into_iter()
        .flatten()
        .any(|v| !v.is_finite())
    {
        return Err(AppError::Config("Expected finite disk overrides".into()));
    }
    let mut cfg = sim.config.clone();
    if let Some(z) = metallicity {
        cfg.metallicity = z.clamp(0.25, 3.0);
    }
    if let Some(lt) = lifetime_myr {
        cfg.disk_lifetime_myr = lt.clamp(1.5, 10.0);
    }
    if let Some(a) = alpha_visc {
        cfg.alpha_visc = a.clamp(2e-4, 1.25e-3);
    }
    if let Some(p) = sigma_slope {
        cfg.sigma_slope = p.clamp(0.5, 1.5);
    }
    sim.reset(cfg);
    Ok(())
}

fn parse_profile(name: &str) -> Result<FormationModel, JsValue> {
    serde_json::from_value(serde_json::Value::String(name.into()))
        .map_err(|_| AppError::Config(format!("Unknown formation model: {name}")).into())
}

fn parse_physics_version(version: &str) -> Result<PhysicsVersion, JsValue> {
    match version {
        "1" => Ok(PhysicsVersion::V1),
        "2" => Ok(PhysicsVersion::V2),
        _ => Err(AppError::Config(format!("Unsupported physics version: {version}")).into()),
    }
}

/// Run the browser build without allocating a GPU. The optional overrides
/// correspond to disk mass and migration on a shared simulation link.
#[wasm_bindgen]
pub struct HeadlessSystem(Simulation);

#[wasm_bindgen]
impl HeadlessSystem {
    #[wasm_bindgen(constructor)]
    pub fn new(
        scenario: &str,
        seed: &str,
        disk: Option<f64>,
        migration: Option<f64>,
    ) -> Result<Self, JsValue> {
        let mut cfg = seeded_config(scenario, seed)?;
        if disk.is_some_and(|d| !d.is_finite()) || migration.is_some_and(|m| !m.is_finite()) {
            return Err(
                AppError::Config("Expected finite disk and migration settings".into()).into(),
            );
        }
        if let Some(d) = disk {
            cfg.disk_mass_mmsn = d.clamp(0.3, 3.);
        }
        if let Some(m) = migration {
            cfg.migration_strength = m.clamp(0., 2.5);
        }
        Ok(Self(Simulation::new(cfg)))
    }

    /// Choose the numerical rules for a study before its first step.
    pub fn set_physics_version(&mut self, version: &str) -> Result<(), JsValue> {
        if self.0.age_myr != 0. {
            return Err(AppError::Config("Expected an unstarted run".into()).into());
        }
        self.0.config.physics_version = parse_physics_version(version)?;
        Ok(())
    }

    /// Set formation inputs before integration. Refinement is only for convergence tests.
    pub fn configure_study(&mut self, profile: &str, refinement: u8) -> Result<(), JsValue> {
        if self.0.age_myr > 0. || refinement > 2 {
            return Err(AppError::Config("Expected an unstarted run and level 0–2".into()).into());
        }
        let mut cfg = self.0.config.clone();
        cfg.profile = parse_profile(profile)?;
        self.0 = Simulation::with_refinement(cfg, refinement);
        Ok(())
    }

    /// Set the late gravity mode before the first step, as in the browser.
    pub fn set_fine_orbits(&mut self, enabled: bool) -> Result<(), JsValue> {
        if self.0.age_myr != 0. {
            return Err(AppError::Config("Expected an unstarted run".into()).into());
        }
        self.0.config.fine_orbits = enabled;
        Ok(())
    }

    /// Override disk physics parameters before the first step for headless sweeps.
    pub fn configure_disk(
        &mut self,
        metallicity: Option<f64>,
        lifetime_myr: Option<f64>,
        alpha_visc: Option<f64>,
        sigma_slope: Option<f64>,
    ) -> Result<(), JsValue> {
        apply_disk_overrides(
            &mut self.0,
            metallicity,
            lifetime_myr,
            alpha_visc,
            sigma_slope,
        )?;
        Ok(())
    }

    /// Instantaneous pebble masses in Earth masses, in the 2–8 and 8–32 AU bands.
    pub fn pebble_bands(&self) -> Vec<f64> {
        vec![
            self.0.disk.pebbles_between(2., 8.),
            self.0.disk.pebbles_between(8., 32.),
        ]
    }

    pub fn max_residual_me(&self) -> f64 {
        self.0.max_sampled_residual_me()
    }

    pub fn config_json(&self) -> String {
        serde_json::to_string(&self.0.config).unwrap()
    }

    /// Check the integrated state across builds, independently of cameras,
    /// rendering and visibility thresholds. Only computed on explicit request.
    pub fn formation_fingerprint(&self) -> String {
        let sim = &self.0;
        // FNV-1a over little-endian IEEE-754 values. Do not round through
        // JSON or use the platform-dependent standard library hasher.
        let mut hash = 0xcbf29ce484222325_u64;
        let mut add = |value: f64| {
            for byte in value.to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        };
        add(sim.age_myr);
        add(sim.orbital_years);
        add(sim.total_impacts.into());
        add(sim.ejected_count.into());
        add(sim.accreted_by_star_count.into());
        for &sigma in sim.disk.sigma_g.iter().chain(&sim.disk.sigma_p) {
            add(sigma);
        }
        for star in &sim.stars {
            add(star.id.into());
            add(star.mass_solar);
            for value in star.pos.to_array().into_iter().chain(star.vel.to_array()) {
                add(value);
            }
        }
        for body in sim.bodies.iter().filter(|b| b.alive) {
            add(body.id.into());
            add(body.iron_me);
            add(body.silicate_me);
            add(body.water_me);
            add(body.gas_me);
            add(body.impact_count.into());
            add(body.last_impact_age_myr);
            for value in body.pos.to_array().into_iter().chain(body.vel.to_array()) {
                add(value);
            }
        }
        format!("{hash:016x}")
    }

    pub fn run_to(&mut self, age: f64) -> Result<String, JsValue> {
        if !age.is_finite() || age < self.0.age_myr - 1e-10 || age > 100. {
            return Err(AppError::Config("Expected a later age up to 100 Myr".into()).into());
        }
        while self.0.age_myr + 1e-10 < age {
            self.0.step_until(0.05, 10., age);
        }
        Ok(serde_json::to_string(&self.0.snapshot()).unwrap())
    }
}

#[wasm_bindgen]
pub struct AccretoApp {
    graphics: Graphics,
    cinema: Option<cinema::Cinema>,
    sim: Simulation,
    preview: Option<physics::orrery::Preview>,
    draft: SimConfig,
    camera: Camera,
    renderer: Renderer,
    visual: VisualSettings,
    speed_mult: f64,
    paused: bool,
    reference: Option<(SimConfig, f64)>,
    stop_age: Option<f64>,
    simulation_id: u32,
    surface_err_streak: u32,
}

#[wasm_bindgen]
impl AccretoApp {
    /// Boot the WebGPU simulation attached to an existing `<canvas>` element.
    pub async fn create(canvas: web_sys::HtmlCanvasElement) -> Result<AccretoApp, JsValue> {
        utils::init_panic_hook();

        let graphics = Graphics::new(canvas).await?;
        let aspect = graphics.size.0 as f32 / graphics.size.1.max(1) as f32;
        let mut sim = Simulation::new(SimConfig::default());
        sim.enable_recording();
        let camera = Camera::new(aspect);
        let renderer = Renderer::new(
            &graphics.device,
            &graphics.queue,
            graphics.hdr_scene_format,
            graphics.config.format,
            graphics.surface_is_srgb,
            graphics.size,
            &sim,
            DEFAULT_PARTICLE_COUNT,
        );

        Ok(Self {
            graphics,
            cinema: None,
            draft: sim.config.clone(),
            sim,
            preview: None,
            camera,
            renderer,
            visual: VisualSettings::default(),
            speed_mult: 0.3,
            paused: false,
            reference: None,
            stop_age: None,
            simulation_id: 1,
            surface_err_streak: 0,
        })
    }

    pub fn is_device_lost(&self) -> bool {
        self.graphics.is_device_lost()
    }

    pub fn max_texture_dim(&self) -> u32 {
        self.graphics.max_texture_dim()
    }

    /// Resize the WebGPU swapchain and HDR post-processing targets safely.
    pub fn resize(&mut self, width: u32, height: u32) {
        if self.graphics.resize(width, height) {
            let (w, h) = self.graphics.size;
            let old = self.camera.aspect;
            self.camera.set_aspect(w, h);
            if self.preview.is_some() && (old - self.camera.aspect).abs() > 0.01 {
                self.frame_orbit();
            }
            self.renderer.resize(
                &self.graphics.device,
                &self.graphics.queue,
                (w, h),
                self.visual.bloom_strength,
            );
        }
    }

    /// Step astrophysics & render one HDR WebGPU frame.
    pub fn frame(&mut self, dt_sec: f64, analysis: bool) {
        if self.graphics.is_device_lost() {
            return;
        }
        let dt = if dt_sec.is_finite() {
            dt_sec.clamp(0.0, 0.05)
        } else {
            0.0
        };
        let (dt_orb_code, dt_myr) = if !self.paused {
            // Leave room for input, drawing and the browser compositor. The
            // clock only limits work between complete gravitational steps.
            let clock = web_sys::window().and_then(|window| window.performance());
            // Spend more of the frame on integration only when fast-forwarding.
            let fast = ((self.speed_mult - 10.) / 90.).clamp(0., 1.);
            let budget_ms = if analysis {
                10. + 4. * fast
            } else {
                7. + 4. * fast
            };
            let deadline = clock
                .as_ref()
                .map_or(f64::INFINITY, |c| c.now() + budget_ms);
            if self.preview.is_some() {
                self.preview_frame(dt * self.speed_mult, || {
                    clock.as_ref().is_some_and(|c| c.now() >= deadline)
                });
                (0., 0.)
            } else {
                self.sim.step_with_budget(
                    dt,
                    self.speed_mult,
                    self.stop_age.unwrap_or(f64::INFINITY),
                    || clock.as_ref().is_some_and(|c| c.now() >= deadline),
                )
            }
        } else {
            (0.0, 0.0)
        };
        self.draw(dt, analysis, dt_orb_code, dt_myr);
    }

    fn draw(&mut self, dt: f64, analysis: bool, dt_orb_code: f64, dt_myr: f64) {
        if !self.paused
            && self.preview.is_none()
            && self
                .stop_age
                .is_some_and(|age| self.sim.age_myr + 1e-10 >= age)
        {
            self.stop_age = None;
            self.paused = true;
        }
        let eye_dist = self.camera.eye_position().length() as f64;
        let star_r_f64 = self
            .sim
            .star_visual_radius_for_mode(eye_dist, self.visual.scale_mode);
        let followed = self
            .sim
            .selected_body_id
            .and_then(|id| self.sim.body_by_id(id));
        let (followed_pos, min_cam_dist) = if let Some(b) = followed {
            let has_r = b.has_visible_rings(&self.sim);
            // The zoom floor and the drawn planet must use the same close-up size.
            let disp_r = b.display_radius_for_view(
                star_r_f64,
                has_r,
                1.0,
                self.visual.scale_mode,
                true,
                1.0,
            );
            let disp_r = self.camera.update_inspection_radius(b.id, disp_r, dt) as f32;
            let min_d = if has_r {
                (disp_r * 5.6).clamp(0.055, 2.2)
            } else {
                (disp_r * 3.8).clamp(0.028, 1.5)
            };
            (Some(self.sim.display_position(b)), min_d)
        } else {
            let m_sqrt = (self.sim.host_mass_solar() as f32).sqrt();
            let cb_min = if self.sim.config.star_architecture.is_circumbinary() {
                (self.sim.config.binary_sep_au as f32 * 2.2).max(0.85)
            } else {
                0.0
            };
            let star_min = match self.visual.scale_mode {
                PlanetScaleMode::TrueScale => (0.55 * m_sqrt)
                    .clamp(0.25, 0.90)
                    .max(star_r_f64 as f32 * 8.0)
                    .max(cb_min * 0.65),
                PlanetScaleMode::Adaptive => (1.15 * m_sqrt)
                    .clamp(0.45, 1.8)
                    .max(star_r_f64 as f32 * 7.0)
                    .max(cb_min),
            };
            (None, star_min)
        };
        self.camera.set_min_distance(if self.preview.is_some() {
            0.08
        } else {
            min_cam_dist
        });
        self.camera.update(dt as f32, followed_pos, self.paused);

        let (output, needs_reconfigure) = if analysis {
            (None, false)
        } else {
            let Some((frame, resize)) = self.acquire_frame() else {
                return;
            };
            (Some(frame), resize)
        };

        let view = output.as_ref().map(|frame| {
            frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default())
        });

        self.renderer.render(
            &self.graphics.device,
            &self.graphics.queue,
            view.as_ref(),
            &mut self.sim,
            &self.camera,
            &self.visual,
            dt as f32,
            dt_orb_code as f32,
            dt_myr as f32,
            self.speed_mult as f32,
            self.paused,
        );

        if let Some(frame) = output {
            frame.present();
        }
        if needs_reconfigure {
            self.graphics.reconfigure();
        }
    }

    fn acquire_frame(&mut self) -> Option<(wgpu::SurfaceTexture, bool)> {
        let mut needs_reconfigure = false;
        let output = match self.graphics.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => {
                self.surface_err_streak = 0;
                frame
            }
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.surface_err_streak = 0;
                needs_reconfigure = true;
                frame
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface_err_streak = self.surface_err_streak.saturating_add(1);
                if self.surface_err_streak <= 6 {
                    self.graphics.reconfigure();
                } else {
                    console_log!(
                        "Accreto: persistent swapchain loss ({} frames)",
                        self.surface_err_streak
                    );
                }
                return None;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.surface_err_streak = self.surface_err_streak.saturating_add(1);
                if self.surface_err_streak == 1 {
                    console_log!("Accreto: WebGPU surface validation error while acquiring frame");
                }
                return None;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return None;
            }
        };
        Some((output, needs_reconfigure))
    }

    /// Only transfer the radial grid while the linked analysis plots are open.
    pub fn solids_json(&self) -> String {
        serde_json::to_string(&self.sim.solids()).expect("serializable disk inventory")
    }

    /// Return a JSON snapshot of current epoch, stellar parameters, counts, selected body, and Mass-Distance chart data.
    pub fn telemetry_json(&mut self) -> String {
        let mut snap = self.sim.snapshot();
        // Keep the formation clock and budget readings anchored together.
        // The isolated elapsed time is reported separately in orrery_json.
        if let Some(saved) = &self.preview {
            snap.orbital_years = saved.formation.orbital_years;
            snap.post_gas_years = saved.formation.post_gas_years();
        }
        self.sim.selection_merger = None;
        snap.planet_scale_mode = self.visual.scale_mode;
        if let Some(id) = self.sim.selected_body_id
            && let Some(b) = self.sim.body_by_id(id)
        {
            let eye_dist = self.camera.eye_position().length() as f64;
            let star_r = self
                .sim
                .star_visual_radius_for_mode(eye_dist, self.visual.scale_mode);
            let has_r = b.has_visible_rings(&self.sim);
            let disp_r = self.camera.body_radius(
                b,
                star_r,
                has_r,
                adaptive_zoom_scale(eye_dist),
                self.visual.scale_mode,
                true,
            );
            let phys_r = b.physical_radius_au().max(1e-6);
            snap.selected_visual_scale = Some((disp_r / phys_r).max(1.0));
        }
        serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
    }

    /// Only serialize the requested branch while its inspector is open.
    pub fn formation_history_json(&self) -> String {
        let branch = self
            .sim
            .selected_body_id
            .and_then(|id| self.sim.formation_track(id));
        serde_json::to_string(&branch).unwrap_or_else(|_| "null".into())
    }

    pub fn has_impact_replay(&self, id: u32, other: u32, age: f64) -> bool {
        self.sim.recorder.has_impact(id, other, age)
    }

    pub fn replay_count(&self) -> usize {
        self.sim.recorder.clips.len()
    }

    /// Read the movie library once when the viewer opens, never in the frame loop.
    pub fn recordings_json(&self) -> String {
        let subjects: Vec<_> = self
            .sim
            .bodies
            .iter()
            .filter(|b| b.alive && !b.is_rogue)
            .map(|b| (b.id, b.total_mass_me()))
            .collect();
        serde_json::json!({ "clips": self.sim.recorder.clips, "subjects": subjects, "age": self.sim.age_myr }).to_string()
    }

    /// Request an Analysis branch without changing the camera or its selection.
    pub fn analysis_history_json(&self, id: u32) -> String {
        serde_json::to_string(&self.sim.formation_track(id)).unwrap_or_else(|_| "null".into())
    }

    pub fn balance_json(&self, albedo: f64, emissivity: f64) -> String {
        let result = self
            .sim
            .selected_body_id
            .and_then(|id| self.sim.energy_balance(id, albedo, emissivity));
        serde_json::to_string(&result).unwrap_or_else(|_| "null".into())
    }

    pub fn budget_json(&self) -> String {
        serde_json::to_string(&self.sim.monitor.latest).unwrap_or_default()
    }

    /// Return current simulation configuration as JSON.
    pub fn config_json(&self) -> String {
        serde_json::to_string(&self.sim.config).unwrap_or_else(|_| "{}".to_string())
    }

    // === Playback & Time Controls ===

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn toggle_paused(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() {
            self.speed_mult = speed.clamp(0.00001, 100.0);
        }
    }

    pub fn speed(&self) -> f64 {
        self.speed_mult
    }

    // === Scenario & Astrophysics Parameter Controls ===

    pub fn set_scenario(&mut self, scenario_id: &str) -> Result<String, JsValue> {
        self.load_scenario_with_seed(scenario_id, "")
    }

    pub fn load_scenario_with_seed(
        &mut self,
        scenario_id: &str,
        seed_str: &str,
    ) -> Result<String, JsValue> {
        self.draft = seeded_config(scenario_id, seed_str)?;
        Ok(self.apply_config_keep_seed())
    }

    /// Update only the draft configuration to a scenario preset (without altering the running simulation).
    pub fn set_draft_scenario(
        &mut self,
        scenario_id: &str,
        seed_str: &str,
    ) -> Result<String, JsValue> {
        let mut next = seeded_config(scenario_id, seed_str)?;
        next.profile = self.draft.profile;
        next.physics_version = self.draft.physics_version;
        next.fine_orbits = self.draft.fine_orbits;
        self.draft = next;
        Ok(serde_json::to_string(&self.draft).unwrap_or_default())
    }

    pub fn draft_config_json(&self) -> String {
        serde_json::to_string(&self.draft).unwrap_or_default()
    }

    pub fn pin_reference(&mut self) -> String {
        self.reference = Some((self.sim.config.clone(), self.sim.age_myr));
        self.telemetry_json()
    }

    pub fn clear_reference(&mut self) {
        self.reference = None;
        self.stop_age = None;
    }

    pub fn run_comparison(&mut self, metallicity: f64) -> Option<String> {
        let (cfg, age) = self.reference.clone()?;
        self.draft = cfg;
        self.set_metallicity(metallicity);
        let json = self.apply_config_keep_seed();
        self.stop_age = (age > 0.0).then_some(age);
        self.paused = false;
        Some(json)
    }

    pub fn cancel_comparison(&mut self) {
        self.stop_age = None;
    }

    pub fn matching_age(&self) -> bool {
        self.stop_age.is_some()
    }

    /// Stop a shared replay on the same complete step as a headless measurement.
    pub fn pause_at(&mut self, age_myr: f64) {
        if age_myr.is_finite() && self.sim.age_myr < age_myr && age_myr <= 1000. {
            self.stop_age = Some(age_myr);
        }
    }

    pub fn clear_stop_age(&mut self) {
        self.stop_age = None;
    }

    pub fn stop_age(&self) -> f64 {
        self.stop_age.unwrap_or(0.)
    }

    fn apply_default_scenario_view(&mut self) {
        let preset = if matches!(
            self.sim.config.scenario,
            ScenarioId::CompactSuperEarths | ScenarioId::TrappistResonant
        ) {
            CameraPreset::InnerSystem
        } else {
            CameraPreset::ObliqueDisk
        };
        self.camera
            .apply_preset_for_star(preset, self.sim.host_mass_solar());
        // Frame multi-star architectures cleanly on load while keeping gentle autopilot active:
        // - Close circumbinary: zoom in closer so the orbiting twin stars & Artymowicz-Lubow cavity shine immediately.
        // - Wide binary / Trinary: frame the outer companion star cleanly inside the initial vista.
        if self.sim.config.star_architecture == StarArchitecture::CloseBinary {
            self.camera.set_distance_keep_autopilot(16.5);
        } else if self.sim.config.star_architecture.has_outer_companion() {
            let sep = match self.sim.config.star_architecture {
                StarArchitecture::WideBinary => self.sim.config.binary_sep_au,
                StarArchitecture::Trinary => self.sim.config.outer_star_sep_au,
                _ => 0.0,
            } as f32;
            let frame_d = (sep * 1.56).clamp(32.0, 52.0);
            self.camera.pull_out_to_keep_autopilot(frame_d);
        }
    }

    pub fn reset_view(&mut self) {
        self.sim.selected_body_id = None;
        self.sim.selection_merger = None;
        self.camera.clear_focus();
        self.apply_default_scenario_view();
    }

    pub fn current_seed(&self) -> String {
        self.sim.config.seed.to_string()
    }

    pub fn inject_rogue_planet(&mut self) -> u32 {
        self.invalidate_forecast();
        let id = self.sim.inject_rogue_planet();
        self.renderer.mark_dirty();
        let pull_dist =
            (18.0 * (self.sim.config.star_mass_solar as f32).powf(0.5)).clamp(7.5, 22.0);
        if self.sim.selected_body_id.is_none() {
            self.camera.pull_out_to(pull_dist);
        }
        id
    }

    pub fn trigger_star_flyby(&mut self) -> bool {
        let launched = self.sim.trigger_star_flyby();
        if launched {
            self.invalidate_forecast();
            self.renderer.mark_dirty();
            self.sim.selected_body_id = None;
            self.sim.selection_merger = None;
            self.camera.clear_focus();
            let pull_dist =
                (28.0 * (self.sim.config.star_mass_solar as f32).powf(0.5)).clamp(12.0, 32.0);
            self.camera.pull_out_to(pull_dist);
        }
        launched
    }

    pub fn restart(&mut self) {
        self.stop_age = None;
        let mut cfg = self.sim.config.clone();
        cfg.seed = cfg.seed.wrapping_add(137);
        if cfg.scenario == ScenarioId::Discovery {
            cfg = population::discovery_draw(cfg.seed);
            cfg.profile = self.sim.config.profile;
            cfg.fine_orbits = self.sim.config.fine_orbits;
        }
        cfg.physics_version = PhysicsVersion::CURRENT;
        self.sim.reset(cfg);
        self.invalidate_forecast();
        self.draft = self.sim.config.clone();
        self.renderer.reseed_particles(
            &self.graphics.device,
            &self.graphics.queue,
            &self.sim,
            self.renderer.particle_count(),
        );
        self.camera.clear_focus();
    }

    pub fn apply_config_keep_seed(&mut self) -> String {
        self.stop_age = None;
        let cfg = self.draft.clone();
        self.sim.reset(cfg);
        self.invalidate_forecast();
        self.draft = self.sim.config.clone();
        self.renderer.reseed_particles(
            &self.graphics.device,
            &self.graphics.queue,
            &self.sim,
            self.renderer.particle_count(),
        );
        self.camera.clear_focus();
        self.apply_default_scenario_view();
        self.config_json()
    }

    pub fn discard_config(&mut self) -> String {
        self.draft = self.sim.config.clone();
        self.config_json()
    }

    pub fn set_star_architecture(&mut self, arch_id: &str) -> String {
        if let Some(arch) = StarArchitecture::from_str_id(arch_id) {
            self.draft.star_architecture = arch;
            self.draft.sanitize_multi_star();
        }
        serde_json::to_string(&self.draft).unwrap_or_default()
    }

    pub fn set_companion_mass(&mut self, mass_solar: f64) {
        if mass_solar.is_finite() {
            self.draft.companion_mass_solar = mass_solar.clamp(0.10, 1.50);
        }
    }

    pub fn set_binary_sep(&mut self, sep_au: f64) {
        if !sep_au.is_finite() {
            return;
        }
        let clamped = match self.draft.star_architecture {
            StarArchitecture::WideBinary => sep_au.clamp(10.0, 36.0),
            _ => sep_au.clamp(0.15, 0.65),
        };
        self.draft.binary_sep_au = clamped;
        self.set_outer_star_sep(self.draft.outer_star_sep_au);
    }

    pub fn set_binary_ecc(&mut self, ecc: f64) {
        if ecc.is_finite() {
            self.draft.binary_ecc = ecc.clamp(0.0, 0.40);
        }
    }

    pub fn set_outer_star_mass(&mut self, mass_solar: f64) {
        if mass_solar.is_finite() {
            self.draft.outer_star_mass_solar = mass_solar.clamp(0.10, 1.20);
        }
    }

    pub fn set_outer_star_sep(&mut self, sep_au: f64) {
        if self.draft.star_architecture != StarArchitecture::Trinary || !sep_au.is_finite() {
            return;
        }
        let min_sep = (self.draft.binary_sep_au * 28.0).max(16.0);
        self.draft.outer_star_sep_au = sep_au.clamp(min_sep, 40.0);
    }

    pub fn set_star_mass(&mut self, mass_solar: f64) {
        if mass_solar.is_finite() {
            self.draft.star_mass_solar = mass_solar.clamp(0.10, 2.0);
        }
    }

    pub fn set_viscosity(&mut self, alpha: f64) {
        if alpha.is_finite() {
            self.draft.alpha_visc = alpha.clamp(2e-4, 1.25e-3);
        }
    }

    pub fn set_sigma_slope(&mut self, slope: f64) {
        if slope.is_finite() {
            self.draft.sigma_slope = slope.clamp(0.5, 1.5);
        }
    }

    pub fn set_seed(&mut self, seed_str: &str) -> Result<String, JsValue> {
        let seed = seed_str
            .trim()
            .parse::<u64>()
            .map_err(|_| AppError::Config("Seed must be a non-negative integer".into()))?;
        if seed == self.draft.seed {
            return Ok(serde_json::to_string(&self.draft).unwrap_or_default());
        }
        if self.draft.scenario == ScenarioId::Discovery {
            let mut drawn = population::discovery_draw(seed);
            drawn.profile = self.draft.profile;
            drawn.physics_version = self.draft.physics_version;
            drawn.fine_orbits = self.draft.fine_orbits;
            self.draft = drawn;
        } else {
            self.draft.seed = seed;
        }
        Ok(serde_json::to_string(&self.draft).unwrap_or_default())
    }

    /// Preview derived initial disk metrics for the current draft configuration (without mutating the live run).
    pub fn disk_summary_json(&self) -> String {
        let mut cfg = self.draft.clone();
        cfg.sanitize_multi_star();
        let bounds = Simulation::disk_bounds_for_config(&cfg);
        let host_m = cfg.host_mass_solar();
        let grid = disk::DiskGrid::new_with_bounds(
            host_m,
            cfg.disk_mass_mmsn,
            cfg.metallicity,
            cfg.alpha_visc,
            bounds,
        );
        let sigma_g_1au =
            grid.sample_sigma_g(1.0_f64.clamp(grid.r_in, grid.r_out)) * units::ME_PER_AU2_TO_G_CM2;
        let sigma_p_1au =
            grid.sample_sigma_p(1.0_f64.clamp(grid.r_in, grid.r_out)) * units::ME_PER_AU2_TO_G_CM2;
        let gas_to_dust_bulk = if grid.initial_pebble_mass_me > 1e-9 {
            grid.initial_gas_mass_me / grid.initial_pebble_mass_me
        } else {
            0.0
        };
        let z_base = 0.015 * cfg.metallicity.clamp(0.15, 4.0);
        serde_json::json!({
            "gas_mass_msun": grid.initial_gas_mass_me * units::EARTH_MASS_IN_SOLAR,
            "gas_mass_mj": grid.initial_gas_mass_me / units::EARTH_MASSES_PER_JUPITER,
            "pebble_mass_me": grid.initial_pebble_mass_me,
            "sigma_g_1au_cgs": sigma_g_1au,
            "sigma_p_1au_cgs": sigma_p_1au,
            "gas_to_dust_bulk": gas_to_dust_bulk,
            "gas_to_dust_inner": 1.0 / (z_base * 0.78),
            "gas_to_dust_outer": 1.0 / (z_base * 1.35),
            "r_in_au": grid.r_in,
            "r_out_au": grid.r_out,
            "r_snow_au": grid.r_snow,
            "sigma_slope": cfg.sigma_slope.clamp(0.5, 1.5),
            "alpha_visc": cfg.alpha_visc,
            "disk_lifetime_myr": cfg.disk_lifetime_myr,
        })
        .to_string()
    }

    pub fn export_lab_json(&self) -> Result<String, JsValue> {
        let sim = self.preview.as_ref().map_or(&self.sim, |p| &p.formation);
        Ok(sim.export_lab_checkpoint()?)
    }

    pub fn export_csv(&self) -> String {
        let sim = self.preview.as_ref().map_or(&self.sim, |p| &p.formation);
        sim.export_planets_csv()
    }

    pub fn set_fine_orbits(&mut self, enabled: bool) {
        self.draft.fine_orbits = enabled;
    }

    pub fn set_physics_version(&mut self, version: &str) -> Result<(), JsValue> {
        self.draft.physics_version = parse_physics_version(version)?;
        Ok(())
    }

    pub fn set_formation_model(&mut self, name: &str) -> Result<(), JsValue> {
        self.draft.profile = parse_profile(name)?;
        Ok(())
    }

    pub fn set_disk_mass(&mut self, mmsn: f64) {
        if mmsn.is_finite() {
            self.draft.disk_mass_mmsn = mmsn.clamp(0.3, 3.0);
        }
    }

    pub fn set_metallicity(&mut self, z: f64) {
        if z.is_finite() {
            self.draft.metallicity = z.clamp(0.25, 3.0);
        }
    }

    pub fn set_disk_lifetime(&mut self, myr: f64) {
        if myr.is_finite() {
            self.draft.disk_lifetime_myr = myr.clamp(1.5, 10.0);
        }
    }

    pub fn set_migration_strength(&mut self, strength: f64) {
        if strength.is_finite() {
            self.draft.migration_strength = strength.clamp(0.0, 2.5);
        }
    }

    pub fn set_particle_count(&mut self, count: u32) {
        self.renderer.reseed_particles(
            &self.graphics.device,
            &self.graphics.queue,
            &self.sim,
            count,
        );
    }

    pub fn particle_count(&self) -> u32 {
        self.renderer.particle_count()
    }

    // === Visual Overlay Controls ===

    pub fn set_flow(&mut self, enabled: bool, face: usize) {
        self.visual.flow = enabled;
        self.visual.flow_face = face.min(disk::GRID_BINS - 2);
        self.renderer.mark_dirty();
    }

    pub fn flow_json(&self) -> String {
        let d = &self.sim.disk;
        let k = self.visual.flow_face;
        let traps: Vec<_> = (1..disk::GRID_BINS)
            .filter(|&i| d.trap_at(i))
            .map(|i| d.r[i])
            .collect();
        serde_json::json!({
            "radius": (d.r[k] + d.r[k+1]) * 0.5,
            "flux": d.flux[k],
            "traps": traps,
            "sublimation": d.sublimated_me_myr,
            "active": self.sim.gas_fraction > 0.004 && d.total_pebble_mass_me > 1e-6,
        })
        .to_string()
    }

    pub fn set_show_nebula(&mut self, show: bool) {
        self.visual.show_nebula = show;
    }

    pub fn set_millimeter(&mut self, enabled: bool) {
        self.visual.millimeter = enabled;
    }

    pub fn set_show_snow_line(&mut self, show: bool) {
        self.visual.show_snow_line = show;
    }

    pub fn set_show_habitable_zone(&mut self, show: bool) {
        self.visual.show_habitable_zone = show;
    }

    pub fn set_show_orbits(&mut self, show: bool) {
        self.visual.show_orbits = show;
    }

    pub fn set_show_axes(&mut self, show: bool) {
        self.visual.show_axes = show;
    }

    pub fn show_axes(&self) -> bool {
        self.visual.show_axes
    }

    pub fn set_planet_scale_mode(&mut self, mode_id: &str) {
        if let Some(mode) = PlanetScaleMode::from_str_id(mode_id) {
            self.visual.scale_mode = mode;
        }
    }

    pub fn planet_scale_mode(&self) -> String {
        self.visual.scale_mode.as_str_id().to_string()
    }

    /// Enable or disable the compact tablet/mobile GPU tier (28 tight nebula steps, skips ultra-fine
    /// Milky Way dust star layer, and defaults dust count to 28,032 unless customized).
    pub fn set_compact_gpu(&mut self, compact: bool) -> u32 {
        self.visual.compact_gpu = compact;
        if compact && self.renderer.particle_count() == DEFAULT_PARTICLE_COUNT {
            self.renderer.reseed_particles(
                &self.graphics.device,
                &self.graphics.queue,
                &self.sim,
                COMPACT_PARTICLE_COUNT,
            );
        }
        self.renderer.particle_count()
    }

    // === Camera & Interactive Planet Picking ===

    pub fn orbit_camera(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() && dy.is_finite() {
            self.camera.orbit(dx, dy);
        }
    }

    pub fn zoom_camera(&mut self, delta: f32) {
        if delta.is_finite() {
            self.camera.zoom(delta);
        }
    }

    pub fn set_camera_preset(&mut self, preset_id: &str) {
        if let Some(preset) = CameraPreset::from_str_id(preset_id) {
            self.sim.selected_body_id = None;
            self.sim.selection_merger = None;
            self.camera.clear_focus();
            self.camera
                .apply_preset_for_star(preset, self.sim.host_mass_solar());
            if preset == CameraPreset::ObliqueDisk {
                if self.sim.config.star_architecture == StarArchitecture::CloseBinary {
                    self.camera.set_distance_keep_autopilot(16.5);
                } else if self.sim.config.star_architecture.has_outer_companion() {
                    let sep = match self.sim.config.star_architecture {
                        StarArchitecture::WideBinary => self.sim.config.binary_sep_au,
                        StarArchitecture::Trinary => self.sim.config.outer_star_sep_au,
                        _ => 0.0,
                    } as f32;
                    self.camera
                        .pull_out_to_keep_autopilot((sep * 1.56).clamp(32.0, 52.0));
                }
            }
        }
    }

    pub fn set_auto_orbit(&mut self, enabled: bool) {
        self.camera.set_auto_orbit(enabled);
    }

    pub fn is_auto_orbit(&self) -> bool {
        self.camera.is_auto_orbit()
    }

    pub fn toggle_auto_orbit(&mut self) -> bool {
        let next = !self.camera.is_auto_orbit();
        self.camera.set_auto_orbit(next);
        next
    }

    pub fn pick_at_ndc(&mut self, ndc_x: f32, ndc_y: f32) -> u32 {
        if !ndc_x.is_finite() || !ndc_y.is_finite() {
            return 0;
        }
        let star_r = self.sim.star_visual_radius_for_mode(
            self.camera.eye_position().length() as f64,
            self.visual.scale_mode,
        );
        if let Some(id) = self.camera.pick_body(
            Vec2::new(ndc_x, ndc_y),
            &self.sim,
            star_r,
            self.visual.scale_mode,
        ) {
            self.select_body(id);
            id
        } else {
            self.clear_selection();
            0
        }
    }

    /// Inspection speed targeting at most 22.5 degrees per second on a bound orbit.
    pub fn follow_calm_speed(&self, id: u32) -> f64 {
        let Some(b) = self.sim.body_by_id(id) else {
            return 16.;
        };
        if b.is_rogue || !b.resolved_orbit {
            return 16.;
        }
        let a = b.semi_major_axis_au;
        let m_host = self.sim.host_mass_solar().max(0.08);
        let period_yr = (a.powi(3) / m_host).sqrt();
        // Bound angular speed at periapsis, where a short-period or
        // eccentric orbit moves fastest across the background.
        let e = b.eccentricity.clamp(0.0, 0.92);
        let periapsis_factor = ((1.0 - e).powi(3) / (1.0 + e)).sqrt();
        (period_yr * periapsis_factor / (physics::ORBIT_YR_PER_SEC * 16.0)).clamp(0.00001, 16.0)
    }

    pub fn select_body(&mut self, id: u32) {
        if self.preview.is_some() {
            self.track_orbit(id);
            return;
        }
        let same_body = self.sim.selected_body_id == Some(id);
        if let Some(b) = self.sim.body_by_id(id) {
            let pos = self.sim.display_position(b);
            let has_r = b.has_visible_rings(&self.sim);
            let is_bound = !b.is_rogue && b.eccentricity < 0.92;
            self.sim.selected_body_id = Some(id);
            self.sim.selection_merger = None;
            let star_r = self
                .sim
                .star_visual_radius_for_mode(pos.length() * 2.5, self.visual.scale_mode);
            let rad = self
                .sim
                .body_by_id(id)
                .map(|body| {
                    body.display_radius_for_view(
                        star_r,
                        has_r,
                        1.0,
                        self.visual.scale_mode,
                        true,
                        1.0,
                    ) as f32
                })
                .unwrap_or(0.05);
            self.camera.focus_body(pos, rad, has_r, is_bound, same_body);
        }
    }

    /// Frame the illustrative moon orbits on explicit entry into moon view.
    pub fn frame_moons(&mut self) {
        let Some(b) = self
            .sim
            .selected_body_id
            .and_then(|id| self.sim.body_by_id(id))
        else {
            return;
        };
        if b.moons.is_empty() {
            return;
        }
        let star_r = self
            .sim
            .star_visual_radius_for_mode(b.pos.length() * 2.5, self.visual.scale_mode);
        let rings = b.has_visible_rings(&self.sim);
        let radius =
            b.display_radius_for_view(star_r, rings, 1., self.visual.scale_mode, true, 1.) as f32;
        let extent = if rings { 3.25 } else { 2.05 }
            + 0.78 * b.moons.len().min(4).saturating_sub(1) as f32
            + 0.6;
        self.camera.frame_radius(radius * extent);
    }

    pub fn clear_selection(&mut self) {
        self.sim.selected_body_id = None;
        self.sim.selection_merger = None;
        self.camera.clear_focus();
    }
}

#[cfg(test)]
mod tests {
    use crate::renderer::{
        GpuGiantWake, GpuGravBody, GpuImpactBurst, GpuParticle, GpuPlanet, OverlaySegment,
        SceneUniforms, SimComputeUniforms,
    };

    #[test]
    fn headless_checkpoints_match_a_reseeded_frame_loop() {
        for (scenario, seed, profile) in [
            ("discovery", "183000000", "standard"),
            ("discovery", "183000002", "standard"),
            ("solar-analog", "186000000", "standard"),
            ("solar-analog", "186000000", "kanagawa"),
            ("discovery", "183000013", "free"),
            ("discovery", "183000265", "icy-ring"),
            ("discovery", "189000000", "coupled"),
            ("discovery", "189000001", "concentrated"),
            ("discovery", "189000001", "inertia"),
            ("discovery", "189000001", "faint-rings"),
            ("discovery", "189000001", "partial"),
            ("discovery", "189000001", "moderate"),
            ("discovery", "189000001", "moderate-drift"),
            ("discovery", "189000001", "structured"),
            ("discovery", "183000013", "gradient"),
            ("discovery", "189000000", "trapped"),
            ("discovery", "189000000", "receding"),
            ("discovery", "189000001", "balanced"),
            ("discovery", "189000001", "evolution"),
        ] {
            let mut run = super::HeadlessSystem::new(scenario, seed, None, None).unwrap();
            run.configure_study(profile, 0).unwrap();
            let mut live = super::Simulation::new(Default::default());
            let mut cfg = super::seeded_config(scenario, seed).unwrap();
            cfg.profile = super::parse_profile(profile).unwrap();
            live.reset(cfg);
            for age in [0.037, 0.185] {
                let result: serde_json::Value =
                    serde_json::from_str(&run.run_to(age).unwrap()).unwrap();
                while live.age_myr + 1e-10 < age {
                    live.step_with_budget(1. / 60., 0.3, age, || true);
                }
                let expected: serde_json::Value =
                    serde_json::from_str(&serde_json::to_string(&live.snapshot()).unwrap())
                        .unwrap();
                assert_eq!(result["profile"], profile);
                assert!(run.max_residual_me() < 1e-6);
                for key in ["age_myr", "orbital_years", "gas_fraction", "chart_bodies"] {
                    assert_eq!(result[key], expected[key], "{scenario} {seed} {key}");
                }
            }
        }
    }

    #[test]
    fn gpu_buffer_structs_have_valid_alignment() {
        assert_eq!(std::mem::size_of::<SceneUniforms>(), 320);
        assert_eq!(std::mem::size_of::<SceneUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<GpuImpactBurst>(), 96);
        assert_eq!(std::mem::size_of::<SimComputeUniforms>(), 512);
        assert_eq!(std::mem::size_of::<SimComputeUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<GpuGravBody>(), 32);
        assert_eq!(std::mem::size_of::<GpuGiantWake>(), 16);
        assert_eq!(std::mem::size_of::<GpuParticle>(), 48);
        assert_eq!(std::mem::size_of::<GpuPlanet>(), 288);
        assert_eq!(std::mem::size_of::<OverlaySegment>(), 40);
    }

    #[test]
    fn all_wgsl_shaders_parse_and_validate_with_core_webgpu_capabilities() {
        for (name, src, expected_eps) in crate::shaders::PROGRAMS {
            let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| {
                panic!("WGSL parse failed in {name}:\n{}", e.emit_to_string(src))
            });
            // Strict core WebGPU validation (no non-standard extensions!)
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            );
            validator
                .validate(&module)
                .unwrap_or_else(|e| panic!("Core WebGPU WGSL validation failed in {name}:\n{e:?}"));
            let actual: Vec<&str> = module
                .entry_points
                .iter()
                .map(|e| e.name.as_str())
                .collect();
            for ep in expected_eps {
                assert!(
                    actual.contains(ep),
                    "Shader {name} missing required entry point {ep:?} (found {actual:?})"
                );
            }
        }
    }

    #[test]
    fn wgsl_shaders_have_no_inverted_numeric_smoothstep() {
        // WGSL 1.0 Section 17.5.19 and Apple Metal MSL declare `smoothstep(low, high, x)` with
        // `low >= high` undefined/indeterminate — guard every shader statically against regressions!
        for (name, src, _) in crate::shaders::PROGRAMS {
            let bytes = src.as_bytes();
            let mut offset = 0usize;
            while let Some(rel) = src[offset..].find("smoothstep(") {
                let start = offset + rel + "smoothstep(".len();
                let mut depth = 1usize;
                let mut j = start;
                let mut args: Vec<&str> = Vec::new();
                let mut cur = start;
                while j < bytes.len() && depth > 0 {
                    match bytes[j] {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                args.push(src[cur..j].trim());
                            }
                        }
                        b',' if depth == 1 => {
                            args.push(src[cur..j].trim());
                            cur = j + 1;
                        }
                        _ => {}
                    }
                    j += 1;
                }
                assert_eq!(
                    args.len(),
                    3,
                    "{name}: unexpected smoothstep arity: {args:?}"
                );
                if let (Ok(lo), Ok(hi)) = (args[0].parse::<f64>(), args[1].parse::<f64>()) {
                    let line = src[..start].matches('\n').count() + 1;
                    assert!(
                        lo < hi,
                        "{name}:{line}: inverted smoothstep({lo}, {hi}, {}) violates WGSL/Metal spec!",
                        args[2]
                    );
                }
                offset = start;
            }
        }
    }

    #[test]
    fn planets_shader_uses_continuous_weights_without_hard_planet_kind_snaps() {
        // Ensure planets.wgsl only branches on special entity types (star=9, impact=10, moon=11, tail=12)
        // and NEVER snaps between planet classes (kind 0..8) with hard `if (kind > ...)` thresholds!
        let src = crate::shaders::PLANETS;
        let fs_body = src
            .split_once("fn shade(")
            .expect("planets.wgsl must contain the material shader")
            .1;
        for forbidden in [
            "kind > 7.5",
            "kind > 6.5",
            "kind > 5.5",
            "kind > 4.5",
            "kind > 3.5",
            "kind > 2.5",
            "kind > 1.5",
            "kind >= 1.5",
        ] {
            assert!(
                !fs_body.contains(forbidden),
                "planets.wgsl shading must not contain discrete planet branch `{forbidden}`"
            );
        }
    }

    #[test]
    fn wgsl_shaders_have_no_pow_square_hazards() {
        // In WGSL/Metal, `pow(x, y)` is undefined/NaN whenever `x < 0`, even for `y == 2.0`.
        // Guard every shader statically against `pow(..., 2.0)` regressions.
        for (name, src, _) in crate::shaders::PROGRAMS {
            let bytes = src.as_bytes();
            let mut offset = 0usize;
            while let Some(rel) = src[offset..].find("pow(") {
                let before = if offset + rel > 0 {
                    bytes[offset + rel - 1]
                } else {
                    b' '
                };
                let start = offset + rel + "pow(".len();
                if before.is_ascii_alphanumeric() || before == b'_' {
                    offset = start;
                    continue;
                }
                let mut depth = 1usize;
                let mut j = start;
                let mut args: Vec<&str> = Vec::new();
                let mut cur = start;
                while j < bytes.len() && depth > 0 {
                    match bytes[j] {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                args.push(src[cur..j].trim());
                            }
                        }
                        b',' if depth == 1 => {
                            args.push(src[cur..j].trim());
                            cur = j + 1;
                        }
                        _ => {}
                    }
                    j += 1;
                }
                if args.len() == 2
                    && args[1]
                        .parse::<f64>()
                        .is_ok_and(|e| (e - 2.0).abs() < 1e-12)
                {
                    let line = src[..start].matches('\n').count() + 1;
                    panic!(
                        "{name}:{line}: use explicit squaring instead of pow({}, 2.0) to avoid negative-base NaNs on Metal/WebGPU",
                        args[0]
                    );
                }
                offset = start;
            }
        }
    }

    #[test]
    fn seeded_config_rejects_unparseable_or_overflow_seed_strings() {
        assert!(super::seeded_config("solar-analog", "").is_ok());
        assert!(super::seeded_config("solar-analog", "18446744073709551615").is_ok());
        assert!(super::seeded_config("solar-analog", "18446744073709551616").is_err());
        assert!(super::seeded_config("solar-analog", "-5").is_err());
        assert!(super::seeded_config("solar-analog", "not-a-seed").is_err());
        assert!(super::seeded_config("unknown-scenario", "42").is_err());
    }

    #[test]
    fn disk_overrides_preserve_refinement_and_reject_non_finite_values() {
        let mut sim = super::Simulation::with_refinement(
            super::SimConfig::for_scenario(super::ScenarioId::SolarAnalog),
            2,
        );
        assert!(super::apply_disk_overrides(&mut sim, Some(f64::NAN), None, None, None).is_err());
        assert!(
            super::apply_disk_overrides(&mut sim, None, Some(f64::INFINITY), None, None).is_err()
        );
        super::apply_disk_overrides(&mut sim, Some(1.4), Some(4.5), Some(6e-4), Some(1.35))
            .unwrap();
        assert!((sim.config.metallicity - 1.4).abs() < 1e-12);
        assert!((sim.config.disk_lifetime_myr - 4.5).abs() < 1e-12);
        assert!((sim.config.alpha_visc - 6e-4).abs() < 1e-12);
        assert!((sim.config.sigma_slope - 1.35).abs() < 1e-12);

        let mut expected = super::Simulation::with_refinement(sim.config.clone(), 2);
        let mut unrefined = super::Simulation::with_refinement(sim.config.clone(), 0);
        while sim.age_myr + 1e-10 < 0.02 {
            sim.step_until(0.05, 10., 0.02);
        }
        while expected.age_myr + 1e-10 < 0.02 {
            expected.step_until(0.05, 10., 0.02);
        }
        while unrefined.age_myr + 1e-10 < 0.02 {
            unrefined.step_until(0.05, 10., 0.02);
        }
        let fp_actual = super::HeadlessSystem(sim).formation_fingerprint();
        let fp_expected = super::HeadlessSystem(expected).formation_fingerprint();
        let fp_unrefined = super::HeadlessSystem(unrefined).formation_fingerprint();
        assert_eq!(fp_actual, fp_expected);
        assert_ne!(
            fp_actual, fp_unrefined,
            "refinement level 2 should preserve finer time steps rather than resetting to level 0"
        );
    }
}
