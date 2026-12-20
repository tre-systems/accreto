//! Initial stellar orbits, disk boundaries and seeded solids.

use super::*;

enum SeedRegion {
    Belt,
    Inner,
    Outer,
}

fn seed_orbit(
    rng: &mut StdRng,
    m_star: f64,
    r: f64,
    angle: f64,
    ecc: f64,
    inc_rad: f64,
) -> (DVec3, DVec3) {
    let v_k = (m_star / r).sqrt();
    let x = r * libm::cos(angle);
    let z_coord = r * libm::sin(angle);
    let y = r * libm::sin(inc_rad) * (rng.random::<f64>() * 2.0 - 1.0);
    let speed_mod = 1.0 + ecc * (rng.random::<f64>() * 2.0 - 1.0) * 0.5;
    let vx = v_k * libm::sin(angle) * speed_mod;
    let vz = -v_k * libm::cos(angle) * speed_mod;
    let vy = v_k * inc_rad * 0.55;

    (DVec3::new(x, y, z_coord), DVec3::new(vx, vy, vz))
}

impl Simulation {
    fn build_stars(config: &SimConfig) -> Vec<StarBody> {
        let m_a = config.star_mass_solar.clamp(0.10, 2.0);
        match config.star_architecture {
            StarArchitecture::Single => vec![StarBody {
                id: 0,
                role: StarRole::Primary,
                mass_solar: m_a,
                pos: DVec3::ZERO,
                vel: DVec3::ZERO,
                acc: DVec3::ZERO,
                semi_major_axis_au: 0.0,
                eccentricity: 0.0,
            }],
            StarArchitecture::CloseBinary => {
                let m_b = config.companion_mass_solar.clamp(0.10, 1.50);
                let a_in = config.binary_sep_au.clamp(0.15, 0.65);
                let e_in = config.binary_ecc.clamp(0.0, 0.38);
                let m_in = m_a + m_b;
                // Periapsis separation & exact Keplerian prograde velocity in Inner Binary COM frame
                let r_rel = a_in * (1.0 - e_in);
                let v_rel = (m_in / a_in * (1.0 + e_in) / (1.0 - e_in)).sqrt();
                let phi = -0.99_f64;
                let r_hat = DVec3::new(libm::cos(phi), 0.0, libm::sin(phi));
                let t_hat = DVec3::new(libm::sin(phi), 0.0, -libm::cos(phi));
                let fa = m_b / m_in;
                let fb = m_a / m_in;
                vec![
                    StarBody {
                        id: 0,
                        role: StarRole::Primary,
                        mass_solar: m_a,
                        pos: -r_hat * (r_rel * fa),
                        vel: -t_hat * (v_rel * fa),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fa,
                        eccentricity: e_in,
                    },
                    StarBody {
                        id: 1,
                        role: StarRole::InnerCompanion,
                        mass_solar: m_b,
                        pos: r_hat * (r_rel * fb),
                        vel: t_hat * (v_rel * fb),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fb,
                        eccentricity: e_in,
                    },
                ]
            }
            StarArchitecture::WideBinary => {
                let m_b = config.companion_mass_solar.clamp(0.10, 1.50);
                let a_bin = config.binary_sep_au.clamp(10.0, 36.0);
                let e_bin = config.binary_ecc.clamp(0.0, 0.40);
                let mu = m_a + m_b;
                let r_rel = a_bin * (1.0 - e_bin);
                let v_rel = (mu / a_bin * (1.0 + e_bin) / (1.0 - e_bin)).sqrt();
                let phi = -1.30_f64;
                let r_hat = DVec3::new(libm::cos(phi), 0.0, libm::sin(phi));
                let t_hat = DVec3::new(libm::sin(phi), 0.0, -libm::cos(phi));
                vec![
                    StarBody {
                        id: 0,
                        role: StarRole::Primary,
                        mass_solar: m_a,
                        pos: DVec3::ZERO,
                        vel: DVec3::ZERO,
                        acc: DVec3::ZERO,
                        semi_major_axis_au: 0.0,
                        eccentricity: 0.0,
                    },
                    StarBody {
                        id: 1,
                        role: StarRole::OuterCompanion,
                        mass_solar: m_b,
                        pos: r_hat * r_rel,
                        vel: t_hat * v_rel,
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_bin,
                        eccentricity: e_bin,
                    },
                ]
            }
            StarArchitecture::Trinary => {
                let m_b = config.companion_mass_solar.clamp(0.10, 1.50);
                let a_in = config.binary_sep_au.clamp(0.15, 0.65);
                let e_in = config.binary_ecc.clamp(0.0, 0.35);
                let m_in = m_a + m_b;
                let r_rel = a_in * (1.0 - e_in);
                let v_rel = (m_in / a_in * (1.0 + e_in) / (1.0 - e_in)).sqrt();
                let phi_in = -0.99_f64;
                let r_hat_in = DVec3::new(libm::cos(phi_in), 0.0, libm::sin(phi_in));
                let t_hat_in = DVec3::new(libm::sin(phi_in), 0.0, -libm::cos(phi_in));
                let fa = m_b / m_in;
                let fb = m_a / m_in;

                let m_c = config.outer_star_mass_solar.clamp(0.10, 1.20);
                let a_out = config.outer_star_sep_au.max(a_in * 28.0).clamp(16.0, 40.0);
                let e_out = 0.16_f64;
                let mu_out = m_in + m_c;
                let r_out = a_out * (1.0 - e_out);
                let v_out = (mu_out / a_out * (1.0 + e_out) / (1.0 - e_out)).sqrt();
                let phi_out = -1.28_f64;
                let r_hat_out = DVec3::new(libm::cos(phi_out), 0.0, libm::sin(phi_out));
                let t_hat_out = DVec3::new(libm::sin(phi_out), 0.0, -libm::cos(phi_out));

                vec![
                    StarBody {
                        id: 0,
                        role: StarRole::Primary,
                        mass_solar: m_a,
                        pos: -r_hat_in * (r_rel * fa),
                        vel: -t_hat_in * (v_rel * fa),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fa,
                        eccentricity: e_in,
                    },
                    StarBody {
                        id: 1,
                        role: StarRole::InnerCompanion,
                        mass_solar: m_b,
                        pos: r_hat_in * (r_rel * fb),
                        vel: t_hat_in * (v_rel * fb),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fb,
                        eccentricity: e_in,
                    },
                    StarBody {
                        id: 2,
                        role: StarRole::OuterCompanion,
                        mass_solar: m_c,
                        pos: r_hat_out * r_out,
                        vel: t_hat_out * v_out,
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_out,
                        eccentricity: e_out,
                    },
                ]
            }
        }
    }

