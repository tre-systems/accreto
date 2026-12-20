//! Accretion, thermal evolution and circumplanetary moon formation.

use super::*;

// The disk can deliver less than requested. Compare what actually arrived with
// the same cap used for withdrawal, before rounding the separate core species
// can turn a fully supplied step into another step of accretion heating.
fn pebbles_supply_heat(
    version: PhysicsVersion,
    gained: f64,
    room: f64,
    core: f64,
    limit: f64,
) -> bool {
    gained > 0.
        && match version {
            PhysicsVersion::V1 => core < limit,
            PhysicsVersion::V2 => gained < room,
        }
}

impl Simulation {
    // Bitsch & Johansen (2016), Appendix B. At fixed core mass, temperature
    // and supply, integrate dE/dt = min(supply, A/E) until E = core, then
    // allow disk-limited flow for just the remaining time. Masses in Earth
    // masses, time in Myr. No seed atmosphere or division by E is needed.
    pub(super) fn cooling_limited_gas(
        core: f64,
        env: f64,
        temp_k: f64,
        supply: f64,
        dt: f64,
    ) -> f64 {
        if supply <= 0. || env >= core {
            return supply.max(0.) * dt;
        }
        const OPACITY: f64 = 0.5; // cm²/g, fixed grain opacity
        const F: f64 = 0.2;
        let a = 0.000175 / (F * F * OPACITY) * libm::pow(core, 11. / 3.) * (81. / temp_k).sqrt();
        let start = (a / supply).clamp(env, core);
        let cooling_time = dt - (start - env) / supply;
        if cooling_time <= 0. {
            return supply * dt;
        }
        let crossover = (core - start) * (core + start) / (2. * a);
        if cooling_time >= crossover {
            core - env + supply * (cooling_time - crossover)
        } else {
            let delta_sq = 2. * a * cooling_time;
            start - env + delta_sq / ((start * start + delta_sq).sqrt() + start)
        }
    }

