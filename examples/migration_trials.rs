//! Paired late outcomes for the six published Hot Jupiter test seeds.
use accreto::physics::{BodyKind, experiments::Trial};
use accreto::scenarios::{ScenarioId, SimConfig};

fn main() {
    use Trial::*;
    let control = std::env::args().any(|a| a == "--control");
    println!(
        "trial,seed,age_myr,orbit_years,giant_mergers,giants,inner_giant_au,hz_axis,hz_full,hz_reservoir_me"
    );
    std::thread::scope(|scope| {
        for k in 0..6 {
            scope.spawn(move || {
                let mut cfg = SimConfig::for_scenario(ScenarioId::HotJupiter);
                cfg.seed += 7919 * k;
                for trial in [
                    Reference,
                    HalfStep,
                    QuarterMigration,
                    PhysicalContact,
                    HalfDamping,
                    WiderTrap,
                    TwiceOrbitalTime,
                ] {
                    let mut sim = trial.start(cfg.clone());
                    if control {
                        sim.enable_tangential_control();
                    }
                    while sim.age_myr < 40. - 1e-10 {
                        sim.step_until(0.05, 4., 40.);
                    }
                    assert!(
                        sim.max_sampled_residual_me() < 1e-6
                            && sim.measure_budget().residual_me.abs() < 1e-6
                    );
                    let t = sim.snapshot();
                    let giants: Vec<_> = t
                        .chart_bodies
                        .iter()
                        .filter(|b| b.kind == BodyKind::GasGiant)
                        .collect();
                    let axis = t
                        .chart_bodies
                        .iter()
                        .filter(|b| b.in_habitable_zone)
                        .count();
                    let full = t.chart_bodies.iter().filter(|b| b.orbit_within_hz).count();
                    let s = sim.solids();
                    println!(
                        "{trial:?},{},{:.5},{:.3},{},{},{},{axis},{full},{:.7}",
                        cfg.seed,
                        sim.age_myr,
                        sim.orbital_years,
                        sim.giant_mergers,
                        giants.len(),
                        giants
                            .first()
                            .map(|b| format!("{:.6}", b.semi_major_axis_au))
                            .unwrap_or_default(),
                        s.hz_small_me + s.hz_pebbles_me
                    );
                }
            });
        }
    });
}
