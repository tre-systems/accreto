//! A disposable, gravity-only branch at the last accepted formation step.
use super::*;
use crate::{AccretoApp, Camera, CameraPreset};
use wasm_bindgen::prelude::*;

pub(crate) struct Preview {
    pub(crate) formation: Simulation,
    camera: Camera,
    paused: bool,
    speed: f64,
    lap: Option<Lap>,
    stopped: bool,
}

struct Lap {
    normal: DVec3,
    angle: f64,
    start: f64,
}

impl Lap {
    fn advance(&mut self, from: DVec3, to: DVec3) {
        // Count signed turns in the initial orbital plane. A perturbed orbit
        // need not return to the same longitude after one Kepler period.
        let x = from.dot(to) - from.dot(self.normal) * to.dot(self.normal);
        self.angle += libm::atan2(from.cross(to).dot(self.normal), x);
    }
}

impl Simulation {
    fn prepare_preview(&mut self) {
        self.preview = true;
        self.physical_contact = true;
        self.pending_sec = 0.;
        self.parts_left = 0;
        self.selected_body_id = None;
        self.selection_merger = None;
        self.impact_events.clear();
        self.star_flare = 0.;
        self.refresh_collision_radii();
        self.prime_encounters();
        self.compute_accelerations();
        self.refresh_elements();
    }

    fn refresh_elements(&mut self) {
        let mass = self.host_mass_solar();
        for b in &mut self.bodies {
            b.update_elements(mass);
        }
    }

    fn orbit_data(&self, id: u32) -> Option<OrbitData> {
        let b = self.body_by_id(id)?;
        if !b.resolved_orbit || b.is_rogue {
            return None;
        }
        let a = b.semi_major_axis_au;
        let e = b.eccentricity;
        let mass_me = b.total_mass_me();
        Some(OrbitData {
            id,
            mass_me,
            mass_mj: mass_me / EARTH_MASSES_PER_JUPITER,
            semi_major_axis_au: a,
            inclination_deg: b.inclination_deg,
            period: (a.powi(3) / (self.host_mass_solar() + b.total_mass_solar())).sqrt(),
            speed: b.vel.length() * CODE_TIME_PER_YEAR * 149_597_870.7 / (365.25 * 86400.),
            eccentricity: e,
            nearest: a * (1. - e),
            farthest: a * (1. + e),
        })
    }

    // Same aligned encounter scheduler as formation. A frame budget can
    // slow playback, never lengthen a step to catch up with the wall clock.
    fn advance_preview(
        &mut self,
        seconds: f64,
        id: Option<u32>,
        lap: &mut Option<Lap>,
        mut expired: impl FnMut() -> bool,
    ) -> bool {
        self.pending_sec += seconds;
        let mass = self.host_mass_solar();
        let mut stopped = false;
        let mut steps = 0;
        loop {
            if steps == 4096 || (steps > 0 && steps % 8 == 0 && expired()) {
                self.pending_sec = 0.;
                break;
            }
            if self.parts_left == 0 {
                self.tick_parts = self.orbital_subdivisions(mass) * STEP_UNITS;
                self.parts_left = self.tick_parts;
            }
            let units = self.step_units();
            let h = self.tick_sec * units as f64 / self.tick_parts as f64;
            if self.pending_sec + 1e-12 < h {
                break;
            }
            steps += 1;
            self.pending_sec -= h;
            self.parts_left -= units;
            let dt = h * self.orbit_rate * CODE_TIME_PER_YEAR;
            let track = if lap.is_some() {
                id.and_then(|id| self.body_by_id(id).map(|b| (id, b.pos)))
            } else {
                None
            };
            if self.forward_gravity() {
                self.forward_substep(dt, 0.);
            } else {
                self.verlet_substep(dt, 0.);
            }
            self.orbital_years += h * self.orbit_rate;
            if self.bodies.iter().any(|b| !b.alive) || self.resolve_collisions_and_escapes(dt) {
                self.bodies.retain(|b| b.alive);
                stopped = true;
                self.pending_sec = 0.;
                break;
            }
            if let (Some((id, from)), Some(turn)) = (track, lap.as_mut())
                && let Some(b) = self.body_by_id(id)
            {
                turn.advance(from, b.pos);
                if turn.angle >= 2. * PI {
                    self.pending_sec = 0.;
                    break;
                }
            }
        }
        self.refresh_elements();
        stopped
    }
}

