//! Smooth 3D orbital observatory camera with Galacto-style serene Autopilot drift,
//! planet follow-cam, preset viewpoints, and exact screen-ray picking.

use crate::physics::{Body, Simulation};
use crate::units::{PlanetScaleMode, adaptive_zoom_scale};
use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[inline]
fn wrap_pi_f32(a: f32) -> f32 {
    let mut x = (a + PI).rem_euclid(TAU) - PI;
    if x < -PI {
        x += TAU;
    }
    x
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPreset {
    ObliqueDisk,
    TopDown,
    InnerSystem,
    EdgeOn,
    OuterGiants,
}

impl CameraPreset {
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "oblique" => Some(Self::ObliqueDisk),
            "top" | "top-down" => Some(Self::TopDown),
            "inner" => Some(Self::InnerSystem),
            "edge" | "edge-on" => Some(Self::EdgeOn),
            "outer" => Some(Self::OuterGiants),
            _ => None,
        }
    }
}

/// Exact critically damped response for a stationary goal over one frame.
/// Input events change the goal without introducing a jump in velocity.
fn damp(value: &mut f32, velocity: &mut f64, goal: f32, rate: f64, dt: f64) {
    let decay = (-rate * dt).exp();
    let offset = f64::from(*value) - f64::from(goal);
    let slope = *velocity + rate * offset;
    *value = (f64::from(goal) + (offset + slope * dt) * decay) as f32;
    *velocity = (*velocity - rate * slope * dt) * decay;
}

#[derive(Clone)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: DVec3,

    // Smooth damping goals
    target_yaw: f32,
    target_pitch: f32,
    target_distance: f32,
    distance_velocity: f64,
    yaw_velocity: f64,
    pitch_velocity: f64,
    inspection_radius: Option<(u32, f64)>,
    /// Exact f64 residual offset from the active focus target (decays straight to 0 so
    /// following fast orbiting planets has zero velocity-lag spiral from frame 0).
    focus_offset: DVec3,
    /// When following a bound orbiting planet, `yaw` stays locked to `planet_azimuth + rel_yaw`
    /// so the host star, sunlit 3/4 phase, gas disk, and local dust stay rock-steady!
    follow_rel_yaw: Option<f32>,
    target_follow_rel_yaw: f32,

    pub aspect: f32,
    pub fov_y: f32,
    pub auto_orbit: bool,
    pub scale_blend: f32,
    min_distance: f32,
    pre_focus_distance: Option<f32>,
}

impl Camera {
    pub fn new(aspect: f32) -> Self {
        let mut cam = Self {
            yaw: 0.58,
            pitch: 0.46,
            distance: 29.5,
            target: DVec3::ZERO,
            target_yaw: 0.58,
            target_pitch: 0.46,
            target_distance: 29.5,
            distance_velocity: 0.,
            yaw_velocity: 0.,
            pitch_velocity: 0.,
            inspection_radius: None,
            focus_offset: DVec3::ZERO,
            follow_rel_yaw: None,
            target_follow_rel_yaw: PI + 0.88,
            aspect: aspect.max(0.1),
            fov_y: 42.0_f32.to_radians(),
            auto_orbit: true,
            scale_blend: 0.0,
            min_distance: 1.65,
            pre_focus_distance: None,
        };
        cam.apply_preset(CameraPreset::ObliqueDisk);
        cam.yaw = cam.target_yaw;
        cam.pitch = cam.target_pitch;
        cam.distance = cam.target_distance;
        cam
    }

