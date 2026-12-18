//! Dynamical state export for an independent direct integration. No camera,
//! chart cuts, orbital-element reconstruction or display extrapolation.
use super::*;
use crate::{HeadlessSystem, error::AppError};
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
struct Particle {
    id: u32,
    mass_me: f64,
    radius_au: f64,
    pos_au: [f64; 3],
    vel_au_yr: [f64; 3],
}

#[derive(Serialize)]
struct State {
    seed: String,
    // Keep the published V1 Cartesian archive byte-compatible.
    #[serde(skip_serializing_if = "Option::is_none")]
    physics_version: Option<PhysicsVersion>,
    profile: FormationModel,
    age_myr: f64,
    orbital_years: f64,
    post_gas_years: f64,
    gas_fraction: f64,
    star_solar: f64,
    star_radius_au: f64,
    earth_solar: f64,
    impacts_since_cutoff: u32,
    particles: Vec<Particle>,
}

impl Simulation {
    fn dynamical_state(&self) -> Result<String, AppError> {
        let Some(post_gas_years) = self.post_gas_years() else {
            return Err(AppError::Config("Gas torques still active".into()));
        };
        if self.stars.len() != 1 || self.flyby_star.active {
            return Err(AppError::Config("Expected an isolated single star".into()));
        }
        // The single-star frame is translating and non-rotating. The
        // independent solver must restore stellar motion (move to the COM).
        let star_solar = self.host_mass_solar();
        let particles = self
            .bodies
            .iter()
            .filter(|b| b.alive)
            .map(|b| Particle {
                id: b.id,
                mass_me: b.total_mass_me(),
                radius_au: b.physical_radius_earth() * EARTH_RADIUS_IN_AU,
                pos_au: b.pos.to_array(),
                vel_au_yr: (b.vel * CODE_TIME_PER_YEAR).to_array(),
            })
            .collect();
        let state = State {
            seed: self.config.seed.to_string(),
            physics_version: (self.config.physics_version != PhysicsVersion::V1)
                .then_some(self.config.physics_version),
            profile: self.config.profile,
            age_myr: self.age_myr,
            orbital_years: self.orbital_years,
            post_gas_years,
            gas_fraction: self.gas_fraction,
            star_solar,
            star_radius_au: star_radius_au(star_solar, self.age_myr),
            earth_solar: EARTH_MASS_IN_SOLAR,
            impacts_since_cutoff: self.post_gas_impacts(),
            particles,
        };
        serde_json::to_string(&state).map_err(|e| AppError::Config(e.to_string()))
    }

    fn export_cutoff(&mut self, max_age: f64) -> Result<String, AppError> {
        if self.age_myr != 0. || self.stars.len() != 1 || !(0. ..=100.).contains(&max_age) {
            return Err(AppError::Config(
                "Expected a fresh single star and age limit up to 100 Myr".into(),
            ));
        }
        // Only a completed disk tick can switch off the torques. Constrain
        // each request to this boundary, including on very expensive ticks.
        while self.cutoff.is_none() {
            let end = self.age_myr + self.tick_sec * MYR_PER_SEC;
            if end > max_age + 1e-8 {
                return Err(AppError::Config(
                    "No gas cutoff by the requested age".into(),
                ));
            }
            while self.age_myr < end - 1e-10 {
                self.step_until(0.05, 1., end);
            }
        }
        if self.post_gas_years() != Some(0.) || self.parts_left != 0 {
            return Err(AppError::Config("Incomplete cutoff tick".into()));
        }
        self.dynamical_state()
    }
}

#[wasm_bindgen]
impl HeadlessSystem {
    /// Start a fresh single-star run, stopping on the first gas torque cutoff tick.
    pub fn cutoff_state(&mut self, max_age: f64) -> Result<String, JsValue> {
        Ok(self.0.export_cutoff(max_age)?)
    }

    /// Instantaneous host-relative coordinates in AU and AU/year, including minors.
    pub fn cartesian_state(&self) -> Result<String, JsValue> {
        Ok(self.0.dynamical_state()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutoff_export_is_on_a_tick_and_keeps_minor_bodies() {
        for level in 0..=2 {
            let mut sim = Simulation::with_refinement(SimConfig::default(), level);
            sim.disk.total_gas_mass_me = 0.;
            sim.disk.sigma_g.fill(0.);
            sim.disk.sigma_g_eff.fill(0.);
            sim.gas_fraction = 0.;
            let result = sim.export_cutoff(0.1).unwrap();
            let exported: serde_json::Value = serde_json::from_str(&result).unwrap();
            assert_eq!(sim.post_gas_years(), Some(0.));
            assert_eq!(sim.parts_left, 0);
            assert!((sim.orbital_years - sim.tick_sec * ORBIT_YR_PER_SEC).abs() < 1e-10);
            let ps = exported["particles"].as_array().unwrap();
            assert_eq!(ps.len(), sim.bodies.len());
            assert!(sim.bodies.iter().any(Body::is_minor));
            for (body, row) in sim.bodies.iter().zip(ps) {
                assert_eq!(row["id"], body.id);
                let v = row["vel_au_yr"][0].as_f64().unwrap();
                assert!((v - body.vel.x * CODE_TIME_PER_YEAR).abs() < 1e-12);
                let r = row["radius_au"].as_f64().unwrap();
                assert!((r - body.physical_radius_earth() * EARTH_RADIUS_IN_AU).abs() < 1e-15);
            }
            assert!(sim.export_cutoff(0.1).is_err());
        }
    }

    #[test]
    fn cutoff_rejects_a_binary_or_an_unreached_boundary() {
        let mut sim = Simulation::new(SimConfig::default());
        assert!(sim.dynamical_state().is_err());
        assert!(sim.export_cutoff(f64::NAN).is_err());
        assert!(sim.export_cutoff(1e-6).is_err());
        let mut binary = Simulation::new(SimConfig::for_scenario(ScenarioId::Circumbinary));
        assert!(binary.export_cutoff(30.).is_err());
        assert_eq!(binary.age_myr, 0.);
    }
}