#[derive(Serialize)]
struct OrbitData {
    id: u32,
    mass_me: f64,
    mass_mj: f64,
    semi_major_axis_au: f64,
    inclination_deg: f64,
    period: f64,
    speed: f64,
    eccentricity: f64,
    nearest: f64,
    farthest: f64,
}

impl AccretoApp {
    pub(crate) fn frame_orbit(&mut self) {
        if let Some(o) = self.visual.orbit_id.and_then(|id| self.sim.orbit_data(id)) {
            self.camera.set_min_distance(0.08);
            let aspect = self.camera.aspect.clamp(0.32, 1.);
            let span = if aspect < 0.85 { 5.3 } else { 4.3 };
            self.camera
                .set_distance_keep_autopilot(span * o.farthest as f32 / aspect);
        }
    }

    pub(crate) fn preview_frame(&mut self, seconds: f64, expired: impl FnMut() -> bool) {
        let preview = self.preview.as_mut().unwrap();
        if preview.stopped {
            self.paused = true;
            return;
        }
        if preview.lap.as_ref().is_some_and(|l| l.angle >= 2. * PI) {
            preview.lap = None;
        }
        let id = self.visual.orbit_id;
        preview.stopped = self
            .sim
            .advance_preview(seconds, id, &mut preview.lap, expired);
        if preview.stopped || preview.lap.as_ref().is_some_and(|l| l.angle >= 2. * PI) {
            self.paused = true;
        }
        if id.and_then(|id| self.sim.orbit_data(id)).is_none() {
            preview.lap = None;
            self.visual.orbit_id = None;
        }
    }
}

#[wasm_bindgen]
impl AccretoApp {
    pub fn set_orrery(&mut self, active: bool) -> Result<(), JsError> {
        if active == self.preview.is_some() {
            return Ok(());
        }
        if active {
            let mut copy: Simulation = bitcode::decode(&self.checkpoint())?;
            copy.prepare_preview();
            let formation = std::mem::replace(&mut self.sim, copy);
            let selected = formation.selected_body_id;
            self.preview = Some(Preview {
                formation,
                camera: self.camera.clone(),
                speed: self.speed_mult,
                paused: self.paused,
                lap: None,
                stopped: false,
            });
            self.camera.apply_preset(CameraPreset::TopDown);
            self.camera.set_auto_orbit(false);
            let default = self
                .sim
                .bodies
                .iter()
                .filter(|b| !b.is_rogue && b.resolved_orbit)
                .max_by(|a, b| {
                    let score = |p: &Body| p.total_mass_me() / p.semi_major_axis_au.max(1.).powi(2);
                    score(a).total_cmp(&score(b))
                })
                .map(|b| b.id);
            if let Some(id) = selected
                .filter(|id| self.sim.orbit_data(*id).is_some())
                .or(default)
            {
                self.track_orbit(id);
            }
            self.paused = false;
        } else if let Some(saved) = self.preview.take() {
            self.sim = saved.formation;
            self.camera = saved.camera;
            self.camera
                .set_aspect(self.graphics.size.0, self.graphics.size.1);
            self.speed_mult = saved.speed;
            self.paused = saved.paused;
            self.visual.orbit_id = None;
        }
        self.invalidate_forecast();
        self.renderer.mark_dirty();
        Ok(())
    }

    pub fn track_orbit(&mut self, id: u32) {
        if let Some(preview) = &mut self.preview
            && let Some(o) = self.sim.orbit_data(id)
        {
            self.visual.orbit_id = Some(id);
            preview.lap = None;
            self.frame_orbit();
            self.set_speed(o.period / (ORBIT_YR_PER_SEC * 14.));
        }
    }

    pub fn follow_one_orbit(&mut self) {
        if let Some(preview) = &mut self.preview
            && !preview.stopped
            && let Some(id) = self.visual.orbit_id
            && let Some(b) = self.sim.body_by_id(id)
        {
            if preview.lap.as_ref().is_some_and(|l| l.angle < 2. * PI) {
                preview.lap = None;
                return;
            }
            preview.lap = Some(Lap {
                normal: b.pos.cross(b.vel).normalize_or_zero(),
                angle: 0.,
                start: self.sim.orbital_years,
            });
            self.paused = false;
        }
    }

