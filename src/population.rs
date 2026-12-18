//! Chosen priors for synthetic single-star systems. Presets use their own inputs.
use crate::scenarios::{ScenarioId, SimConfig};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::f64::consts::PI;

/// Reference draw used in the paired population and migration experiments.
pub const DISCOVERY_SCALE: f64 = 0.85;

/// Browser population. Only the FGK group enters the disk and torque fit.
/// Rescale the bounded draw so the paired controls use exactly the same input.
pub fn discovery_draw(seed: u64) -> SimConfig {
    let mut cfg = discovery_system(seed, DISCOVERY_SCALE);
    if cfg.star_mass_solar >= 0.60 {
        cfg.disk_mass_mmsn = (cfg.disk_mass_mmsn * 0.45 / DISCOVERY_SCALE).max(0.30);
        cfg.migration_strength = 0.5;
    }
    cfg
}

/// Box-Muller standard normal draw from StdRng.
fn rand_normal(rng: &mut StdRng) -> f64 {
    let u1 = rng.random::<f64>().clamp(1e-12, 1.0 - 1e-12);
    let u2 = rng.random::<f64>();
    (-2.0 * libm::log(u1)).sqrt() * libm::cos(2.0 * PI * u2)
}

pub fn sample_system(rng: &mut StdRng, is_mdwarf: bool, seed: u64, scale: f64) -> SimConfig {
    let star_mass = if is_mdwarf {
        (0.20 + 0.35 * rng.random::<f64>()).clamp(0.20, 0.55)
    } else {
        (1.0 + 0.16 * rand_normal(rng)).clamp(0.70, 1.35)
    };
    let feh = (0.22 * rand_normal(rng)).clamp(-0.60, 0.48);
    let metallicity = libm::pow(10.0_f64, feh).clamp(0.25, 3.0);
    let disk_mmsn = (libm::pow(10.0_f64, 0.26 * rand_normal(rng))).clamp(0.35, 3.0);
    // Mamajek (2009) / Ribas et al. (2015): median disk lifetime ~3.2 Myr, range 1.5-8.5 Myr
    let disk_lifetime = (3.2 * libm::exp(0.42 * rand_normal(rng))).clamp(1.5, 8.5);
    let alpha_visc = libm::pow(10.0_f64, -3.65 + 0.65 * rng.random::<f64>());
    SimConfig {
        scenario: ScenarioId::SolarAnalog,
        star_mass_solar: star_mass,
        disk_mass_mmsn: (scale * disk_mmsn).clamp(0.30, 3.),
        metallicity,
        disk_lifetime_myr: disk_lifetime,
        migration_strength: 1.0,
        alpha_visc,
        seed,
        ..SimConfig::default()
    }
}

/// Keep the parameter stream independent of the disk-seeding stream.
/// Blocks of three consecutive seeds give two FGK draws and one M dwarf.
pub fn discovery_system(seed: u64, scale: f64) -> SimConfig {
    let mut rng = StdRng::seed_from_u64(seed ^ 0x297b_6ae8_dba6_d191);
    SimConfig {
        scenario: ScenarioId::Discovery,
        ..sample_system(&mut rng, seed % 3 == 2, seed, scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_draw_changes_only_the_two_fitted_fgk_inputs() {
        for seed in 0..120 {
            let mut reference = discovery_system(seed, DISCOVERY_SCALE);
            if seed % 3 != 2 {
                reference.disk_mass_mmsn = (reference.disk_mass_mmsn * 0.45 / 0.85).max(0.30);
                reference.migration_strength = 0.5;
            }
            assert_eq!(
                serde_json::to_string(&reference).unwrap(),
                serde_json::to_string(&discovery_draw(seed)).unwrap()
            );
        }
    }

    #[test]
    fn discovery_labels_do_not_change_the_integrated_system() {
        use crate::physics::Simulation;
        let cfg = discovery_system(60_000_000, DISCOVERY_SCALE);
        assert_eq!(cfg.scenario, ScenarioId::Discovery);
        let mut disk = Simulation::new(cfg.clone());
        let mut preset = Simulation::new(SimConfig {
            scenario: ScenarioId::SolarAnalog,
            ..cfg
        });
        for _ in 0..120 {
            disk.step(0.05, 2.);
            preset.step(0.05, 2.);
        }
        assert_eq!(disk.bodies.len(), preset.bodies.len());
        for (a, b) in disk.bodies.iter().zip(&preset.bodies) {
            assert_eq!(a.pos, b.pos);
            assert_eq!(a.total_mass_me(), b.total_mass_me());
        }
    }

    #[test]
    fn paired_draws_change_only_the_disk_normalisation() {
        for seed in 0..120 {
            let mut full = discovery_system(seed, 1.);
            let half = discovery_system(seed, 0.5);
            assert_eq!(full.star_mass_solar < 0.6, seed % 3 == 2);
            full.disk_mass_mmsn = (full.disk_mass_mmsn / 2.).max(0.3);
            assert_eq!(
                serde_json::to_string(&full).unwrap(),
                serde_json::to_string(&half).unwrap()
            );
        }
    }
}
