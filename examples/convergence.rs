//! Paired timestep refinement at identical formation ages. Run in release mode.
use accreto::physics::Simulation;
use accreto::scenarios::{ScenarioId, SimConfig};

fn measure(preset: ScenarioId, i: u64, disk: u8, orbit: u8) -> ([f64; 3], String) {
    let mut cfg = SimConfig::for_scenario(preset);
    cfg.seed += i * 7919;
    let seed = cfg.seed;
    let mut sim = Simulation::with_steps(cfg, disk, orbit);
    if std::env::args().any(|a| a == "--control") {
        sim.use_migration_reference();
        sim.enable_tangential_control();
    }
    // 9.25 Myr is exactly 5,000 default disk ticks. Compare integrated
    // states, excluding fractional time reserved for display interpolation.
    while sim.age_myr < 9.25 - 1e-8 {
        sim.step_until(0.05, 1., 9.25 - 1e-9);
    }
    let snap = sim.snapshot();
    assert!(
        (snap.age_myr - 9.25).abs() < 1e-7,
        "incorrect comparison age {}",
        snap.age_myr
    );
    let budget = sim.measure_budget();
    let values = [
        budget.bodies_me,
        snap.planet_count as f64,
        snap.total_impacts as f64,
    ];
    let line = format!(
        "{preset:?} seed={} orbit=2^-{orbit} initial disk step={:.1} yr | bodies={:.2} Me | gas={:.3}% | planets={} giants={} impacts={} | ΔE/|E0|={:+.4e} |ΔL|/|L0|={:.4e} | max mass residual={:.3e} Me",
        seed,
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
    (values, line)
}

fn main() {
    let ensemble = std::env::args().any(|arg| arg == "--ensemble");
    let compact = std::env::args().any(|arg| arg == "--compact");
    // Additional seeds exclude the six used to develop the model.
    let seeds = if compact {
        6..30
    } else if ensemble {
        0..6
    } else {
        0..1
    };
    let samples = seeds.clone().count();
    for preset in [
        ScenarioId::SolarAnalog,
        ScenarioId::CompactSuperEarths,
        ScenarioId::GrandTack,
    ] {
        if compact && preset != ScenarioId::CompactSuperEarths {
            continue;
        }
        let mut baseline = Vec::new();
        let levels: &[(u8, u8)] = if compact {
            &[(0, 0), (2, 2)]
        } else if ensemble {
            &[(0, 0), (1, 1), (2, 2), (1, 0), (0, 1)]
        } else {
            &[(0, 0), (1, 1), (2, 2)]
        };
        for &(disk, orbit) in levels {
            // Collect in seed order so paired comparisons and output are deterministic.
            let handles: Vec<_> = seeds
                .clone()
                .map(|i| std::thread::spawn(move || measure(preset, i, disk, orbit)))
                .collect();
            let mut systems = Vec::new();
            for handle in handles {
                let (values, line) = handle.join().unwrap();
                println!("{line}");
                systems.push(values);
            }
            if samples > 1 {
                let stats = |systems: &[[f64; 3]], k: usize| {
                    let n = systems.len() as f64;
                    let avg = systems.iter().map(|x| x[k]).sum::<f64>() / n;
                    let se = (systems.iter().map(|x| (x[k] - avg).powi(2)).sum::<f64>()
                        / (n * (n - 1.)))
                        .sqrt();
                    format!("{avg:.2} ± {se:.2}")
                };
                println!(
                    "{preset:?} N={samples} levels disk={disk} orbit={orbit} | bodies={} Me | planets={} | impacts={} (one SE)",
                    stats(&systems, 0),
                    stats(&systems, 1),
                    stats(&systems, 2)
                );
                if baseline.is_empty() {
                    baseline = systems;
                } else {
                    let delta: Vec<_> = systems
                        .iter()
                        .zip(&baseline)
                        .map(|(s, b)| std::array::from_fn(|k| s[k] - b[k]))
                        .collect();
                    println!(
                        "  paired change from default | bodies={} Me | planets={} | impacts={} (one SE)",
                        stats(&delta, 0),
                        stats(&delta, 1),
                        stats(&delta, 2)
                    );
                    let abs =
                        |k: usize| delta.iter().map(|d| d[k].abs()).sum::<f64>() / samples as f64;
                    println!(
                        "  mean absolute change | bodies={:.2} Me | planets={:.2} | impacts={:.2}",
                        abs(0),
                        abs(1),
                        abs(2)
                    );
                }
            }
        }
    }
}
