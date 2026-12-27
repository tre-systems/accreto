//! Headless multi-seed model diagnostics for Accreto.
//!
//! The randomized sample uses chosen priors. It includes no survey selection effects.
//! Fractions of simulated systems are not measured occurrence rates.
//!
//! Run with:
//!     cargo run --release --example population_benchmark

use accreto::physics::{Body, BodyKind, Simulation};
use accreto::population::{DISCOVERY_SCALE, discovery_draw, discovery_system, sample_system};
use accreto::scenarios::{ScenarioId, SimConfig};
use accreto::units::{EARTH_MASS_IN_SOLAR, EARTH_MASSES_PER_JUPITER, hill_radius_au};
use rand::SeedableRng;
use rand::rngs::StdRng;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
struct BodyRecord {
    kind: BodyKind,
    mass_me: f64,
    radius_re: f64,
    a_au: f64,
    ecc: f64,
    inc_deg: f64,
    temp_k: f64,
    iron_frac: f64,
    water_frac: f64,
    gas_frac: f64,
    impacts: u32,
    in_hz: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct RunSummary {
    scenario: ScenarioId,
    seed: u64,
    star_mass: f64,
    disk_mmsn: f64,
    metallicity: f64,
    disk_lifetime: f64,
    age_myr: f64,
    orbital_years: f64,
    gas_frac: f64,
    leftover_pebbles_me: f64,
    active_bodies: usize,
    unmerged_embryos: usize,
    total_impacts: u32,
    post_gas_impacts: u32,
    hit_and_run: u32,
    ejected: u32,
    starfall: u32,
    // Grand Tack / giant migration tracking
    had_giant: bool,
    min_giant_a_au: f64,
    age_at_min_giant_a_myr: f64,
    final_innermost_giant_a_au: Option<f64>,
    max_giant_outward_tack_au: f64,
    max_residual_me: f64,
    wall_sec: f64,
    steps_called: usize,
    planets: Vec<BodyRecord>,
}

fn body_to_record(b: &Body, hz_in: f64, hz_out: f64) -> BodyRecord {
    let m = b.total_mass_me().max(1e-9);
    let kind = b.classify();
    let (in_hz, _) = b.hz_membership(hz_in, hz_out);
    BodyRecord {
        kind,
        mass_me: m,
        radius_re: b.physical_radius_earth(),
        a_au: b.semi_major_axis_au,
        ecc: b.eccentricity,
        inc_deg: b.inclination_deg,
        temp_k: b.temperature_k,
        iron_frac: b.iron_me / m,
        water_frac: b.water_me / m,
        gas_frac: b.gas_me / m,
        impacts: b.impact_count,
        in_hz,
    }
}

// Sample the physical state independently of the rendered frame rate.
fn check_state(sim: &Simulation) {
    let seed = sim.config.seed;
    let age = sim.age_myr;
    let budget = sim.measure_budget();
    assert!(
        sim.max_sampled_residual_me() < 1e-6
            && budget.residual_me.abs() < 1e-6
            && budget.energy.is_finite()
            && budget.angular_momentum.iter().all(|v| v.is_finite()),
        "seed {seed} invalid budget {budget:?}"
    );
    let disk = &sim.disk;
    assert!(
        (0.0..=1.0).contains(&sim.gas_fraction)
            && sim.snow_line.is_finite()
            && sim.snow_line > 0.
            && sim.hz_inner > 0.
            && sim.hz_outer.is_finite()
            && sim.hz_outer > sim.hz_inner,
        "seed {seed} invalid disk or reference distances at {age} Myr"
    );
    assert!(
        disk.sigma_g
            .iter()
            .chain(&disk.sigma_p)
            .chain(&disk.sigma_g_eff)
            .all(|v| v.is_finite() && *v >= 0.)
            && disk.temp_k.iter().all(|v| v.is_finite() && *v > 0.),
        "seed {seed} invalid disk at {age} Myr"
    );
    for b in sim.bodies.iter().filter(|b| b.alive) {
        let id = b.id;
        assert!(
            b.pos.is_finite()
                && b.vel.is_finite()
                && [
                    b.total_mass_me(),
                    b.physical_radius_earth(),
                    b.density_g_cm3(),
                    b.semi_major_axis_au,
                    b.temperature_k,
                    b.eq_temp_k
                ]
                .iter()
                .all(|v| v.is_finite() && *v > 0.)
                && b.eccentricity.is_finite()
                && b.eccentricity >= 0.
                && (0.0..=180.).contains(&b.inclination_deg),
            "seed {seed} invalid orbit or body {id} at {age} Myr"
        );
        let p = sim.formation_track(id).unwrap().now;
        assert!(
            [
                b.iron_me,
                b.silicate_me,
                b.water_me,
                b.gas_me,
                p.ice,
                p.vapor
            ]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.)
                && p.ice <= p.volatiles + 1e-10
                && p.vapor <= p.gas + 1e-10,
            "seed {seed} invalid composition for {id} at {age} Myr: {p:?}"
        );
        for moon in &b.moons {
            assert!(
                moon.orbit_rp > 1.
                    && moon.orbit_rp.is_finite()
                    && moon.radius_re > 0.
                    && moon.radius_re.is_finite()
                    && moon.period_days > 0.
                    && moon.period_days.is_finite(),
                "seed {seed} invalid moon of {id} at {age} Myr: {moon:?}"
            );
        }
    }
}

fn benchmark_system(cfg: SimConfig) -> Simulation {
    let mut sim = Simulation::new(cfg);
    if std::env::args().any(|a| a == "--control") {
        sim.use_migration_reference();
        sim.enable_tangential_control();
    }
    sim
}

fn run_single(cfg: SimConfig, target_myr: f64, speed_mult: f64) -> RunSummary {
    let wall_t0 = Instant::now();
    let mut sim = benchmark_system(cfg.clone());
    let mut max_outward_tack = 0.0_f64;
    let mut min_giant_a_au = f64::INFINITY;
    let mut age_at_min_giant_a_myr = 0.0;

    check_state(&sim);
    let mut next_check = 1.;
    // A compact system can use the whole frame budget on a fraction of
    // one late disk tick. Stop by age, independent of the number of frames.
    let mut steps_called = 0usize;
    while sim.age_myr + 1e-10 < target_myr {
        // Stop at the same physical substep for every playback speed.
        sim.step_until(0.05, speed_mult, target_myr);
        steps_called += 1;
        if sim.age_myr >= next_check {
            check_state(&sim);
            next_check += 1.;
        }

        for b in &sim.bodies {
            if b.is_counted_planet() && b.total_mass_me() >= 30.0 {
                let a = b.semi_major_axis_au;
                if a < min_giant_a_au {
                    min_giant_a_au = a;
                    age_at_min_giant_a_myr = sim.age_myr;
                }
                max_outward_tack = max_outward_tack.max(b.migration.reversal_au);
            }
        }
    }
    assert!(
        sim.age_myr + 1e-10 >= target_myr,
        "benchmark ended short of target"
    );
    let mut final_innermost_giant_a: Option<f64> = None;
    for b in &sim.bodies {
        if b.is_counted_planet() && b.total_mass_me() >= 30.0 {
            let a = b.semi_major_axis_au;
            final_innermost_giant_a = Some(match final_innermost_giant_a {
                Some(prev) => prev.min(a),
                None => a,
            });
        }
    }

    assert!(
        // At least three orbital steps per 1850-year disk tick.
        (sim.age_myr - target_myr).abs() < 0.00185 / 3. + 1e-8,
        "seed {} reached {} Myr",
        cfg.seed,
        sim.age_myr
    );
    check_state(&sim);
    let mut planets: Vec<BodyRecord> = sim
        .bodies
        .iter()
        .filter(|b| b.is_counted_planet())
        .map(|b| body_to_record(b, sim.hz_inner, sim.hz_outer))
        .collect();
    let snap = sim.snapshot();
    assert_eq!(snap.planet_count, planets.len());
    assert_eq!(
        snap.gas_giant_count,
        planets
            .iter()
            .filter(|p| p.kind == BodyKind::GasGiant)
            .count()
    );
    assert_eq!(
        snap.planet_count,
        snap.chart_bodies
            .iter()
            .filter(|b| b.mass_me >= 0.12)
            .count()
    );
    for b in &snap.chart_bodies {
        let total = b.iron_pct + b.silicate_pct + b.water_pct + b.gas_pct;
        assert!(
            b.resolved_orbit && !b.is_rogue && b.eccentricity < 1. && (total - 100.).abs() < 1e-8,
            "invalid chart body {} for seed {}",
            b.id,
            cfg.seed
        );
    }
    planets.sort_by(|a, b| a.a_au.total_cmp(&b.a_au));

    let active_bodies = sim.bodies.iter().filter(|b| b.alive).count();
    let unmerged_embryos = sim
        .bodies
        .iter()
        .filter(|b| b.alive && b.total_mass_me() < 0.12)
        .count();
    let post_gas_impacts = sim.post_gas_impacts();

    RunSummary {
        scenario: cfg.scenario,
        seed: cfg.seed,
        star_mass: cfg.star_mass_solar,
        disk_mmsn: cfg.disk_mass_mmsn,
        metallicity: cfg.metallicity,
        disk_lifetime: cfg.disk_lifetime_myr,
        age_myr: sim.age_myr,
        orbital_years: sim.orbital_years,
        gas_frac: sim.gas_fraction,
        leftover_pebbles_me: sim.disk.total_pebble_mass_me,
        active_bodies,
        unmerged_embryos,
        total_impacts: sim.total_impacts,
        post_gas_impacts,
        hit_and_run: sim.hit_and_run_count,
        ejected: sim.ejected_count,
        starfall: sim.accreted_by_star_count,
        had_giant: min_giant_a_au.is_finite(),
        min_giant_a_au: if min_giant_a_au.is_finite() {
            min_giant_a_au
        } else {
            0.0
        },
        age_at_min_giant_a_myr,
        final_innermost_giant_a_au: final_innermost_giant_a,
        max_giant_outward_tack_au: max_outward_tack,
        max_residual_me: sim
            .max_sampled_residual_me()
            .max(sim.measure_budget().residual_me.abs()),
        wall_sec: wall_t0.elapsed().as_secs_f64(),
        steps_called,
        planets,
    }
}

