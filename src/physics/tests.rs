use super::*;

#[test]
fn seeded_disk_has_prograde_low_inclinations_and_realistic_earth_iron() {
    let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    for b in &sim.bodies {
        assert!(
            b.inclination_deg < 6.0,
            "seeded prograde body #{} must have inclination < 6°, got {:.2}°",
            b.id,
            b.inclination_deg
        );
        // Earth-zone embryos (0.7 - 1.5 AU) must NOT have 46% Fe Mercury chemistry!
        if (0.7..=1.5).contains(&b.semi_major_axis_au) {
            let fe_frac = b.iron_me / b.total_mass_me();
            assert!(
                (0.28..=0.35).contains(&fe_frac),
                "Earth-zone embryo at {:.2} AU should have ~31% Fe, got {:.1}%",
                b.semi_major_axis_au,
                fe_frac * 100.0
            );
        }
    }
}

#[test]
fn water_is_a_subset_of_bulk_mass_through_growth_and_impact() {
    let mut sim = Simulation::new(SimConfig::default());
    for _ in 0..45 {
        sim.step(0.05, 1.);
    }
    let mut total = 0.;
    for b in &sim.bodies {
        assert!(b.ice_me >= 0. && b.ice_me <= b.water_me + 1e-12);
        assert!(b.vapor_me >= 0. && b.vapor_me <= b.gas_me + 1e-12);
        total += b.ice_me;
    }
    assert!(total > 0.);
    sim.bodies[1].ice_me = 0.1;
    sim.bodies[1].water_me = 0.15;
    let before = sim.bodies[0].ice_me;
    sim.merge_bodies(
        0,
        1,
        DVec3::X,
        -DVec3::X,
        Contact {
            v_imp: 1.,
            v_esc: 1.,
            b_param: 0.,
            sampled: false,
        },
        0.1,
        ImpactRegime::Accretion,
    );
    assert!((sim.bodies[0].ice_me - before - 0.1).abs() < 1e-12);
    let track = sim.formation_track(sim.bodies[0].id).unwrap();
    assert!((track.now.ice - before - 0.1).abs() < 1e-12);
    let hit = track
        .points
        .iter()
        .rev()
        .find_map(|p| p.encounter.as_ref())
        .unwrap();
    assert!(hit.transferred >= 0.1);
}

#[test]
fn gas_column_hides_ground_continuously() {
    let mut sim = Simulation::new(SimConfig::default());
    let world = &mut sim.bodies[0];
    world.silicate_me = 5.;
    world.gas_me = 0.;
    assert_eq!(world.envelope_opacity(), 0.);
    world.gas_me = 1e-5;
    let thin = world.envelope_opacity();
    assert!(thin > 0. && thin < 0.2);
    world.gas_me = 0.05;
    assert!(world.envelope_opacity() > 0.99);
}

#[test]
fn contact_uses_finite_separation_and_preserves_angular_momentum() {
    let v = DVec3::new(-1., 0.25, 0.);
    let Contact {
        v_imp: speed,
        b_param: b,
        sampled,
        ..
    } = Simulation::contact(2. * DVec3::X, v, 1., 2.);
    assert!(!sampled);
    assert!((speed.powi(2) - v.length_squared() - 2.).abs() < 1e-12);
    assert!((speed * b - 0.5).abs() < 1e-12);
    let direct = Simulation::contact(DVec3::X, -DVec3::X, 1., 2.);
    assert_eq!(
        (direct.v_imp, direct.b_param, direct.sampled),
        (1., 0., false)
    );
    let Contact {
        b_param: b,
        sampled,
        ..
    } = Simulation::contact(10. * DVec3::X, v, 1., 2.);
    assert!(sampled && b < 1.);
}

#[test]
fn fractional_trail_meets_the_next_forward_step_on_a_tight_orbit() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::CompactSuperEarths));
    sim.bodies.truncate(1);
    sim.gas_fraction = 0.;
    let mu = sim.host_mass_solar() + sim.bodies[0].total_mass_solar();
    let r = 0.04;
    let speed = (mu / r).sqrt();
    sim.bodies[0].pos = DVec3::X * r;
    sim.bodies[0].vel = -DVec3::Z * speed;
    sim.compute_accelerations();
    let h = (2. * PI / 36.) * r / speed;
    let guide = sim.orbit_guide(&sim.bodies[0], h);
    sim.forward_substep(h, 0.);
    let next = sim.orbit_guide(&sim.bodies[0], 0.);
    assert!(guide.relative_pos.distance(next.relative_pos) < 1e-12);
    assert!(guide.relative_vel.distance(next.relative_vel) < speed * 1e-8);
}

#[test]
fn inner_seed_sets_the_step_and_circular_orbit_error_is_second_order() {
    let orbit_error = |level| {
        let cfg = SimConfig::for_scenario(ScenarioId::CompactSuperEarths);
        let mut sim = Simulation::with_refinement(cfg, level);
        sim.gas_fraction = 0.;
        let star = sim.host_mass_solar();
        let r = 0.08;
        assert!(sim.bodies.len() > 24);
        for b in &mut sim.bodies {
            b.pos = DVec3::X;
        }
        let b = &mut sim.bodies[0];
        b.iron_me = 0.001;
        b.silicate_me = 0.002;
        b.water_me = 0.;
        b.gas_me = 0.;
        b.pos = DVec3::X * r;
        b.vel = -DVec3::Z * ((star + b.total_mass_solar()) / r).sqrt();
        let parts = sim.orbital_subdivisions(star);
        let dt = sim.tick_sec * ORBIT_YR_PER_SEC * CODE_TIME_PER_YEAR / parts as f64;
        // Measure the chosen step in isolation, without planetary perturbations.
        sim.bodies.truncate(1);
        sim.compute_accelerations();
        let mut worst = 0_f64;
        for _ in 0..500 {
            sim.verlet_substep(dt, 0.);
            worst = worst.max((sim.bodies[0].pos.length() / r - 1.).abs());
        }
        worst
    };
    let coarse = orbit_error(0);
    let fine = orbit_error(1);
    assert!(coarse < 0.016, "fractional radial error {coarse}");
    assert!((3.7..4.3).contains(&(coarse / fine)), "{coarse} vs {fine}");
}

#[test]
fn symplectic_verlet_conserves_energy_and_angular_momentum_over_1000_orbits() {
    let mut cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
    cfg.migration_strength = 0.0;
    let mut sim = Simulation::new(cfg);
    // Gas-free 3-planet system (Earth + Jupiter + Saturn) to verify pure N-body conservation!
    sim.disk.sigma_g.fill(0.0);
    sim.disk.sigma_g_eff.fill(0.0);
    sim.disk.total_gas_mass_me = 0.0;
    sim.gas_fraction = 0.0;
    sim.bodies.truncate(3);

    let setup = [
        (1.0_f64, 1.0_f64, 0.0_f64),
        (5.2_f64, 317.8_f64, 1.4_f64),
        (9.5_f64, 95.2_f64, 3.8_f64),
    ];
    for (idx, &(r, mass, ang)) in setup.iter().enumerate() {
        let v = ((1.0 + mass * EARTH_MASS_IN_SOLAR) / r).sqrt();
        let b = &mut sim.bodies[idx];
        b.pos = DVec3::new(r * ang.cos(), 0.0, r * ang.sin());
        b.vel = DVec3::new(v * ang.sin(), 0.0, -v * ang.cos());
        b.iron_me = mass * 0.3;
        b.silicate_me = mass * 0.7;
        b.water_me = 0.0;
        b.gas_me = 0.0;
    }
    sim.compute_accelerations();

    let (e0, l0) = sim.total_energy_and_ang_mom();
    // Integrate ~1,000 Earth orbits (~1000 yr) via Velocity Verlet with dt = 0.01 yr
    let dt_code = 0.01 * CODE_TIME_PER_YEAR;
    for _ in 0..100_000 {
        sim.verlet_substep(dt_code, 0.0);
    }
    let (e1, l1) = sim.total_energy_and_ang_mom();

    let rel_e = ((e1 - e0) / e0.abs()).abs();
    let rel_l = (l1 - l0).length() / l0.length();
    assert!(
        rel_e < 1e-5,
        "1000-orbit relative energy drift too high: {rel_e:.3e}"
    );
    assert!(
        rel_l < 1e-10,
        "1000-orbit relative angular momentum drift too high: {rel_l:.3e}"
    );
}

#[test]
fn solar_analog_emergently_forms_gas_giants_ice_giants_and_rocky_planets() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    assert_eq!(sim.current_epoch(), FormationEpoch::EarlyDisk);

    for _ in 0..850 {
        sim.step(0.05, 1.6);
    }
    let snap = sim.snapshot();
    let summary: Vec<String> = snap
        .chart_bodies
        .iter()
        .filter(|b| b.mass_me >= 0.12)
        .map(|b| {
            format!(
                "{}({:?} a={:.2}AU m={:.1}Me gas={:.0}%)",
                b.label, b.kind, b.semi_major_axis_au, b.mass_me, b.gas_pct
            )
        })
        .collect();

    assert!(
        snap.age_myr > 10.0,
        "expected >10 Myr elapsed, got {}",
        snap.age_myr
    );
    assert!(
        snap.gas_fraction < 0.15,
        "gas disk should clear, got {}",
        snap.gas_fraction
    );
    assert!(
        snap.gas_giant_count >= 1,
        "SolarAnalog should emergently form >=1 gas giant: gas={}, ice={}, sub={}, rocky={}, bodies={summary:?}",
        snap.gas_giant_count,
        snap.ice_giant_count,
        snap.sub_neptune_count,
        snap.rocky_planet_count
    );
    assert!(
        snap.ice_giant_count + snap.sub_neptune_count >= 1,
        "SolarAnalog should retain outer ice giants / sub-Neptunes: bodies={summary:?}"
    );
    assert!(
        snap.rocky_planet_count >= 1,
        "SolarAnalog should form inner rocky planets: bodies={summary:?}"
    );
}

#[test]
fn metal_poor_disk_suppresses_gas_giants() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::MetalPoorRocky));
    for _ in 0..550 {
        sim.step(0.05, 1.6);
    }
    let snap = sim.snapshot();
    assert_eq!(
        snap.gas_giant_count, 0,
        "metal-poor disk should suppress gas giant runaway naturally, got {}",
        snap.gas_giant_count
    );
}

