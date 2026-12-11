//! Paired timestep refinement at identical formation ages. Run in release mode.
use accreto::physics::{MYR_PER_SEC, Simulation};
use accreto::scenarios::{ScenarioId, SimConfig};

fn main() {
    for preset in [
        ScenarioId::SolarAnalog,
        ScenarioId::CompactSuperEarths,
        ScenarioId::GrandTack,
    ] {
        let cfg = SimConfig::for_scenario(preset);
        for level in 0..=2 {
            let mut sim = Simulation::with_refinement(cfg.clone(), level);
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
            println!(
                "{preset:?} dt={:.1} yr | bodies={:.2} Me | gas={:.3}% | planets={} giants={} impacts={} | ΔE/|E0|={:+.4e} |ΔL|/|L0|={:.4e} | max mass residual={:.3e} Me",
                1850. / (1 << level) as f64,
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
    }
}