fn run_parallel(label: &str, jobs: Vec<(SimConfig, f64, f64)>) -> Vec<RunSummary> {
    let n_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(jobs.len().max(1));
    let total = jobs.len();
    let results: Vec<std::sync::Mutex<Option<RunSummary>>> =
        (0..total).map(|_| std::sync::Mutex::new(None)).collect();
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let done_cnt = std::sync::atomic::AtomicUsize::new(0);

    std::thread::scope(|s| {
        for _ in 0..n_threads {
            let jobs_ref = &jobs;
            let res_ref = &results;
            let idx_ref = &next_idx;
            let done_ref = &done_cnt;
            s.spawn(move || {
                loop {
                    let i = idx_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= jobs_ref.len() {
                        break;
                    }
                    let (ref cfg, target_myr, speed) = jobs_ref[i];
                    let summary = run_single(cfg.clone(), target_myr, speed);
                    let d = done_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if d == total || d.is_multiple_of(8) || summary.wall_sec > 8.0 {
                        eprintln!(
                            "  [{label}] {d}/{total} done ({:?} seed={} -> {:.1} Myr, {} bodies, {:.1}s, {} calls)",
                            summary.scenario,
                            summary.seed,
                            summary.age_myr,
                            summary.active_bodies,
                            summary.wall_sec,
                            summary.steps_called
                        );
                    }
                    *res_ref[i].lock().unwrap() = Some(summary);
                }
            });
        }
    });

    results
        .into_iter()
        .map(|m| m.into_inner().unwrap().unwrap())
        .collect()
}

struct Statistic(Option<f64>);

impl std::fmt::Display for Statistic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(v) => v.fmt(f),
            None => f.write_str("—"),
        }
    }
}

fn median(v: Vec<f64>) -> Statistic {
    percentile(v, 0.5)
}

// Linear interpolation between order statistics, including for small samples.
fn percentile(mut v: Vec<f64>, p: f64) -> Statistic {
    if v.is_empty() {
        return Statistic(None);
    }
    assert!(v.iter().all(|x| x.is_finite()));
    v.sort_by(f64::total_cmp);
    let i = (v.len() - 1) as f64 * p.clamp(0., 1.);
    let a = v[i.floor() as usize];
    let b = v[i.ceil() as usize];
    Statistic(Some(a + (b - a) * i.fract()))
}

fn mean(v: &[f64]) -> f64 {
    assert!(!v.is_empty());
    v.iter().fold(0., |sum, x| sum + x) / v.len() as f64
}

/// Laskar (1997) normalized Angular Momentum Deficit for a set of planets.
fn compute_amd(planets: &[&BodyRecord]) -> f64 {
    let mut num = 0.0;
    let mut den = 0.0;
    for p in planets {
        let lam = p.mass_me * p.a_au.max(1e-4).sqrt();
        let cos_i = p.inc_deg.to_radians().cos();
        let factor = (1.0 - (1.0 - p.ecc.powi(2)).sqrt() * cos_i).max(0.0);
        num += lam * factor;
        den += lam;
    }
    if den > 0.0 { num / den } else { f64::NAN }
}

/// Chambers (2001) Radial Mass Concentration statistic S_c.
/// Solar System inner terrestrial planets: S_c = 89.9.
fn compute_mass_concentration_sc(planets: &[&BodyRecord]) -> Option<f64> {
    // The denominator is minimized at the mass-weighted mean of log10(a).
    // Compact systems can lie entirely inside 0.1 AU.
    if planets.len() < 2 {
        return None;
    }
    let total: f64 = planets.iter().map(|p| p.mass_me).sum();
    let center = planets
        .iter()
        .map(|p| p.mass_me * p.a_au.log10())
        .sum::<f64>()
        / total;
    let denom: f64 = planets
        .iter()
        .map(|p| p.mass_me * (center - p.a_au.log10()).powi(2))
        .sum();
    (denom > 0.).then_some(total / denom)
}

fn mutual_hill_k(p1: &BodyRecord, p2: &BodyRecord, m_star: f64) -> f64 {
    let a_mid = 0.5 * (p1.a_au + p2.a_au);
    let r_hm = hill_radius_au(a_mid, p1.mass_me + p2.mass_me, m_star);
    if r_hm > 1e-9 {
        (p2.a_au - p1.a_au) / r_hm
    } else {
        f64::NAN
    }
}

