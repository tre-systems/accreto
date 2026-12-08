//! Smooth 3D orbital observatory camera with damped motion, planet follow-cam,
//! preset viewpoints, and exact screen-ray picking for clicking planets in 3D space.

use crate::physics::Body;
use glam::{Mat4, Vec3, Vec4};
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
            "top-down" => Some(Self::TopDown),
            "inner" => Some(Self::InnerSystem),
            "edge-on" => Some(Self::EdgeOn),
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
    target_distance: f32,
    target_focus: Vec3,

    pub aspect: f32,
    pub fov_y: f32,
    pub auto_orbit: bool,
}

impl Camera {
    pub fn new(aspect: f32) -> Self {
        let mut cam = Self {
            yaw: 0.62,
            pitch: 0.62,
            distance: 22.0,
            target: Vec3::ZERO,
            target_yaw: 0.62,
            target_pitch: 0.62,
            target_distance: 22.0,
            target_focus: Vec3::ZERO,
            aspect: aspect.max(0.1),
            fov_y: 44.0_f32.to_radians(),
            auto_orbit: false,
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

    pub fn apply_preset(&mut self, preset: CameraPreset) {
        match preset {
            CameraPreset::ObliqueDisk => {
                self.target_yaw = 0.58;
                self.target_pitch = 0.56;
                self.target_distance = 22.0;
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::TopDown => {
                self.target_pitch = FRAC_PI_2 - 0.04;
                self.target_distance = 34.0;
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::InnerSystem => {
                self.target_pitch = 0.52;
                self.target_distance = 5.4;
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::EdgeOn => {
                self.target_pitch = 0.08;
                self.target_distance = 17.5;
                self.target_focus = Vec3::ZERO;
            }
            CameraPreset::OuterGiants => {
                self.target_pitch = 0.72;
                self.target_distance = 54.0;
                self.target_focus = Vec3::ZERO;
            }
        }
    }

    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        self.auto_orbit = false;
        self.target_yaw -= delta_x * 0.0055;
        self.target_pitch =
            (self.target_pitch + delta_y * 0.0055).clamp(-FRAC_PI_2 + 0.04, FRAC_PI_2 - 0.03);
    }

    pub fn zoom(&mut self, wheel_delta: f32) {
        let factor = (1.0 + wheel_delta * 0.0012).clamp(0.72, 1.38);
        self.target_distance = (self.target_distance * factor).clamp(1.1, 105.0);
    }

    pub fn focus_body(&mut self, body_pos: Vec3, body_vis_radius: f32) {
        self.target_focus = body_pos;
        let ideal_dist = (body_vis_radius * 9.5).clamp(1.35, 8.0);
        if self.target_distance > ideal_dist * 2.2 {
            self.target_distance = ideal_dist;
        }
    }

    pub fn clear_focus(&mut self) {
        self.target_focus = Vec3::ZERO;
    }

    pub fn update(&mut self, dt_sec: f32, followed_pos: Option<Vec3>) {
        if let Some(pos) = followed_pos {
            self.target_focus = pos;
        } else {
            self.target_focus = Vec3::ZERO;
        }

        if self.auto_orbit {
            self.target_yaw += dt_sec * 0.09;
        }

        let k = 1.0 - (-dt_sec * 8.5).exp();
        self.yaw += (self.target_yaw - self.yaw) * k;
        self.pitch += (self.target_pitch - self.pitch) * k;
        self.distance += (self.target_distance - self.distance) * k;
        self.target += (self.target_focus - self.target) * (1.0 - (-dt_sec * 11.0).exp());

        // Keep yaw bounded cleanly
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
        Mat4::perspective_rh(self.fov_y, self.aspect, 0.04, 450.0)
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

    /// Ray-pick the closest clickable planet/embryo under normalized screen coordinates `(ndc_x, ndc_y)` in `[-1, 1]`.
    pub fn pick_body(&self, ndc_x: f32, ndc_y: f32, bodies: &[Body]) -> Option<u32> {
        let vp = self.view_proj_matrix();
        let mut best_id = None;
        let mut best_score = f32::INFINITY;

        for b in bodies {
            if !b.alive {
                continue;
            }
            let pos = Vec3::new(b.pos.x as f32, b.pos.y as f32, b.pos.z as f32);
            let clip = vp * Vec4::new(pos.x, pos.y, pos.z, 1.0);
            if clip.w <= 0.05 {
                continue;
            }
            let sx = clip.x / clip.w;
            let sy = clip.y / clip.w;
            let dx = (sx - ndc_x) * self.aspect;
            let dy = sy - ndc_y;
            let screen_dist = (dx * dx + dy * dy).sqrt();

            // Screen-space hit threshold scales generously with visual radius + clickable floor
            let vis_r = b.visual_radius() as f32;
            let proj_r = (vis_r / clip.w) * 1.45;
            let hit_r = proj_r.max(0.042);

            if screen_dist <= hit_r {
                // Prefer more massive / closer-to-cursor bodies
                let weight = screen_dist - (b.total_mass_me().ln().max(0.0) as f32) * 0.002;
                if weight < best_score {
                    best_score = weight;
                    best_id = Some(b.id);
                }
            }
        }
        best_id
    }
}