    pub fn orrery_json(&self) -> String {
        let Some(p) = &self.preview else {
            return "null".into();
        };
        serde_json::json!({
            "elapsed": self.sim.orbital_years - p.formation.orbital_years,
            "stopped": p.stopped,
            "rate": self.speed_mult * self.sim.orbit_rate,
            "seeds": self.sim.bodies.iter().filter(|b| b.resolved_orbit && !b.is_rogue && b.total_mass_me() < 0.015)
                .map(|b| (b.id, b.semi_major_axis_au)).collect::<Vec<_>>(),
            "turn": p.lap.as_ref().map(|l| (l.angle / (2. * PI)).clamp(0., 1.)),
            "duration": p.lap.as_ref().map(|l| self.sim.orbital_years - l.start),
            "orbit": self.visual.orbit_id.and_then(|id| self.sim.orbit_data(id)),
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_body() -> Simulation {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(1);
        let b = &mut sim.bodies[0];
        b.iron_me = 0.;
        b.silicate_me = 0.;
        b.water_me = 0.;
        b.gas_me = 0.;
        sim
    }

    #[test]
    fn eccentric_lap_measures_a_turn_and_freezes_formation() {
        let mut sim = single_body();
        let b = &mut sim.bodies[0];
        b.pos = 0.4 * DVec3::X;
        b.vel = -2. * DVec3::Z;
        let id = b.id;
        sim.prepare_preview();
        let disk = bitcode::encode(&sim.disk);
        let o = sim.orbit_data(id).unwrap();
        assert!((o.speed - 59.57).abs() < 0.01);
        assert!((o.period - 1.).abs() < 1e-10);
        assert!((o.semi_major_axis_au - 1.).abs() < 1e-10);
        assert!(o.inclination_deg.abs() < 1e-10);
        assert_eq!(o.mass_me, 0.);
        assert!((o.nearest - 0.4).abs() < 1e-10 && (o.farthest - 1.6).abs() < 1e-10);
        let mut lap = Some(Lap {
            normal: DVec3::Y,
            angle: 0.,
            start: 0.,
        });
        assert!(!sim.advance_preview(1., Some(id), &mut lap, || false));
        assert!(lap.unwrap().angle >= 2. * PI);
        assert!(
            (1.0..1.004).contains(&sim.orbital_years),
            "{}",
            sim.orbital_years
        );
        assert_eq!(sim.age_myr, 0.);
        assert_eq!(sim.bodies[0].total_mass_me(), 0.);
        assert_eq!(disk, bitcode::encode(&sim.disk));
    }

    #[test]
    fn hyperbolic_pass_matches_ias15_on_both_sides_of_the_starfall_limit() {
        // REBOUND 4.6 IAS15, G = M = 1, massless body at a = -0.05,
        // f = -1.8, q = 0.0139 or 0.0141. Rotate +Y to -Z for Accreto.
        for (hit, x, z, vx, vz) in [
            (
                true,
                -0.01013783880065597,
                0.043453429914809,
                5.472764396259982,
                -5.905204450353613,
            ),
            (
                false,
                -0.010314974482596004,
                0.04421267979951768,
                5.429047428541101,
                -5.880332481040136,
            ),
        ] {
            let mut sim = single_body();
            sim.bodies[0].pos = DVec3::new(x, 0., z);
            sim.bodies[0].vel = DVec3::new(vx, 0., vz);
            sim.prepare_preview();
            let stopped = sim.advance_preview(
                0.012 / (CODE_TIME_PER_YEAR * ORBIT_YR_PER_SEC),
                None,
                &mut None,
                || false,
            );
            assert_eq!(hit, stopped);
            if !hit {
                let expected = DVec3::new(-0.019312175247837716, 0., -0.05355900276835501);
                let error = sim.display_position(&sim.bodies[0]).distance(expected);
                assert!(error < 1e-6, "{error} AU");
            }
        }
    }

    #[test]
    fn preview_is_independent_of_frame_rate_and_cannot_advance_the_original() {
        let sim = Simulation::new(SimConfig::default());
        let bytes = bitcode::encode(&sim);
        let mut a: Simulation = bitcode::decode(&bytes).unwrap();
        let mut b = sim.clone();
        a.prepare_preview();
        b.prepare_preview();
        a.advance_preview(0.1, None, &mut None, || false);
        for _ in 0..100 {
            b.advance_preview(0.001, None, &mut None, || false);
        }
        assert!(a.orbital_years > 0.25);
        assert_eq!(a.orbital_years, b.orbital_years);
        for (a, b) in a.bodies.iter().zip(&b.bodies) {
            assert_eq!(a.pos, b.pos);
            assert_eq!(a.vel, b.vel);
        }
        assert_eq!(bitcode::encode(&sim), bytes);
    }
}