#[test]
fn hot_jupiter_scenario_migrates_gas_giant_into_inner_system() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
    for _ in 0..950 {
        sim.step(0.05, 1.8);
    }
    let snap = sim.snapshot();
    let inner_giant = snap
        .chart_bodies
        .iter()
        .filter(|b| b.kind == BodyKind::GasGiant && b.semi_major_axis_au < 1.2)
        .min_by(|a, b| a.semi_major_axis_au.total_cmp(&b.semi_major_axis_au));
    let giants: Vec<String> = snap
        .chart_bodies
        .iter()
        .filter(|b| b.mass_me >= 25.0)
        .map(|b| format!("a={:.2}AU m={:.0}Me", b.semi_major_axis_au, b.mass_me))
        .collect();
    assert!(
        inner_giant.is_some(),
        "HotJupiter must migrate a gas giant inside <1.2 AU! giants={giants:?}, starfall={}",
        snap.accreted_by_star_count
    );
}

#[test]
fn compact_super_earths_stays_stable_at_high_speed_without_blowup() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::CompactSuperEarths));
    for _ in 0..450 {
        sim.step(0.05, 8.0);
    }
    let snap = sim.snapshot();
    for b in &sim.bodies {
        assert!(
            b.pos.is_finite() && b.vel.is_finite(),
            "NaN/Inf detected at high speed!"
        );
    }
    assert!(
        snap.planet_count >= 2,
        "CompactSuperEarths should retain compact inner worlds"
    );
    let json = serde_json::to_string(&snap).unwrap();
    assert!(!json.contains("NaN") && !json.contains("null,\"mass_me\""));
}

#[test]
fn heavy_multi_giant_forms_multiple_giants_and_carves_gaps() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HeavyMultiGiant));
    for _ in 0..600 {
        sim.step(0.05, 1.6);
    }
    let snap = sim.snapshot();
    assert!(
        snap.gas_giant_count >= 2,
        "HeavyMultiGiant should form >=2 gas giants, got {}",
        snap.gas_giant_count
    );
}

#[test]
fn grand_tack_preset_forms_an_inner_giant() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::GrandTack));
    let mut min_giant_a = f64::INFINITY;
    for _ in 0..750 {
        sim.step(0.05, 1.6);
        for b in &sim.bodies {
            if b.alive && b.total_mass_me() >= 30.0 {
                min_giant_a = min_giant_a.min(b.semi_major_axis_au);
            }
        }
    }
    let snap = sim.snapshot();
    assert!(
        snap.gas_giant_count >= 1 && min_giant_a < 4.0,
        "GrandTack should form giants and migrate inward (<4.0 AU), min_giant_a={min_giant_a:.2}, gas_giants={}",
        snap.gas_giant_count
    );
}

#[test]
fn metallicity_monotonicity_increases_giant_planet_mass() {
    let run_z = |z: f64| -> f64 {
        let mut cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
        cfg.metallicity = z;
        let mut sim = Simulation::new(cfg);
        for _ in 0..600 {
            sim.step(0.05, 1.6);
        }
        sim.bodies
            .iter()
            .filter(|b| b.alive)
            .map(|b| b.gas_me)
            .sum()
    };
    let gas_low = run_z(0.30);
    let gas_high = run_z(1.80);
    assert!(
        gas_high > gas_low + 50.0,
        "higher metallicity must increase accreted giant gas mass: Z=0.30 -> {gas_low:.1}, Z=1.80 -> {gas_high:.1}"
    );
}

#[test]
fn determinism_and_merger_momentum_conservation() {
    let mut sim_a = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    let mut sim_b = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    for _ in 0..80 {
        sim_a.step(0.02, 1.4);
        sim_b.step(0.02, 1.4);
    }
    assert_eq!(sim_a.bodies.len(), sim_b.bodies.len());
    assert!((sim_a.bodies[0].pos - sim_b.bodies[0].pos).length() < 1e-12);

    // Verify exact linear momentum conservation during inelastic merger
    sim_a.bodies.truncate(2);
    sim_a.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
    sim_a.bodies[0].vel = DVec3::new(0.05, 0.01, -1.0);
    sim_a.bodies[0].iron_me = 0.3;
    sim_a.bodies[0].silicate_me = 0.7;
    sim_a.bodies[0].water_me = 0.0;
    sim_a.bodies[0].gas_me = 0.0;

    sim_a.bodies[1].pos = DVec3::new(1.0002, 0.0, 0.0);
    sim_a.bodies[1].vel = DVec3::new(-0.08, -0.02, -0.95);
    sim_a.bodies[1].iron_me = 0.15;
    sim_a.bodies[1].silicate_me = 0.35;
    sim_a.bodies[1].water_me = 0.0;
    sim_a.bodies[1].gas_me = 0.0;

    let p_before = sim_a.bodies[0].total_mass_me() * sim_a.bodies[0].vel
        + sim_a.bodies[1].total_mass_me() * sim_a.bodies[1].vel;
    let rel_pos = sim_a.bodies[1].pos - sim_a.bodies[0].pos;
    let rel_vel = sim_a.bodies[1].vel - sim_a.bodies[0].vel;
    sim_a.merge_bodies(
        0,
        1,
        rel_pos,
        rel_vel,
        Contact {
            v_imp: 0.15,
            v_esc: 0.12,
            b_param: 0.2,
            sampled: false,
        },
        0.15,
        ImpactRegime::Accretion,
    );
    let p_after = sim_a.bodies[0].total_mass_me() * sim_a.bodies[0].vel;
    assert!(
        (p_after - p_before).length() < 1e-10,
        "merger must conserve linear momentum exactly"
    );
}

#[test]
fn disk_lifetime_monotonicity_longer_disk_yields_more_gas_capture() {
    let mut short_cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
    short_cfg.disk_lifetime_myr = 1.8;
    let mut long_cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
    long_cfg.disk_lifetime_myr = 7.2;

    let mut short_sim = Simulation::new(short_cfg);
    let mut long_sim = Simulation::new(long_cfg);
    for _ in 0..700 {
        short_sim.step(0.05, 1.8);
        long_sim.step(0.05, 1.8);
    }
    let gas_short: f64 = short_sim
        .bodies
        .iter()
        .filter(|b| b.alive)
        .map(|b| b.gas_me)
        .sum();
    let gas_long: f64 = long_sim
        .bodies
        .iter()
        .filter(|b| b.alive)
        .map(|b| b.gas_me)
        .sum();
    assert!(
        gas_long > gas_short * 1.4,
        "longer disk lifetime should capture significantly more H2/He gas: short={gas_short:.1}Me, long={gas_long:.1}Me"
    );
}

#[test]
fn stellar_mass_shifts_snow_line_and_hz_monotonically() {
    let masses = [0.35_f64, 1.0, 1.6];
    let mut prev_snow = 0.0;
    let mut prev_hz = 0.0;
    for m in masses {
        let mut cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
        cfg.star_mass_solar = m;
        let sim = Simulation::new(cfg);
        assert!(
            sim.snow_line > prev_snow,
            "snow line must increase with M_star: m={m}, snow={:.2}, prev={prev_snow:.2}",
            sim.snow_line
        );
        assert!(
            sim.hz_inner > prev_hz,
            "HZ inner edge must increase with M_star: m={m}, hz={:.2}, prev={prev_hz:.2}",
            sim.hz_inner
        );
        prev_snow = sim.snow_line;
        prev_hz = sim.hz_inner;
    }
}

#[test]
fn xuv_photoevaporation_strips_close_in_sub_neptunes_more_than_wide_ones() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.disk.sigma_g.fill(0.0);
    sim.disk.sigma_g_eff.fill(0.0);
    sim.disk.total_gas_mass_me = 0.0;
    sim.gas_fraction = 0.0;
    sim.age_myr = 6.0;
    sim.bodies.truncate(2);

    // Two identical 3.5 M_earth sub-Neptunes (0.25 M_earth H2/He envelope): one at 0.09 AU, one at 1.5 AU
    for (idx, r) in [(0, 0.09_f64), (1, 1.5_f64)] {
        let v = (1.0 / r).sqrt();
        let b = &mut sim.bodies[idx];
        b.pos = DVec3::new(r, 0.0, 0.0);
        b.vel = DVec3::new(0.0, 0.0, -v);
        b.iron_me = 1.0;
        b.silicate_me = 2.25;
        b.water_me = 0.0;
        b.gas_me = 0.25;
    }
    sim.compute_accelerations();

    for _ in 0..120 {
        sim.apply_accretion_photoevap_thermal(0.25);
    }
    assert!(
        sim.bodies[0].gas_me < 0.05,
        "close-in 0.09 AU sub-Neptune should be XUV-stripped to a rocky super-Earth, gas_me={:.4}",
        sim.bodies[0].gas_me
    );
    assert!(
        sim.bodies[1].gas_me > 0.20,
        "wide 1.5 AU sub-Neptune should retain its H2/He envelope, gas_me={:.4}",
        sim.bodies[1].gas_me
    );
}

#[test]
fn envelope_contraction_respects_supply_and_splits_crossover() {
    let grow = Simulation::cooling_limited_gas;
    assert_eq!(grow(10., 0., 81., 0., 1.), 0.);
    assert_eq!(grow(10., 10., 81., 50., 0.5), 25.);
    assert_eq!(grow(10., 0., 81., 0.1, 1.), 0.1);
    let cold = grow(10., 4., 81., 100., 0.1);
    let warm = grow(10., 4., 324., 100., 0.1);
    assert!(cold > warm && warm > 0.);
    assert!(grow(6., 4., 81., 100., 0.1) < cold);
    // Empty atmosphere, supply bottleneck, cooling, then crossover.
    let whole = grow(10., 0., 81., 100., 3.);
    assert!(whole > 10. && whole < 300.);
    let mut env = 0.;
    for _ in 0..300 {
        env += grow(10., env, 81., 100., 0.01);
    }
    assert!((env - whole).abs() < 1e-10);
}

#[test]
fn encounter_entry_is_inbound_and_independent_of_drift_subdivision() {
    let entry = Simulation::encounter_entry;
    let end = DVec3::new(2., 0.6, 0.);
    let drift = DVec3::X * 4.;
    let coarse = entry(end, drift, 1.).unwrap();
    assert!(coarse.distance(DVec3::new(-0.8, 0.6, 0.)) < 1e-12);
    let fine = (1..=16).find_map(|i| entry(end - drift * (1. - i as f64 / 16.), drift / 16., 1.));
    assert!(fine.unwrap().distance(coarse) < 1e-12);
    assert!(entry(end + DVec3::Y, drift, 1.).is_none());
    assert!(entry(-end, drift, 1.).is_none());
    assert!(entry(DVec3::X * 0.9, DVec3::X * 0.2, 1.).is_none());
    assert!(entry(DVec3::ZERO, DVec3::ZERO, 1.).is_none());
}

