//! Circular prograde test moons with prescribed host spin. The primary
//! integration includes the system mass in the parent, never a second time.
use crate::physics::{Body, Moon, MoonComposition, MoonOrigin, Simulation};
use crate::units::{EARTH_MASS_IN_SOLAR, EARTH_RADIUS_IN_AU, hill_radius_au};
use std::f64::consts::TAU;

const DAYS_PER_YEAR: f64 = 365.25;
const DISPLAY_SLOWDOWN: f64 = 1000.;

pub(crate) fn period_days(a_au: f64, host_me: f64) -> f64 {
    DAYS_PER_YEAR * (a_au.powi(3) / (host_me * EARTH_MASS_IN_SOLAR)).sqrt()
}

/// Integrate da/dt = 3 (k2/Q) (m/M) (R/a)^5 a n sign(spin - n)
/// exactly for fixed mass, radius and spin. a^(13/2) is linear in time.
/// A non-positive endpoint means the orbit crossed the destruction boundary.
fn migrate(a_rp: f64, period_d: f64, mass_ratio: f64, giant: bool, dt_days: f64) -> f64 {
    let (spin_hours, dissipation) = if giant { (10., 1e-5) } else { (24., 0.003) };
    let difference = 24. * period_d - spin_hours;
    if difference.abs() < 1e-10 {
        return a_rp;
    }
    let fraction = 3. * dissipation * mass_ratio * TAU * dt_days / (period_d * a_rp.powi(5))
        * difference.signum();
    a_rp * libm::pow((1. + 6.5 * fraction).max(0.), 1. / 6.5)
}

impl Moon {
    fn density(&self) -> f64 {
        match self.composition {
            MoonComposition::Rocky | MoonComposition::Volcanic => 3.3,
            MoonComposition::Icy | MoonComposition::HazyTitan => 1.8,
        }
    }

    pub fn display_phase(&self, extra_orbit_yr: f64) -> f32 {
        if self.period_days <= 0. {
            return self.seed * std::f32::consts::TAU;
        }
        (self.phase + TAU * extra_orbit_yr * DAYS_PER_YEAR / (self.period_days * DISPLAY_SLOWDOWN))
            as f32
    }
}

impl Body {
    pub(crate) fn evolve_moons(&mut self, star_mass: f64, gas: f64, dt_myr: f64, orbit_yr: f64) {
        if self.moons.is_empty() {
            return;
        }
        let mass = self.total_mass_me();
        let radius = self.physical_radius_earth();
        let r_au = radius * EARTH_RADIUS_IN_AU;
        let density = 5.514 * mass / radius.powi(3);
        let giant = self.gas_me / mass >= 0.05;
        let peri = self.semi_major_axis_au * (1. - self.eccentricity).max(0.);
        let limit = 0.48 * hill_radius_au(peri, mass, star_mass) / r_au;
        self.moons.retain_mut(|moon| {
            let satellite_density = moon.density();
            let contact = 1. + moon.radius_re / radius;
            let roche = (2.44 * libm::cbrt(density / satellite_density)).max(contact);
            // During gas supply, regular satellite locations are prescribed
            // in planet radii. Once free, keep a in AU as the planet contracts.
            let embedded = gas > 0.005 && moon.origin == MoonOrigin::CircumplanetaryDisk;
            let mut a = moon.free_orbit_au.map_or(moon.orbit_rp, |au| au / r_au);
            if a <= roche || a > limit {
                return false;
            }
            if !embedded {
                let ratio = moon.radius_re.powi(3) * satellite_density / (5.514 * mass);
                a = migrate(
                    a,
                    period_days(a * r_au, mass),
                    ratio,
                    giant,
                    dt_myr * 1e6 * DAYS_PER_YEAR,
                );
                if a <= roche || a > limit {
                    return false;
                }
                moon.free_orbit_au = Some(a * r_au);
            }
            moon.orbit_rp = a;
            moon.period_days = period_days(a * r_au, mass);
            moon.phase = (moon.phase
                + TAU * orbit_yr * DAYS_PER_YEAR / (moon.period_days * DISPLAY_SLOWDOWN))
                .rem_euclid(TAU);
            true
        });
        Simulation::sort_and_label_moons(&mut self.moons);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios::SimConfig;

    #[test]
    fn kepler_and_constant_q_limits() {
        // Lunar and Io-like periods, neglecting moon mass.
        assert!((period_days(60.3 * EARTH_RADIUS_IN_AU, 1.) - 27.45).abs() < 0.15);
        assert!((period_days(66.2 * EARTH_RADIUS_IN_AU, 317.8) - 1.77).abs() < 0.02);
        let days = 1e5 * DAYS_PER_YEAR;
        let outward = migrate(60.3, 27.45, 0.0123, false, days);
        assert!(outward > 60.3);
        let half = migrate(60.3, 27.45, 0.0123, false, days / 2.);
        let twice = migrate(
            half,
            27.45 * (half / 60.3).powf(1.5),
            0.0123,
            false,
            days / 2.,
        );
        assert!((twice - outward).abs() < 1e-10);
        assert!(migrate(4., 0.5, 1e-5, false, days) < 4.);
        assert_eq!(migrate(4., 1., 1e-5, false, days), 4.);
    }

    #[test]
    fn orbits_are_bounded_between_roche_and_hill_limits() {
        let mut sim = Simulation::new(SimConfig::default());
        let b = &mut sim.bodies[0];
        b.iron_me = 0.32;
        b.silicate_me = 0.68;
        b.gas_me = 0.;
        b.water_me = 0.;
        b.eccentricity = 0.;
        b.semi_major_axis_au = 1.;
        for orbit_rp in [1.9, 30., 150.] {
            b.moons.push(Moon {
                name_suffix: "III".into(),
                radius_re: 0.2,
                orbit_rp,
                seed: 0.,
                origin: MoonOrigin::ImpactForged,
                composition: MoonComposition::Rocky,
                phase: 0.,
                period_days: 0.,
                free_orbit_au: None,
            });
        }
        b.evolve_moons(1., 0., 0.01, 0.14);
        assert_eq!(b.moons.len(), 1);
        assert_eq!(b.moons[0].name_suffix, "I");
        assert!(b.moons[0].orbit_rp > 30.);
        assert!(b.moons[0].phase > 0.);
        assert!(b.moons[0].period_days > 0.);
    }
}
