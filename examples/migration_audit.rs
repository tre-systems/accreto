//! Paired migration sensitivities. Redirect stdout to CSV. No survey selection model.
use accreto::{
    physics::{BodyKind, Simulation},
    population::{DISCOVERY_SCALE, discovery_system},
};
use std::sync::atomic::{AtomicUsize, Ordering};

fn measure(i: usize, age: f64, control: bool) {
    let seed = 150_000_000 + (i / 3) as u64;
    let mut cfg = discovery_system(seed, DISCOVERY_SCALE);
    cfg.migration_strength = [0.5, 1., 2.][i % 3];
    let mut sim = Simulation::new(cfg.clone());
    sim.use_migration_reference();
    if control {
        sim.enable_tangential_control();
    }
    while sim.age_myr < age - 1e-8 {
        sim.step_until(0.05, 4., age - 1e-9);
    }
    let residual = sim
        .max_sampled_residual_me()
        .max(sim.measure_budget().residual_me.abs());
    assert!(
        residual < 1e-6 && (sim.age_myr - age).abs() < 1e-7,
        "seed {seed}"
    );
    let mut giants = 0;
    let mut hot = 0;
    let mut axes = 0;
    let mut orbits = 0;
    for b in &sim.bodies {
        assert!(b.pos.is_finite() && b.vel.is_finite() && b.total_mass_me() > 0.);
        if b.is_counted_planet() && b.classify() == BodyKind::GasGiant {
            giants += 1;
            hot += usize::from(b.semi_major_axis_au < 0.1);
        }
        let (axis, orbit) = b.hz_membership(sim.hz_inner, sim.hz_outer);
        axes += usize::from(axis);
        orbits += usize::from(orbit);
    }
    let s = sim.solids();
    assert!(s.hz_pebbles_me >= 0. && s.hz_small_me >= 0. && orbits <= axes);
    println!(
        "{seed},{age},{},{:.6},{:.6},{:.6},{:.6},{:.8},{giants},{hot},{axes},{orbits},{:.8},{:.8},{:.8e}",
        cfg.migration_strength,
        cfg.star_mass_solar,
        cfg.disk_mass_mmsn,
        cfg.metallicity,
        cfg.disk_lifetime_myr,
        cfg.alpha_visc,
        s.hz_pebbles_me,
        s.hz_small_me,
        residual
    );
}
fn main() {
    let control = std::env::args().any(|a| a == "--control");
    let mut args = std::env::args().skip(1).filter(|a| a != "--control");
    let seeds: usize = args.next().map(|n| n.parse().unwrap()).unwrap_or(1002);
    let ticks: usize = args.next().map(|n| n.parse().unwrap()).unwrap_or(3000);
    let next = AtomicUsize::new(0);
    println!(
        "seed,age_myr,migration,star_msun,disk_mmsn,metallicity,lifetime_myr,alpha,giants,hot_giants,hz_axis,hz_entire,hz_pebbles_me,hz_small_me,max_residual_me"
    );
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().unwrap().get().min(9) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= seeds * 3 {
                        break;
                    }
                    measure(i, ticks as f64 * 0.00185, control);
                }
            });
        }
    });
}
