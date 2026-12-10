//! Smooth 3D orbital observatory camera with Galacto-style serene Autopilot drift,
//! planet follow-cam, preset viewpoints, and exact screen-ray picking.

use crate::physics::Body;
use crate::units::{PlanetScaleMode, adaptive_zoom_scale};
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::f32::consts::{FRAC_PI_2, PI};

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

pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,

    // Smooth damping goals
    target_yaw: f32,
    target_pitch: f32,
    base_pitch: f32,
    target_distance: f32,
    target_focus: Vec3,

    pub aspect: f32,
    pub fov_y: f32,
    pub auto_orbit: bool,
    autopilot_phase: f32,
    focus_lock: f32,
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
            target: Vec3::ZERO,
            target_yaw: 0.58,
            target_pitch: 0.46,
            base_pitch: 0.46,
            target_distance: 29.5,
            target_focus: Vec3::ZERO,
            aspect: aspect.max(0.1),
            fov_y: 42.0_f32.to_radians(),
            auto_orbit: true,
            autopilot_phase: 0.0,
            focus_lock: 0.0,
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
            self.aspect = width as f32 / height as f32;
        }
    }

    pub fn set_auto_orbit(&mut self, enabled: bool) {
        self.auto_orbit = enabled;
        self.base_pitch = self.target_pitch;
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
        self.min_distance = (1.65 * m_star.sqrt()).clamp(0.45, 2.2);
        match preset {
            CameraPreset::ObliqueDisk => {
                // Pulled back so the entire protoplanetary disk frames cleanly against obsidian space
                self.target_yaw = 0.58;
                self.target_pitch = 0.46;
                self.target_distance = (29.5 * m_scale).clamp(6.8, 36.0);
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::TopDown => {
                self.target_pitch = FRAC_PI_2 - 0.04;
                self.target_distance = (38.0 * m_scale).clamp(8.5, 46.0);
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::InnerSystem => {
                self.target_pitch = 0.48;
                self.target_distance = (5.2 * m_star.powf(0.85)).clamp(0.85, 7.2);
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::EdgeOn => {
                // Showcases the JWST/Hubble dark equatorial dust lane bisecting flared bowls!
                self.target_pitch = 0.06;
                self.target_distance = (22.0 * m_scale).clamp(5.2, 28.0);
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::OuterGiants => {
                self.target_pitch = 0.64;
                self.target_distance = (58.0 * m_scale).clamp(14.0, 68.0);
                self.target_focus = Vec3::ZERO;
            }
        }
        self.base_pitch = self.target_pitch;
    }

    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        self.auto_orbit = false;
        self.target_yaw -= delta_x * 0.0055;
        self.target_pitch =
            (self.target_pitch + delta_y * 0.0055).clamp(-FRAC_PI_2 + 0.04, FRAC_PI_2 - 0.03);
        self.base_pitch = self.target_pitch;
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
        let factor = (1.0 + wheel_delta * 0.0012).clamp(0.72, 1.38);
        self.target_distance = (self.target_distance * factor).clamp(self.min_distance, 115.0);
    }

    pub fn focus_body(&mut self, body_pos: Vec3, body_vis_radius: f32, has_rings: bool) {
        self.auto_orbit = false;
        if self.pre_focus_distance.is_none() {
            self.pre_focus_distance = Some(self.target_distance);
        }
        self.target_focus = body_pos;
        self.focus_lock = 0.0;
        let min_d = if has_rings {
            (body_vis_radius * 5.6).clamp(0.055, 2.2)
        } else {
            (body_vis_radius * 3.8).clamp(0.028, 1.5)
        };
        self.min_distance = min_d;
        let ideal_dist = if has_rings {
            (body_vis_radius * 8.2).clamp(min_d, 5.4)
        } else {
            (body_vis_radius * 5.8).clamp(min_d, 4.8)
        };
        if self.target_distance > ideal_dist * 1.85 || self.target_distance < min_d * 1.05 {
            self.target_distance = ideal_dist;
        }
    }

    pub fn clear_focus(&mut self) {
        self.target_focus = Vec3::ZERO;
        self.focus_lock = 0.0;
        if let Some(prev) = self.pre_focus_distance.take() {
            self.target_distance = prev.clamp(self.min_distance, 115.0);
        }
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

    pub fn update(&mut self, dt_sec: f32, followed_pos: Option<Vec3>) {
        let is_following = followed_pos.is_some();
        if let Some(pos) = followed_pos {
            self.target_focus = pos;
            self.focus_lock = (self.focus_lock + dt_sec * 3.0).min(1.0);
        } else {
            self.target_focus = Vec3::ZERO;
            self.focus_lock = 0.0;
        }

        if self.auto_orbit {
            // Serene Galacto-style slow orbital drift harmonized to 0.30x default orbital cadence
            // (damp breathing amplitude near EdgeOn / TopDown so those viewpoints stay crisp!)
            self.target_yaw += dt_sec * 0.034;
            self.autopilot_phase += dt_sec * 0.090;
            let breathe = if self.base_pitch < 0.14 || self.base_pitch > FRAC_PI_2 - 0.18 {
                0.010
            } else {
                0.056
            };
            self.target_pitch = (self.base_pitch + self.autopilot_phase.sin() * breathe)
                .clamp(0.03, FRAC_PI_2 - 0.03);
        }

        self.target_distance = self.target_distance.clamp(self.min_distance, 115.0);

        let k = 1.0 - (-dt_sec * 8.5).exp();
        self.yaw += (self.target_yaw - self.yaw) * k;
        self.pitch += (self.target_pitch - self.pitch) * k;
        self.distance += (self.target_distance - self.distance) * k;
        let scale_goal = if is_following { 1.0_f32 } else { 0.0_f32 };
        let scale_k = 1.0 - (-dt_sec * 7.5).exp();
        self.scale_blend =
            (self.scale_blend + (scale_goal - self.scale_blend) * scale_k).clamp(0.0, 1.0);
        if is_following {
            // Smoothly transition into a rock-steady zero-lag lock so fast close-in Hot Jupiters
            // stay dead-center without camera jitter!
            let base_track = 1.0 - (-dt_sec * 12.0).exp();
            let track_k = base_track + (1.0 - base_track) * (self.focus_lock * self.focus_lock);
            self.target += (self.target_focus - self.target) * track_k;
        } else {
            self.target += (self.target_focus - self.target) * (1.0 - (-dt_sec * 10.0).exp());
        }

        if self.yaw > PI * 4.0 {
            self.yaw -= PI * 4.0;
            self.target_yaw -= PI * 4.0;
        } else if self.yaw < -PI * 4.0 {
            self.yaw += PI * 4.0;
            self.target_yaw += PI * 4.0;
        }
    }

    pub fn eye_position(&self) -> Vec3 {
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        let cy = self.yaw.cos();
        let sy = self.yaw.sin();
        self.target
            + Vec3::new(
                self.distance * cp * cy,
                self.distance * sp,
                self.distance * cp * sy,
            )
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.eye_position(), self.target, Vec3::Y)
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
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        (right, up, forward)
    }

    /// Ray-pick the closest clickable planet/embryo under normalized screen coordinates `ndc` in `[-1, 1]`.
    pub fn pick_body(
        &self,
        ndc: Vec2,
        bodies: &[Body],
        star_vis_rad: f64,
        gas_fraction: f64,
        scale_mode: PlanetScaleMode,
        selected_id: Option<u32>,
    ) -> Option<u32> {
        let vp = self.view_proj_matrix();
        let free_scale = adaptive_zoom_scale(self.eye_position().length() as f64);
        let mut best_id = None;
        let mut best_score = f32::INFINITY;

        for b in bodies {
            if !b.alive {
                continue;
            }
            let pos = Vec3::new(b.pos.x as f32, b.pos.y as f32, b.pos.z as f32);
            let clip = vp * Vec4::new(pos.x, pos.y, pos.z, 1.0);
            if clip.w <= 0.002 {
                continue;
            }
            let sx = clip.x / clip.w;
            let sy = clip.y / clip.w;
            let dx = (sx - ndc.x) * self.aspect;
            let dy = sy - ndc.y;
            let screen_dist = (dx * dx + dy * dy).sqrt();

            let has_r = b.has_rings(gas_fraction) > 0.05;
            let is_focused = selected_id == Some(b.id);
            let vis_r = b.display_radius_for_view(
                star_vis_rad,
                has_r,
                free_scale,
                scale_mode,
                is_focused,
                self.scale_blend as f64,
            ) as f32;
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
            &sim.bodies,
            sim.star_visual_radius(cam.distance as f64),
            sim.gas_fraction,
            PlanetScaleMode::Adaptive,
            None,
        );
        assert!(
            picked.is_some(),
            "clicking directly on a visible body should pick a body"
        );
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
    fn camera_zoom_floor_clears_star_and_ringed_planets() {
        let mut cam = Camera::new(16.0 / 9.0);
        cam.set_min_distance(1.65);
        for _ in 0..40 {
            cam.zoom(-600.0);
        }
        cam.update(2.0, None);
        assert!(
            cam.distance >= 1.64,
            "free camera must not zoom inside star clearance floor: {}",
            cam.distance
        );

        // Ringed gas giant (disp_rad = 0.16 AU, rings out to ~0.40 AU)
        cam.focus_body(Vec3::new(5.2, 0.0, 0.0), 0.16, true);
        let ring_min = cam.min_distance();
        assert!(
            ring_min >= 0.85,
            "ringed giant zoom floor must stay outside outer ring edge: {ring_min}"
        );
        for _ in 0..40 {
            cam.zoom(-600.0);
        }
        cam.update(2.0, Some(Vec3::new(5.2, 0.0, 0.0)));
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
        cam.update(4.0, None);
        assert!(
            cam.distance < 1.2 && cam.distance > 0.7,
            "TRAPPIST-1 InnerSystem should frame compactly around 0.85-1.1 AU, got {}",
            cam.distance
        );

        let before = cam.target_distance;
        // Close-up of tiny 0.011 AU TRAPPIST-1 world should allow zooming well below old 0.18 AU floor
        cam.focus_body(Vec3::new(0.08, 0.0, 0.0), 0.011, false);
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
}