fn print_scenario_report(label: &str, runs: &[RunSummary]) {
    let n = runs.len() as f64;
    let avg_planets = mean(
        &runs
            .iter()
            .map(|r| r.planets.len() as f64)
            .collect::<Vec<_>>(),
    );
    let avg_embryos = mean(
        &runs
            .iter()
            .map(|r| r.unmerged_embryos as f64)
            .collect::<Vec<_>>(),
    );
    let avg_impacts = mean(
        &runs
            .iter()
            .map(|r| r.total_impacts as f64)
            .collect::<Vec<_>>(),
    );
    let avg_post_gas = mean(
        &runs
            .iter()
            .map(|r| r.post_gas_impacts as f64)
            .collect::<Vec<_>>(),
    );
    let avg_har = mean(
        &runs
            .iter()
            .map(|r| r.hit_and_run as f64)
            .collect::<Vec<_>>(),
    );
    let avg_eject = mean(&runs.iter().map(|r| r.ejected as f64).collect::<Vec<_>>());
    let avg_starfall = mean(&runs.iter().map(|r| r.starfall as f64).collect::<Vec<_>>());
    let avg_orb_yr = mean(&runs.iter().map(|r| r.orbital_years).collect::<Vec<_>>());

    let mut n_gg = 0usize;
    let mut n_ig = 0usize;
    let mut n_sn = 0usize;
    let mut n_rocky = 0usize;
    let mut n_hz = 0usize;
    let mut runs_with_gg = 0usize;
    let mut runs_with_hj = 0usize;
    let mut runs_with_wj = 0usize;
    let mut runs_with_cj = 0usize;
    let mut runs_with_ig = 0usize;
    let mut runs_with_hz = 0usize;

    let mut gg_masses = Vec::new();
    let mut gg_a = Vec::new();
    let mut gg_ecc = Vec::new();
    let mut ig_masses = Vec::new();
    let mut ig_a = Vec::new();
    let mut sn_masses = Vec::new();
    let mut sn_a = Vec::new();

    let mut inner_rocky_counts = Vec::new();
    let mut inner_rocky_tot_mass = Vec::new();
    let mut inner_rocky_masses = Vec::new();
    let mut inner_rocky_ecc = Vec::new();
    let mut inner_rocky_inc = Vec::new();
    let mut inner_rocky_h2o = Vec::new();
    let mut earth_zone_fe = Vec::new();
    let mut mercury_zone_fe = Vec::new();
    let mut inner_amds = Vec::new();
    let mut inner_scs = Vec::new();
    let mut mars_vs_earth_ratios = Vec::new();
    let mut giant_hill_ks = Vec::new();
    let mut inner_hill_ks = Vec::new();
    let mut period_ratios = Vec::new();
    let mut size_ratios = Vec::new();

    for r in runs {
        let mut r_gg = 0;
        let mut r_hj = 0;
        let mut r_wj = 0;
        let mut r_cj = 0;
        let mut r_ig = 0;
        let mut r_hz = 0;

        let inner_cut = if r.star_mass < 0.5 { 0.6 } else { 2.2 };
        let is_inner_rocky = |p: &BodyRecord| {
            p.a_au < inner_cut
                && matches!(
                    p.kind,
                    BodyKind::Terrestrial
                        | BodyKind::OceanWorld
                        | BodyKind::SuperEarth
                        | BodyKind::MagmaWorld
                )
        };
        let inner_rocky: Vec<&BodyRecord> =
            r.planets.iter().filter(|p| is_inner_rocky(p)).collect();

        inner_rocky_counts.push(inner_rocky.len() as f64);
        inner_rocky_tot_mass.push(inner_rocky.iter().map(|p| p.mass_me).sum::<f64>());
        if inner_rocky.len() >= 2 {
            inner_amds.push(compute_amd(&inner_rocky));
            inner_scs.extend(compute_mass_concentration_sc(&inner_rocky));
            for w in inner_rocky.windows(2) {
                inner_hill_ks.push(mutual_hill_k(w[0], w[1], r.star_mass));
            }
        }

        // Mars/Earth mass ratio in 1 M_sun systems
        if r.star_mass >= 0.8 {
            let m_earth_zone: f64 = r
                .planets
                .iter()
                .filter(|p| p.a_au >= 0.6 && p.a_au < 1.25 && p.mass_me < 15.0)
                .map(|p| p.mass_me)
                .sum();
            let m_mars_zone: f64 = r
                .planets
                .iter()
                .filter(|p| p.a_au >= 1.25 && p.a_au <= 2.2 && p.mass_me < 15.0)
                .map(|p| p.mass_me)
                .sum();
            if m_earth_zone > 0.05 {
                mars_vs_earth_ratios.push(m_mars_zone.max(0.) / m_earth_zone);
            }
        }

        // Adjacent period & radius ratios for compact inner planets (< 1.0 AU, M < 25 M_e)
        let compact: Vec<&BodyRecord> = r
            .planets
            .iter()
            .filter(|p| p.a_au < 1.0 && p.mass_me < 25.0)
            .collect();
        for w in compact.windows(2) {
            let pr = (w[1].a_au / w[0].a_au).powf(1.5);
            if pr > 1.01 && pr < 10.0 {
                period_ratios.push(pr);
                let rr = w[1].radius_re / w[0].radius_re.max(0.1);
                size_ratios.push(rr.max(1.0 / rr));
            }
        }

        let giants: Vec<&BodyRecord> = r
            .planets
            .iter()
            .filter(|p| p.kind == BodyKind::GasGiant)
            .collect();
        for w in giants.windows(2) {
            giant_hill_ks.push(mutual_hill_k(w[0], w[1], r.star_mass));
        }

        for p in &r.planets {
            match p.kind {
                BodyKind::GasGiant => {
                    n_gg += 1;
                    r_gg += 1;
                    if p.a_au < 0.12 {
                        r_hj += 1;
                    } else if p.a_au < 1.0 {
                        r_wj += 1;
                    } else if p.a_au <= 10.0 {
                        r_cj += 1;
                    }
                    gg_masses.push(p.mass_me);
                    gg_a.push(p.a_au);
                    gg_ecc.push(p.ecc);
                }
                BodyKind::IceGiant => {
                    n_ig += 1;
                    r_ig += 1;
                    ig_masses.push(p.mass_me);
                    ig_a.push(p.a_au);
                }
                BodyKind::SubNeptune => {
                    n_sn += 1;
                    sn_masses.push(p.mass_me);
                    sn_a.push(p.a_au);
                }
                BodyKind::Terrestrial
                | BodyKind::OceanWorld
                | BodyKind::SuperEarth
                | BodyKind::MagmaWorld => {
                    n_rocky += 1;
                }
                _ => {}
            }
            if p.in_hz {
                n_hz += 1;
                r_hz += 1;
            }
            if is_inner_rocky(p) {
                inner_rocky_masses.push(p.mass_me);
                inner_rocky_ecc.push(p.ecc);
                inner_rocky_inc.push(p.inc_deg);
                inner_rocky_h2o.push(p.water_frac * 100.0);
                if p.a_au < 0.50 * r.star_mass {
                    mercury_zone_fe.push(p.iron_frac * 100.0);
                } else if p.a_au >= 0.70 * r.star_mass && p.a_au <= 1.50 * r.star_mass {
                    earth_zone_fe.push(p.iron_frac * 100.0);
                }
            }
        }

        if r_gg > 0 {
            runs_with_gg += 1;
        }
        if r_hj > 0 {
            runs_with_hj += 1;
        }
        if r_wj > 0 {
            runs_with_wj += 1;
        }
        if r_cj > 0 {
            runs_with_cj += 1;
        }
        if r_ig > 0 {
            runs_with_ig += 1;
        }
        if r_hz > 0 {
            runs_with_hz += 1;
        }
    }

    println!("================================================================================");
    println!(
        "SCENARIO: {label} (N={} seeds, age={:.1} Myr, mean orb_yr={:.0})",
        runs.len(),
        runs[0].age_myr,
        avg_orb_yr
    );
    println!(
        "  Counts/sys : planets={avg_planets:.1} (GG={:.2}, IG={:.2}, SN={:.2}, Rocky={:.2}) | unmerged_embryos={avg_embryos:.1}",
        n_gg as f64 / n,
        n_ig as f64 / n,
        n_sn as f64 / n,
        n_rocky as f64 / n
    );
    println!(
        "  Seed fractions: GasGiant={:.0}% (HJ<0.12AU={:.0}%, WJ 0.12-1AU={:.0}%, CJ 1-10AU={:.0}%) | IceGiant={:.0}% | HZ_Rocky={:.0}% (avg {:.2}/sys)",
        100.0 * runs_with_gg as f64 / n,
        100.0 * runs_with_hj as f64 / n,
        100.0 * runs_with_wj as f64 / n,
        100.0 * runs_with_cj as f64 / n,
        100.0 * runs_with_ig as f64 / n,
        100.0 * runs_with_hz as f64 / n,
        n_hz as f64 / n
    );
    println!(
        "  Dynamics   : impacts={avg_impacts:.1} (post-gas={avg_post_gas:.1}, hit&run={avg_har:.1}) | eject={avg_eject:.1} | starfall={avg_starfall:.1}",
    );
    if !gg_masses.is_empty() {
        println!(
            "  GasGiants  : med M={:.0} Me ({:.2} Mj) [p10={:.0}, p90={:.0}] | med a={:.2} AU [p10={:.2}, p90={:.2}] | med e={:.3} [p90={:.3}] | med Hill_K={:.1}",
            median(gg_masses.clone()),
            median(
                gg_masses
                    .iter()
                    .map(|m| m / EARTH_MASSES_PER_JUPITER)
                    .collect()
            ),
            percentile(gg_masses.clone(), 0.1),
            percentile(gg_masses.clone(), 0.9),
            median(gg_a.clone()),
            percentile(gg_a.clone(), 0.1),
            percentile(gg_a.clone(), 0.9),
            median(gg_ecc.clone()),
            percentile(gg_ecc.clone(), 0.9),
            median(giant_hill_ks)
        );
    }
    if !ig_masses.is_empty() {
        println!(
            "  IceGiants  : med M={:.1} Me [p10={:.1}, p90={:.1}] | med a={:.2} AU [p10={:.2}, p90={:.2}]",
            median(ig_masses.clone()),
            percentile(ig_masses.clone(), 0.1),
            percentile(ig_masses.clone(), 0.9),
            median(ig_a.clone()),
            percentile(ig_a.clone(), 0.1),
            percentile(ig_a.clone(), 0.9),
        );
    }
    if !sn_masses.is_empty() {
        println!(
            "  SubNeptunes: med M={:.1} Me | med a={:.2} AU [p10={:.2}, p90={:.2}]",
            median(sn_masses),
            median(sn_a.clone()),
            percentile(sn_a.clone(), 0.1),
            percentile(sn_a.clone(), 0.9),
        );
    }
    println!(
        "  InnerRocky : count={:.1}/sys, tot_M={:.2} Me [med ind M={:.2}, p90={:.2}] | med e={:.3}, med inc={:.2} deg | AMD={:.4}, S_c={:.1} | Hill_K={:.1}",
        mean(&inner_rocky_counts),
        mean(&inner_rocky_tot_mass),
        median(inner_rocky_masses.clone()),
        percentile(inner_rocky_masses, 0.9),
        median(inner_rocky_ecc),
        median(inner_rocky_inc),
        median(inner_amds),
        median(inner_scs),
        median(inner_hill_ks)
    );
    println!(
        "  Chemistry  : Inner volatiles med={:.2}% [p90={:.2}%] | Mercury-zone Fe={:.1}% | Earth-zone Fe={:.1}% | Mars/Earth mass ratio={:.2}",
        median(inner_rocky_h2o.clone()),
        percentile(inner_rocky_h2o, 0.9),
        median(mercury_zone_fe),
        median(earth_zone_fe),
        median(mars_vs_earth_ratios)
    );
    if !period_ratios.is_empty() {
        let near_mmr = period_ratios
            .iter()
            .filter(|&&p| {
                (p - 1.5).abs() < 0.08 || (p - 2.0).abs() < 0.10 || (p - 1.333).abs() < 0.06
            })
            .count();
        println!(
            "  Compact<1AU: N_pairs={} | med P_ratio={:.2} [p10={:.2}, p90={:.2}], near 4:3/3:2/2:1={:.0}% | med R_ratio={:.2}",
            period_ratios.len(),
            median(period_ratios.clone()),
            percentile(period_ratios.clone(), 0.1),
            percentile(period_ratios.clone(), 0.9),
            100.0 * near_mmr as f64 / period_ratios.len() as f64,
            median(size_ratios)
        );
    }

    // Grand Tack / Giant Migration diagnostics
    let tack_runs: Vec<&RunSummary> = runs.iter().filter(|r| r.had_giant).collect();
    if !tack_runs.is_empty() {
        let min_as: Vec<f64> = tack_runs.iter().map(|r| r.min_giant_a_au).collect();
        let tacks: Vec<f64> = tack_runs
            .iter()
            .map(|r| r.max_giant_outward_tack_au)
            .collect();
        let reversed = tack_runs
            .iter()
            .filter(|r| r.max_giant_outward_tack_au >= 0.5)
            .count();
        println!(
            "  GiantMig   : med min_a={:.2} AU (at {:.1} Myr) | disk torque reversal proxy med={:.2} AU [p90={:.2}], candidates>=0.5AU={:.0}%",
            median(min_as),
            median(tack_runs.iter().map(|r| r.age_at_min_giant_a_myr).collect()),
            median(tacks.clone()),
            percentile(tacks, 0.9),
            100.0 * reversed as f64 / tack_runs.len() as f64
        );
    }

    // Print 2 concrete example systems for qualitative inspection
    for sample in runs.iter().take(2) {
        let p_str: Vec<String> = sample
            .planets
            .iter()
            .take(12)
            .map(|p| {
                format!(
                    "{:?}(a={:.2},m={:.2}Me,R={:.1}Re,e={:.2},volatiles={:.1}%,gas={:.0}%)",
                    p.kind,
                    p.a_au,
                    p.mass_me,
                    p.radius_re,
                    p.ecc,
                    p.water_frac * 100.0,
                    p.gas_frac * 100.0
                )
            })
            .collect();
        println!(
            "  Sample seed={} ({} planets, {} embryos): {}",
            sample.seed,
            sample.planets.len(),
            sample.unmerged_embryos,
            p_str.join(" | ")
        );
    }
}

