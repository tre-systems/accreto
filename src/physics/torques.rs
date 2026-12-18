//! Experimental gradient-dependent Type I torques. The local power-law
//! approximation is for embedded low-mass planets on nearly circular orbits.

use super::{DiskGrid, FormationModel, GRID_BINS, PI};

// Sensitivity test for a receding torque boundary (Liu et al. 2017).
// Use the global remaining gas fraction as a proxy for the accretion rate.
// The gas grid itself retains its original inner edge.
pub(super) fn torque_edge(inner: f64, gas: f64) -> f64 {
    inner * libm::pow(gas.clamp(0.1, 1.), -2. / 7.)
}

// Inertial slowdown of the gap-opening contribution only. Use the
// unperturbed column in Earth masses/AU², not the depleted gap floor.
pub(super) fn inertia_factor(mass: f64, sigma: f64, r: f64) -> f64 {
    let local = 4. * PI * r * r * sigma;
    local / (local + mass)
}

const GAMMA: f64 = 1.4;

#[derive(Clone, Copy)]
pub(super) enum Regime {
    Saturated,
    Diffusive,
}

impl Regime {
    pub(super) fn for_model(profile: FormationModel) -> Option<Self> {
        match profile {
            FormationModel::Gradient => Some(Self::Saturated),
            FormationModel::Trapped
            | FormationModel::Balanced
            | FormationModel::Receding
            | FormationModel::ModerateDrift => Some(Self::Diffusive),
            _ => None,
        }
    }

    /// Signed torque, normalized by Γ₀. Positive means outward.
    /// Paardekooper, Baruteau & Kley (2011), eqs. 3–7, 19, 23, 30–31 and 48–53.
    fn torque(self, slope: f64, beta: f64, q: f64, h: f64, viscosity: f64) -> f64 {
        let wave = -2.5 - 1.7 * beta + 0.1 * slope;
        if matches!(self, Self::Saturated) {
            return wave / GAMMA;
        }
        // b/H = 0.4, fixed adiabatic index and unit Prandtl number (χ = ν).
        let width = 1.1 / GAMMA.sqrt().sqrt() * (q / h).sqrt();
        let chi2 = width.powi(3) / (2.0 * PI * viscosity * h * h);
        let nu2 = (4.0 / 9.0) * chi2;
        let (f, g, k) = diffusion(nu2);
        let (ft, gt, kt) = diffusion(chi2);
        let baro = (1.5 - slope) * (1.1 * f * g + 0.7 * (1.0 - k));
        let entropy = (beta - (GAMMA - 1.0) * slope)
            * (7.9 / GAMMA * f * ft * (g * gt).sqrt()
                + (2.2 - 1.4 / GAMMA) * ((1.0 - k) * (1.0 - kt)).sqrt());
        (wave + baro + entropy) / GAMMA
    }

    /// Coefficient for −d ln a/dt. The factor −2 converts the torque on
    /// circular angular momentum into a fractional inward drift rate.
    pub(super) fn coefficient(
        self,
        disk: &DiskGrid,
        radius: f64,
        q: f64,
        h: f64,
        viscosity: f64,
    ) -> f64 {
        let (slope, beta) = gradients(disk, radius);
        -2.0 * self.torque(slope, beta, q, h, viscosity)
    }
}

fn diffusion(p2: f64) -> (f64, f64, f64) {
    let cut = |x: f64| {
        if x < 1.0 {
            (16.0 / 25.0) * (x * x.sqrt()).sqrt()
        } else {
            1.0 - (9.0 / 25.0) * libm::pow(x, -4.0 / 3.0)
        }
    };
    let u = p2 * (45.0 * PI);
    (1.0 / (1.0 + p2 / 1.69), cut(u / 8.0), cut(u / 28.0))
}