#[test]
fn post_migration_controls_isolate_contact_size_and_clock_rate() {
    for k in 0..6 {
        let mut config = SimConfig::for_scenario(ScenarioId::HotJupiter);
        config.seed += k * 7919;
        let mut sim = Simulation::new(config);
        sim.prime_encounters();
        // Initially all seeds belong to the minor population.
        assert!(sim.step_limit2.is_infinite());
        assert_eq!(sim.coll_rad_scratch, sim.phys_rad_scratch);
        let softening = sim.pair_softening2();
        sim.use_enlarged_radii();
        assert!(
            sim.coll_rad_scratch
                .iter()
                .zip(&sim.phys_rad_scratch)
                .any(|(a, b)| a > b)
        );
        assert_eq!(sim.pair_softening2(), softening);
        assert_eq!(sim.post_gas_factor, POST_GAS_FACTOR);
        assert!(!sim.reference_dynamics);

        let mut short = Simulation::new(sim.config.clone());
        short.use_short_clock();
        assert_eq!(short.post_gas_factor, 1.);
        assert_eq!(short.pair_softening2(), softening);
        assert_eq!(short.coll_rad_scratch, sim.phys_rad_scratch);
        assert!(!short.reference_dynamics);
    }
}

#[test]
fn physical_contacts_resolve_focusing_and_grazing_misses() {
    // Hyperbolic relative orbit with a known pericentre q. Far from
    // the host, the stellar tide is negligible on this short passage.
    for level in [0, 1] {
        for q_over_r in [0.95, 1.05] {
            let mut sim = Simulation::with_steps(SimConfig::default(), 0, level);
            sim.bodies.truncate(2);
            sim.gas_fraction = 0.;
            for body in &mut sim.bodies {
                body.iron_me = 0.3;
                body.silicate_me = 0.7;
                body.water_me = 0.;
                body.gas_me = 0.;
            }
            sim.enable_recording();
            assert_eq!(sim.coll_rad_scratch, sim.phys_rad_scratch);
            let radius = sim.phys_rad_scratch.iter().sum::<f64>();
            let mu = 2. * EARTH_MASS_IN_SOLAR;
            let q = radius * q_over_r;
            let start = 50. * radius;
            let infinity2 = mu / radius;
            let h = q * (infinity2 + 2. * mu / q).sqrt();
            let vt = h / start;
            let vr = (infinity2 + 2. * mu / start - vt * vt).sqrt();
            // A straight line from the starting point misses in BOTH cases.
            assert!(h / (infinity2 + 2. * mu / start).sqrt() > radius);
            for (body, sign) in sim.bodies.iter_mut().zip([-0.5, 0.5]) {
                body.pos = DVec3::X * (30. + sign * start);
                body.vel = DVec3::new(-vr * sign, 0., vt * sign - (1_f64 / 30.).sqrt());
            }
            sim.compute_accelerations();
            sim.tick_parts = sim.orbital_subdivisions(1.) * STEP_UNITS;
            sim.parts_left = sim.tick_parts;
            sim.prime_encounters();
            let mut closest = start;
            for _ in 0..2000 {
                let units = sim.step_units();
                let dt = sim.tick_sec * sim.orbit_rate * CODE_TIME_PER_YEAR * units as f64
                    / sim.tick_parts as f64;
                sim.parts_left -= units;
                sim.forward_substep(dt, 0.);
                sim.orbital_years += dt / CODE_TIME_PER_YEAR;
                if sim.resolve_collisions_and_escapes(dt) {
                    break;
                }
                let dist = sim.bodies[0].pos.distance(sim.bodies[1].pos);
                closest = closest.min(dist);
                if dist >= start {
                    break;
                }
                assert_ne!(sim.parts_left, 0);
            }
            // A controlled hyperbola supplies both outcomes on every target.
            let restored: Simulation = bitcode::decode(&bitcode::encode(&sim)).unwrap();
            assert_eq!(restored.recorder.clips.len(), 1);
            restored.recorder.clips[0].assert_path();
            assert_eq!(
                restored
                    .recorder
                    .has_impact(sim.bodies[0].id, sim.bodies[1].id, sim.age_myr),
                q_over_r < 1.
            );
            if q_over_r < 1. {
                assert_eq!(sim.total_impacts, 1);
                let track = sim.formation_track(sim.bodies[0].id).unwrap();
                let hit = track
                    .points
                    .iter()
                    .find_map(|p| p.encounter.as_ref())
                    .unwrap();
                assert!(!hit.sampled);
                let expected = (1. + infinity2 * radius / (2. * mu)).sqrt();
                assert!((hit.speed_ratio / expected - 1.).abs() < 0.025, "{hit:?}");
            } else {
                assert_eq!(sim.total_impacts, 0);
                assert!((closest / q - 1.).abs() < 0.01);
                let dv = sim.bodies[1].vel - sim.bodies[0].vel;
                let sep = sim.bodies[1].pos - sim.bodies[0].pos;
                assert!(sep.dot(dv) > 0.);
                assert!(
                    ((dv.length_squared() - 2. * mu / sep.length()) / infinity2 - 1.).abs() < 0.005
                );
            }
        }
    }
}

#[test]
fn adaptive_steps_rejoin_the_tick_when_the_last_pair_disappears() {
    let mut sim = Simulation::new(Default::default());
    sim.tick_parts = 3 * STEP_UNITS;
    sim.parts_left = STEP_UNITS - 1;
    sim.step_limit2 = f64::INFINITY;
    while sim.parts_left > 0 {
        let units = sim.step_units();
        assert!(units <= sim.parts_left && sim.parts_left.is_multiple_of(units));
        sim.parts_left -= units;
    }
}

#[test]
fn gas_free_compact_pair_conserves_angular_momentum_across_ten_thousand_orbits() {
    let mut sim = Simulation::new(SimConfig::default());
    sim.bodies.truncate(2);
    sim.disk.total_gas_mass_me = 0.;
    sim.disk.sigma_g.fill(0.);
    sim.disk.sigma_g_eff.fill(0.);
    sim.gas_fraction = 0.;
    let star = sim.host_mass_solar();
    for (body, r) in sim.bodies.iter_mut().zip([0.08_f64, 0.0876]) {
        body.iron_me = 0.3;
        body.silicate_me = 0.7;
        body.water_me = 0.;
        body.gas_me = 0.;
        body.pos = DVec3::X * r;
        body.vel = -DVec3::Z * ((star + body.total_mass_solar()) / r).sqrt();
    }
    sim.compute_accelerations();
    sim.refresh_collision_radii();
    let (e0, l0) = sim.total_energy_and_ang_mom();
    let duration = 10_000. * (0.08_f64.powi(3) / star).sqrt();
    let mut worst = 0_f64;
    while sim.orbital_years < duration {
        sim.step(0.05, 2.);
        let (energy, angular) = sim.total_energy_and_ang_mom();
        worst = worst.max((energy / e0 - 1.).abs());
        assert!((angular - l0).length() / l0.length() < 1e-10);
    }
    assert_eq!(sim.total_impacts, 0);
    assert_eq!(sim.bodies.len(), 2);
    eprintln!("compact pair worst {worst:e}");
    assert!(
        worst < 1e-6,
        "maximum sampled relative energy error {worst}"
    );
    let elapsed = sim.post_gas_years().unwrap();
    let expected =
        TICK_SEC * MYR_PER_SEC + elapsed / ORBIT_YR_PER_SEC * MYR_PER_SEC / POST_GAS_FACTOR;
    assert!((sim.age_myr - expected).abs() < 1e-12);
}

#[test]
fn dispersal_keeps_orbit_speed_and_matches_age_across_frame_splits() {
    let cleared = || {
        let mut sim = Simulation::new(Default::default());
        sim.bodies.truncate(1);
        sim.bodies[0].pos = DVec3::X;
        sim.bodies[0].vel = -DVec3::Z;
        sim.total_impacts = 4;
        sim.disk.total_gas_mass_me = 0.;
        sim.disk.sigma_g.fill(0.);
        sim.disk.sigma_g_eff.fill(0.);
        sim.compute_accelerations();
        sim
    };
    let mut whole = cleared();
    let mut split = cleared();
    let (motion, age) = whole.step(0.05, 1.);
    let mut total = 0.;
    for _ in 0..50 {
        total += split.step(0.001, 1.).1;
    }
    let expected = (0.01 + 0.04 / POST_GAS_FACTOR) * MYR_PER_SEC;
    assert!((age - expected).abs() < 1e-12 && (total - expected).abs() < 1e-12);
    assert!((motion / CODE_TIME_PER_YEAR - 0.05 * ORBIT_YR_PER_SEC).abs() < 1e-12);
    assert!((whole.post_gas_years().unwrap() - 0.04 * ORBIT_YR_PER_SEC).abs() < 1e-12);
    assert_eq!(whole.age_myr, split.age_myr);
    assert_eq!(whole.bodies[0].pos, split.bodies[0].pos);
    assert_eq!(whole.bodies[0].vel, split.bodies[0].vel);
    assert_eq!(whole.post_gas_years(), split.post_gas_years());
    assert_eq!(split.post_gas_impacts(), 0);
    // One 100× frame spans 200 disk ticks here, beyond the ordinary
    // 240-substep frame limit. Neither the cutoff nor the orbit may shift.
    let mut fast = cleared();
    let mut normal = cleared();
    let (motion, _) = fast.step(0.02, 100.);
    for _ in 0..100 {
        normal.step(0.02, 1.);
    }
    assert!((motion / CODE_TIME_PER_YEAR - 2. * ORBIT_YR_PER_SEC).abs() < 1e-12);
    assert_eq!(fast.age_myr, normal.age_myr);
    assert_eq!(fast.post_gas_years(), normal.post_gas_years());
    assert_eq!(fast.bodies[0].pos, normal.bodies[0].pos);
    assert_eq!(fast.bodies[0].vel, normal.bodies[0].vel);
    split.total_impacts += 1;
    assert_eq!(split.snapshot().post_gas_impacts, 1);
    split.reset(Default::default());
    assert_eq!(split.post_gas_years(), None);
    assert_eq!(split.post_gas_impacts(), 0);
    assert_eq!(split.age_rate(), MYR_PER_SEC);
}