// Isotropic orientations give a uniform cos(i). Integrate over viewing angle
// instead of drawing a favourable line of sight for each synthetic system.
fn projected_giant_weight(mass: f64) -> f64 {
    let above = |cut: f64| (1.0 - (cut / mass).powi(2)).max(0.0).sqrt();
    above(30.0) - above(6000.0)
}

#[test]
fn projected_weight_respects_both_mass_limits() {
    assert_eq!(projected_giant_weight(29.), 0.);
    assert_eq!(projected_giant_weight(30.), 0.);
    assert!((projected_giant_weight(50.) - 0.8).abs() < 1e-12);
    assert!(projected_giant_weight(6000.) > 0.99);
    assert!(projected_giant_weight(12000.) < 0.14);
}

fn projected_counts(runs: &[RunSummary], lo: f64, hi: f64) -> Vec<f64> {
    runs.iter()
        .map(|system| {
            system
                .planets
                .iter()
                .filter(|p| (lo..hi).contains(&p.a_au) && p.ecc < 1.)
                .map(|p| projected_giant_weight(p.mass_me))
                .sum::<f64>()
                * 100.
        })
        .collect()
}

// The sampling plan fixes the host counts. Weight within-group variances
// by squared group shares, keeping all planets of one star together.
fn stratified_estimate(runs: &[RunSummary], counts: &[f64]) -> (f64, f64) {
    assert!(!runs.is_empty());
    assert_eq!(runs.len(), counts.len());
    let mut strata = [Vec::new(), Vec::new()];
    for (r, &v) in runs.iter().zip(counts) {
        strata[usize::from(r.star_mass < 0.6)].push(v);
    }
    let variance = strata
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| (estimate(s).1 * s.len() as f64 / counts.len() as f64).powi(2))
        .sum::<f64>();
    (mean(counts), variance.sqrt())
}

// Wilson score interval for independent stars with a binary outcome.
// This is not an interval for planet multiplicity or projected counts.
fn host_fraction(k: usize, n: usize) -> String {
    assert!(k <= n);
    if n == 0 {
        return "no hosts sampled".into();
    }
    let size = n as f64;
    let p = k as f64 / size;
    let z = 1.959963984540054;
    let d = 1. + z * z / size;
    let center = (p + z * z / (2. * size)) / d;
    let half = z * ((p * (1. - p) + z * z / (4. * size)) / size).sqrt() / d;
    format!(
        "{k}/{n} ({:.1}%, {:.1}–{:.1}%)",
        p * 100.,
        (center - half).max(0.) * 100.,
        (center + half).min(1.) * 100.
    )
}

fn estimate(counts: &[f64]) -> (f64, f64) {
    assert!(counts.len() >= 2);
    let avg = mean(counts);
    let n = counts.len() as f64;
    let se = (counts.iter().map(|v| (v - avg).powi(2)).sum::<f64>() / (n * (n - 1.))).sqrt();
    (avg, se)
}

