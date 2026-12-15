//! Open-system mass ledger and sampled barycentric mechanics.
//! Neither diagnostic applies a correction to the integrated state.

use crate::physics::{Body, Simulation};
use glam::DVec3;
use serde::Serialize;

#[derive(Default, Debug, Clone, Copy, Serialize, bitcode::Encode, bitcode::Decode)]
pub struct Transfers {
    pub injected_me: f64,
    pub disk_transport_me: f64,
    pub tidal_me: f64,
    pub stellar_me: f64,
    pub ejected_me: f64,
    pub stripped_me: f64,
    pub evaporated_me: f64,
    pub replaced_me: f64,
}

#[derive(Default, Debug, Clone, Copy, Serialize, bitcode::Encode, bitcode::Decode)]
pub struct Budget {
    pub age_myr: f64,
    pub initial_me: f64,
    pub disk_me: f64,
    pub bodies_me: f64,
    pub transfers: Transfers,
    pub residual_me: f64,
    pub energy: f64,
    pub angular_momentum: [f64; 3],
    pub energy_change: Option<f64>,
    pub angular_change: Option<f64>,
}

#[derive(Default, Clone, bitcode::Encode, bitcode::Decode)]
pub(crate) struct Monitor {
    pub transfers: Transfers,
    pub latest: Budget,
    pub max_residual_me: f64,
    reference: Option<(f64, DVec3)>,
}

impl Simulation {
    /// Signed disk mass change covers winds, inner-boundary flow and numerical
    /// changes inside the disk solver. The residual independently tests transfers
    /// between the grid and the bodies, not the grid solver's internal balance.
    pub fn measure_budget(&self) -> Budget {
        let t = self.monitor.transfers;
        let initial = self.disk.initial_gas_mass_me + self.disk.initial_pebble_mass_me;
        let disk = self.disk.total_gas_mass_me + self.disk.total_pebble_mass_me;
        let bodies = self
            .bodies
            .iter()
            .filter(|b| b.alive)
            .map(Body::total_mass_me)
            .sum::<f64>();
        let sinks = t.disk_transport_me
            + t.tidal_me
            + t.stellar_me
            + t.ejected_me
            + t.stripped_me
            + t.evaporated_me
            + t.replaced_me;
        let (energy, angular) = self.total_energy_and_ang_mom();
        let (e0, l0) = self.monitor.reference.unwrap_or((energy, angular));
        Budget {
            age_myr: self.age_myr,
            initial_me: initial,
            disk_me: disk,
            bodies_me: bodies,
            transfers: t,
            residual_me: initial + t.injected_me - disk - bodies - sinks,
            energy,
            angular_momentum: angular.to_array(),
            energy_change: (e0.abs() > 1e-18).then(|| (energy - e0) / e0.abs()),
            angular_change: (l0.length() > 1e-18).then(|| (angular - l0).length() / l0.length()),
        }
    }

    /// Sample on the formation clock. Keep the quadratic potential sum off the render path.
    pub(crate) fn sample_budget(&mut self) {
        let budget = self.measure_budget();
        self.monitor
            .reference
            .get_or_insert((budget.energy, DVec3::from_array(budget.angular_momentum)));
        self.monitor.latest = budget;
        self.monitor.max_residual_me = self.monitor.max_residual_me.max(budget.residual_me.abs());
    }

    pub fn max_sampled_residual_me(&self) -> f64 {
        self.monitor.max_residual_me
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios::{ScenarioId, SimConfig};

    #[test]
    fn accounts_for_external_mass_and_detects_untracked_mass() {
        let mut sim = Simulation::new(SimConfig::default());
        let id = sim.inject_rogue_planet();
        let rogue = sim.body_by_id(id).unwrap().total_mass_me();
        assert_eq!(sim.measure_budget().transfers.injected_me, rogue);
        sim.trigger_star_flyby();
        for _ in 0..320 {
            sim.step(0.05, 1.8);
        }
        let b = sim.measure_budget();
        assert!(b.transfers.disk_transport_me > 0.);
        assert!(b.residual_me.abs() < 1e-7, "{b:?}");
        assert!(sim.max_sampled_residual_me() < 1e-7);
        sim.bodies[0].iron_me += 1.;
        assert!((sim.measure_budget().residual_me + 1.).abs() < 1e-7);
        sim.reset(SimConfig::for_scenario(ScenarioId::TrappistResonant));
        assert_eq!(sim.measure_budget().transfers.injected_me, 0.);
        assert_eq!(sim.measure_budget().energy_change, Some(0.));
    }
}