    pub(crate) fn disk_bounds_for_config(config: &SimConfig) -> DiskBounds {
        let sigma_slope = config.sigma_slope.clamp(0.5, 1.5);
        match config.star_architecture {
            StarArchitecture::Single => DiskBounds {
                sigma_slope,
                ..DiskBounds::default()
            },
            StarArchitecture::CloseBinary => {
                let m_a = config.star_mass_solar;
                let m_b = config.companion_mass_solar;
                let inner_cav =
                    artymowicz_lubow_cavity_au(config.binary_sep_au, config.binary_ecc, m_a, m_b);
                let l0 = combined_effective_luminosity(&[m_a, m_b], 0.0, 1.0);
                DiskBounds {
                    inner_cavity_au: inner_cav,
                    outer_trunc_au: 0.0,
                    initial_host_lum_solar: l0,
                    sigma_slope,
                }
            }
            StarArchitecture::WideBinary => {
                let m_a = config.star_mass_solar;
                let m_b = config.companion_mass_solar;
                let outer_t = artymowicz_lubow_outer_trunc_au(
                    config.binary_sep_au,
                    config.binary_ecc,
                    m_a,
                    m_b,
                );
                DiskBounds {
                    inner_cavity_au: 0.0,
                    outer_trunc_au: outer_t,
                    initial_host_lum_solar: effective_luminosity(m_a, 0.0, 1.0),
                    sigma_slope,
                }
            }
            StarArchitecture::Trinary => {
                let m_a = config.star_mass_solar;
                let m_b = config.companion_mass_solar;
                let m_c = config.outer_star_mass_solar;
                let inner_cav =
                    artymowicz_lubow_cavity_au(config.binary_sep_au, config.binary_ecc, m_a, m_b);
                let outer_t =
                    artymowicz_lubow_outer_trunc_au(config.outer_star_sep_au, 0.16, m_a + m_b, m_c);
                let l0 = combined_effective_luminosity(&[m_a, m_b], 0.0, 1.0);
                DiskBounds {
                    inner_cavity_au: inner_cav,
                    outer_trunc_au: outer_t,
                    initial_host_lum_solar: l0,
                    sigma_slope,
                }
            }
        }
    }

