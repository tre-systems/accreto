//! Matched physical-contact Verlet controls. No forced giant trajectories.
use accreto::physics::{BodyKind, Simulation};
use accreto::scenarios::{ScenarioId, SimConfig};
use std::sync::atomic::{AtomicUsize, Ordering};

fn record(sim: &Simulation, trial: &str, target: f64) {
    let residual = sim
        .max_sampled_residual_me()
        .max(sim.measure_budget().residual_me.abs());
    assert!(residual < 1e-6 && (sim.age_myr - target).abs() < 0.001);
    let mut giants = 0;
    let mut inner = f64::INFINITY;
    let mut exterior = 0.;
    let mut hz = 0;
    for b in &sim.bodies {
        assert!(b.pos.is_finite() && b.vel.is_finite() && b.total_mass_me() > 0.);
        if b.is_counted_planet() && b.classify() == BodyKind::GasGiant {
            giants += 1;
            inner = inner.min(b.semi_major_axis_au);
        } else if b.has_resolved_orbit() && b.semi_major_axis_au >= 0.1 {
            exterior += b.solid_mass_me();
        }
        hz += usize::from(b.hz_membership(sim.hz_inner, sim.hz_outer).1);
    }
    let axis = if inner.is_finite() {
        format!("{inner:.7}")
    } else {
        String::new()
    };
    println!(
        "{},{},{trial},{target},{:.7},{:.5},{:.5},{:.7},{},{},{},{},{},{giants},{axis},{exterior:.7},{hz},{residual:.6e}",
        sim.config.scenario.as_str(),
        sim.config.seed,
        sim.age_myr,
        sim.orbital_years,
        sim.post_gas_years().unwrap_or_default(),
        sim.gas_fraction,
        sim.total_impacts,
        sim.post_gas_impacts(),
        sim.giant_mergers,
        sim.accreted_by_star_count,
        sim.ejected_count
    );
}

fn run(k: usize, trial: &str) {
    let mut cfg = SimConfig::for_scenario(ScenarioId::HotJupiter);
    cfg.seed += k as u64 * 7919;
    let mut sim = Simulation::with_steps(cfg, 0, u8::from(trial == "half-step"));
    sim.use_verlet_control();
    if trial == "expanded" {
        sim.use_enlarged_radii();
    }
    if trial == "short" {
        sim.use_short_clock();
    }
    // Compare complete ticks with freshly measured elements. Continue the
    // physical-contact control beyond the paired epoch for every seed.
    for target in [10_f64, 40., 100.] {
        if target == 100. && trial != "physical" {
            break;
        }
        let end = (target / 0.00185).round() * 0.00185;
        while sim.age_myr < end - 1e-8 {
            sim.step_until(0.05, 4., end - 1e-8);
        }
        assert!(
            (sim.age_myr - end).abs() < 1e-7,
            "seed {} {trial} {} vs {end}",
            sim.config.seed,
            sim.age_myr
        );
        record(&sim, trial, target);
    }
}

fn main() {
    let seeds: usize = std::env::args()
        .nth(1)
        .map(|n| n.parse().unwrap())
        .unwrap_or(6);
    println!(
        "scenario,seed,trial,target_myr,age_myr,orbital_yr,post_gas_yr,gas_fraction,impacts,post_gas_impacts,giant_mergers,starfalls,ejections,giants,inner_giant_au,exterior_solids_me,full_hz,max_residual_me"
    );
    let trials = ["physical", "half-step", "expanded", "short"];
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().unwrap().get().min(8) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= trials.len() * seeds {
                        break;
                    }
                    run(i % seeds, trials[i / seeds]);
                }
            });
        }
    });
}
