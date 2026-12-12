//! Paired timestep refinement at identical formation ages. Run in release mode.
use accreto::physics::{MYR_PER_SEC, Simulation};
use accreto::scenarios::{ScenarioId, SimConfig};

fn main() {
    let ensemble = std::env::args().any(|arg| arg == "--ensemble");
    let samples = if ensemble { 6 } else { 1 };
    for preset in [
        ScenarioId::SolarAnalog,
        ScenarioId::CompactSuperEarths,
        ScenarioId::GrandTack,
    ] {
        let mut cfg = SimConfig::for_scenario(preset);
        let mut levels = vec![(0, 0), (1, 1), (2, 2)];
        if ensemble {
            levels.extend([(1, 0), (0, 1)]);
        }
        for (disk, orbit) in levels {
            let mut systems = Vec::new();
            for i in 0..samples {
                cfg.seed = SimConfig::for_scenario(preset).seed + i * 7919;
                let mut sim = Simulation::with_steps(cfg.clone(), disk, orbit);
                let mut remaining = 9.25;
                while remaining > 1e-9 {
                    let dt = (remaining / MYR_PER_SEC).min(0.05);
                    remaining -= sim.step(dt, 1.).1;
                }
                let snap = sim.snapshot();
                assert!(
                    (snap.age_myr - 9.25).abs() < 1e-7,
                    "incorrect comparison age {}",
                    snap.age_myr
                );
                let budget = sim.measure_budget();
                systems.push([
                    budget.bodies_me,
                    snap.planet_count as f64,
                    snap.total_impacts as f64,
                ]);
                println!(
                    "{preset:?} seed={} orbit=2^-{orbit} disk={:.1} yr | bodies={:.2} Me | gas={:.3}% | planets={} giants={} impacts={} | ΔE/|E0|={:+.4e} |ΔL|/|L0|={:.4e} | max mass residual={:.3e} Me",
                    cfg.seed,
                    1850. / (1 << disk) as f64,
                    budget.bodies_me,
                    100. * snap.gas_fraction,
                    snap.planet_count,
                    snap.gas_giant_count,
                    snap.total_impacts,
                    budget.energy_change.unwrap(),
                    budget.angular_change.unwrap(),
                    sim.max_sampled_residual_me()
                );
            }
            if ensemble {
                let stats = |k: usize| {
                    let n = systems.len() as f64;
                    let avg = systems.iter().map(|x| x[k]).sum::<f64>() / n;
                    let se = (systems.iter().map(|x| (x[k] - avg).powi(2)).sum::<f64>()
                        / (n * (n - 1.)))
                        .sqrt();
                    format!("{avg:.2} ± {se:.2}")
                };
                println!(
                    "{preset:?} N={samples} levels disk={disk} orbit={orbit} | bodies={} Me | planets={} | impacts={} (one SE)",
                    stats(0),
                    stats(1),
                    stats(2)
                );
            }
        }
    }
}