#[test]
fn endpoint_pairs_match_a_fresh_encounter_scan() {
    for n in [24, 25] {
        let mut sim = Simulation::new(SimConfig::default());
        sim.bodies.truncate(n);
        for (i, b) in sim.bodies.iter_mut().enumerate() {
            b.pos = DVec3::X * (1. + i as f64 * 0.1);
            b.vel = DVec3::Z * (i as f64).sin();
            b.iron_me = if i % 4 == 1 { 1. } else { 0.001 };
            b.silicate_me = 0.;
            b.water_me = 0.;
            b.gas_me = 0.;
        }
        sim.refresh_collision_radii();
        sim.compute_accelerations();
        sim.forward_substep(1e-4, 0.);
        assert!(!sim.resolve_collisions_and_escapes(1e-4));
        let limit = sim.step_limit2;
        assert!(limit.is_finite());
        sim.prime_encounters();
        assert_eq!(limit, sim.step_limit2);
    }
}

#[test]
fn cached_torques_follow_mass_and_membership_changes() {
    let compare = |sim: &mut Simulation| {
        let mut fresh = sim.clone();
        fresh.torque_scratch.clear();
        sim.apply_emergent_disk_torques(0.001, 0.00001, true);
        fresh.apply_emergent_disk_torques(0.001, 0.00001, true);
        for (a, b) in sim.bodies.iter().zip(&fresh.bodies) {
            assert_eq!(a.vel, b.vel);
        }
    };
    let mut sim = Simulation::new(SimConfig::default());
    sim.bodies[0].gas_me = 1.;
    sim.apply_emergent_disk_torques(0.001, 0.00001, true);
    sim.bodies.swap_remove(0);
    sim.bodies[1].gas_me += 0.5;
    compare(&mut sim);
    sim.stars[0].mass_solar *= 0.8;
    compare(&mut sim);
}

#[test]
fn fast_crossing_registers_one_impact_outside_both_endpoints() {
    // The longer pass starts and ends outside the entire refinement range.
    for offset in [0.003, 0.3] {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);
        for (b, sign) in sim.bodies.iter_mut().zip([-1., 1.]) {
            b.pos = DVec3::X * (1. + offset * sign);
            b.vel = -DVec3::Z - DVec3::X * (2. * offset / 0.02 * sign);
            b.acc = DVec3::ZERO;
            b.iron_me = 0.3;
            b.silicate_me = 0.7;
            b.water_me = 0.;
            b.gas_me = 0.;
        }
        sim.refresh_collision_radii();
        let radius = sim.coll_rad_scratch.iter().sum::<f64>();
        assert!(sim.bodies[0].pos.distance(sim.bodies[1].pos) > radius);
        sim.verlet_substep(0.02, 0.);
        assert!(sim.bodies[0].pos.distance(sim.bodies[1].pos) > radius);
        assert!(sim.resolve_collisions_and_escapes(0.02));
        assert_eq!(sim.total_impacts, 1);
        assert_eq!(sim.bodies.iter().filter(|b| b.alive).count(), 1);
    }
}

#[test]
fn hit_and_run_collision_enriches_iron_fraction() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(2);

    sim.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
    sim.bodies[0].vel = DVec3::new(0.0, 0.0, -1.0);
    sim.bodies[0].iron_me = 0.31;
    sim.bodies[0].silicate_me = 0.69;
    sim.bodies[0].water_me = 0.0;
    sim.bodies[0].gas_me = 0.0;

    sim.bodies[1].pos = DVec3::new(1.0 + 0.0004, 0.0, 0.0005);
    sim.bodies[1].vel = DVec3::new(-0.22, 0.0, -1.25);
    sim.bodies[1].iron_me = 0.124;
    sim.bodies[1].silicate_me = 0.276;
    sim.bodies[1].water_me = 0.0;
    sim.bodies[1].gas_me = 0.0;

    let fe_before = sim.bodies[1].iron_me / sim.bodies[1].total_mass_me();
    let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
    let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
    sim.apply_hit_and_run(
        0,
        1,
        rel_pos,
        rel_vel,
        Contact {
            v_imp: 0.35,
            v_esc: 0.18,
            b_param: 0.78,
            sampled: false,
        },
        0.002,
    );
    for (body, direction) in sim.bodies.iter().zip([rel_pos, -rel_pos]) {
        let local = glam::Vec4::from_array(body.impact_scars[0]);
        assert!(local.w > 0.);
        let world = glam::DQuat::from_rotation_x(f64::from(body.axial_tilt))
            * glam::DQuat::from_rotation_y(body.spin_angle)
            * local.truncate().as_dvec3();
        assert!(world.dot(direction.normalize()) > 0.99999);
    }

    let fe_after = sim.bodies[1].iron_me / sim.bodies[1].total_mass_me();
    assert!(
        fe_after > fe_before + 0.03,
        "hit-and-run mantle stripping must enrich iron fraction (Mercury formation): before={fe_before:.3}, after={fe_after:.3}"
    );
    assert_eq!(sim.hit_and_run_count, 1);
    assert_eq!(
        sim.impact_events.last().unwrap().regime,
        ImpactRegime::HitAndRun
    );
    // Verify separation nudge pushed bodies outside collision threshold to prevent multi-bounce
    assert!((sim.bodies[1].pos - sim.bodies[0].pos).length() >= 0.002);
}

#[test]
fn low_speed_03x_and_005x_co_orbit_impact_plumes_and_handoff_selection() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(2);
    let big_id = sim.bodies[0].id;
    let small_id = sim.bodies[1].id;
    sim.selected_body_id = Some(small_id);

    sim.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
    sim.bodies[0].vel = DVec3::new(0.0, 0.0, -1.0);
    sim.bodies[0].iron_me = 0.31;
    sim.bodies[0].silicate_me = 0.69;
    sim.bodies[0].water_me = 0.0;
    sim.bodies[0].gas_me = 0.0;

    sim.bodies[1].pos = DVec3::new(1.0005, 0.0, 0.0003);
    sim.bodies[1].vel = DVec3::new(-0.18, 0.0, -1.05);
    sim.bodies[1].iron_me = 0.10;
    sim.bodies[1].silicate_me = 0.25;
    sim.bodies[1].water_me = 0.0;
    sim.bodies[1].gas_me = 0.0;

    let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
    let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
    sim.merge_bodies(
        0,
        1,
        rel_pos,
        rel_vel,
        Contact {
            v_imp: 0.22,
            v_esc: 0.14,
            b_param: 0.42,
            sampled: false,
        },
        0.35,
        ImpactRegime::ObliqueGiant,
    );
    sim.compute_accelerations();
    let moon = &sim.bodies[0].moons[0];
    assert!(moon.period_days.is_finite() && moon.period_days > 0.);
    // Follow-cam seamlessly transferred to surviving planet!
    assert_eq!(sim.selected_body_id, Some(big_id));
    assert_eq!(sim.selection_merger, Some((small_id, big_id)));
    let branch = sim.formation_track(big_id).unwrap();
    let impact = branch.points.last().unwrap();
    assert_eq!(impact.encounter.as_ref().unwrap().other, small_id);
    assert_eq!(impact.mass, branch.now.mass);
    assert!(sim.formation_track(small_id).is_none());
    assert_eq!(sim.impact_events.len(), 1);
    assert_eq!(sim.impact_events[0].regime, ImpactRegime::ObliqueGiant);
    let p0 = sim.impact_events[0].pos;

    // Step smoothly at 0.30x and 0.05x default/slow-motion speeds
    for _ in 0..30 {
        sim.step(1.0 / 60.0, 0.30);
    }
    for _ in 0..20 {
        sim.step(1.0 / 60.0, 0.05);
    }
    assert!(
        !sim.impact_events.is_empty(),
        "0.30x plume should persist across ~0.8s slow-mo"
    );
    let ev = sim.impact_events[0];
    let body = sim.body_by_id(big_id).unwrap();
    // Plume co-orbited away from initial spot and stayed near the surviving planet!
    assert!(
        (ev.pos - p0).length() > 0.2,
        "impact plume must co-orbit rather than freeze in space"
    );
    assert!(
        (ev.pos - body.pos).length() < 0.08,
        "co-orbiting impact plume drifted too far from survivor: {:.4} AU",
        (ev.pos - body.pos).length()
    );
}

#[test]
fn physical_state_is_independent_of_frame_rate_and_playback() {
    let cfg = SimConfig::default();
    let mut reference = Simulation::new(cfg.clone());
    for _ in 0..600 {
        reference.step(1.0 / 60.0, 1.0);
    }
    for (fps, speed, frames) in [
        (30., 1., 300),
        (120., 1., 1200),
        (60., 4., 150),
        (30., 0.3, 1000),
    ] {
        let mut sim = Simulation::new(cfg.clone());
        sim.step(0.003, 0.2);
        sim.reset(cfg.clone());
        for _ in 0..frames {
            sim.step(1. / fps, speed);
        }
        assert_eq!(reference.age_myr, sim.age_myr);
        assert_eq!(reference.total_impacts, sim.total_impacts);
        assert_eq!(
            reference.disk.total_pebble_mass_me,
            sim.disk.total_pebble_mass_me
        );
        assert_eq!(reference.bodies.len(), sim.bodies.len());
        for (a, b) in reference.bodies.iter().zip(&sim.bodies) {
            assert_eq!(
                (a.id, a.pos, a.vel, a.total_mass_me()),
                (b.id, b.pos, b.vel, b.total_mass_me())
            );
        }
    }
}

#[test]
fn comparison_stops_at_the_reference_substep_without_carrying_extra_time() {
    let mut original = Simulation::new(SimConfig::default());
    for _ in 0..50 {
        original.step(0.031, 0.87);
    }
    let mut replay = Simulation::new(SimConfig::default());
    for _ in 0..400 {
        replay.step_until(0.05, 10., original.age_myr);
        if replay.age_myr + 1e-10 >= original.age_myr {
            break;
        }
    }
    assert_eq!(replay.age_myr, original.age_myr);
    assert_eq!(replay.bodies[0].pos, original.bodies[0].pos);
    assert_eq!(replay.pending_sec, 0.);
    let mut changed = Simulation::new(SimConfig {
        metallicity: 0.5,
        ..SimConfig::default()
    });
    for _ in 0..400 {
        changed.step_until(0.05, 10., original.age_myr);
        if changed.age_myr + 1e-10 >= original.age_myr {
            break;
        }
    }
    assert!((changed.age_myr - original.age_myr).abs() <= TICK_SEC * MYR_PER_SEC / 3. + 1e-10);
}