    pub fn new(mut config: SimConfig) -> Self {
        config.sanitize_multi_star();
        let stars = Self::build_stars(&config);
        let bounds = Self::disk_bounds_for_config(&config);
        let host_m = config.host_mass_solar();
        let disk = DiskGrid::new_with_bounds(
            host_m,
            config.disk_mass_mmsn,
            config.metallicity,
            config.alpha_visc,
            bounds,
        );
        let (hz_in, hz_out) = if config.star_architecture.is_circumbinary() && stars.len() >= 2 {
            multi_star_habitable_zone_au(&[stars[0].mass_solar, stars[1].mass_solar])
        } else {
            multi_star_habitable_zone_au(&[stars[0].mass_solar])
        };
        let r_snow = disk.r_snow;
        let mut sim = Self {
            config,
            disk,
            stars,
            origin_acc: DVec3::ZERO,
            bodies: Vec::with_capacity(MAX_GPU_BODIES),
            flyby_star: FlybyStar::default(),
            age_myr: 0.0,
            orbital_years: 0.0,
            cutoff: None,
            gas_fraction: 1.0,
            snow_line: r_snow,
            hz_inner: hz_in,
            hz_outer: hz_out,
            total_impacts: 0,
            hit_and_run_count: 0,
            ejected_count: 0,
            accreted_by_star_count: 0,
            last_major_impact_myr: -100.0,
            impact_events: Vec::new(),
            star_flare: 0.0,
            selected_body_id: None,
            selection_merger: None,
            monitor: Monitor::default(),
            resonances: Resonances::default(),
            tick_sec: TICK_SEC,
            orbital_factor: 1.,
            orbit_rate: ORBIT_YR_PER_SEC,
            physical_contact: true,
            reference_dynamics: false,
            verlet_control: false,
            post_gas_factor: POST_GAS_FACTOR,
            step_limit2: f64::INFINITY,
            damping_scale: 1.,
            trap_scale: 1.,
            #[cfg(not(target_arch = "wasm32"))]
            tangential_control: false,
            giant_mergers: 0,
            close_pair: false,
            pending_sec: 0.0,
            tick_parts: 0,
            parts_left: 0,
            next_id: 1,
            event_counter: 0,
            recorder: recording::Recorder::default(),
            perturber_scratch: Vec::with_capacity(32),
            torque_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            drift_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            star_drift: [DVec3::ZERO; 3],
            preview: false,
            coll_rad_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            phys_rad_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            stir_scratch: Vec::with_capacity(64),
            gravity_sources: Vec::with_capacity(64),
            gradient: Vec::with_capacity(MAX_GPU_BODIES),
        };
        sim.seed_system();
        sim.sample_budget();
        sim
    }

    /// Convergence experiments only. Halve both the disk and orbital intervals
    /// per level while preserving the two-clock ratio and all initial conditions.
    pub fn with_refinement(config: SimConfig, level: u8) -> Self {
        Self::with_steps(config, level, level)
    }

    /// Refine the disk or the target orbital interval independently, while
    /// keeping elapsed orbital time per unit formation time unchanged.
    pub fn with_steps(config: SimConfig, disk: u8, orbital: u8) -> Self {
        assert!(disk <= 2 && orbital <= 2);
        let mut sim = Self::new(config);
        sim.tick_sec = TICK_SEC / (1_u32 << disk) as f64;
        sim.orbital_factor = (1_u32 << orbital) as f64 / (1_u32 << disk) as f64;
        sim
    }

    pub fn reset(&mut self, mut config: SimConfig) {
        config.sanitize_multi_star();
        self.config = config;
        self.stars = Self::build_stars(&self.config);
        self.origin_acc = DVec3::ZERO;
        let bounds = Self::disk_bounds_for_config(&self.config);
        self.disk = DiskGrid::new_with_bounds(
            self.config.host_mass_solar(),
            self.config.disk_mass_mmsn,
            self.config.metallicity,
            self.config.alpha_visc,
            bounds,
        );
        let (arr, n) = self.host_star_masses();
        let (hz_in, hz_out) = multi_star_habitable_zone_au(&arr[..n]);
        self.hz_inner = hz_in;
        self.hz_outer = hz_out;
        self.snow_line = self.disk.r_snow;
        self.bodies.clear();
        self.flyby_star = FlybyStar::default();
        self.age_myr = 0.0;
        self.orbital_years = 0.0;
        self.cutoff = None;
        self.step_limit2 = f64::INFINITY;
        self.star_drift.fill(DVec3::ZERO);
        self.gas_fraction = 1.0;
        self.total_impacts = 0;
        self.giant_mergers = 0;
        self.hit_and_run_count = 0;
        self.ejected_count = 0;
        self.accreted_by_star_count = 0;
        self.last_major_impact_myr = -100.0;
        self.impact_events.clear();
        self.star_flare = 0.0;
        self.selected_body_id = None;
        self.selection_merger = None;
        self.pending_sec = 0.0;
        self.tick_parts = 0;
        self.close_pair = false;
        self.parts_left = 0;
        self.next_id = 1;
        self.event_counter = 0;
        self.recorder = recording::Recorder {
            enabled: self.recorder.enabled,
            ..Default::default()
        };
        self.monitor = Monitor::default();
        self.resonances = Resonances::default();
        self.seed_system();
        self.sample_budget();
    }