    /// Solid growth, envelope contraction and disk-limited gas supply,
    /// XUV photoevaporation and thermal cooling.
    pub(super) fn apply_accretion_photoevap_thermal(&mut self, dt_myr: f64) -> bool {
        let m_star = self.host_mass_solar();
        let gas_frac = self.gas_fraction;
        let alpha_gap = (self.config.alpha_visc * 3.5).clamp(1.0e-3, 5.0e-3);
        let mut significant_mass_change = false;
        let (host_masses, host_n) = self.host_star_masses();
        // Optional outer companion star radiative heating (WideBinary Star B / Trinary Star C)
        let outer_star_info = self
            .stars
            .iter()
            .find(|s| s.role == StarRole::OuterCompanion)
            .map(|s| {
                let l_out = effective_luminosity(s.mass_solar, self.age_myr, 0.0);
                (s.pos, l_out)
            });

        // Bitsch et al. (2018) pebble-isolation alpha correction factor
        let alpha_term = 0.34 * (-3.0 / libm::log10(alpha_gap)).powi(4) + 0.66;
        // Anchor inner Izidoro silicate condensation ring to stellar mass (NOT cooling live snow line!)
        let r_ring_peak = (1.0 * libm::pow(m_star, 0.85)).clamp(0.10, 1.65);

        for idx in 0..self.bodies.len() {
            if !self.bodies[idx].alive {
                continue;
            }
            let r = self.bodies[idx].pos.xz().length().max(self.disk.r_in);
            let ds = self.disk.sample_all(r);
            let h_r = ds.h_over_r;
            let t_mid = ds.temp_k;
            let sigma_g_eff = ds.sigma_g_eff;
            let sigma_p = ds.sigma_p;
            let st = ds.stokes;
            let eta_abs = ds.eta.abs().max(0.0012);
            let gap_local = ds.gap;

            let m_solid = self.bodies[idx].solid_mass_me();
            let m_total = self.bodies[idx].total_mass_me();
            let is_unbound_or_rogue =
                self.bodies[idx].is_rogue || self.bodies[idx].eccentricity >= 0.90;
            let rh = hill_radius_au(r, m_total.max(1e-4), m_star);

            let mut dm_solid = 0.0_f64;
            let mut dm_gas = 0.0_f64;

            if !is_unbound_or_rogue && gas_frac > 0.005 && sigma_g_eff > 1e-4 {
                // 1. CONSERVATIVE BONDI-TO-HILL PEBBLE ACCRETION + OLIGARCHIC PLANETESIMAL ACCRETION
                let m_iso = (16.5 * (h_r / 0.05).powi(3) * m_star * alpha_term).clamp(0.45, 22.0);

                let isolation_room = (m_iso - m_solid).max(0.0);
                if m_solid >= 0.0030 && m_solid < m_iso && sigma_p > 1e-6 {
                    let v_k_au_myr = (m_star / r).sqrt() * (2.0 * PI * 1.0e6);
                    let omega_k_myr = v_k_au_myr / r;

                    let r_acc_hill = libm::cbrt(st / 0.1).clamp(0.15, 1.1) * rh;
                    let r_acc_bondi =
                        ((4.0 * st * (m_solid * EARTH_MASS_IN_SOLAR / m_star)) / eta_abs).sqrt()
                            * r;
                    let r_acc = r_acc_hill.min(r_acc_bondi * 1.35);

                    // Smooth physical Bondi settling factor (preserves calm 0.5-1.0 Myr gradual emergence
                    // while removing the M^2.48 stall so outer Ice Giants & M-dwarf super-Earths grow cleanly!)
                    let onset = libm::pow((m_solid / 0.125).clamp(0.010, 1.0), 1.28);
                    let v_rel = eta_abs * v_k_au_myr + omega_k_myr * r_acc;

                    let h_p =
                        (h_r * r) * (self.config.alpha_visc / (self.config.alpha_visc + st)).sqrt();
                    let rate_2d = 2.0 * r_acc * v_rel * sigma_p * onset;
                    let rate_3d = ((PI / 8.0).sqrt() * (r_acc / h_p.max(1e-5))).min(1.0) * rate_2d;
                    // Sticky icy pebbles outside snow line vs. partially bouncing dry silicates inside
                    let dry_sticking = if t_mid > SNOW_LINE_TEMP_K { 0.14 } else { 1.0 };
                    let peb_rate = 0.0185 * dry_sticking * rate_3d;

                    // B. Kokubo & Ida (1998) oligarchic planetesimal accretion inside the snow line
                    let d_ring = (libm::log(r / r_ring_peak) / 0.62).abs();
                    let ring_taper = 0.30 + 0.95 * libm::exp(-0.5 * d_ring * d_ring);
                    let m_iso_olig = libm::pow(2.0 * PI * 11.5 * r * r * sigma_p, 1.5)
                        * (EARTH_MASS_IN_SOLAR / (3.0 * m_star)).sqrt()
                        * ring_taper;
                    let m_iso_cap = (1.8 * self.config.metallicity.sqrt()).clamp(0.32, 3.2);
                    let m_iso_olig = m_iso_olig.clamp(0.022, m_iso_cap);
                    let olig_rate = if t_mid > SNOW_LINE_TEMP_K * 0.85 && m_solid < m_iso_olig {
                        let r_phys_au = 4.26e-5 * libm::cbrt(m_solid);
                        let safronov = 54.0
                            * (r / m_star).clamp(0.15, 2.5)
                            * libm::pow((m_solid / 0.05).clamp(0.1, 3.0), 0.45)
                            * gas_frac.sqrt();
                        let raw_olig =
                            PI * r_phys_au * r_phys_au * safronov * omega_k_myr * sigma_p;
                        raw_olig * libm::pow((m_solid / 0.05).clamp(0.10, 1.0), 0.70)
                    } else {
                        0.0
                    };

                    let requested = ((peb_rate + olig_rate) * dt_myr).min(isolation_room);

                    if requested > 0.0 {
                        let feed_w = (2.6 * rh + h_r * r).max(0.14 * r);
                        let (mass, ice) = self.disk.accrete(r, feed_w, requested, false);
                        dm_solid = mass;
                        let (fe_f, si_f, h2o_f) =
                            Self::condensation_chemistry(t_mid, ice / mass.max(1e-30));
                        let b = &mut self.bodies[idx];
                        b.ice_me += ice;
                        b.iron_me += dm_solid * fe_f;
                        b.silicate_me += dm_solid * si_f;
                        b.water_me += dm_solid * h2o_f;
                    }
                }

                // 2. Accretion heating during solid growth, then envelope contraction.
                let core_after = self.bodies[idx].solid_mass_me();
                let gas_now = self.bodies[idx].gas_me;

                if core_after >= 1.3 {
                    let feed_w = (3.6 * rh + 1.6 * h_r * r).max(0.28 * r);
                    let sigma_bg = ds.sigma_g;
                    let sigma_local_rel = (sigma_bg * libm::pow(r, 0.85) / 55.0).clamp(0.0, 25.0);

                    let req_gas = if gas_now < core_after
                        && pebbles_supply_heat(
                            self.config.physics_version,
                            dm_solid,
                            isolation_room,
                            core_after,
                            m_iso,
                        ) {
                        // While pebbles supply heat, allow a modest attached atmosphere.
                        let cap = (0.009 * libm::pow(core_after / 2., 2.15)).min(0.25) * core_after;
                        (0.55 * core_after * sigma_local_rel * gap_local.sqrt() * dt_myr)
                            .min((cap - gas_now).max(0.))
                    } else {
                        let omega_rel =
                            (m_star / r.powi(3)).sqrt() / (1.0 / 5.2_f64.powi(3)).sqrt();
                        let local_bg_mass = (sigma_bg * r * r / 240.0).clamp(0.0, 35.0);
                        let gap_exp = if self.config.profile.kanagawa_migration() {
                            0.50
                        } else {
                            0.35
                        };
                        let tt_rate = 295.0
                            * local_bg_mass
                            * libm::pow(gap_local, gap_exp)
                            * omega_rel.clamp(0.08, 3.0)
                            * libm::pow((core_after + gas_now) / 20.0, 0.60);
                        let visc_supply = 560.0
                            * (self.config.alpha_visc / 4.0e-4)
                            * (h_r / 0.05).powi(2)
                            * sigma_local_rel
                            * libm::pow(r / 5.2, 0.25);
                        Self::cooling_limited_gas(
                            core_after,
                            gas_now,
                            t_mid,
                            tt_rate.min(visc_supply),
                            dt_myr,
                        )
                    };

                    if req_gas > 0.0 {
                        let (mass, vapor) = self.disk.accrete(r, feed_w, req_gas, true);
                        dm_gas = mass;
                        self.bodies[idx].vapor_me += vapor;
                        let b = &mut self.bodies[idx];
                        if let Some(epoch) = &mut b.envelope_epoch {
                            *epoch = evolution::mix_epoch(*epoch, b.gas_me, self.age_myr, dm_gas);
                        }
                        b.gas_me += dm_gas;
                        if dm_gas > 0.05 {
                            significant_mass_change = true;
                        }
                    }

                    // Canup & Ward (2006) circumplanetary-disk regular moon formation & tidal evolution!
                    let new_tot = self.bodies[idx].total_mass_me();
                    if new_tot >= 14.0 && r > 0.30 * m_star.sqrt() {
                        Self::maybe_spawn_cpd_moons(&mut self.bodies[idx], t_mid, m_star);
                    }
                    // Gently ease ringed giant axial obliquity via secular spin-orbit torque (no 1-frame snap!)
                    if self.bodies[idx].ring_coupling(gas_frac) > 0.15
                        && self.bodies[idx].axial_tilt.abs() < 0.22
                    {
                        let sgn = if self.bodies[idx].axial_tilt != 0.0 {
                            self.bodies[idx].axial_tilt.signum()
                        } else if self.bodies[idx].seed > 0.5 {
                            1.0
                        } else {
                            -1.0
                        };
                        let target_tilt = sgn * (0.24 + 0.22 * self.bodies[idx].seed);
                        let ease = (1.0 - libm::exp(-dt_myr * 2.2)) as f32;
                        self.bodies[idx].axial_tilt +=
                            (target_tilt - self.bodies[idx].axial_tilt) * ease;
                    }
                }
            }

            // Refresh orbital-averaged equilibrium temperature (thermal inertia damps eccentric swings!)
            // BEFORE Hill-stability moon pruning & XUV evaporation. Include wide outer companion flux when present.
            let t_orb_mid = if !is_unbound_or_rogue && self.bodies[idx].semi_major_axis_au > 0.01 {
                self.disk
                    .sample_all(
                        self.bodies[idx]
                            .semi_major_axis_au
                            .clamp(self.disk.r_in, self.disk.r_out),
                    )
                    .temp_k
            } else {
                t_mid
            };
            let t_eq_body = if let Some((out_pos, l_out)) = outer_star_info {
                let d_out = (self.bodies[idx].pos - out_pos).length().max(0.12);
                let t_out = 278.0 * libm::pow(l_out, 0.25) / d_out.sqrt();
                libm::pow(t_orb_mid.powi(4) + t_out.powi(4), 0.25)
            } else {
                t_orb_mid
            };
            self.bodies[idx].eq_temp_k = t_eq_body;

            // 3. CONTINUOUS OWEN & WU (2017) XUV PHOTOEVAPORATION (Fulton Valley + Hot Neptunian Desert + Cometary Tails!)
            // Accurate PMS saturated XUV L_XUV/L_bol ~ 10^-3 across FGK and ultra-cool M-dwarfs (Luger & Barnes 2015)
            self.bodies[idx].xuv_tail_strength = 0.0;
            if gas_frac < 0.35 && self.bodies[idx].gas_me > 1e-6 && !is_unbound_or_rogue {
                let b = &mut self.bodies[idx];
                let r_p_re = b.physical_radius_earth();
                let m_p_me = b.total_mass_me().max(0.1);
                let tau_sat_myr = (80.0 * libm::pow(m_star, -1.1)).clamp(45.0, 280.0);
                let l_xuv_sat = combined_effective_luminosity(
                    &host_masses[..host_n],
                    self.age_myr.min(tau_sat_myr),
                    0.0,
                )
                .max(0.004 * m_star);
                let l_xuv_rel = l_xuv_sat * libm::pow(1.0 + self.age_myr / tau_sat_myr, -1.23);
                // Energy-limited mass loss runs smoothly across ALL masses (massive giants lose ~1e-4 Me/Myr,
                // while 25-60 Me Hot Neptunes & close-in Sub-Neptunes erode naturally!)
                let disk_shield = ((0.35 - gas_frac) / 0.20).clamp(0.0, 1.0);
                let loss_rate_me_per_myr = if b.envelope_epoch.is_some() {
                    evolution::escape(b, m_star, l_xuv_sat, self.age_myr, tau_sat_myr, r)
                        * disk_shield
                } else {
                    2.4e-5 * l_xuv_rel * r_p_re.powi(3) / (r * r * m_p_me) * disk_shield
                };
                let lost = (loss_rate_me_per_myr * dt_myr).min(b.gas_me);
                b.vapor_me *= 1. - lost / b.gas_me.max(1e-30);
                b.gas_me = (b.gas_me - lost).max(0.0);
                b.photoevap_lost_me += lost;
                self.monitor.transfers.evaporated_me += lost;

                // Continuous, smooth XUV cometary tail strength (zero hard jump at 820 K or 25 M_earth!)
                let r_tail_max = (0.45 * m_star.sqrt()).max(0.12);
                if r < r_tail_max && (loss_rate_me_per_myr > 1.5e-4 || b.eq_temp_k > 750.0) {
                    let evap_signal = ((loss_rate_me_per_myr * 26.0).sqrt()).clamp(0.0, 1.0);
                    let therm_wind = if b.gas_me > 2.0 {
                        let t_f = ((b.eq_temp_k - 750.0) / 750.0).clamp(0.0, 1.2);
                        let p_f = ((r_tail_max - r) / r_tail_max).clamp(0.0, 1.0);
                        (0.75 * t_f * p_f).clamp(0.0, 0.95)
                    } else {
                        0.0
                    };
                    let combined = evap_signal.max(therm_wind);
                    if combined > 0.04 {
                        b.xuv_tail_strength = combined.clamp(0.0, 1.0) as f32;
                    }
                }
            }

            // 4. THERMAL EVOLUTION (Stefan-Boltzmann accretion heating + radiative magma-ocean cooling)
            let dm_tot = dm_solid + dm_gas;
            let b = &mut self.bodies[idx];
            b.accretion_rate = if dt_myr > 1e-9 { dm_tot / dt_myr } else { 0.0 };

            if b.accretion_rate > 0.1 {
                let r_re = b.physical_radius_earth().max(0.2);
                let t_acc_cap = if b.gas_me > b.solid_mass_me() * 0.20 {
                    650.0
                } else {
                    2200.0
                };
                let t_acc = (260.0
                    * libm::pow(
                        b.total_mass_me().max(0.1) * b.accretion_rate / r_re.powi(3),
                        0.25,
                    ))
                .min(t_acc_cap);
                if t_acc > b.excess_heat_k {
                    b.excess_heat_k += (t_acc - b.excess_heat_k) * (dt_myr * 2.5).min(1.0);
                }
            }

            if b.excess_heat_k > 0.0 {
                let is_gas_dom = b.gas_me > b.solid_mass_me() * 0.18;
                let base_tau = if is_gas_dom {
                    // Impact photospheric flash cools rapidly (~1.2 Myr) while deep interior contracts slowly (~14 Myr)
                    if b.excess_heat_k > 220.0 { 1.2 } else { 14.0 }
                } else {
                    let t_base = 2.0 + 1.6 * libm::cbrt(b.total_mass_me().clamp(0.05, 10.0));
                    // Faster Stefan-Boltzmann radiative cooling above 1800 K magma-ocean temperatures
                    let rad_boost = 1.0 + ((b.excess_heat_k - 1800.0).max(0.0) / 900.0).powi(2);
                    t_base / rad_boost
                };
                b.excess_heat_k *= libm::exp(-dt_myr / base_tau);
                if b.excess_heat_k < 1.0 {
                    b.excess_heat_k = 0.0;
                }
            }

            b.record_growth(self.age_myr, self.snow_line, dm_gas);
            b.eq_temp_k = t_eq_body;
            b.temperature_k = if b.excess_heat_k == 0.0 {
                t_eq_body
            } else {
                libm::pow(t_eq_body.powi(4) + b.excess_heat_k.powi(4), 0.25)
            };
        }

        significant_mass_change
    }