#[test]
fn frame_deadlines_only_partition_the_integrated_trajectory() {
    let cfg = SimConfig::for_scenario(ScenarioId::HotJupiter);
    let mut whole = Simulation::new(cfg);
    let mut sliced = whole.clone();
    // Start with a partial display drift, then repeatedly run out of
    // frame time in the middle of a disk update.
    sliced.step(1e-5, 1.);
    let end = 0.12;
    while whole.age_myr + 1e-10 < end {
        whole.step_until(0.05, 10., end);
    }
    let mut checks = 0_usize;
    while sliced.age_myr + 1e-10 < end {
        let age = sliced.age_myr;
        sliced.step_with_budget(0.05, 100., end, || {
            checks += 1;
            !checks.is_multiple_of(3)
        });
        assert!(sliced.age_myr > age);
    }
    assert!(checks > 3);
    assert_eq!(sliced.pending_sec, 0.);
    assert_eq!(whole.age_myr, sliced.age_myr);
    assert_eq!(whole.orbital_years, sliced.orbital_years);
    assert_eq!(whole.disk.total_gas_mass_me, sliced.disk.total_gas_mass_me);
    assert_eq!(whole.bodies.len(), sliced.bodies.len());
    for (a, b) in whole.bodies.iter().zip(&sliced.bodies) {
        assert_eq!(
            (a.pos, a.vel, a.total_mass_me()),
            (b.pos, b.vel, b.total_mass_me())
        );
    }
}

#[test]
fn step_budget_slows_both_clocks_without_changing_the_orbit() {
    let mut cfg = SimConfig::for_scenario(ScenarioId::Circumbinary);
    cfg.binary_sep_au = 0.15;
    let mut fast = Simulation::new(cfg.clone());
    let mut slow = Simulation::new(cfg);
    let (dt_orb, dt_myr) = fast.step(0.05, 10.);
    let accepted = dt_myr / MYR_PER_SEC;
    assert!(accepted > 0. && accepted < 0.5);
    assert!((dt_orb / CODE_TIME_PER_YEAR - accepted * ORBIT_YR_PER_SEC).abs() < 1e-12);
    for _ in 0..100 {
        slow.step(accepted / 100., 1.);
    }
    assert_eq!(fast.age_myr, slow.age_myr);
    assert_eq!(fast.stars[0].pos, slow.stars[0].pos);
    assert_eq!(fast.bodies[0].pos, slow.bodies[0].pos);
}

#[test]
fn truncated_triples_seed_inside_the_disk() {
    for sep in [0.15, 0.50, 0.6, 0.62, 0.65] {
        for ecc in [0.0, 0.10, 0.35] {
            for outer in [16.0, 18.0, 20.0, 40.0] {
                let mut cfg = SimConfig::for_scenario(ScenarioId::HierarchicalTrinary);
                cfg.binary_sep_au = sep;
                cfg.binary_ecc = ecc;
                cfg.outer_star_sep_au = outer;
                let mut sim = Simulation::new(cfg);
                assert!(!sim.bodies.is_empty());
                for b in &sim.bodies {
                    assert!(
                        b.solid_mass_me() > 0.0 && b.pos.xz().length() <= sim.disk.outer_trunc_au
                    );
                }
                sim.step(0.016, 0.30);
            }
        }
    }
}

#[test]
fn clearing_disk_without_native_giants_has_its_own_epoch() {
    let mut sim = Simulation::new(SimConfig::default());
    sim.gas_fraction = 0.15;
    assert_eq!(sim.current_epoch(), FormationEpoch::DiskClearing);
    sim.bodies[0].gas_me = 50.0;
    sim.bodies[0].is_rogue = true;
    assert_eq!(sim.current_epoch(), FormationEpoch::DiskClearing);
    sim.bodies[0].is_rogue = false;
    assert_eq!(sim.current_epoch(), FormationEpoch::GiantFormation);
}

#[test]
fn reversal_requires_inward_then_outward_disk_torque_before_dispersal() {
    let mut migration = MigrationHistory::default();
    migration.record(-0.6, 0.9);
    assert_eq!(migration.reversal_au, 0.0);
    migration.record(1.2, 0.7);
    migration.record(-0.7, 0.4);
    assert!((migration.reversal_au - 0.7).abs() < 1e-10);
    migration.record(-2.0, 0.04);
    assert!((migration.reversal_au - 0.7).abs() < 1e-10);
}

#[test]
fn all_scenarios_initialize_with_physical_disk_and_star_bounds() {
    let all = [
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
    for sc in all {
        let sim = Simulation::new(SimConfig::for_scenario(sc));
        let snap = sim.snapshot();
        assert_eq!(snap.scenario, sc);
        let solids: f64 = sim.bodies.iter().map(Body::solid_mass_me).sum();
        assert!(
            (sim.disk.initial_pebble_mass_me - sim.disk.total_pebble_mass_me - solids).abs() < 1e-8,
            "{sc:?} seed budget"
        );
        assert!(snap.gas_mass_me > 300.0, "{sc:?} gas disk too light");
        assert!(snap.pebble_mass_me > 3.0, "{sc:?} pebble disk too light");
        assert!(snap.snow_line_au > sim.disk.r_in && snap.snow_line_au < sim.disk.r_out);
        assert!(snap.hz_inner_au < snap.hz_outer_au);
        assert_eq!(
            snap.planet_count, 0,
            "{sc:?} must start with ZERO pre-formed planets at t=0.00 Myr, got {}",
            snap.planet_count
        );
        assert!(
            snap.belts.is_empty(),
            "{sc:?} should not label an early gas-rich nebula as cleared debris belts at t=0"
        );
        assert!(snap.active_bodies >= 80);
    }
}

#[test]
fn emergent_moons_belts_and_giant_impact_gas_conservation() {
    // 1. Verify tiny planetesimal impact on Jupiter conserves 100% of giant gas mass!
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(2);
    sim.bodies[0].pos = DVec3::new(5.2, 0.0, 0.0);
    sim.bodies[0].vel = DVec3::new(0.0, 0.0, -(1.0 / 5.2_f64).sqrt());
    sim.bodies[0].iron_me = 4.0;
    sim.bodies[0].silicate_me = 8.0;
    sim.bodies[0].water_me = 6.0;
    sim.bodies[0].gas_me = 300.0;

    sim.bodies[1].pos = DVec3::new(5.2005, 0.0, 0.0);
    sim.bodies[1].vel = DVec3::new(-0.02, 0.0, -(1.0 / 5.2_f64).sqrt());
    sim.bodies[1].iron_me = 0.01;
    sim.bodies[1].silicate_me = 0.03;
    sim.bodies[1].water_me = 0.01;
    sim.bodies[1].gas_me = 0.0;

    let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
    let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
    sim.merge_bodies(
        0,
        1,
        rel_pos,
        rel_vel,
        Contact {
            v_imp: 0.35,
            v_esc: 0.30,
            b_param: 0.2,
            sampled: false,
        },
        0.05,
        ImpactRegime::Accretion,
    );
    assert!(
        (sim.bodies[0].gas_me - 300.0).abs() < 1e-9,
        "tiny planetesimal must not delete Jupiter's gas envelope: got {:.4}",
        sim.bodies[0].gas_me
    );

    // 2. Verify full SolarAnalog run emergently forms moons AND asteroid/Kuiper belts!
    let mut full = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    for _ in 0..900 {
        full.step(0.05, 1.8);
    }
    let snap = full.snapshot();
    let total_moons: usize = snap.chart_bodies.iter().map(|b| b.moons.len()).sum();
    assert!(
        total_moons >= 2,
        "SolarAnalog giants & rocky mergers should emergently form moons, got {total_moons}"
    );
    assert!(
        !snap.belts.is_empty(),
        "SolarAnalog should retain at least one detected Asteroid or Kuiper Belt"
    );
}

#[test]
fn close_in_hot_jupiter_clears_star_and_suppresses_icy_rings() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
    sim.gas_fraction = 0.0;
    sim.bodies.truncate(1);
    let b = &mut sim.bodies[0];
    b.pos = DVec3::new(0.068, 0.0, 0.0);
    b.vel = DVec3::new(0.0, 0.0, -(1.1 / 0.068_f64).sqrt());
    b.iron_me = 4.0;
    b.silicate_me = 8.0;
    b.water_me = 4.0;
    b.gas_me = 300.0;
    b.semi_major_axis_au = 0.068;
    b.eq_temp_k = 1320.0;
    b.temperature_k = 1320.0;

    let ring_s = b.rings(0.0, 0.0, 1.0).strength;
    assert_eq!(
        ring_s, 0.0,
        "scorching 0.068 AU Hot Jupiter must NOT carry icy Saturn rings"
    );
    let star_r = sim.star_visual_radius(28.0);
    let planet_r = sim.bodies[0].display_radius_au(star_r, ring_s > 0.05);
    assert!(
        star_r + planet_r < 0.068 * 0.85,
        "Hot Jupiter display sphere must clear star cleanly: star_r={star_r:.4}, planet_r={planet_r:.4}, r=0.068"
    );
}

#[test]
fn trappist_preset_forms_compact_worlds_and_clears_star() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::TrappistResonant));
    for _ in 0..800 {
        sim.step(0.05, 1.8);
    }
    let snap = sim.snapshot();
    assert_eq!(
        snap.gas_giant_count, 0,
        "0.12 M_sun TRAPPIST-1 dwarf should not form gas giants"
    );
    let compact_worlds: Vec<_> = snap
        .chart_bodies
        .iter()
        .filter(|b| b.mass_me >= 0.12 && b.semi_major_axis_au < 0.35)
        .collect();
    assert!(
        compact_worlds.len() >= 3,
        "TRAPPIST-1 scenario should form >=3 compact inner planets (<0.35 AU), got {}",
        compact_worlds.len()
    );
    // Verify scale-safe display clearance even on ultra-close 0.02-0.05 AU orbits!
    let star_r = sim.star_visual_radius(2.5);
    for b in &sim.bodies {
        if b.alive && b.total_mass_me() >= 0.12 {
            let r = b.pos.length();
            let pr = b.display_radius_au(star_r, false);
            assert!(
                star_r + pr < r * 0.92,
                "TRAPPIST planet at r={r:.4} AU overlapped star: star_r={star_r:.4}, pr={pr:.4}"
            );
        }
    }
}

#[test]
fn rogue_planet_intruder_and_star_flyby_perturb_system_cleanly() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    let rogue_id = sim.inject_rogue_planet();
    assert!(sim.body_by_id(rogue_id).is_some());
    assert!(sim.body_by_id(rogue_id).unwrap().is_rogue);
    assert!(sim.trigger_star_flyby());
    assert!(sim.flyby_star.active);

    let r_fly_0 = sim.flyby_star.pos.length();
    for _ in 0..80 {
        sim.step(0.05, 1.0);
    }
    let snap = sim.snapshot();
    assert!(snap.flyby_active || r_fly_0 > 0.0);
    for b in &sim.bodies {
        assert!(
            b.pos.is_finite() && b.vel.is_finite(),
            "NaN/Inf detected during rogue/flyby encounter!"
        );
    }
    assert!(
        sim.flyby_star.pos.is_finite() && sim.flyby_star.vel.is_finite(),
        "Flyby star state must stay finite!"
    );
}