    fn add_seed(
        &mut self,
        rng: &mut StdRng,
        region: SeedRegion,
        pos: DVec3,
        vel: DVec3,
        (mass_me, ice_me): (f64, f64),
        t_mid: f64,
    ) {
        let (fe_f, si_f, h2o_f) = Self::condensation_chemistry(t_mid, ice_me / mass_me);
        let id = self.alloc_id();
        let el = compute_orbital_elements(
            pos,
            vel,
            self.host_mass_solar(),
            mass_me * EARTH_MASS_IN_SOLAR,
        );
        // Draw order is part of a shared seed. Outer seeds have a fixed spin rate.
        let spin_angle = rng.random::<f64>() * 2.0 * PI;
        let (spin_rate, tilt_range) = match region {
            SeedRegion::Belt => (0.6 + 1.6 * rng.random::<f64>(), 0.42),
            SeedRegion::Inner => (0.8 + 1.4 * rng.random::<f64>(), 0.35),
            SeedRegion::Outer => (1.2, 0.25),
        };
        self.bodies.push(Body {
            id,
            pos,
            vel,
            acc: DVec3::ZERO,
            iron_me: mass_me * fe_f,
            silicate_me: mass_me * si_f,
            water_me: mass_me * h2o_f,
            ice_me,
            vapor_me: 0.,
            gas_me: 0.0,
            eq_temp_k: t_mid,
            temperature_k: t_mid,
            excess_heat_k: 0.0,
            accretion_rate: 0.0,
            spin_angle,
            spin_rate,
            axial_tilt: (rng.random::<f32>() - 0.5) * tilt_range,
            impact_count: 0,
            giant_impact_count: 0,
            last_impact_age_myr: -100.0,
            seed: rng.random::<f32>(),
            alive: true,
            birth_a_au: el.semi_major_axis_au,
            birth_beyond_snow: t_mid <= SNOW_LINE_TEMP_K,
            min_a_au: el.semi_major_axis_au,
            migration: MigrationHistory::default(),
            max_a_au: el.semi_major_axis_au,
            photoevap_lost_me: 0.0,
            xuv_tail_strength: 0.0,
            is_rogue: false,
            moons: Vec::new(),
            semi_major_axis_au: el.semi_major_axis_au,
            resolved_orbit: el.resolved_axis(),
            eccentricity: el.eccentricity,
            inclination_deg: el.inclination_deg,
            periapsis_rad: el.periapsis_rad,
            true_anomaly_rad: el.true_anomaly_rad,
            age_myr_cache: 0.0,
            envelope_epoch: (self.config.profile == FormationModel::Evolution)
                .then_some(self.age_myr),
            delivered_h2o_me: 0.,
            impact_loss_me: 0.,
            history: History::default(),
            impact_scars: [[0.; 4]; 4],
            scar_ages_myr: [0.; 4],
            debris_epoch_myr: -100.,
        });
    }