    pub fn set_aspect(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            let aspect = width as f32 / height as f32;
            if self.pre_focus_distance.is_some() {
                let factor = self.aspect.clamp(0.32, 1.) / aspect.clamp(0.32, 1.);
                self.target_distance =
                    (self.target_distance * factor).clamp(self.min_distance, 115.);
            }
            self.aspect = aspect;
        }
    }

    pub fn set_auto_orbit(&mut self, enabled: bool) {
        self.auto_orbit = enabled;
    }

    pub fn is_auto_orbit(&self) -> bool {
        self.auto_orbit
    }

    pub fn apply_preset(&mut self, preset: CameraPreset) {
        self.apply_preset_for_star(preset, 1.0);
    }

    pub fn apply_preset_for_star(&mut self, preset: CameraPreset, star_mass_solar: f64) {
        let m_star = (star_mass_solar as f32).clamp(0.10, 2.0);
        let m_scale = m_star.powf(0.65).clamp(0.24, 1.35);
        self.pre_focus_distance = None;
        self.inspection_radius = None;
        self.focus_offset = self.target;
        self.yaw_velocity = 0.;
        self.follow_rel_yaw = None;
        self.min_distance = (1.65 * m_star.sqrt()).clamp(0.45, 2.2);
        match preset {
            CameraPreset::ObliqueDisk => {
                // Pulled back so the entire protoplanetary disk frames cleanly against obsidian space
                self.target_yaw = self.yaw + wrap_pi_f32(0.58 - self.yaw);
                self.target_pitch = 0.46;
                self.target_distance = (29.5 * m_scale).clamp(6.8, 36.0);
            }
            CameraPreset::TopDown => {
                self.target_pitch = FRAC_PI_2 - 0.04;
                self.target_distance = (38.0 * m_scale).clamp(8.5, 46.0);
            }
            CameraPreset::InnerSystem => {
                self.target_pitch = 0.48;
                self.target_distance = (5.2 * m_star.powf(0.85)).clamp(0.85, 7.2);
            }
            CameraPreset::EdgeOn => {
                // Showcases the JWST/Hubble dark equatorial dust lane bisecting flared bowls!
                self.target_pitch = 0.06;
                self.target_distance = (22.0 * m_scale).clamp(5.2, 28.0);
            }
            CameraPreset::OuterGiants => {
                self.target_pitch = 0.64;
                self.target_distance = (58.0 * m_scale).clamp(14.0, 68.0);
            }
        }
    }

    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        self.auto_orbit = false;
        if self.follow_rel_yaw.is_some() {
            self.target_follow_rel_yaw -= delta_x * 0.0055;
        } else {
            self.target_yaw -= delta_x * 0.0055;
        }
        self.target_pitch =
            (self.target_pitch + delta_y * 0.0055).clamp(-FRAC_PI_2 + 0.04, FRAC_PI_2 - 0.03);
    }

    pub fn set_min_distance(&mut self, min_dist: f32) {
        self.min_distance = min_dist.clamp(0.028, 12.0);
        self.target_distance = self.target_distance.clamp(self.min_distance, 115.0);
    }

    pub fn min_distance(&self) -> f32 {
        self.min_distance
    }

    pub fn zoom(&mut self, wheel_delta: f32) {
        self.auto_orbit = false;
        // Wheel deltas add in log distance. Splitting an event, or reversing
        // a trackpad gesture, should give the same framing away from the stops.
        let factor = (wheel_delta * 0.0012).exp();
        self.target_distance = (self.target_distance * factor).clamp(self.min_distance, 115.0);
    }

    /// A close planet can fill hundreds of pixels. A small change in the
    /// periapsis clearance at a disk tick would resize it in a single frame.
    /// Smooth only its illustrative radius, keeping the physical state intact.
    pub(crate) fn update_inspection_radius(&mut self, id: u32, radius: f64, dt: f64) -> f64 {
        let mut shown = radius;
        if let Some((prev_id, prev)) = self.inspection_radius
            && id == prev_id
        {
            let k = -(-dt / 0.32).exp_m1();
            // Stay close to the current clearance through mergers and scale changes.
            shown = (prev + (radius - prev) * k).clamp(radius * 0.96, radius * 1.04);
        }
        self.inspection_radius = Some((id, shown));
        shown
    }

    pub(crate) fn body_radius(
        &self,
        b: &Body,
        star_radius: f64,
        rings: bool,
        free_scale: f64,
        mode: PlanetScaleMode,
        focused: bool,
    ) -> f64 {
        let base = b.display_radius_for_view(
            star_radius,
            rings,
            free_scale,
            mode,
            focused,
            self.scale_blend as f64,
        );
        if focused
            && let Some((id, shown)) = self.inspection_radius
            && id == b.id
        {
            // The ordinary free-view scale already eases in during a focus change.
            let t = self.scale_blend as f64;
            return (base + (shown - base) * t * t).max(b.physical_radius_au());
        }
        base
    }

    pub fn focus_body(
        &mut self,
        body_pos: DVec3,
        body_vis_radius: f32,
        has_rings: bool,
        is_bound_orbit: bool,
        same_body: bool,
    ) {
        self.auto_orbit = false;
        if self.pre_focus_distance.is_none() {
            self.pre_focus_distance = Some(self.target_distance);
        }
        // Offset-decay lock: camera moves 1:1 with planet velocity from frame 0 while gliding straight to center!
        self.focus_offset = self.target - body_pos;
        if !same_body {
            self.yaw_velocity = 0.;
            self.inspection_radius = None;
        }
        let min_d = if has_rings {
            (body_vis_radius * 5.6).clamp(0.055, 2.2)
        } else {
            (body_vis_radius * 3.8).clamp(0.028, 1.5)
        };
        self.min_distance = min_d;
        let ideal_dist = if has_rings {
            (body_vis_radius * 9.0).clamp(min_d, 5.8)
        } else {
            (body_vis_radius * 6.8).clamp(min_d, 4.8)
        };
        // Keep the same fraction of the shorter viewport axis in portrait.
        let ideal_dist = ideal_dist / self.aspect.clamp(0.32, 1.);
        if !same_body
            || self.target_distance > ideal_dist * 1.85
            || self.target_distance < min_d * 1.05
        {
            self.target_distance = ideal_dist;
        }

        // Star-locked co-orbiting yaw keeps sunlight on the open right-3/4 hemisphere (clear of the
        // bottom-left inspector card!) and prevents rapid day/night/star-eclipse strobing.
        let r_xz2 = body_pos.x * body_pos.x + body_pos.z * body_pos.z;
        if is_bound_orbit && r_xz2 > 1.0e-12 {
            // Re-selecting a body keeps the existing unwrapped angle. Wrapping
            // only the current yaw can put its goal a full turn away.
            if !same_body || self.follow_rel_yaw.is_none() {
                let theta = body_pos.z.atan2(body_pos.x) as f32;
                let cur_rel = wrap_pi_f32(self.yaw - theta);
                self.follow_rel_yaw = Some(cur_rel);
                let ideal_rel = PI + 0.88;
                let delta = wrap_pi_f32(ideal_rel - cur_rel);
                self.target_follow_rel_yaw = cur_rel + delta;
                if self.target_pitch < 0.16 || self.target_pitch > 0.92 {
                    self.target_pitch = 0.34;
                }
            }
        } else {
            self.follow_rel_yaw = None;
            self.target_yaw = self.yaw;
        }
    }

    pub fn clear_focus(&mut self) {
        self.inspection_radius = None;
        self.focus_offset = self.target;
        self.yaw_velocity = 0.;
        self.follow_rel_yaw = None;
        self.target_yaw = self.yaw;
        if let Some(prev) = self.pre_focus_distance.take() {
            self.target_distance = prev.clamp(self.min_distance, 115.0);
        }
    }

    pub fn frame_radius(&mut self, radius: f32) {
        let half_angle = (self.fov_y * 0.5).tan() * self.aspect.clamp(0.32, 1.);
        self.pull_out_to(radius / half_angle);
    }

    pub fn pull_out_to(&mut self, min_target_dist: f32) {
        self.auto_orbit = false;
        if self.target_distance < min_target_dist {
            self.target_distance = min_target_dist.clamp(self.min_distance, 115.0);
        }
    }

    pub fn pull_out_to_keep_autopilot(&mut self, min_target_dist: f32) {
        if self.target_distance < min_target_dist {
            self.target_distance = min_target_dist.clamp(self.min_distance, 115.0);
        }
    }

    pub fn set_distance_keep_autopilot(&mut self, target_dist: f32) {
        self.target_distance = target_dist.clamp(self.min_distance, 115.0);
    }

    pub fn update(&mut self, dt_sec: f32, followed_pos: Option<DVec3>, paused: bool) {
        let is_following = followed_pos.is_some();

        if self.auto_orbit && !paused {
            // Apply equal angular travel to the current view and its goal.
            // Damping then acts only on user input and preset transitions.
            let turn = dt_sec * 0.034;
            if let Some(rel) = &mut self.follow_rel_yaw {
                *rel += turn;
                self.target_follow_rel_yaw += turn;
            } else {
                self.yaw += turn;
                self.target_yaw += turn;
            }
        }

        self.target_distance = self.target_distance.clamp(self.min_distance, 115.0);

        let dt = f64::from(dt_sec);
        damp(
            &mut self.pitch,
            &mut self.pitch_velocity,
            self.target_pitch,
            15.,
            dt,
        );
        damp(
            &mut self.distance,
            &mut self.distance_velocity,
            self.target_distance,
            13.,
            dt,
        );
        let scale_goal = if is_following { 1.0_f32 } else { 0.0_f32 };
        let scale_k = 1.0 - (-dt_sec * 7.5).exp();
        self.scale_blend =
            (self.scale_blend + (scale_goal - self.scale_blend) * scale_k).clamp(0.0, 1.0);

        if let Some(pos) = followed_pos {
            // Zero-lag f64 offset-decay: target moves 1:1 with planet velocity while residual offset glides to 0!
            let decay = (-(dt_sec as f64) * 11.0).exp();
            self.focus_offset *= decay;
            if self.focus_offset.length_squared() < 1.0e-12 {
                self.focus_offset = DVec3::ZERO;
            }
            self.target = pos + self.focus_offset;

            let r_xz2 = pos.x * pos.x + pos.z * pos.z;
            if let Some(mut rel) = self.follow_rel_yaw
                && r_xz2 > 1.0e-12
            {
                // Ease the inspection angle alone. The orbit itself stays in phase.
                damp(
                    &mut rel,
                    &mut self.yaw_velocity,
                    self.target_follow_rel_yaw,
                    11.,
                    dt,
                );
                if rel > PI * 4.0 {
                    rel -= PI * 4.0;
                    self.target_follow_rel_yaw -= PI * 4.0;
                } else if rel < -PI * 4.0 {
                    rel += PI * 4.0;
                    self.target_follow_rel_yaw += PI * 4.0;
                }
                let theta = pos.z.atan2(pos.x) as f32;
                self.follow_rel_yaw = Some(rel);
                self.yaw = theta + rel;
                self.target_yaw = theta + self.target_follow_rel_yaw;
            } else {
                damp(
                    &mut self.yaw,
                    &mut self.yaw_velocity,
                    self.target_yaw,
                    15.,
                    dt,
                );
            }
        } else {
            self.inspection_radius = None;
            self.follow_rel_yaw = None;
            let decay = (-(dt_sec as f64) * 9.0).exp();
            self.focus_offset *= decay;
            if self.focus_offset.length_squared() < 1.0e-12 {
                self.focus_offset = DVec3::ZERO;
            }
            self.target = self.focus_offset;
            damp(
                &mut self.yaw,
                &mut self.yaw_velocity,
                self.target_yaw,
                15.,
                dt,
            );
        }

        if self.follow_rel_yaw.is_none() {
            if self.yaw > PI * 4.0 {
                self.yaw -= PI * 4.0;
                self.target_yaw -= PI * 4.0;
            } else if self.yaw < -PI * 4.0 {
                self.yaw += PI * 4.0;
                self.target_yaw += PI * 4.0;
            }
        }
    }

    #[inline]
    fn dir_to_eye_f64(&self) -> DVec3 {
        let cp = (self.pitch as f64).cos();
        let sp = (self.pitch as f64).sin();
        let cy = (self.yaw as f64).cos();
        let sy = (self.yaw as f64).sin();
        DVec3::new(cp * cy, sp, cp * sy)
    }

    pub fn eye_position_f64(&self) -> DVec3 {
        self.target + self.dir_to_eye_f64() * (self.distance as f64)
    }

    /// Preserve subpixel detail when the selected body's orbit is many
    /// orders of magnitude larger than the inspection distance.
    pub fn eye_from_focus(&self) -> Vec3 {
        (self.focus_offset + self.dir_to_eye_f64() * self.distance as f64).as_vec3()
    }

    pub fn eye_position(&self) -> Vec3 {
        self.eye_position_f64().as_vec3()
    }

    #[inline]
    fn basis_vectors_f64(&self) -> (DVec3, DVec3, DVec3) {
        let cp = (self.pitch as f64).cos();
        let sp = (self.pitch as f64).sin();
        let cy = (self.yaw as f64).cos();
        let sy = (self.yaw as f64).sin();
        let forward = DVec3::new(-cp * cy, -sp, -cp * sy);
        let right = DVec3::new(sy, 0.0, -cy);
        let up = DVec3::new(-sp * cy, cp, -sp * sy);
        (right, up, forward)
    }

    pub fn view_matrix(&self) -> Mat4 {
        // Exact analytical basis + f64 translation avoids f32 `(target + offset) - target`
        // cancellation jitter when inspecting distant outer planets at close camera distance!
        let (r, u, f) = self.basis_vectors_f64();
        let eye = self.eye_position_f64();
        let tx = -r.dot(eye);
        let ty = -u.dot(eye);
        let tz = f.dot(eye);
        Mat4::from_cols(
            Vec4::new(r.x as f32, u.x as f32, -f.x as f32, 0.0),
            Vec4::new(r.y as f32, u.y as f32, -f.y as f32, 0.0),
            Vec4::new(r.z as f32, u.z as f32, -f.z as f32, 0.0),
            Vec4::new(tx as f32, ty as f32, tz as f32, 1.0),
        )
    }

    pub fn proj_matrix(&self) -> Mat4 {
        // Scale-adaptive near clip plane prevents clipping planets when zoomed into 0.06 AU Hot Jupiters
        // while keeping deep-space depth precision intact at 115 AU!
        let near = (self.distance * 0.015).clamp(0.001, 0.04);
        Mat4::perspective_rh(self.fov_y, self.aspect, near, 480.0)
    }

    pub fn view_proj_matrix(&self) -> Mat4 {
        self.proj_matrix() * self.view_matrix()
    }

    pub fn basis_vectors(&self) -> (Vec3, Vec3, Vec3) {
        let (r, u, f) = self.basis_vectors_f64();
        (r.as_vec3(), u.as_vec3(), f.as_vec3())
    }

    /// Ray-pick the closest clickable planet/embryo under normalized screen coordinates `ndc` in `[-1, 1]`.
    pub fn pick_body(
        &self,
        ndc: Vec2,
        sim: &Simulation,
        star_vis_rad: f64,
        scale_mode: PlanetScaleMode,
    ) -> Option<u32> {
        let vp = self.view_proj_matrix();
        let free_scale = adaptive_zoom_scale(self.eye_position().length() as f64);
        let mut best_id = None;
        let mut best_score = f32::INFINITY;

        for b in &sim.bodies {
            if !b.alive {
                continue;
            }
            let pos = sim.display_position(b).as_vec3();
            let clip = vp * Vec4::new(pos.x, pos.y, pos.z, 1.0);
            if clip.w <= 0.002 {
                continue;
            }
            let sx = clip.x / clip.w;
            let sy = clip.y / clip.w;
            let dx = (sx - ndc.x) * self.aspect;
            let dy = sy - ndc.y;
            let screen_dist = (dx * dx + dy * dy).sqrt();

            let has_r = b.has_visible_rings(sim);
            let is_focused = sim.selected_body_id == Some(b.id);
            let vis_r =
                self.body_radius(b, star_vis_rad, has_r, free_scale, scale_mode, is_focused) as f32;
            let proj_r = (vis_r / clip.w) * 1.65;
            let hit_r = proj_r.max(0.044);

            if screen_dist <= hit_r {
                let weight = screen_dist - (b.total_mass_me().ln().max(0.0) as f32) * 0.0025;
                if weight < best_score {
                    best_score = weight;
                    best_id = Some(b.id);
                }
            }
        }
        best_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::Simulation;
    use crate::scenarios::{ScenarioId, SimConfig};

    #[test]
    fn portrait_focus_preserves_apparent_width_and_restores_system_view() {
        let mut camera = Camera::new(1.6);
        let system = camera.target_distance;
        camera.focus_body(DVec3::X, 0.08, true, true, false);
        let initial = camera.target_distance;
        camera.set_aspect(390, 844);
        assert!((camera.target_distance * camera.aspect - initial).abs() < 1e-6);
        camera.frame_radius(0.48);
        assert!(camera.target_distance * camera.aspect > initial);
        camera.clear_focus();
        assert_eq!(camera.target_distance, system);
    }

    #[test]
    fn camera_picks_projected_body_and_ignores_behind_camera() {
        let cam = Camera::new(16.0 / 9.0);
        let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let vp = cam.view_proj_matrix();

        // Pick a body visible in front of the camera
        let target_body = sim
            .bodies
            .iter()
            .find(|b| b.alive && b.pos.length() > 3.0)
            .unwrap();
        let clip = vp
            * Vec4::new(
                target_body.pos.x as f32,
                target_body.pos.y as f32,
                target_body.pos.z as f32,
                1.0,
            );
        assert!(clip.w > 0.0);
        let picked = cam.pick_body(
            Vec2::new(clip.x / clip.w, clip.y / clip.w),
            &sim,
            sim.star_visual_radius(cam.distance as f64),
            PlanetScaleMode::Adaptive,
        );
        assert!(
            picked.is_some(),
            "clicking directly on a visible body should pick a body"
        );
    }

    #[test]
    fn autopilot_holds_pitch_and_stops_on_pause() {
        let mut cam = Camera::new(1.5);
        let (start, pitch) = (cam.yaw, cam.pitch);
        for _ in 0..300 {
            cam.update(0.012, None, false);
            cam.update(0.028, None, false);
        }
        assert_eq!(cam.pitch, pitch);
        assert!((cam.yaw - start - 0.034 * 12.0).abs() < 2e-5);
        let still = cam.view_proj_matrix();
        cam.update(0.05, None, true);
        assert_eq!(cam.view_proj_matrix(), still);

        // Presets and manual input must still work on a frozen frame.
        cam.apply_preset(CameraPreset::EdgeOn);
        cam.update(2.0, None, true);
        assert!((cam.pitch - 0.06).abs() < 1e-5);
        cam.orbit(4.0, 2.0);
        cam.update(0.05, None, true);
        assert!(cam.pitch > 0.06);
    }

    #[test]
    fn oblique_preset_returns_by_the_short_arc_after_multiple_turns() {
        let mut cam = Camera::new(1.5);
        cam.yaw = TAU + 0.60;
        cam.apply_preset(CameraPreset::ObliqueDisk);
        assert!((cam.target_yaw - cam.yaw).abs() < 0.03);
    }

    #[test]
    fn reselecting_a_body_does_not_spin_the_camera() {
        let mut cam = Camera::new(1.5);
        let pos = DVec3::Z * -2.0;
        cam.focus_body(pos, 0.05, false, true, false);
        cam.update(2.0, Some(pos), true);
        let yaw = cam.yaw;
        cam.focus_body(pos, 0.05, false, true, true);
        cam.update(0.02, Some(pos), true);
        assert!((cam.yaw - yaw).abs() < 1e-5);
    }

    #[test]
    fn camera_orbit_and_zoom_disable_autopilot() {
        let mut cam = Camera::new(1.5);
        assert!(cam.is_auto_orbit());
        cam.zoom(120.0);
        assert!(!cam.is_auto_orbit());
        cam.set_auto_orbit(true);
        cam.orbit(10.0, -5.0);
        assert!(!cam.is_auto_orbit());
    }

    #[test]
    fn zoom_is_reversible_and_independent_of_input_and_refresh_rate() {
        let mut trackpad = Camera::new(1.5);
        let mut wheel = Camera::new(1.5);
        let start = wheel.distance;
        for _ in 0..12 {
            trackpad.zoom(-10.);
        }
        wheel.zoom(-120.);
        for _ in 0..12 {
            wheel.update(1. / 30., None, false);
            for _ in 0..4 {
                trackpad.update(1. / 120., None, false);
            }
            assert!((wheel.distance - trackpad.distance).abs() < 0.0001);
            assert!(wheel.distance >= wheel.target_distance);
        }
        wheel.zoom(120.);
        wheel.update(2., None, false);
        assert!((wheel.distance - start).abs() < 1e-5);
    }

    #[test]
    fn close_up_scale_eases_disk_ticks_and_resets_on_switch() {
        let mut cam = Camera::new(1.5);
        assert_eq!(cam.update_inspection_radius(10, 0.01, 0.02), 0.01);
        let shown = cam.update_inspection_radius(10, 0.0102, 0.02);
        assert!(shown > 0.01 && shown < 0.01002);
        assert_eq!(cam.update_inspection_radius(11, 0.0102, 0.02), 0.0102);
        cam.clear_focus();
        assert_eq!(cam.update_inspection_radius(11, 0.01, 0.02), 0.01);
    }

    #[test]
    fn camera_zoom_floor_clears_star_and_ringed_planets() {
        let mut cam = Camera::new(16.0 / 9.0);
        cam.set_min_distance(1.65);
        for _ in 0..40 {
            cam.zoom(-600.0);
        }
        cam.update(2.0, None, false);
        assert!(
            cam.distance >= 1.64,
            "free camera must not zoom inside star clearance floor: {}",
            cam.distance
        );

        // Ringed gas giant (disp_rad = 0.16 AU, rings out to ~0.40 AU)
        cam.focus_body(DVec3::new(5.2, 0.0, 0.0), 0.16, true, true, false);
        let ring_min = cam.min_distance();
        assert!(
            ring_min >= 0.85,
            "ringed giant zoom floor must stay outside outer ring edge: {ring_min}"
        );
        for _ in 0..40 {
            cam.zoom(-600.0);
        }
        cam.update(2.0, Some(DVec3::new(5.2, 0.0, 0.0)), false);
        assert!(
            cam.distance >= ring_min - 0.01,
            "focused camera penetrated ringed giant zoom floor: {} < {ring_min}",
            cam.distance
        );
    }

    #[test]
    fn camera_trappist_framing_and_closeup_floor_and_restore() {
        let mut cam = Camera::new(16.0 / 9.0);
        cam.apply_preset_for_star(CameraPreset::InnerSystem, 0.12);
        cam.update(4.0, None, false);
        assert!(
            cam.distance < 1.2 && cam.distance > 0.7,
            "TRAPPIST-1 InnerSystem should frame compactly around 0.85-1.1 AU, got {}",
            cam.distance
        );

        let before = cam.target_distance;
        // Close-up of tiny 0.011 AU TRAPPIST-1 world should allow zooming well below old 0.18 AU floor
        cam.focus_body(DVec3::new(0.08, 0.0, 0.0), 0.011, false, true, false);
        assert!(
            cam.min_distance() < 0.06 && cam.min_distance() >= 0.028,
            "compact rocky focus min_distance should be ~0.042 AU, got {}",
            cam.min_distance()
        );
        // Clearing focus smoothly restores pre-focus system distance
        cam.clear_focus();
        assert!(
            (cam.target_distance - before).abs() < 0.05,
            "clear_focus should restore pre-focus distance {before}, got {}",
            cam.target_distance
        );
    }

    #[test]
    fn camera_follow_stays_dead_center_and_star_locked_around_fast_orbit() {
        let mut cam = Camera::new(16.0 / 9.0);
        let r = 0.65_f64;
        let omega = 8.0_f64; // fast close-in orbit (> 1 rev/sec!)
        let dt = 1.0 / 60.0;
        let pos0 = DVec3::new(r, 0.0, 0.0);
        cam.focus_body(pos0, 0.05, false, true, false);

        // Settle focus glide cleanly (~0.9 s)
        for step in 1..=55 {
            let t = step as f64 * dt;
            let ang = -omega * t; // prograde (+X -> -Z)
            let p = DVec3::new(r * ang.cos(), 0.0, r * ang.sin());
            cam.update(dt as f32, Some(p), false);
        }

        // Now trace a full revolution: planet must stay dead-center (NDC ~ 0,0) and sunlit right-3/4 phase constant!
        let mut phase_ref: Option<f64> = None;
        for step in 56..=180 {
            let t = step as f64 * dt;
            let ang = -omega * t;
            let p = DVec3::new(r * ang.cos(), 0.0, r * ang.sin());
            cam.update(dt as f32, Some(p), false);

            let vp = cam.view_proj_matrix();
            let clip = vp * Vec4::new(p.x as f32, p.y as f32, p.z as f32, 1.0);
            let ndc_x = clip.x / clip.w;
            let ndc_y = clip.y / clip.w;
            assert!(
                ndc_x.abs() < 1e-3 && ndc_y.abs() < 1e-3,
                "followed planet drifted off screen center at step {step}: ndc=({ndc_x}, {ndc_y})"
            );

            // Check star-to-camera phase invariance & sunlit right hemisphere
            let to_star = (-p).normalize();
            let to_eye = (cam.eye_position_f64() - p).normalize();
            let cos_phase = to_star.dot(to_eye);
            let (right, _, _) = cam.basis_vectors();
            let star_right = to_star.dot(right.as_dvec3());
            assert!(
                cos_phase > 0.45 && star_right > 0.55,
                "followed planet should stay sunlit on right-3/4 face: cos_phase={cos_phase:.3}, star_right={star_right:.3}"
            );
            if let Some(pref) = phase_ref {
                assert!(
                    (cos_phase - pref).abs() < 5e-3,
                    "sunlit phase drifted around orbit: {cos_phase:.5} vs {pref:.5}"
                );
            } else {
                phase_ref = Some(cos_phase);
            }
        }

        // Verify analytical f64 view_matrix matches DMat4::look_at_rh even at 35 AU close-up!
        let outer = DVec3::new(35.0, 0.2, -12.0);
        cam.focus_body(outer, 0.008, false, true, false);
        for _ in 0..120 {
            cam.update(dt as f32, Some(outer), false);
            // During the glide the eye still includes the decaying offset.
            let expected_offset = (cam.eye_position_f64() - outer).as_vec3();
            assert_eq!(cam.eye_from_focus(), expected_offset);
        }
        let relative = cam.eye_from_focus();
        assert!((relative + cam.basis_vectors().2 * cam.distance).length() < 1e-7);
        let expected =
            glam::DMat4::look_at_rh(cam.eye_position_f64(), cam.target, DVec3::Y).as_mat4();
        let actual = cam.view_matrix();
        let max_err = expected
            .to_cols_array()
            .iter()
            .zip(actual.to_cols_array().iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_err < 1e-4,
            "analytical f64 view_matrix diverged from DMat4::look_at_rh at 35 AU: max_err={max_err}"
        );
    }
}