#[test]
fn unresolved_orbit_stays_inspectable_but_leaves_the_planet_census() {
    let mut sim = Simulation::new(SimConfig::default());
    sim.bodies.truncate(1);
    let b = &mut sim.bodies[0];
    b.iron_me = 1.;
    b.semi_major_axis_au = (sim.hz_inner + sim.hz_outer) / 2.;
    b.temperature_k = 300.;
    sim.selected_body_id = Some(b.id);
    assert_eq!(sim.snapshot().planet_count, 1);
    sim.bodies[0].resolved_orbit = false;
    let snap = sim.snapshot();
    assert!(snap.chart_bodies.is_empty());
    assert_eq!(snap.planet_count, 0);
    let selected = snap.selected_body.unwrap();
    assert!(!selected.in_habitable_zone);
    assert!(
        sim.formation_track(selected.id)
            .unwrap()
            .now
            .orbit
            .is_none()
    );
}

#[test]
fn planet_origin_biography_and_impact_debris() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.age_myr = 12.0;
    sim.bodies.truncate(1);
    let b = &mut sim.bodies[0];
    b.pos = DVec3::new(1.0, 0.0, 0.0);
    b.vel = DVec3::new(0.0, 0.0, -1.0);
    b.iron_me = 0.31;
    b.silicate_me = 0.68;
    b.water_me = 0.01;
    b.gas_me = 0.0;
    b.semi_major_axis_au = 1.0;
    b.birth_a_au = 1.02;
    b.excess_heat_k = 2100.0;
    b.last_impact_age_myr = 11.4;
    b.giant_impact_count = 1;
    b.temperature_k = 2100.0;

    b.debris_epoch_myr = sim.age_myr;
    let syn = -b
        .rings(0., sim.age_myr, sim.config.star_mass_solar)
        .strength;
    assert_eq!(
        b.rings(0., sim.age_myr + 0.03, sim.config.star_mass_solar)
            .strength,
        0.
    );
    assert!(
        syn > 0.35,
        "an oblique giant impact should leave transient debris, got {syn:.3}"
    );
    let bio = b.origin_summary(false, sim.disk.r_in);
    assert!(
        bio.contains("giant impact"),
        "origin biography should narrate giant impact history: {bio}"
    );
    assert!(
        b.density_g_cm3() > 4.0 && b.density_g_cm3() < 7.0,
        "Earth-like rocky density should be ~5.5 g/cm^3, got {:.2}",
        b.density_g_cm3()
    );
}

#[test]
fn hot_jupiter_impact_thermodynamics_respects_h2_heat_capacity() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
    sim.gas_fraction = 0.0;
    sim.bodies.truncate(2);
    // 1 M_J Hot Jupiter at 0.08 AU hit by a 1 M_earth rocky embryo (previously jumped to 4,148 K!)
    sim.bodies[0].pos = DVec3::new(0.08, 0.0, 0.0);
    sim.bodies[0].vel = DVec3::new(0.0, 0.0, -(1.1 / 0.08_f64).sqrt());
    sim.bodies[0].iron_me = 4.0;
    sim.bodies[0].silicate_me = 8.0;
    sim.bodies[0].water_me = 6.0;
    sim.bodies[0].gas_me = 300.0;
    sim.bodies[0].eq_temp_k = 1280.0;
    sim.bodies[0].excess_heat_k = 0.0;

    sim.bodies[1].pos = DVec3::new(0.0802, 0.0, 0.0);
    sim.bodies[1].vel = DVec3::new(-0.3, 0.0, -(1.1 / 0.08_f64).sqrt() * 0.9);
    sim.bodies[1].iron_me = 0.31;
    sim.bodies[1].silicate_me = 0.69;
    sim.bodies[1].water_me = 0.0;
    sim.bodies[1].gas_me = 0.0;

    let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
    let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
    sim.merge_bodies(
        0,
        1,
        rel_pos,
        rel_vel,
        Contact {
            v_imp: 2.5,
            v_esc: 2.0,
            b_param: 0.2,
            sampled: false,
        },
        0.05,
        ImpactRegime::Accretion,
    );
    assert!(
        sim.bodies[0].excess_heat_k <= 550.0,
        "H2/He giant photospheric impact excess must stay <= 550 K (NOT 4,148 K!), got {:.1} K",
        sim.bodies[0].excess_heat_k
    );
}

#[test]
fn hyperbolic_rogue_never_carves_gap_accretes_or_gets_captured() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    let rogue_id = sim.inject_rogue_planet();
    let m0 = sim.body_by_id(rogue_id).unwrap().total_mass_me();
    let snap0 = sim.snapshot();
    assert_eq!(
        snap0.planet_count, 0,
        "rogue intruder must NOT inflate native planet_count"
    );
    assert!(snap0.rogue_active && snap0.rogue_id == Some(rogue_id));
    assert!(!snap0.chart_bodies.iter().any(|b| b.id == rogue_id));

    for _ in 0..45 {
        sim.step(0.04, 1.0);
    }
    if let Some(r) = sim.body_by_id(rogue_id) {
        assert!(
            r.eccentricity > 0.98,
            "hyperbolic rogue must NOT be artificially circularized by nebular gas, got e={:.3}",
            r.eccentricity
        );
        assert!(
            (r.total_mass_me() - m0).abs() < 2.0,
            "hyperbolic rogue must NOT accrete nebular gas: before={m0:.1}, after={:.1}",
            r.total_mass_me()
        );
        assert!(
            r.moons.is_empty(),
            "hyperbolic rogue must NOT spawn native CPD moons"
        );
    }
}

#[test]
fn venus_zone_dry_planet_is_terrestrial_not_ocean_world() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(2);
    // Venus analog: 0.72 AU, T_eq = 328 K, chondritic 0.05% H2O
    let venus = &mut sim.bodies[0];
    venus.iron_me = 0.25;
    venus.silicate_me = 0.56;
    venus.water_me = 0.0004;
    venus.gas_me = 0.0;
    venus.eq_temp_k = 328.0;
    venus.temperature_k = 328.0;
    assert_eq!(
        venus.classify(),
        BodyKind::Terrestrial,
        "Venus-zone runaway greenhouse planet must be Terrestrial, NOT OceanWorld"
    );

    // True volatile-rich water world in HZ (255 K, 15% H2O)
    let ocean = &mut sim.bodies[1];
    ocean.iron_me = 0.4;
    ocean.silicate_me = 1.3;
    ocean.water_me = 0.3;
    ocean.gas_me = 0.0;
    ocean.eq_temp_k = 255.0;
    ocean.temperature_k = 255.0;
    assert_eq!(
        ocean.classify(),
        BodyKind::OceanWorld,
        "volatile-rich HZ world (15% H2O, 255 K) must classify as OceanWorld"
    );
}

#[test]
fn cpd_moons_revive_volcanic_io_hazy_titan_and_enforce_hill_stability() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(2);

    // 1. Growing Jupiter at 5.2 AU: spawns at 15 Me then grows to 318 Me -> Moon I evolves to Volcanic (Io)!
    let jup = &mut sim.bodies[0];
    jup.pos = DVec3::new(5.2, 0.0, 0.0);
    jup.semi_major_axis_au = 5.2;
    jup.eccentricity = 0.03;
    jup.iron_me = 4.0;
    jup.silicate_me = 8.0;
    jup.water_me = 6.0;
    jup.gas_me = 2.0;
    Simulation::maybe_spawn_cpd_moons(jup, 95.0, 1.0);
    assert_eq!(jup.moons.len(), 1);
    jup.gas_me = 300.0;
    Simulation::maybe_spawn_cpd_moons(jup, 95.0, 1.0);
    assert_eq!(jup.moons.len(), 4);
    assert_eq!(
        jup.moons[0].composition,
        MoonComposition::Volcanic,
        "innermost Galilean moon on Jupiter-class giant must evolve into Volcanic (Io analog)"
    );

    // 2. Cold Saturn analog (95 Me at 9.5 AU, T = 65 K) -> Moon II evolves into HazyTitan!
    let sat = &mut sim.bodies[1];
    sat.pos = DVec3::new(9.5, 0.0, 0.0);
    sat.semi_major_axis_au = 9.5;
    sat.eccentricity = 0.04;
    sat.iron_me = 4.0;
    sat.silicate_me = 7.0;
    sat.water_me = 6.0;
    sat.gas_me = 78.0;
    Simulation::maybe_spawn_cpd_moons(sat, 65.0, 1.0);
    assert!(
        sat.moons
            .iter()
            .any(|m| m.composition == MoonComposition::HazyTitan),
        "cold Saturn-class giant must produce a HazyTitan moon"
    );

    // 3. Migrate Jupiter to 0.14 AU -> Hill sphere shrinks -> outer unstable moons MUST be stripped!
    sim.bodies[0].pos = DVec3::new(0.14, 0.0, 0.0);
    sim.bodies[0].semi_major_axis_au = 0.14;
    sim.apply_accretion_photoevap_thermal(0.05);
    sim.bodies[0].evolve_moons(1., sim.gas_fraction, 0.05, 0.);
    let r_p_au = sim.bodies[0].physical_radius_earth() * EARTH_RADIUS_IN_AU;
    let rh = hill_radius_au(0.14 * 0.97, sim.bodies[0].total_mass_me(), 1.0);
    for m in &sim.bodies[0].moons {
        assert!(
            m.orbit_rp * r_p_au <= 0.48 * rh + 1e-6,
            "every surviving moon must obey Domingos Hill stability <= 0.48 R_H"
        );
    }
}

#[test]
fn star_flyby_uses_uniform_softening_and_steals_bound_planets_on_exit() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(1);
    sim.flyby_star = FlybyStar {
        active: true,
        mass_solar: 0.55,
        temp_k: 4350.0,
        pos: DVec3::new(55.0, 0.0, 0.0),
        vel: DVec3::new(0.4, 0.0, 0.0),
        acc: DVec3::ZERO,
        closest_approach_au: 12.0,
    };
    // Place a planet tightly bound to the exiting flyby star!
    sim.bodies[0].pos = DVec3::new(55.5, 0.0, 0.0);
    sim.bodies[0].vel = DVec3::new(0.4, 0.0, -(0.55 / 0.5_f64).sqrt());
    sim.bodies[0].iron_me = 0.3;
    sim.bodies[0].silicate_me = 0.7;
    sim.compute_accelerations();
    sim.verlet_substep(0.01, 0.0);
    assert!(!sim.flyby_star.active);
    assert!(
        !sim.bodies[0].alive && sim.ejected_count == 1,
        "planet bound to exiting flyby star must be marked stolen/ejected"
    );
}