// Take a four-cell secant in log radius, using the background density.
// The gap filter is applied separately. Restrict steep edges to keep this
// local power-law approximation bounded near a clearing front.
fn gradients(disk: &DiskGrid, radius: f64) -> (f64, f64) {
    let center = disk.bin_index_f(radius);
    let lo = (center - 2.0).max(0.0);
    let hi = (center + 2.0).min((GRID_BINS - 1) as f64);
    let sample = |a: &[f64; GRID_BINS], u: f64| {
        let i = (u as usize).min(GRID_BINS - 2);
        a[i] + (a[i + 1] - a[i]) * (u - i as f64)
    };
    let slope = |a: &[f64; GRID_BINS]| {
        let ratio = sample(a, lo).max(1e-7) / sample(a, hi).max(1e-7);
        libm::log(ratio) / ((hi - lo) * disk.d_ln_r)
    };
    (
        slope(&disk.sigma_g).clamp(-2.0, 3.0),
        slope(&disk.temp_k).clamp(-0.5, 1.5),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn moving_edge_starts_at_the_grid_and_saturates() {
        assert_eq!(super::torque_edge(0.05, 1.), 0.05);
        assert!(super::torque_edge(0.05, 0.5) > 0.05);
        let last = super::torque_edge(0.05, 0.);
        assert!(last < 0.1 && last > 0.09);
        assert_eq!(last, super::torque_edge(0.05, 0.1));
    }

    use super::*;
    use crate::physics::Simulation;
    use crate::scenarios::{ScenarioId, SimConfig};
    use glam::DVec3;

    #[test]
    fn planet_inertia_slows_drift_most_in_a_depleted_disk() {
        let sigma = 100. / (4. * PI * 25.);
        assert_eq!(inertia_factor(100., 0., 5.), 0.);
        assert!((inertia_factor(100., sigma, 5.) - 0.5).abs() < 1e-14);
        assert!(inertia_factor(300., sigma, 5.) < 0.5);
        assert!(inertia_factor(100., sigma * 1e6, 5.) > 0.99999);
    }

    #[test]
    fn gradient_sampling_recovers_power_laws_and_excludes_gap_filter() {
        let mut disk = DiskGrid::new(1., 1., 1., 4e-4);
        disk.sigma_g = disk.r.map(|r| 20. * r.powf(-0.75));
        disk.temp_k = disk.r.map(|r| 280. * r.powf(-0.55));
        disk.sigma_g_eff.fill(0.);
        disk.gap.fill(0.03);
        for r in [disk.r_in, 0.67, 2.11, disk.r_out] {
            let (slope, beta) = gradients(&disk, r);
            assert!((slope - 0.75).abs() < 1e-12);
            assert!((beta - 0.55).abs() < 1e-12);
        }
        disk.sigma_g[..50].fill(0.);
        let (slope, _) = gradients(&disk, disk.r[50]);
        assert_eq!(slope, -2.);
    }

    #[test]
    fn diffusion_allows_a_sign_change_and_recovers_the_saturated_limit() {
        // Disk parameters of Paardekooper et al. (2011), Fig. 5. These are
        // independent evaluations of the equations, not measured data points.
        let torque = |r: Regime, alpha| r.torque(0.5, 1., 1.26e-5, 0.05, alpha);
        let wave = torque(Regime::Saturated, 4e-4);
        assert!((wave + 4.15 / 1.4).abs() < 1e-12);
        assert!((torque(Regime::Diffusive, 1e-16) - wave).abs() < 1e-10);
        assert!((torque(Regime::Diffusive, 4e-4) + 0.20464649791244).abs() < 1e-12);
        assert!((torque(Regime::Diffusive, 1e-3) - 0.57850847987837).abs() < 1e-12);
        for x in [8., 28.] {
            let p2 = x / (45. * PI);
            let (_, g, k) = diffusion(p2 * (1. - 1e-10));
            let (_, g2, k2) = diffusion(p2 * (1. + 1e-10));
            assert!((g - g2).abs() < 1e-9 && (k - k2).abs() < 1e-9);
        }
    }

    #[test]
    fn migration_impulse_respects_disk_direction_and_disables_spacing_brake() {
        // A synthetic power law isolates torque from gravity and growth.
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);
        sim.disk.sigma_g = sim.disk.r.map(|r| 20. * r.powf(-0.5));
        sim.disk.temp_k = sim.disk.r.map(|r| 280. / r);
        sim.disk.gap.fill(1.);
        sim.disk.h_over_r.fill(0.033);
        // Ratio 1.32 lies inside the empirical brake region.
        for (b, r) in sim.bodies.iter_mut().zip([0.25, 0.30]) {
            b.pos = DVec3::X * r;
            b.vel = -DVec3::Z / r.sqrt();
            b.eccentricity = 0.;
            b.iron_me = 0.;
            b.silicate_me = 1.;
            b.gas_me = 0.;
            b.water_me = 0.;
        }
        let drift = |profile, strength| {
            let mut trial = sim.clone();
            trial.config.profile = profile;
            trial.config.migration_strength = strength;
            let before = trial.bodies[1].vel;
            trial.apply_emergent_disk_torques(0.002, 1e-5, true);
            (trial.bodies[1].vel - before).z
        };
        assert!(drift(FormationModel::Standard, 1.).abs() < 1e-14);
        assert!(drift(FormationModel::Gradient, 1.) > 0.);
        assert!(drift(FormationModel::Trapped, 1.) < 0.);
        assert_eq!(
            drift(FormationModel::Trapped, 1.),
            drift(FormationModel::Balanced, 1.)
        );
        assert!(drift(FormationModel::Trapped, 0.).abs() < 1e-14);
    }
}