    /// Draw the belt, inner ring and outer seeds from the local disk inventory.
    fn seed_system(&mut self) {
        let mut rng = StdRng::seed_from_u64(self.config.seed);
        let m_star = self.host_mass_solar();
        if matches!(
            self.config.profile,
            FormationModel::Ring | FormationModel::IcyRing | FormationModel::Coupled
        ) {
            self.disk.enable_pressure_ring(m_star);
        }
        if let Some(contrast) = self.config.profile.ring_contrast() {
            self.disk
                .enable_evolving_rings(m_star, self.config.seed, contrast);
        }
        let r_snow = self.disk.r_snow;
        let is_cb = self.config.star_architecture.is_circumbinary();
        let a_crit_p = if is_cb && self.stars.len() >= 2 {
            holman_wiegert_ptype_crit_au(
                self.config.binary_sep_au,
                self.config.binary_ecc,
                self.stars[0].mass_solar,
                self.stars[1].mass_solar,
            )
        } else {
            0.0
        };
        let mut r_in_seed = (self.disk.r_in * 2.4).max(0.20 * libm::pow(m_star, 0.70));
        if is_cb {
            r_in_seed = r_in_seed.max(a_crit_p * 1.04);
        }
        let mut r_out_seed = (self.disk.r_out * 0.72).clamp(10.0, 40.0);
        if self.disk.outer_trunc_au > 0.0 {
            r_out_seed = r_out_seed.min(self.disk.outer_trunc_au);
        }
        // A companion can truncate the disk inside the nominal seed annulus.
        if r_out_seed <= r_in_seed {
            self.compute_accelerations();
            return;
        }
        let ln_min = libm::log(r_in_seed);
        let ln_max = libm::log(r_out_seed);

        // 1. Draw the low-mass belt population from local solids.
        let n_planetesimals = 126_usize;
        for i in 0..n_planetesimals {
            let u = (i as f64 + rng.random::<f64>()) / n_planetesimals as f64;
            let r = libm::exp(ln_min + u * (ln_max - ln_min));
            let angle = rng.random::<f64>() * 2.0 * PI;

            let ecc = 0.012 + 0.038 * rng.random::<f64>();
            let inc_rad = (0.006 + 0.028 * rng.random::<f64>())
                * if rng.random::<bool>() { 1.0 } else { -1.0 };

            let (pos, vel) = seed_orbit(&mut rng, m_star, r, angle, ecc, inc_rad);

            let t_mid = self.disk.sample_temp(r);
            let requested = 0.0004 + 0.0019 * rng.random::<f64>().powi(2);
            let (base_mass, ice_me) = self.disk.accrete(r, r * 0.14, requested, false);
            if base_mass <= 0.0 {
                continue;
            }

            self.add_seed(
                &mut rng,
                SeedRegion::Belt,
                pos,
                vel,
                (base_mass, ice_me),
                t_mid,
            );
        }

        // 2. Concentrate inner seeds in a silicate ring (Izidoro et al. 2022).
        let n_terrestrial = 10_usize;
        let mut r_ter_min = if m_star < 0.20 {
            self.disk.r_in * 1.45
        } else {
            (self.disk.r_in * 2.8).max(0.24 * libm::pow(m_star, 0.85))
        };
        let profile = self.config.profile;
        let annulus = matches!(
            profile,
            FormationModel::Annulus | FormationModel::Concentrated
        );
        if annulus {
            r_ter_min = (self.disk.r_in * 1.5).max(self.disk.r_silicate * 1.05);
        }
        if is_cb {
            r_ter_min = r_ter_min.max(a_crit_p * 1.06);
        }
        let width = if annulus { 0.40 } else { 0.85 };
        let mut r_ter_max = (r_snow * width).max(r_ter_min * 2.8);
        if self.disk.outer_trunc_au > 0.0 {
            r_ter_max = r_ter_max
                .min(self.disk.outer_trunc_au * 0.72)
                .max(r_ter_min * 1.65)
                .min(self.disk.outer_trunc_au);
        }
        // Relax both preferred margins symmetrically in a narrow annulus.
        let mid = (r_ter_min + r_ter_max) * 0.5;
        let r_ring_peak =
            (0.31 * r_snow).clamp((r_ter_min * 1.25).min(mid), (r_ter_max * 0.75).max(mid));
        for i in 0..n_terrestrial {
            if r_ter_max <= r_ter_min || self.bodies.len() >= MAX_GPU_BODIES {
                break;
            }
            let frac = (i as f64 + 0.15 + 0.70 * rng.random::<f64>()) / n_terrestrial as f64;
            let r = libm::exp(
                libm::log(r_ter_min) + frac * (libm::log(r_ter_max) - libm::log(r_ter_min)),
            );
            let angle = rng.random::<f64>() * 2.0 * PI;
            let ecc = 0.018 + 0.036 * rng.random::<f64>();
            let inc_rad = (0.006 + 0.022 * rng.random::<f64>())
                * if rng.random::<bool>() { 1.0 } else { -1.0 };

            let (pos, vel) = seed_orbit(&mut rng, m_star, r, angle, ecc, inc_rad);

            let t_mid = self.disk.sample_temp(r);
            let local_sp = self.disk.sample_sigma_p(r);
            // Sub-Lunar streaming-instability seeds scaled strictly by local DiskGrid solid density
            let d_ring = (libm::log(r / r_ring_peak) / 0.56).abs();
            let ring_profile = 0.35 + 0.85 * libm::exp(-0.5 * d_ring * d_ring);
            let annulus_me = (2.0 * PI * r * r * local_sp * 0.0012).clamp(0.0034, 0.010);
            let mass_me = (annulus_me * ring_profile * (0.72 + 0.56 * rng.random::<f64>()))
                .clamp(0.0036, 0.0095);

            let mass_me = if matches!(
                profile,
                FormationModel::Rocky | FormationModel::Concentrated
            ) {
                4.0 * mass_me
            } else {
                mass_me
            };
            let (mass_me, ice_me) = self.disk.accrete(r, r * 0.14, mass_me, false);
            if mass_me <= 0.0 {
                continue;
            }
            self.add_seed(
                &mut rng,
                SeedRegion::Inner,
                pos,
                vel,
                (mass_me, ice_me),
                t_mid,
            );
        }

        // 3. Sample outer seeds near the ice enhancement where the disk permits.
        let n_outer = 5_usize;
        let mut outer_r_min = (r_snow * 1.22).max(r_in_seed * 2.0);
        let mut outer_r_max = (r_out_seed * 0.78).max(outer_r_min * 3.8);
        if self.disk.outer_trunc_au > 0.0 {
            let r_t = self.disk.outer_trunc_au;
            outer_r_min = (r_snow * 1.12).max(r_in_seed * 1.35).min(r_t * 0.74);
            outer_r_min = outer_r_min.max(r_in_seed);
            outer_r_max = (r_t * 0.96).max(outer_r_min * 1.32).min(r_t);
        }
        for w in 0..n_outer {
            if self.bodies.len() >= MAX_GPU_BODIES {
                break;
            }
            let frac = (w as f64 + 0.16 + 0.44 * rng.random::<f64>()) / n_outer as f64;
            let r = libm::exp(
                libm::log(outer_r_min) + frac * (libm::log(outer_r_max) - libm::log(outer_r_min)),
            );
            let t_mid = self.disk.sample_temp(r);
            let local_sp = self.disk.sample_sigma_p(r);

            // Weight the local supply towards the snow line.
            let snow_peak = libm::exp(-0.5 * (libm::log(r / (r_snow * 1.65)) / 1.15).powi(2));
            let ring_solid_me = 2.0 * PI * r * r * local_sp * 0.00062;
            let mass_me = (ring_solid_me * (0.50 + 0.72 * snow_peak)).clamp(0.0064, 0.0108);

            let mass_me = if matches!(profile, FormationModel::Icy | FormationModel::IcyRing) {
                3.0 * mass_me
            } else {
                mass_me
            };
            let (mass_me, ice_me) = self.disk.accrete(r, r * 0.22, mass_me, false);
            if mass_me <= 0.0 {
                continue;
            }

            let angle = rng.random::<f64>() * 2.0 * PI;
            let v_k = (m_star / r).sqrt();
            let pos = DVec3::new(r * libm::cos(angle), 0.0, r * libm::sin(angle));
            let vel = DVec3::new(v_k * libm::sin(angle), 0.0, -v_k * libm::cos(angle));
            self.add_seed(
                &mut rng,
                SeedRegion::Outer,
                pos,
                vel,
                (mass_me, ice_me),
                t_mid,
            );
        }

        for b in &mut self.bodies {
            b.record_birth(self.snow_line);
        }
        self.compute_accelerations();
        self.refresh_collision_radii();
        self.sync_disk_perturbers();
        self.disk
            .recompute_gaps(self.host_mass_solar(), &self.perturber_scratch);
        self.disk.pack_gpu_bins();
    }

    /// The feeding annulus supplies actual ice. Partition only the remaining
    /// material using the local refractory and non-water volatile recipe.
    pub(super) fn condensation_chemistry(temp_k: f64, ice: f64) -> (f64, f64, f64) {
        let rest = 1. - ice;
        let (iron, other) = if temp_k > SNOW_LINE_TEMP_K {
            let hot = ((temp_k - 980.) / 470.).clamp(0., 1.);
            (0.31 + 0.31 * hot, 0.0005 * (1. - 0.8 * hot))
        } else if temp_k > CO2_ICE_LINE_K {
            (0.16 / 0.52, 0.)
        } else {
            (0.12 / 0.52, 0.12 / 0.52)
        };
        (rest * iron, rest * (1. - iron - other), ice + rest * other)
    }
}