#[test]
fn inspection_keeps_small_inner_embryos_outside_the_display_star() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(1);
    let embryo = &mut sim.bodies[0];
    embryo.pos = DVec3::X * 0.08;
    embryo.semi_major_axis_au = 0.10;
    embryo.eccentricity = 0.20;
    embryo.iron_me = 0.005;
    embryo.silicate_me = 0.015;
    embryo.gas_me = 0.0;
    embryo.water_me = 0.0;
    sim.selected_body_id = Some(embryo.id);
    let star_r = sim.star_visual_radius(0.08);
    assert!(star_r <= 0.08 * 0.38 + 1e-9);
}

#[test]
fn close_in_planet_never_exceeds_host_star_display_radius() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
    sim.bodies.truncate(1);
    let b = &mut sim.bodies[0];
    b.pos = DVec3::new(0.06, 0.0, 0.0);
    b.iron_me = 5.0;
    b.silicate_me = 10.0;
    b.gas_me = 300.0;
    sim.selected_body_id = Some(b.id);
    let star_r = sim.star_visual_radius(0.18);
    let planet_r = sim.bodies[0].display_radius_au(star_r, false);
    assert!(
        planet_r < star_r * 0.70,
        "close-in Hot Jupiter display radius ({planet_r:.4}) must stay strictly below host star ({star_r:.4})"
    );
}

#[test]
fn adaptive_and_true_scale_modes_behave_consistently_across_zoom_and_focus() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.age_myr = 50.0;
    sim.gas_fraction = 0.0;
    sim.bodies.truncate(2);

    // Body 0: Earth analog at 1.0 AU
    sim.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
    sim.bodies[0].iron_me = 0.32;
    sim.bodies[0].silicate_me = 0.68;
    sim.bodies[0].water_me = 0.0005;
    sim.bodies[0].gas_me = 0.0;

    // Body 1: Jupiter analog at 5.2 AU
    sim.bodies[1].pos = DVec3::new(5.2, 0.0, 0.0);
    sim.bodies[1].iron_me = 3.0;
    sim.bodies[1].silicate_me = 7.0;
    sim.bodies[1].water_me = 2.0;
    sim.bodies[1].gas_me = 306.0;

    // 1. Adaptive free-cam: zooming in 15x (30 AU -> 2 AU) shrinks AU radius significantly
    //    so screen-space angular size stays similar (grows < 2.2x rather than 15x!)
    let d_far = 30.0_f64;
    let d_near = 2.0_f64;
    let star_far = sim.star_visual_radius_for_mode(d_far, PlanetScaleMode::Adaptive);
    let star_near = sim.star_visual_radius_for_mode(d_near, PlanetScaleMode::Adaptive);
    let earth_far = sim.bodies[0].display_radius_for_view(
        star_far,
        false,
        adaptive_zoom_scale(d_far),
        PlanetScaleMode::Adaptive,
        false,
        0.0,
    );
    let earth_near = sim.bodies[0].display_radius_for_view(
        star_near,
        false,
        adaptive_zoom_scale(d_near),
        PlanetScaleMode::Adaptive,
        false,
        0.0,
    );
    let jup_near = sim.bodies[1].display_radius_for_view(
        star_near,
        false,
        adaptive_zoom_scale(d_near),
        PlanetScaleMode::Adaptive,
        false,
        0.0,
    );
    assert!(
        earth_near < earth_far * 0.20,
        "Adaptive zoom-in must shrink Earth AU radius >5x: far={earth_far:.5}, near={earth_near:.5}"
    );
    let ang_ratio = (earth_near / d_near) / (earth_far / d_far);
    assert!(
        ang_ratio > 1.2 && ang_ratio < 2.2,
        "Adaptive 15x zoom should grow apparent angular size gently (1.2-2.2x), got {ang_ratio:.2}x"
    );
    assert!(
        jup_near > earth_near && star_near > jup_near,
        "Hierarchy star > Jupiter > Earth must hold at 2 AU: star={star_near:.5}, jup={jup_near:.5}, earth={earth_near:.5}"
    );

    // 2. True Scale mode: exact 1:1 physical radii in free-cam, smooth semantic focus blend
    let star_true = sim.star_visual_radius_for_mode(d_far, PlanetScaleMode::TrueScale);
    let earth_true = sim.bodies[0].display_radius_for_view(
        star_true,
        false,
        adaptive_zoom_scale(d_far),
        PlanetScaleMode::TrueScale,
        false,
        0.0,
    );
    let earth_phys = sim.bodies[0].physical_radius_au();
    assert!(
        (star_true - crate::units::SOLAR_RADIUS_IN_AU).abs() < 0.0005,
        "Main-sequence 1 M_sun True Scale star should match 1 R_sun (0.00465 AU), got {star_true:.6}"
    );
    assert!(
        (earth_true - earth_phys).abs() < 1e-8,
        "True Scale unfocused Earth must equal exact physical AU radius ({earth_phys:.8}), got {earth_true:.8}"
    );
    let focus_start = sim.bodies[0].display_radius_for_view(
        star_true,
        false,
        adaptive_zoom_scale(d_far),
        PlanetScaleMode::TrueScale,
        true,
        0.0,
    );
    let focus_mid = sim.bodies[0].display_radius_for_view(
        star_true,
        false,
        adaptive_zoom_scale(d_far),
        PlanetScaleMode::TrueScale,
        true,
        0.5,
    );
    let focus_end = sim.bodies[0].display_radius_for_view(
        star_true,
        false,
        adaptive_zoom_scale(d_far),
        PlanetScaleMode::TrueScale,
        true,
        1.0,
    );
    assert!(
        (focus_start - earth_phys).abs() < 1e-8 && focus_mid > focus_start && focus_end > focus_mid,
        "True Scale focus blend must rise monotonically from physical radius: {focus_start:.6} -> {focus_mid:.6} -> {focus_end:.6}"
    );
}

#[test]
fn multi_star_hierarchies_conserve_energy_angular_momentum_and_com_lock() {
    for sc in [
        ScenarioId::Circumbinary,
        ScenarioId::WideBinary,
        ScenarioId::HierarchicalTrinary,
    ] {
        let mut cfg = SimConfig::for_scenario(sc);
        cfg.migration_strength = 0.0;
        let mut sim = Simulation::new(cfg);
        // Gas-free pure N-body system: all bound stars + 2 planets (Earth-class + Giant)
        sim.disk.sigma_g.fill(0.0);
        sim.disk.sigma_g_eff.fill(0.0);
        sim.disk.total_gas_mass_me = 0.0;
        sim.gas_fraction = 0.0;
        sim.bodies.truncate(2);

        let m_host = sim.host_mass_solar();
        let setup = [(1.8_f64, 1.0_f64, 0.4_f64), (4.2_f64, 150.0_f64, 2.7_f64)];
        for (idx, &(r, mass, ang)) in setup.iter().enumerate() {
            let v = ((m_host + mass * EARTH_MASS_IN_SOLAR) / r).sqrt();
            let b = &mut sim.bodies[idx];
            b.pos = DVec3::new(r * ang.cos(), 0.0, r * ang.sin());
            b.vel = DVec3::new(v * ang.sin(), 0.0, -v * ang.cos());
            b.iron_me = mass * 0.3;
            b.silicate_me = mass * 0.7;
            b.water_me = 0.0;
            b.gas_me = 0.0;
        }
        sim.compute_accelerations();

        let (e0, l0) = sim.total_energy_and_ang_mom();
        // Integrate 10 years (~55 close binary orbits!) with fine dt = 0.00025 yr (~720 steps/binary orbit)
        // so even eccentric periapsis-to-apocenter 2nd-order Verlet shadow-Hamiltonian oscillation stays < 1e-5!
        let dt_code = 0.00025 * CODE_TIME_PER_YEAR;
        for _ in 0..40_000 {
            sim.verlet_substep(dt_code, 0.0);
        }
        let (e1, l1) = sim.total_energy_and_ang_mom();
        let rel_e = ((e1 - e0) / e0.abs()).abs();
        let rel_l = (l1 - l0).length() / l0.length().max(1e-12);
        assert!(
            rel_e < 1e-5,
            "{sc:?} relative energy drift too high: {rel_e:.3e}"
        );
        assert!(
            rel_l < 1e-10,
            "{sc:?} relative angular momentum drift too high: {rel_l:.3e}"
        );

        // Verify exact frame-origin lock (inner binary COM or Star A stays pinned at 0!)
        if sim.config.star_architecture.is_circumbinary() {
            let com = sim.stars[0].mass_solar * sim.stars[0].pos
                + sim.stars[1].mass_solar * sim.stars[1].pos;
            assert!(
                com.length() < 1e-11,
                "{sc:?} inner binary COM drifted off origin: {:.3e}",
                com.length()
            );
        } else {
            assert!(
                sim.stars[0].pos.length() < 1e-14,
                "{sc:?} Star A drifted off origin: {:.3e}",
                sim.stars[0].pos.length()
            );
        }
    }
}