fn report_projected_occurrence(label: &str, runs: &[RunSummary]) {
    let rates = |lo, hi| {
        let (avg, se) = stratified_estimate(runs, &projected_counts(runs, lo, hi));
        if se == 0. {
            format!("{avg:.1} (no sample variation)")
        } else {
            format!("{avg:.1} ± {se:.1}")
        }
    };
    println!(
        "  Projected {label} N={} | 30–6000 Me sin i | 2–8 AU {} | 8–32 AU {} planets/100 stars (one stratified SE)",
        runs.len(),
        rates(2., 8.),
        rates(8., 32.)
    );
}

// California Legacy Survey II (Fulton et al. 2021). Give both orbital
// bands equal fractional weight. This descriptive score is not a likelihood.
fn score(runs: &[RunSummary]) -> f64 {
    [(2., 8., 14.1), (8., 32., 8.9)]
        .into_iter()
        .map(|(lo, hi, target)| (mean(&projected_counts(runs, lo, hi)) / target - 1.).powi(2))
        .sum()
}

fn calibrate() {
    let batch = |first, n, scale| {
        let jobs = (first..first + n)
            .map(|seed| (discovery_system(seed, scale), 45., 2.))
            .collect();
        let runs = run_parallel("Calibration", jobs);
        report_projected_occurrence(&format!("disk ×{scale:.2}"), &runs);
        println!("  Fractional squared error {:.4}", score(&runs));
        runs
    };
    // Select one scale on common random numbers before exposing any holdout outcomes.
    let mut best = (f64::INFINITY, 1.);
    for scale in [1., 0.85, 0.70, 0.55, 0.40] {
        let runs = batch(30_000_000, 120_u64, scale);
        let loss = score(&runs);
        if loss < best.0 {
            best = (loss, scale);
        }
    }
    println!(
        "Selected multiplier {:.2}. Independent seeds follow.",
        best.1
    );
    let baseline = batch(60_000_000, 180, 1.);
    let fitted = batch(60_000_000, 180, best.1);
    report_paired(&baseline, &fitted);
    report_host_mix(&fitted);
}

fn report_paired(baseline: &[RunSummary], fitted: &[RunSummary]) {
    assert!(
        baseline
            .iter()
            .map(|r| r.seed)
            .eq(fitted.iter().map(|r| r.seed))
    );
    for (lo, hi) in [(2., 8.), (8., 32.)] {
        let delta: Vec<_> = projected_counts(fitted, lo, hi)
            .into_iter()
            .zip(projected_counts(baseline, lo, hi))
            .map(|(a, b)| a - b)
            .collect();
        let (avg, se) = stratified_estimate(fitted, &delta);
        println!("Paired change at {lo}–{hi} AU: {avg:.1} ± {se:.1} per 100 stars");
    }
}

fn report_host_mix(fitted: &[RunSummary]) {
    // Rosenthal et al. (2021) Table 2, VizieR J/ApJS/255/8/table2,
    // Mass < 0.60 Msun. Match two broad host fractions only. The survey
    // extends outside the mass ranges generated by the simulation.
    let low_fraction = 121. / 719.;
    let mut weighted = [0.; 2];
    let mut variance = [0.; 2];
    for (label, mdwarf) in [("FGK", false), ("M dwarf", true)] {
        let subset: Vec<_> = fitted
            .iter()
            .filter(|run| (run.star_mass < 0.6) == mdwarf)
            .cloned()
            .collect();
        report_projected_occurrence(label, &subset);
        let hosts = subset
            .iter()
            .filter(|r| r.planets.iter().any(|p| p.kind == BodyKind::GasGiant))
            .count();
        println!(
            "    Gas giant hosts (95% Wilson): {}",
            host_fraction(hosts, subset.len())
        );
        let weight = if mdwarf {
            low_fraction
        } else {
            1. - low_fraction
        };
        for (i, (lo, hi)) in [(2., 8.), (8., 32.)].into_iter().enumerate() {
            let (avg, se) = estimate(&projected_counts(&subset, lo, hi));
            weighted[i] += weight * avg;
            variance[i] += (weight * se).powi(2);
        }
    }
    println!(
        "Two host bins reweighted to CLS, per 100 stars: 2–8 AU {:.1} ± {:.1}, 8–32 AU {:.1} ± {:.1}",
        weighted[0],
        variance[0].sqrt(),
        weighted[1],
        variance[1].sqrt()
    );
}

const PRESETS: [ScenarioId; 10] = [
    ScenarioId::SolarAnalog,
    ScenarioId::CompactSuperEarths,
    ScenarioId::HotJupiter,
    ScenarioId::HeavyMultiGiant,
    ScenarioId::MetalPoorRocky,
    ScenarioId::GrandTack,
    ScenarioId::TrappistResonant,
    ScenarioId::Circumbinary,
    ScenarioId::WideBinary,
    ScenarioId::HierarchicalTrinary,
];

fn audit() {
    const SEEDS_PER_PRESET: usize = 3;
    // Keep hand-designed examples separate from the new, fixed-prior sample.
    let mut jobs = Vec::new();
    for scenario in PRESETS {
        let base = SimConfig::for_scenario(scenario);
        for k in 0..SEEDS_PER_PRESET {
            jobs.push((
                SimConfig {
                    seed: base.seed + k as u64 * 7919,
                    ..base.clone()
                },
                45.,
                2.,
            ));
        }
    }
    let split = jobs.len();
    // Separate from both disk-factor selection and comparison samples.
    let control = std::env::args().any(|a| a == "--control");
    for seed in 120_000_000..120_000_180 {
        let cfg = if control {
            discovery_system(seed, DISCOVERY_SCALE)
        } else {
            discovery_draw(seed)
        };
        jobs.push((cfg, 45., 2.));
    }
    let runs = run_parallel("Audit", jobs);
    let draws = &runs[split..];
    if std::env::args().any(|a| a == "--per-star") {
        println!("seed,star_mass_solar,per_100_2_8_au,per_100_8_32_au,planets,impacts");
        let inner = projected_counts(draws, 2., 8.);
        let outer = projected_counts(draws, 8., 32.);
        for ((system, x), y) in draws.iter().zip(inner).zip(outer) {
            println!(
                "{},{},{x},{y},{},{}",
                system.seed,
                system.star_mass,
                system.planets.len(),
                system.total_impacts
            );
        }
        return;
    }
    let worst = runs.iter().map(|r| r.max_residual_me).fold(0., f64::max);
    println!(
        "{} runs at 45 Myr, max sampled mass residual {worst:.3e} Me",
        runs.len()
    );
    let (groups, remainder) = runs[..split].as_chunks::<SEEDS_PER_PRESET>();
    assert!(remainder.is_empty());
    for group in groups {
        println!(
            "{:?} planets: {:?}",
            group[0].scenario,
            group.iter().map(|r| r.planets.len()).collect::<Vec<_>>()
        );
    }
    println!(
        "Discovery planets: {} in {} systems with at least one planet",
        draws.iter().map(|r| r.planets.len()).sum::<usize>(),
        draws.iter().filter(|r| !r.planets.is_empty()).count()
    );
    report_projected_occurrence("Independent Discovery", draws);
    report_host_mix(draws);
}

