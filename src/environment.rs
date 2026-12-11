//! An idealised, globally averaged one-layer radiative balance experiment.
//! Sliders never change the disk, composition, surface appearance or integration.
use crate::physics::{Simulation, StarRole};
use crate::units::effective_luminosity;
use serde::Serialize;

const SOLAR_FLUX: f64 = 1361.;
const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

#[derive(Serialize)]
pub struct Balance {
    pub incident_w_m2: f64,
    pub absorbed_w_m2: f64,
    pub equilibrium_k: f64,
    pub surface_k: f64,
}

fn balance(flux: f64, albedo: f64, emissivity: f64) -> Balance {
    let absorbed = flux * (1. - albedo.clamp(0., 1.)) / 4.;
    let equilibrium = (absorbed / STEFAN_BOLTZMANN).powf(0.25);
    Balance {
        incident_w_m2: flux,
        absorbed_w_m2: absorbed,
        equilibrium_k: equilibrium,
        surface_k: equilibrium / (1. - 0.5 * emissivity.clamp(0., 1.)).powf(0.25),
    }
}

impl Simulation {
    /// Instantaneous unattenuated flux from each bound star at the body's
    /// physical position. Use the same luminosities as star telemetry.
    pub fn energy_balance(&self, id: u32, albedo: f64, emissivity: f64) -> Option<Balance> {
        let body = self.body_by_id(id)?;
        let flux = self
            .stars
            .iter()
            .map(|s| {
                let gas = if s.role == StarRole::OuterCompanion {
                    0.
                } else {
                    self.gas_fraction
                };
                SOLAR_FLUX * effective_luminosity(s.mass_solar, self.age_myr, gas)
                    / (body.pos - s.pos).length_squared().max(1e-12)
            })
            .sum();
        Some(balance(flux, albedo, emissivity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios::{ScenarioId, SimConfig};

    #[test]
    fn solar_constant_and_radiative_limits() {
        let earth = balance(SOLAR_FLUX, 0.30, 0.77);
        assert!((earth.absorbed_w_m2 - 238.175).abs() < 1e-6);
        assert!((earth.equilibrium_k - 255.).abs() < 1.);
        assert!((earth.surface_k - 288.).abs() < 1.);
        assert_eq!(balance(SOLAR_FLUX, 0.3, 0.).surface_k, earth.equilibrium_k);
        assert_eq!(balance(SOLAR_FLUX, 1., 1.).surface_k, 0.);
        assert!(balance(SOLAR_FLUX, 0.8, 0.77).surface_k < earth.surface_k);
        assert!(
            (balance(0.25 * SOLAR_FLUX, 0.3, 1.).surface_k / earth.equilibrium_k
                - 0.5_f64.powf(0.25))
            .abs()
                < 1e-10
        );
    }

    #[test]
    fn companions_contribute_at_their_own_distances() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::WideBinary));
        let id = sim.bodies[0].id;
        let flux = |s: &Simulation| s.energy_balance(id, 0., 0.).unwrap().incident_w_m2;
        let both = flux(&sim);
        let companion = sim.stars.pop().unwrap();
        let contribution = SOLAR_FLUX * effective_luminosity(companion.mass_solar, sim.age_myr, 0.)
            / (sim.bodies[0].pos - companion.pos).length_squared();
        assert!(both > flux(&sim));
        assert!((both - flux(&sim) - contribution).abs() < 1e-6);
    }
}