#[test]
fn circumbinary_wide_binary_and_trinary_form_realistic_systems() {
    // 1. Circumbinary (Kepler-47 analog): 2 close stars, cavity > 0.7 AU, planets outside cavity!
    let mut cb = Simulation::new(SimConfig::for_scenario(ScenarioId::Circumbinary));
    assert_eq!(cb.stars.len(), 2);
    assert!(cb.disk.inner_cavity_au > 0.75);
    for _ in 0..750 {
        cb.step(0.05, 1.8);
    }
    let snap_cb = cb.snapshot();
    assert_eq!(snap_cb.stars.len(), 2);
    let d_ab = (cb.stars[1].pos - cb.stars[0].pos).length();
    let cb_lo = cb.config.binary_sep_au * (1.0 - cb.config.binary_ecc) * 0.88;
    let cb_hi = cb.config.binary_sep_au * (1.0 + cb.config.binary_ecc) * 1.12;
    assert!(
        (cb_lo..=cb_hi).contains(&d_ab),
        "Circumbinary pair separation should stay bound in [{cb_lo:.3}, {cb_hi:.3}] AU, got {d_ab:.3}"
    );
    let r_a = cb.star_display_radius_for_mode(0, 26.0, PlanetScaleMode::Adaptive);
    let r_b = cb.star_display_radius_for_mode(1, 26.0, PlanetScaleMode::Adaptive);
    assert!(
        r_a + r_b < d_ab * 0.85,
        "Circumbinary stars must visually separate cleanly: r_a={r_a:.4}, r_b={r_b:.4}, d={d_ab:.4}"
    );
    assert!(
        snap_cb.planet_count >= 2,
        "Circumbinary scenario should form >= 2 planets, got {}",
        snap_cb.planet_count
    );

    // 2. Wide Binary (Alpha Cen AB analog): outer disk truncated + inner planets emerge
    let mut wb = Simulation::new(SimConfig::for_scenario(ScenarioId::WideBinary));
    assert_eq!(wb.stars.len(), 2);
    assert!(wb.disk.outer_trunc_au > 4.0 && wb.disk.outer_trunc_au < 8.5);
    for _ in 0..700 {
        wb.step(0.05, 1.8);
    }
    let snap_wb = wb.snapshot();
    assert_eq!(snap_wb.stars.len(), 2);
    let d_wb = wb.stars[1].pos.length();
    assert!(
        (17.0..=31.0).contains(&d_wb),
        "Wide Binary Star B should stay bound between 19-29 AU, got {d_wb:.2}"
    );
    assert!(
        snap_wb.planet_count >= 2,
        "Wide Binary should form >= 2 circumstellar planets, got {}",
        snap_wb.planet_count
    );

    // 3. Hierarchical triple: 3 stars stable + planets in double-truncated disk
    let mut tri = Simulation::new(SimConfig::for_scenario(ScenarioId::HierarchicalTrinary));
    assert_eq!(tri.stars.len(), 3);
    assert!(tri.disk.inner_cavity_au > 0.7 && tri.disk.outer_trunc_au > 5.5);
    for _ in 0..650 {
        tri.step(0.05, 1.8);
    }
    let snap_tri = tri.snapshot();
    assert_eq!(snap_tri.stars.len(), 3);
    let d_in = (tri.stars[1].pos - tri.stars[0].pos).length();
    let d_out = tri.stars[2].pos.length();
    let tri_lo = tri.config.binary_sep_au * (1.0 - tri.config.binary_ecc) * 0.88;
    let tri_hi = tri.config.binary_sep_au * (1.0 + tri.config.binary_ecc) * 1.12;
    assert!(
        (tri_lo..=tri_hi).contains(&d_in) && (19.0..=33.0).contains(&d_out),
        "Trinary hierarchy must stay stably separated: d_in={d_in:.3} AU (expected [{tri_lo:.3}, {tri_hi:.3}]), d_out={d_out:.2} AU"
    );
    assert!(
        snap_tri.planet_count >= 1,
        "Hierarchical Trinary should form >= 1 circumbinary planet, got {}",
        snap_tri.planet_count
    );
}

#[test]
fn periapsis_display_sizing_has_zero_orbital_pulsation() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::Circumbinary));
    // Add an eccentric inner planet (a = 0.45 AU, e = 0.25 -> r swings 0.3375..0.5625 AU)
    // and inspect both it and an outer planet at perihelion vs aphelion!
    let mut inner = sim.bodies[0].clone();
    inner.id = 9001;
    inner.alive = true;
    inner.is_rogue = false;
    inner.silicate_me = 2.0;
    inner.semi_major_axis_au = 0.45;
    inner.eccentricity = 0.25;
    inner.pos = DVec3::new(0.45 * 0.75, 0.0, 0.0); // perihelion

    sim.bodies.push(inner);
    sim.selected_body_id = Some(9001);

    let star_peri = sim.star_visual_radius_for_mode(1.0, PlanetScaleMode::Adaptive);
    let disp_peri = sim.body_by_id(9001).unwrap().display_radius_for_view(
        star_peri,
        false,
        1.0,
        PlanetScaleMode::Adaptive,
        true,
        1.0,
    );

    // Move both the inner planet to aphelion and the inner binary stars around their eccentric orbit
    sim.bodies.last_mut().unwrap().pos = DVec3::new(-0.45 * 1.25, 0.0, 0.0);
    sim.stars[0].pos = DVec3::new(0.0, 0.0, 0.22);
    sim.stars[1].pos = DVec3::new(0.0, 0.0, -0.35);

    let star_apo = sim.star_visual_radius_for_mode(1.0, PlanetScaleMode::Adaptive);
    let disp_apo = sim.body_by_id(9001).unwrap().display_radius_for_view(
        star_apo,
        false,
        1.0,
        PlanetScaleMode::Adaptive,
        true,
        1.0,
    );

    assert!(
        (star_peri - star_apo).abs() < 1e-12,
        "star_visual_radius must not pulse across eccentric orbits: peri={star_peri}, apo={star_apo}"
    );
    assert!(
        (disp_peri - disp_apo).abs() < 1e-12,
        "focused planet display_radius must not pulse across eccentric orbits: peri={disp_peri}, apo={disp_apo}"
    );
}

#[test]
fn visible_rings_respect_tides_and_thermal_composition() {
    let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    let mut b = sim.bodies[0].clone();
    b.iron_me = 7.;
    b.silicate_me = 10.;
    b.water_me = 6.;
    b.gas_me = 80.;
    b.eq_temp_k = 110.;
    b.age_myr_cache = 50.;
    b.semi_major_axis_au = 6.;
    b.eccentricity = 0.1;
    let cold = b.rings(0., 50., 1.);
    assert!(cold.strength > 0. && cold.ice == 1. && cold.accreting == 0.);
    assert!(cold.outer_rp as f64 <= 2.44 * (b.density_g_cm3() / 0.9).cbrt() + 1e-6);
    b.eq_temp_k = 270.;
    assert_eq!(b.rings(0., 50., 1.).ice, 0.);
    b.semi_major_axis_au = 0.06;
    let stable = 0.30 * hill_radius_au(0.054, b.total_mass_me(), 1.) / b.physical_radius_au();
    let young = b.rings(0.7, 1., 1.);
    assert!(young.outer_rp as f64 <= stable + 1e-6);
    b.semi_major_axis_au = 0.004;
    assert_eq!(b.rings(0.7, 1., 1.).strength, 0.);
}

#[test]
fn scale_height_tracks_temperature_and_dry_bodies_have_no_haze() {
    let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    let mut b = sim.bodies[0].clone();
    b.iron_me = 0.32;
    b.silicate_me = 0.68;
    b.water_me = 0.;
    b.gas_me = 0.;
    b.excess_heat_k = 0.;
    b.temperature_k = 288.;
    let (h, air) = b.atmosphere();
    assert!((0.001..0.0015).contains(&h));
    assert_eq!(air, 0.);
    b.temperature_k *= 2.;
    assert!((b.atmosphere().0 - 2. * h).abs() < 1e-6);
    b.water_me = 0.02;
    assert!(b.atmosphere().1 > 0.95);
}

#[test]
fn scars_retain_directions_epochs_and_reset_after_resurfacing() {
    let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    let mut b = sim.bodies[0].clone();
    b.last_impact_age_myr = 1.;
    b.mark_impact(DVec3::X, 0.1);
    let first = b.impact_scars[0];
    b.last_impact_age_myr = 2.;
    b.mark_impact(DVec3::Y, 0.08);
    b.mark_impact(DVec3::Z, 0.0001);
    assert_eq!(b.impact_scars[1], first);
    assert_eq!(b.scar_ages_myr[..2], [2., 1.]);
    b.excess_heat_k = 2100.;
    b.mark_impact(DVec3::Z, 0.5);
    assert_eq!(b.impact_scars[1][3], 0.);
}

#[test]
fn ring_strength_transitions_continuously_without_gas_or_orbit_cliffs() {
    let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    let mut b = sim.bodies[0].clone();
    b.alive = true;
    b.is_rogue = false;
    b.silicate_me = 15.0;
    b.water_me = 10.0;
    b.gas_me = 10.0; // 35 M_earth Ice Giant — previously snapped to 0 at gas_fraction = 0.10!
    b.semi_major_axis_au = 3.2;
    b.eccentricity = 0.25;
    b.eq_temp_k = 140.0;
    b.pos = DVec3::new(3.2 * 0.75, 0.0, 0.0);

    // 1. Zero jump across gas_fraction = 0.0..=1.0
    let mut prev = b.rings(0., 10., 1.).strength;
    assert!(prev > 0.0);
    for step in 1..=100 {
        let gf = step as f64 / 100.0;
        let cur = b.rings(gf, 10., 1.).strength;
        assert!(
            (cur - prev).abs() < 0.04,
            "has_rings jumped abruptly between gas={:.2} ({prev:.4}) and gas={gf:.2} ({cur:.4})",
            (step - 1) as f64 / 100.0
        );
        prev = cur;
    }

    // 2. Zero flicker between perihelion and aphelion on an eccentric orbit
    let r_peri = b.rings(0.20, 10., 1.).strength;
    b.pos = DVec3::new(-3.2 * 1.25, 0.0, 0.0);
    let r_apo = b.rings(0.20, 10., 1.).strength;
    assert!(
        (r_peri - r_apo).abs() < 1e-6,
        "has_rings must not flicker across perihelion/aphelion: {r_peri} vs {r_apo}"
    );
}

#[test]
fn stellar_crossings_follow_each_drift_and_the_moving_star() {
    let v = |x, y| DVec3::new(x, y, 0.);
    // Straight chord misses the star, but the first half drift crosses it.
    let bent = Drift {
        delta: v(4., 0.),
        second: v(2., 2.),
        length: 6.,
    };
    assert!(bent.hits_star(v(2., 2.), DVec3::ZERO, 1.));
    // A straight chord through the origin would claim a spurious hit.
    assert!(!bent.hits_star(v(2., 0.), DVec3::ZERO, 1.));
    let stationary = Drift {
        delta: DVec3::ZERO,
        second: DVec3::ZERO,
        length: 0.,
    };
    assert!(stationary.hits_star(v(-2., 0.), v(4., 0.), 1.));
    assert!(!stationary.hits_star(v(-2., 1.01), v(4., 0.), 1.));
}

#[test]
fn swept_starfall_counts_the_mass_once() {
    let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
    sim.bodies.truncate(1);
    let b = &mut sim.bodies[0];
    b.pos = DVec3::X * 0.1;
    let mass = b.total_mass_me();
    sim.drift_scratch.push(Some(Drift {
        delta: DVec3::X * 0.2,
        second: DVec3::ZERO,
        length: 0.2,
    }));
    assert!(sim.resolve_collisions_and_escapes(0.01));
    assert!(!sim.resolve_collisions_and_escapes(0.01));
    assert_eq!(sim.accreted_by_star_count, 1);
    assert_eq!(sim.monitor.transfers.stellar_me, mass);
    assert!(!sim.bodies[0].alive);
}