fn main() {
    if std::env::args().any(|a| a == "--audit") {
        audit();
        return;
    }
    if std::env::args().any(|a| a == "--host-mix") {
        let jobs = (60_000_000..60_000_180)
            .map(|seed| (discovery_system(seed, DISCOVERY_SCALE), 45., 2.))
            .collect();
        let runs = run_parallel("Host mix", jobs);
        let baseline = run_parallel(
            "Baseline",
            (60_000_000..60_000_180)
                .map(|seed| (discovery_system(seed, 1.), 45., 2.))
                .collect(),
        );
        report_projected_occurrence("Baseline", &baseline);
        report_projected_occurrence("Reference draw", &runs);
        report_paired(&baseline, &runs);
        report_host_mix(&runs);
        return;
    }
    if std::env::args().any(|a| a == "--calibrate") {
        calibrate();
        return;
    }
    let t0 = Instant::now();
    let probe_mode = std::env::args().any(|a| a == "--probe");
    let timeline_only = std::env::args().any(|a| a == "--timeline");
    println!("ACCRETO — MODEL POPULATION DIAGNOSTICS");
    println!(
        "Mode: {} | Running parallel native f64 release simulations...\n",
        if timeline_only {
            "TIMELINE (Exp 0 + 1-seed Exp 1 quick check)"
        } else if probe_mode {
            "PROBE (fast timing + sanity)"
        } else {
            "FULL ENSEMBLE"
        }
    );

    // =========================================================================
    // EXPERIMENT 0: Formation-Onset Chronology (0.00 -> 10.0 Myr across all 7 scenarios)
    // =========================================================================
    let scenarios = &PRESETS[..7];
    println!("================================================================================");
    println!("EXPERIMENT 0: FORMATION-ONSET CHRONOLOGY (Zero pre-formed planets at t=0.00 Myr)");
    for &sc in scenarios {
        let mut sim = benchmark_system(SimConfig::for_scenario(sc));
        let snap0 = sim.snapshot();
        let mut t_first_planet: Option<f64> = None;
        let mut t_first_inner_rocky: Option<f64> = None;
        let mut t_first_giant: Option<f64> = None;
        let cps = [0.25, 0.50, 0.80, 1.20, 2.00, 3.50, 5.50, 10.0];
        let mut cp_idx = 0usize;
        let mut cp_counts = Vec::with_capacity(cps.len());

        while sim.age_myr < 10.1 {
            sim.step(0.05, 1.0);
            let snap = sim.snapshot();
            if t_first_planet.is_none() && snap.planet_count > 0 {
                t_first_planet = Some(snap.age_myr);
            }
            if t_first_inner_rocky.is_none()
                && snap
                    .chart_bodies
                    .iter()
                    .any(|b| b.mass_me >= 0.12 && b.semi_major_axis_au < snap.snow_line_au * 0.92)
            {
                t_first_inner_rocky = Some(snap.age_myr);
            }
            if t_first_giant.is_none() && snap.gas_giant_count > 0 {
                t_first_giant = Some(snap.age_myr);
            }
            while cp_idx < cps.len() && sim.age_myr >= cps[cp_idx] {
                cp_counts.push(format!("{}@{:.2}", snap.planet_count, cps[cp_idx]));
                cp_idx += 1;
            }
        }
        println!(
            "  {:18} | t=0: {} pl | 1st_pl={:>6} | 1st_inR={:>6} | 1st_GG={:>6} | P(t): {}",
            sc.as_str(),
            snap0.planet_count,
            t_first_planet
                .map(|v| format!("{v:.2}My"))
                .unwrap_or_else(|| "  none".into()),
            t_first_inner_rocky
                .map(|v| format!("{v:.2}My"))
                .unwrap_or_else(|| "  none".into()),
            t_first_giant
                .map(|v| format!("{v:.2}My"))
                .unwrap_or_else(|| "  none".into()),
            cp_counts.join("  ")
        );
    }
    println!();

    // =========================================================================
    // EXPERIMENT 1: All 7 Scenarios x N Seeds to 40 Myr
    // =========================================================================
    let n_seeds = if timeline_only {
        1_usize
    } else if probe_mode {
        2_usize
    } else {
        6_usize
    };
    let exp1_myr = if timeline_only {
        30.0
    } else if probe_mode {
        35.0
    } else {
        40.0
    };
    let mut jobs_exp1 = Vec::with_capacity(scenarios.len() * n_seeds);
    for &sc in scenarios {
        let base = SimConfig::for_scenario(sc);
        for k in 0..n_seeds {
            let mut cfg = base.clone();
            cfg.seed = base.seed + (k as u64) * 7919;
            jobs_exp1.push((cfg, exp1_myr, 2.0));
        }
    }
    let t1 = Instant::now();
    let res_exp1 = run_parallel("Exp1", jobs_exp1);
    println!(
        "[Exp 1] Completed {} x {:.0} Myr scenario runs in {:.1}s\n",
        res_exp1.len(),
        exp1_myr,
        t1.elapsed().as_secs_f64()
    );
    for (idx, sc) in scenarios.iter().enumerate() {
        let slice = &res_exp1[idx * n_seeds..(idx + 1) * n_seeds];
        print_scenario_report(sc.label(), slice);
    }
    if timeline_only {
        println!(
            "\nTimeline check completed in {:.1}s",
            t0.elapsed().as_secs_f64()
        );
        return;
    }

    // =========================================================================
    // EXPERIMENT 2: Synthetic Exoplanet Population Synthesis (FGK + M-Dwarf)
    // =========================================================================
    let mut rng = StdRng::seed_from_u64(42_202_609);
    let n_fgk = if probe_mode { 8_usize } else { 40_usize };
    let n_mdw = if probe_mode { 4_usize } else { 20_usize };
    let exp2_myr = if probe_mode { 35.0 } else { 45.0 };
    let n_pop = n_fgk + n_mdw;
    let mut jobs_exp2 = Vec::with_capacity(n_pop);
    for i in 0..n_pop {
        let is_mdwarf = i >= n_fgk;
        let cfg = sample_system(&mut rng, is_mdwarf, 9_000_000 + (i as u64) * 104_729, 1.);
        jobs_exp2.push((cfg, exp2_myr, 2.0));
    }

    let t2 = Instant::now();
    let res_exp2 = run_parallel("Exp2", jobs_exp2.clone());
    report_projected_occurrence("baseline", &res_exp2);
    report_projected_occurrence("FGK", &res_exp2[..n_fgk]);
    report_projected_occurrence("M dwarfs", &res_exp2[n_fgk..]);
    if std::env::args().any(|a| a == "--sensitivity") {
        // Paired experiment: vary only initial disk mass, retaining the model floor.
        for (cfg, _, _) in &mut jobs_exp2 {
            cfg.disk_mass_mmsn = (0.5 * cfg.disk_mass_mmsn).max(0.30);
        }
        let lighter = run_parallel("Lighter", jobs_exp2);
        report_projected_occurrence("half disk mass", &lighter);
        report_paired(&res_exp2, &lighter);
    }
    println!(
        "\n[Exp 2] Completed {} x {:.0} Myr randomized exoplanet population runs in {:.1}s",
        res_exp2.len(),
        exp2_myr,
        t2.elapsed().as_secs_f64()
    );

    let fgk = &res_exp2[0..n_fgk];
    let mdw = &res_exp2[n_fgk..n_pop];

    println!("================================================================================");
    println!(
        "EXPERIMENT 2: SYNTHETIC EXOPLANET POPULATION SYNTHESIS (FGK N={n_fgk}, M-DWARF N={n_mdw}, {exp2_myr:.0} Myr)"
    );

    // 2A. Giant planet occurrence vs Metallicity (Fischer & Valenti 2005; Johnson et al. 2010)
    println!(
        "\n  [2A] Giant Planet Occurrence vs Metallicity (FGK stars, M >= 30 Me & gas >= 30%, 95% Wilson intervals):"
    );
    for (bin_label, lo, hi) in [
        ("Metal-poor ([Fe/H] < -0.15, Z < 0.71)", 0.0, 0.71),
        ("Solar      (-0.15..+0.15, Z 0.71-1.41)", 0.71, 1.41),
        ("Metal-rich ([Fe/H] > +0.15, Z > 1.41)", 1.41, 10.0),
    ] {
        let sub: Vec<&RunSummary> = fgk
            .iter()
            .filter(|r| r.metallicity >= lo && r.metallicity < hi)
            .collect();
        let with_gg = sub
            .iter()
            .filter(|r| r.planets.iter().any(|p| p.kind == BodyKind::GasGiant))
            .count();
        let with_cj = sub
            .iter()
            .filter(|r| {
                r.planets
                    .iter()
                    .any(|p| p.kind == BodyKind::GasGiant && p.a_au >= 1.0 && p.a_au <= 10.0)
            })
            .count();
        let with_hj = sub
            .iter()
            .filter(|r| {
                r.planets
                    .iter()
                    .any(|p| p.kind == BodyKind::GasGiant && p.a_au < 0.12)
            })
            .count();
        println!(
            "       {bin_label}: Any GG={} | Cold Jup(1-10AU)={} | Hot Jup(<0.12AU)={}",
            host_fraction(with_gg, sub.len()),
            host_fraction(with_cj, sub.len()),
            host_fraction(with_hj, sub.len()),
        );
    }

    // 2B. Overall FGK vs M-dwarf Occurrence Comparison
    println!("\n  [2B] Host fractions (95% Wilson intervals):");
    for (label, group) in [("FGK", fgk), ("M dwarf", mdw)] {
        let giants = group
            .iter()
            .filter(|r| r.planets.iter().any(|p| p.kind == BodyKind::GasGiant))
            .count();
        let inner = group
            .iter()
            .filter(|r| {
                r.planets
                    .iter()
                    .any(|p| p.a_au < 1. && (1.0..=4.0).contains(&p.radius_re))
            })
            .count();
        println!(
            "       {label}: Any gas giant={} | Inner 1-4 Re (<1 AU)={}",
            host_fraction(giants, group.len()),
            host_fraction(inner, group.len())
        );
    }

    // 2B-extra: Radial zone mass & planet distribution for FGK
    println!("\n  [2B-Radial] FGK Planet & Mass Distribution by Semi-Major Axis (per star):");
    for (z_lbl, lo, hi) in [
        ("0.04-0.5 AU (Close-in)", 0.04, 0.5),
        ("0.5-1.5 AU  (Earth/Venus)", 0.5, 1.5),
        ("1.5-3.0 AU  (Mars/Belt)", 1.5, 3.0),
        ("3.0-10 AU   (Gas Giants)", 3.0, 10.0),
        ("10-35 AU    (Ice Giants)", 10.0, 35.0),
    ] {
        let mut cnt = 0usize;
        let mut tot_m = 0.0;
        let mut ms = Vec::new();
        let mut h2os = Vec::new();
        for r in fgk {
            for p in &r.planets {
                if p.a_au >= lo && p.a_au < hi {
                    cnt += 1;
                    tot_m += p.mass_me;
                    ms.push(p.mass_me);
                    h2os.push(p.water_frac * 100.0);
                }
            }
        }
        println!(
            "       {z_lbl}: {:.2} pl/star | tot_M={:6.2} Me/star | med M={:6.2} Me [p90={:6.2}] | med volatiles={:4.1}%",
            cnt as f64 / fgk.len() as f64,
            tot_m / fgk.len() as f64,
            median(ms.clone()),
            percentile(ms, 0.9),
            median(h2os),
        );
    }

    // 2C. Giant Planet Orbital Distance Distribution (California Legacy Survey, Fulton et al. 2021)
    let all_fgk_giants: Vec<&BodyRecord> = fgk
        .iter()
        .flat_map(|r| r.planets.iter())
        .filter(|p| p.kind == BodyKind::GasGiant)
        .collect();
    if !all_fgk_giants.is_empty() {
        let g_n = all_fgk_giants.len() as f64;
        let b_hj = all_fgk_giants.iter().filter(|p| p.a_au < 0.12).count();
        let b_wj = all_fgk_giants
            .iter()
            .filter(|p| p.a_au >= 0.12 && p.a_au < 1.0)
            .count();
        let b_cj1 = all_fgk_giants
            .iter()
            .filter(|p| p.a_au >= 1.0 && p.a_au < 5.0)
            .count();
        let b_cj2 = all_fgk_giants
            .iter()
            .filter(|p| p.a_au >= 5.0 && p.a_au < 10.0)
            .count();
        let b_wide = all_fgk_giants.iter().filter(|p| p.a_au >= 10.0).count();
        let g_eccs: Vec<f64> = all_fgk_giants.iter().map(|p| p.ecc).collect();
        let g_ms: Vec<f64> = all_fgk_giants.iter().map(|p| p.mass_me).collect();
        println!(
            "\n  [2C] FGK Gas Giant Semi-Major Axis & Eccentricity Distribution (N_giants={}):",
            all_fgk_giants.len()
        );
        println!(
            "       Accreto       : <0.12AU={:.1}%, 0.12-1AU={:.1}%, 1-5AU={:.1}%, 5-10AU={:.1}%, >=10AU={:.1}%",
            100.0 * b_hj as f64 / g_n,
            100.0 * b_wj as f64 / g_n,
            100.0 * b_cj1 as f64 / g_n,
            100.0 * b_cj2 as f64 / g_n,
            100.0 * b_wide as f64 / g_n
        );
        println!(
            "       Mass & Ecc    : med M={:.0} Me ({:.2} Mj) [p10={:.0}, p90={:.0}] | med e={:.3} [p90={:.3}]",
            median(g_ms.clone()),
            median(g_ms.iter().map(|m| m / EARTH_MASSES_PER_JUPITER).collect()),
            percentile(g_ms.clone(), 0.1),
            percentile(g_ms, 0.9),
            median(g_eccs.clone()),
            percentile(g_eccs, 0.9)
        );
    }

    // 2D. Kepler / CKS Fulton Radius Valley (P < 100 d -> a < 0.42 * M_star^(1/3))
    println!(
        "\n  [2D] Close-in Planet Radius Distribution (P < 100 d, R = 0.5..6.0 Re) — model sample:"
    );
    let close_in: Vec<&BodyRecord> = res_exp2
        .iter()
        .flat_map(|r| {
            let a_100d = (100.0_f64 / 365.25).powf(2.0 / 3.0) * r.star_mass.cbrt();
            r.planets
                .iter()
                .filter(move |p| p.a_au < a_100d && (0.5..6.0).contains(&p.radius_re))
        })
        .collect();
    let bins = [
        (0.5, 1.0),
        (1.0, 1.3),
        (1.3, 1.6),
        (1.6, 2.0),
        (2.0, 2.5),
        (2.5, 3.2),
        (3.2, 4.5),
        (4.5, 6.0),
    ];
    println!(
        "       Total close-in (P < 100d) planets across {n_pop} systems: {}",
        close_in.len()
    );
    for (lo, hi) in bins {
        let cnt = close_in
            .iter()
            .filter(|p| p.radius_re >= lo && p.radius_re < hi)
            .count();
        let stripped = close_in
            .iter()
            .filter(|p| p.radius_re >= lo && p.radius_re < hi && p.gas_frac < 0.005)
            .count();
        let bar = "#".repeat((cnt * 40 / close_in.len().max(1)).min(40));
        let tag = if (lo - 1.6).abs() < 0.01 {
            " (observed gap region)"
        } else {
            ""
        };
        println!("       [{lo:.1}-{hi:.1} Re]: {cnt:3} (gas<0.5%={stripped:3}) {bar}{tag}");
    }

    // Also inspect wider inner zone (a < 1.0 AU) radius histogram
    let inner_1au: Vec<&BodyRecord> = res_exp2
        .iter()
        .flat_map(|r| {
            r.planets
                .iter()
                .filter(|p| p.a_au < 1.0 && (0.5..6.0).contains(&p.radius_re))
        })
        .collect();
    println!("       [Also <1.0 AU, N={}]:", inner_1au.len());
    for (lo, hi) in bins {
        let cnt = inner_1au
            .iter()
            .filter(|p| p.radius_re >= lo && p.radius_re < hi)
            .count();
        let gas_rich = inner_1au
            .iter()
            .filter(|p| p.radius_re >= lo && p.radius_re < hi && p.gas_frac >= 0.005)
            .count();
        let bar = "#".repeat((cnt * 40 / inner_1au.len().max(1)).min(40));
        println!("       [{lo:.1}-{hi:.1} Re]: {cnt:3} (gas-rich={gas_rich:3}) {bar}");
    }

    // 2E. Bulk density & water-content sanity across zones (FGK)
    let mut inner_dens = Vec::new();
    let mut inner_h2o_fgk = Vec::new();
    let mut outer_h2o_fgk = Vec::new();
    for r in fgk {
        for p in &r.planets {
            let rho_g_cm3 = 5.51 * p.mass_me / p.radius_re.max(0.1).powi(3);
            if p.a_au < 1.8 && p.gas_frac < 0.01 {
                inner_dens.push(rho_g_cm3);
                inner_h2o_fgk.push(p.water_frac * 100.0);
            } else if p.a_au > 4.0 && p.gas_frac < 0.25 {
                outer_h2o_fgk.push(p.water_frac * 100.0);
            }
        }
    }
    println!("\n  [2E] Bulk Density & Compositional Gradient (FGK):");
    println!(
        "       Gas-poor (<1.8 AU, gas<1%): med rho={:.2} g/cm^3 [p10={:.2}, p90={:.2}]",
        median(inner_dens.clone()),
        percentile(inner_dens.clone(), 0.1),
        percentile(inner_dens, 0.9)
    );
    println!(
        "       Volatile fraction: Inner (<1.8 AU, gas<1%) med={:.2}% [p90={:.2}%] | Outer (>4 AU, gas<25%) med={:.1}%",
        median(inner_h2o_fgk.clone()),
        percentile(inner_h2o_fgk, 0.9),
        median(outer_h2o_fgk)
    );

    // =========================================================================
    // EXPERIMENT 3: Deep-Time 100 Myr Convergence & Speed-Invariance Audit
    // =========================================================================
    println!("\n================================================================================");
    println!("EXPERIMENT 3: LATE EVOLUTION (2 -> 100 Myr) & SPEED INVARIANCE");
    {
        let mut sim = benchmark_system(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let checkpoints = [2.0, 5.0, 10.0, 25.0, 50.0, 100.0];
        let mut next_cp = 0usize;
        let mut reference_energy = None;
        while next_cp < checkpoints.len() {
            sim.step(0.05, 2.0);
            if sim.age_myr >= checkpoints[next_cp] {
                let snap = sim.snapshot();
                let (e_tot, l_vec) = sim.total_energy_and_ang_mom();
                if checkpoints[next_cp] == 25.0 {
                    reference_energy = Some(e_tot);
                }
                let rel_de = reference_energy.map_or_else(
                    || "—".to_owned(),
                    |e| format!("{:.2e}", ((e_tot - e) / e.abs()).abs()),
                );
                let inner_rocky_m: f64 = snap
                    .chart_bodies
                    .iter()
                    .filter(|b| b.semi_major_axis_au < 2.2 && b.mass_me >= 0.12 && b.gas_pct < 5.0)
                    .map(|b| b.mass_me)
                    .sum();
                let embryos = sim
                    .bodies
                    .iter()
                    .filter(|b| b.alive && b.total_mass_me() < 0.12)
                    .count();
                let m_tot_planets: f64 = sim
                    .bodies
                    .iter()
                    .filter(|b| b.alive)
                    .map(|b| b.total_mass_me())
                    .sum();
                println!(
                    "  t={:5.1} Myr ({:5.0} orb_yr) | gas={:5.1}% | planets={:2} (GG={}, IG={}, SN={}, R={:2}) embryos={:3} | impacts={:3} | inner_M={:5.2} Me | M_bodies={:6.1} Me | |L|={:.4e} |dE/E25|={}",
                    snap.age_myr,
                    snap.orbital_years,
                    snap.gas_fraction * 100.0,
                    snap.planet_count,
                    snap.gas_giant_count,
                    snap.ice_giant_count,
                    snap.sub_neptune_count,
                    snap.rocky_planet_count,
                    embryos,
                    snap.total_impacts,
                    inner_rocky_m,
                    m_tot_planets,
                    l_vec.length() / EARTH_MASS_IN_SOLAR,
                    rel_de
                );
                next_cp += 1;
            }
        }
    }

    // Speed invariance test: same SolarAnalog seed run to 25 Myr at 0.30x, 1.0x, 4.0x
    let base_cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
    let speed_jobs = vec![
        (base_cfg.clone(), 25.0, 0.30),
        (base_cfg.clone(), 25.0, 1.00),
        (base_cfg, 25.0, 4.00),
    ];
    let speed_res = run_parallel("Speed", speed_jobs);
    for pair in speed_res.windows(2) {
        assert_eq!(pair[0].age_myr, pair[1].age_myr);
        assert_eq!(pair[0].planets, pair[1].planets);
        assert_eq!(pair[0].total_impacts, pair[1].total_impacts);
    }
    println!("\n  Speed-Invariance Check (SolarAnalog seed=20260101 to 25 Myr):");
    for (sp, r) in [0.30, 1.00, 4.00].iter().zip(speed_res.iter()) {
        let gg = r
            .planets
            .iter()
            .filter(|p| p.kind == BodyKind::GasGiant)
            .count();
        let ig = r
            .planets
            .iter()
            .filter(|p| p.kind == BodyKind::IceGiant)
            .count();
        let rocky = r
            .planets
            .iter()
            .filter(|p| {
                matches!(
                    p.kind,
                    BodyKind::Terrestrial
                        | BodyKind::OceanWorld
                        | BodyKind::SuperEarth
                        | BodyKind::MagmaWorld
                )
            })
            .count();
        let tot_gg_m: f64 = r
            .planets
            .iter()
            .filter(|p| p.kind == BodyKind::GasGiant)
            .map(|p| p.mass_me)
            .sum();
        println!(
            "    speed={sp:4.2}x | orb_yr={:5.1} | planets={:2} (GG={gg}, IG={ig}, R={rocky}) | embryos={:3} | GG_mass={:6.1} Me | impacts={:3}",
            r.orbital_years,
            r.planets.len(),
            r.unmerged_embryos,
            tot_gg_m,
            r.total_impacts
        );
    }

    println!(
        "\nTotal benchmark wall-clock time: {:.1}s",
        t0.elapsed().as_secs_f64()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_zero_event_samples_are_distinct() {
        assert_eq!(host_fraction(0, 0), "no hosts sampled");
        assert_eq!(host_fraction(0, 20), "0/20 (0.0%, 0.0–16.1%)");
        assert_eq!(host_fraction(20, 20), "20/20 (100.0%, 83.9–100.0%)");
        assert_eq!(median(vec![]).to_string(), "—");
        assert_eq!(median(vec![0.]).0, Some(0.));
        assert_eq!(percentile(vec![10., 2., 4.], 0.25).0, Some(3.));
    }

    #[test]
    fn fixed_host_mix_uses_within_group_variation() {
        let mut hosts = vec![run_single(SimConfig::default(), 0., 1.); 6];
        hosts[1].star_mass = 0.3;
        hosts[4].star_mass = 0.2;
        let (rate, se) = stratified_estimate(&hosts, &[100., 0., 100., 100., 0., 100.]);
        assert!((rate - 200. / 3.).abs() < 1e-10);
        assert_eq!(se, 0.);
        let (_, se) = stratified_estimate(&hosts, &[100., 0., 100., 100., 60., 100.]);
        assert!((se - 10.).abs() < 1e-10);
    }

    #[test]
    fn projected_counts_keep_multiple_planets_and_half_open_bins() {
        let mut run = run_single(SimConfig::default(), 0., 1.);
        let sim = Simulation::new(SimConfig::default());
        for axis in [2., 4., 8., 32.] {
            let mut planet = body_to_record(&sim.bodies[0], 1., 2.);
            planet.a_au = axis;
            planet.mass_me = 50.;
            run.planets.push(planet);
        }
        let runs = &[run];
        assert_eq!(projected_counts(runs, 2., 8.), vec![160.]);
        assert_eq!(projected_counts(runs, 8., 32.), vec![80.]);
        let mut pair = runs[0].planets[..2].to_vec();
        pair[0].a_au = 0.01;
        pair[1].a_au = 0.04;
        let sc = compute_mass_concentration_sc(&[&pair[0], &pair[1]]).unwrap();
        assert!((sc - 1. / 2_f64.log10().powi(2)).abs() < 1e-10);
    }

    #[test]
    fn smoke_check_every_preset_and_a_mid_step_moon_formation() {
        for preset in PRESETS {
            run_single(SimConfig::for_scenario(preset), 0.185, 2.);
        }
        run_single(discovery_system(90_000_122, DISCOVERY_SCALE), 3.1, 2.);
    }
}