    pub(crate) fn sort_and_label_moons(moons: &mut [Moon]) {
        const SUFFIXES: [&str; 4] = ["I", "II", "III", "IV"];
        moons.sort_by(|a, b| a.orbit_rp.total_cmp(&b.orbit_rp));
        for (i, m) in moons.iter_mut().enumerate() {
            SUFFIXES[i.min(3)].clone_into(&mut m.name_suffix);
        }
    }

    /// Heuristic circumplanetary-disk formation inspired by Canup & Ward (2006).
    /// Assign up to four regular moons, subject to subsequent orbit checks.
    pub(super) fn maybe_spawn_cpd_moons(b: &mut Body, t_mid: f64, m_star: f64) {
        const THRESHOLDS: [f64; 4] = [14.0, 48.0, 130.0, 250.0];
        const ORBITS_RP: [f64; 4] = [5.8, 10.2, 16.8, 27.5];

        let m = b.total_mass_me();
        let r_host_au = (b.physical_radius_earth() * EARTH_RADIUS_IN_AU).max(1e-7);
        let q_peri = b.semi_major_axis_au.min(b.pos.length()) * (1.0 - b.eccentricity.min(0.85));
        let rh = hill_radius_au(q_peri.max(0.015), m, m_star);
        let max_rp = 0.42 * rh / r_host_au;
        if max_rp < 3.5 {
            return;
        }

        let target_count = THRESHOLDS.iter().filter(|&&th| m >= th).count().min(4);
        // Illustrative radius law. The moon mass scale grows with host mass.
        let cw_r = (0.11 + 0.27 * libm::cbrt((m / 318.0).clamp(0.04, 2.5))).clamp(0.11, 0.42);
        let mut changed = false;
        while b.moons.len() < target_count {
            let k = b.moons.len();
            let seed = ((b.seed * 23.17 + (k as f32) * 0.371).fract()).abs();
            let raw_orb = ORBITS_RP[k] * (0.9 + 0.2 * seed as f64);
            if raw_orb > max_rp && k > 0 {
                break;
            }
            let orbit_rp = raw_orb.min(max_rp).max(3.2);
            let comp = if t_mid <= SNOW_LINE_TEMP_K {
                MoonComposition::Icy
            } else {
                MoonComposition::Rocky
            };
            b.moons.push(Moon {
                name_suffix: "I".into(),
                radius_re: (cw_r * (0.82 + 0.36 * seed as f64)).clamp(0.11, 0.44),
                orbit_rp,
                free_orbit_au: None,
                phase: f64::from(seed) * 2. * PI,
                period_days: crate::satellites::period_days(orbit_rp * r_host_au, m),
                origin: MoonOrigin::CircumplanetaryDisk,
                composition: comp,
                seed,
            });
            changed = true;
        }
        if changed {
            Self::sort_and_label_moons(&mut b.moons);
        }
        // Evolve existing CPD moons as host giant grows into Jupiter / Saturn regimes:
        // Appearance rules only. No moon-moon resonance or tidal heating is solved.
        // - Cold Saturn/Jupiter-class (55-220 Me, T < 145 K): thick N2/CH4 atmosphere turns outer Moon II into HazyTitan!
        if b.moons.len() >= 2 && m >= 120.0 && b.moons[0].origin == MoonOrigin::CircumplanetaryDisk
        {
            b.moons[0].composition = MoonComposition::Volcanic;
        }
        if b.moons.len() >= 2
            && (55.0..=220.0).contains(&m)
            && t_mid < 145.0
            && b.moons[1].origin == MoonOrigin::CircumplanetaryDisk
        {
            b.moons[1].composition = MoonComposition::HazyTitan;
        }
    }
}

#[test]
fn isolation_uses_supplied_mass_even_when_core_rounds_down() {
    // Solar analog 20260101, body 138 near 1.299 Myr.
    let limit: f64 = 13.470_537_182_530_537;
    let room = limit - 13.465_062_902_340_26;
    let rounded = limit.next_down();
    assert!(pebbles_supply_heat(
        PhysicsVersion::V1,
        room,
        room,
        rounded,
        limit
    ));
    assert!(!pebbles_supply_heat(
        PhysicsVersion::V2,
        room,
        room,
        rounded,
        limit
    ));
    assert!(pebbles_supply_heat(
        PhysicsVersion::V2,
        room.next_down(),
        room,
        limit,
        limit
    ));
    assert!(!pebbles_supply_heat(
        PhysicsVersion::V2,
        0.,
        room,
        rounded,
        limit
    ));
}
