//! Paired resolution tests from seeding and from a common dispersal state.
use accreto::physics::{BodyKind, Simulation};
use accreto::scenarios::{ScenarioId, SimConfig};
use std::sync::atomic::{AtomicUsize, Ordering};

fn census(sim: &Simulation, trial: &str, epoch: &str) {
    let residual = sim
        .max_sampled_residual_me()
        .max(sim.measure_budget().residual_me.abs());
    assert!(residual < 1e-6);
    let mut giants = Vec::new();
    for b in &sim.bodies {
        assert!(b.pos.is_finite() && b.vel.is_finite() && b.total_mass_me() > 0.);
        if b.is_counted_planet() && b.classify() == BodyKind::GasGiant {
            giants.push(b);
        }
    }
    giants.sort_by(|a, b| a.semi_major_axis_au.total_cmp(&b.semi_major_axis_au));
    let ids = giants
        .iter()
        .map(|b| b.id.to_string())
        .collect::<Vec<_>>()
        .join("|");
    let axes = giants
        .iter()
        .map(|b| format!("{:.8}", b.semi_major_axis_au))
        .collect::<Vec<_>>()
        .join("|");
    let ecc = giants
        .iter()
        .map(|b| format!("{:.8}", b.eccentricity))
        .collect::<Vec<_>>()
        .join("|");
    println!(
        "{},{trial},{epoch},{:.7},{:.5},{:.5},{},{},{},{},{},{},{ids},{axes},{ecc},{residual:.6e}",
        sim.config.seed,
        sim.age_myr,
        sim.orbital_years,
        sim.post_gas_years().unwrap_or_default(),
        sim.total_impacts,
        sim.post_gas_impacts(),
        sim.giant_mergers,
        sim.accreted_by_star_count,
        sim.ejected_count,
        giants.len()
    );
}

fn advance(sim: &mut Simulation, trial: &str, target: f64) {
    let end = (target / 0.00185).round() * 0.00185;
    while sim.age_myr < end - 1e-8 {
        sim.step_until(0.05, 4., end - 1e-8);
    }
    assert!((sim.age_myr - end).abs() < 1e-7);
    census(sim, trial, &target.to_string());
}

fn run(k: usize, trial: &str, early_only: bool) {
    let mut cfg = SimConfig::for_scenario(ScenarioId::HotJupiter);
    cfg.seed += k as u64 * 7919;
    let (disk, orbit) = match trial {
        "standard" => (0, 0),
        "half" => (0, 1),
        "quarter" => (0, 2),
        "disk-half" => (1, 0),
        _ => unreachable!(),
    };
    let mut sim = Simulation::with_steps(cfg, disk, orbit);
    advance(&mut sim, trial, 10.);
    if early_only || trial == "quarter" {
        return;
    }
    sim.run_to_cutoff();
    census(&sim, trial, "cutoff");
    if trial == "standard" {
        let mut fine = sim.refined_continuation();
        census(&fine, "late-half", "cutoff");
        advance(&mut sim, trial, 40.);
        advance(&mut fine, "late-half", 40.);
    } else {
        advance(&mut sim, trial, 40.);
    }
}

fn main() {
    let early = std::env::args().any(|arg| arg == "--early");
    let mut jobs = Vec::new();
    if early {
        // Change the disk cadence alone on the original six, then check
        // orbital refinement on twelve additional disks from the same preset.
        jobs.extend((0..6).map(|k| (k, "disk-half")));
        for k in 6..18 {
            jobs.extend([(k, "standard"), (k, "half")]);
        }
    } else {
        for trial in ["standard", "half", "quarter"] {
            jobs.extend((0..6).map(|k| (k, trial)));
        }
    }
    println!(
        "seed,trial,epoch,age_myr,orbital_yr,post_gas_yr,impacts,post_gas_impacts,giant_mergers,starfalls,ejections,giants,ids,axes_au,eccentricities,max_residual_me"
    );
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().unwrap().get().min(8) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(seed, trial)) = jobs.get(i) else {
                        break;
                    };
                    run(seed, trial, early);
                }
            });
        }
    });
}
