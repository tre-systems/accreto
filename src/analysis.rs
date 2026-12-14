//! Read-only inventory in the orbital frame used by the inspector.
use crate::physics::Simulation;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Solids {
    /// (cell centre in AU, pebble mass in Earth masses).
    pub disk: Vec<(f64, f64)>,
    /// (semi-major axis in AU, non-envelope mass in Earth masses).
    pub small: Vec<(f64, f64)>,
    pub hz_pebbles_me: f64,
    pub hz_small_me: f64,
}

impl Simulation {
    pub fn solids(&self) -> Solids {
        let d = &self.disk;
        let disk =
            d.r.iter()
                .enumerate()
                .map(|(i, &r)| (r, d.area[i] * d.sigma_p[i]))
                .collect::<Vec<_>>();
        let small = self
            .bodies
            .iter()
            .filter(|b| b.alive && !b.is_rogue && b.resolved_orbit && b.total_mass_me() < 0.12)
            .map(|b| (b.semi_major_axis_au, b.solid_mass_me()))
            .collect::<Vec<_>>();
        // Integrate fractional edge cells assuming uniform surface density within each annulus.
        let edge = d.d_ln_r.exp();
        let hz_pebbles_me = disk
            .iter()
            .map(|&(r, m)| {
                let low = r * r / edge;
                let high = r * r * edge;
                let overlap = high.min(self.hz_outer.powi(2)) - low.max(self.hz_inner.powi(2));
                m * overlap.max(0.) / (high - low)
            })
            .sum();
        let hz_small_me = small
            .iter()
            .filter(|(a, _)| (self.hz_inner..=self.hz_outer).contains(a))
            .map(|(_, m)| m)
            .sum();
        Solids {
            disk,
            small,
            hz_pebbles_me,
            hz_small_me,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_distinguishes_axis_from_excursion_and_excludes_giants() {
        let mut sim = Simulation::new(Default::default());
        let b = &mut sim.bodies[0];
        b.iron_me = 0.3;
        b.silicate_me = 0.7;
        b.water_me = 0.;
        b.gas_me = 0.;
        b.temperature_k = 300.;
        b.semi_major_axis_au = 1.;
        b.eccentricity = 0.25;
        b.resolved_orbit = true;
        assert_eq!(b.hz_membership(0.75, 1.25), (true, true));
        assert_eq!(b.hz_membership(0.8, 1.25), (true, false));
        assert_eq!(b.hz_membership(0.75, 1.2), (true, false));
        assert_eq!(b.hz_membership(1.01, 1.5), (false, false));
        b.gas_me = 50.;
        assert_eq!(b.hz_membership(0.75, 1.25), (false, false));
        b.gas_me = 0.;
        b.resolved_orbit = false;
        assert_eq!(b.hz_membership(0.75, 1.25), (false, false));
    }

    #[test]
    fn stock_partitions_a_grid_cell_and_excludes_planets_and_envelopes() {
        let mut sim = Simulation::new(Default::default());
        sim.disk.sigma_p.fill(0.);
        let r = sim.disk.r[55];
        sim.disk.sigma_p[55] = 1. / sim.disk.area[55];
        sim.hz_inner = r;
        sim.hz_outer = r * sim.disk.d_ln_r.exp();
        sim.bodies.truncate(2);
        for (b, rock) in sim.bodies.iter_mut().zip([0.01, 1.]) {
            b.semi_major_axis_au = r;
            b.resolved_orbit = true;
            b.iron_me = rock;
            b.silicate_me = 0.;
            b.water_me = 0.;
            b.gas_me = 0.001;
        }
        let s = sim.solids();
        assert_eq!(s.hz_small_me, 0.01);
        assert!((s.hz_pebbles_me - 1. / (1. + (-sim.disk.d_ln_r).exp())).abs() < 1e-12);
        sim.hz_inner = 0.;
        sim.hz_outer = 1000.;
        assert!((sim.solids().hz_pebbles_me - 1.).abs() < 1e-12);
    }
}
