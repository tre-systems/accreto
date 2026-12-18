//! Contact detection, collision outcomes, ejecta and escapes.

use super::*;

impl Drift {
    // The forward integrator bends at the midpoint. Its chord can both
    // miss a crossing and cut inside a surface the actual path avoids.
    fn entry(end: DVec3, total: DVec3, second: DVec3, radius: f64) -> Option<(DVec3, DVec3, bool)> {
        if second == DVec3::ZERO {
            return Simulation::encounter_entry(end, total, radius).map(|p| (p, total, false));
        }
        let first = total - second;
        Simulation::encounter_entry(end - second, first, radius)
            .map(|p| (p, 2. * first, true))
            .or_else(|| {
                Simulation::encounter_entry(end, second, radius).map(|p| (p, 2. * second, false))
            })
    }

    pub(super) fn hits_star(self, end: DVec3, star: DVec3, radius: f64) -> bool {
        let reach = radius + self.length + star.length();
        let d2 = end.length_squared();
        d2 < radius * radius
            || (d2 <= reach * reach
                && ((end - (self.delta - star)).length_squared() < radius * radius
                    || Self::entry(end, self.delta - star, self.second, radius).is_some()))
    }
}

impl Simulation {
    fn contact_limits(&self) -> (f64, f64) {
        if self.physical_contact {
            (1., 0.)
        } else if self.gas_fraction > 0.08 {
            (14., 0.25)
        } else {
            (34., 0.34)
        }
    }

    /// Refresh the contact surfaces after growth, at tick boundaries and on merger.
    pub(super) fn refresh_collision_radii(&mut self) {
        let m_star = self.host_mass_solar();
        let (expansion, hill_cap) = self.contact_limits();
        self.phys_rad_scratch.clear();
        self.coll_rad_scratch.clear();
        self.recorder.radii.clear();
        for b in &self.bodies {
            let r_phys = b.physical_radius_earth() * EARTH_RADIUS_IN_AU;
            let r_hill = hill_radius_au(b.pos.length().max(0.015), b.total_mass_me(), m_star);
            let r_coll = (r_phys * expansion).min(r_hill * hill_cap).max(r_phys);
            self.phys_rad_scratch.push(r_phys);
            self.coll_rad_scratch.push(r_coll);
            if self.recorder.enabled {
                self.recorder
                    .radii
                    .push(recording::Recorder::window(r_hill, r_phys));
            }
        }
    }

    #[inline]
    fn refresh_single_collision_radius(&mut self, idx: usize) {
        let m_star = self.host_mass_solar();
        let (expansion, hill_cap) = self.contact_limits();
        let b = &self.bodies[idx];
        let r_phys = b.physical_radius_earth() * EARTH_RADIUS_IN_AU;
        let r_hill = hill_radius_au(b.pos.length().max(0.015), b.total_mass_me(), m_star);
        let r_coll = (r_phys * expansion).min(r_hill * hill_cap).max(r_phys);
        if idx < self.phys_rad_scratch.len() {
            self.phys_rad_scratch[idx] = r_phys;
            self.coll_rad_scratch[idx] = r_coll;
            if self.recorder.enabled {
                self.recorder.radii[idx] = recording::Recorder::window(r_hill, r_phys);
            }
        }
    }

    /// First inward intersection of the linear Verlet drift with the encounter
    /// sphere. Use the smaller quadratic root in cancellation-resistant form.
    pub(super) fn encounter_entry(end: DVec3, drift: DVec3, radius: f64) -> Option<DVec3> {
        let start = end - drift;
        let inward = -start.dot(drift);
        if inward <= 0. {
            return None;
        }
        let c = start.length_squared() - radius * radius;
        if c <= 0. {
            return Some(start);
        }
        let discriminant = inward * inward - c * drift.length_squared();
        if discriminant <= 0. {
            return None;
        }
        let t = c / (inward + discriminant.sqrt());
        (t <= 1.).then(|| start + t * drift)
    }

    /// Starfall/escape cleanup + physical-contact Leinhardt & Stewart (2012) collisions
    /// (momentum-conserving mergers + hit-and-run grazing mantle stripping).
    pub(super) fn resolve_collisions_and_escapes(&mut self, dt_orb: f64) -> bool {
        let m_tot_stars = self.total_bound_star_mass();
        let max_star_r = self
            .stars
            .iter()
            .map(|s| s.pos.length())
            .fold(0.0_f64, f64::max);
        let r_escape = (self.disk.r_out * 2.1).max(max_star_r * 2.5).max(75.0);
        let n = self.bodies.len();
        let mut any_changed = false;
        let mut limit2 = f64::INFINITY;
        let refine = !self.reference_dynamics;
        let fine = self.fine_orbits_active();

        // The tidal disruption radius is common to all bodies at each star.
        let mut disruption = [0.; 3];
        for (i, s) in self.stars.iter().enumerate() {
            let r = (0.014 * libm::pow(s.mass_solar, 0.45)).clamp(0.008, 0.022);
            disruption[i] = r;
        }

        // 1. Starfall onto ANY bound star & hyperbolic ejections (exiting rogues leave cleanly!)
        for (b, drift) in self.bodies.iter_mut().zip(&self.drift_scratch) {
            if !b.alive {
                continue;
            }
            let mut hit_star = false;
            for (idx, s) in self.stars.iter().enumerate() {
                let d2 = (b.pos - s.pos).length_squared();
                // A scattered body can plunge far inside the disk edge within
                // one tick. Resolve motion about the actual star even there.
                if refine && d2 < 0.25 {
                    let orbital = d2 * d2.sqrt() / s.mass_solar;
                    let bound = if fine {
                        // Respond immediately if an encounter sharply reduces
                        // the period between base-step rebases.
                        let crossing = d2 / (b.vel - s.vel).length_squared().max(1e-30);
                        (2. * PI / 64.).powi(2) * orbital.min(crossing)
                    } else {
                        // A hyperbolic visitor can outrun the local orbital clock.
                        (0.04 * orbital)
                            .min(0.08 * d2 / (b.vel - s.vel).length_squared().max(1e-30))
                    };
                    limit2 = limit2.min(bound);
                }
                // Published migration controls retain their endpoint criterion.
                if d2 < disruption[idx] * disruption[idx]
                    || (refine
                        && drift.is_some_and(|d| {
                            d.hits_star(b.pos - s.pos, self.star_drift[idx], disruption[idx])
                        }))
                {
                    hit_star = true;
                    break;
                }
            }
            if hit_star {
                if self.preview {
                    return true;
                }
                self.monitor.transfers.stellar_me += b.total_mass_me();
                b.alive = false;
                if !b.is_rogue {
                    self.accreted_by_star_count += 1;
                }
                self.star_flare = (self.star_flare + 0.55).min(1.8);
                any_changed = true;
                continue;
            }
            let r = b.pos.length();
            if r > r_escape && b.pos.dot(b.vel) > 0.0 {
                let mu = m_tot_stars + b.total_mass_solar();
                let energy = 0.5 * b.vel.length_squared() - mu / r;
                if energy > 0.0 {
                    if self.preview {
                        return true;
                    }
                    self.monitor.transfers.ejected_me += b.total_mass_me();
                    b.alive = false;
                    if !b.is_rogue {
                        self.ejected_count += 1;
                    }
                    any_changed = true;
                }
            }
        }

        if self.coll_rad_scratch.len() != n {
            self.refresh_collision_radii();
        }

        // 2. Pairwise collision check & Leinhardt-Stewart outcome evaluation
        // Skip minor-minor (< 0.012 M_earth) planetesimal pairs when N > 24 (5.3x faster!)
        let skip_minor_pairs = n > 24;
        let record = self.recorder.enabled && !self.preview;
        for i in 0..n {
            if !self.bodies[i].alive {
                continue;
            }
            let i_minor = skip_minor_pairs && self.bodies[i].is_minor();
            let ri_coll = self.coll_rad_scratch[i];
            let Some(di) = self.drift_scratch[i] else {
                continue;
            };
            // Gravity already built a sorted index of possible partners for
            // a minor body. Reuse it instead of visiting every minor pair.
            let (partners, end) = if i_minor {
                let start = self.gravity_sources.partition_point(|a| a.index <= i);
                (&self.gravity_sources[start..], i + 1)
            } else {
                (&[][..], n)
            };
            for j in partners.iter().map(|a| a.index).chain(i + 1..end) {
                if !self.bodies[j].alive {
                    continue;
                }
                let diff = self.bodies[j].pos - self.bodies[i].pos;
                let dist2 = diff.length_squared();
                let sum_r = ri_coll + self.coll_rad_scratch[j];
                if refine {
                    if dist2 < 0.25 {
                        limit2 = limit2.min(self.pair_step_limit2(i, j, dist2, sum_r));
                        if record {
                            let window = self.recorder.radii[i] + self.recorder.radii[j];
                            if dist2 < window * window {
                                self.recorder.observe(
                                    [&self.bodies[i], &self.bodies[j]],
                                    [self.phys_rad_scratch[i], self.phys_rad_scratch[j]],
                                    self.orbital_years,
                                    self.age_myr,
                                    window,
                                );
                            }
                        }
                    }
                } else if dist2 < 16. * sum_r * sum_r
                    && diff.dot(self.bodies[j].vel - self.bodies[i].vel) < 0.
                {
                    self.close_pair = true;
                }
                // A fast pair may enter and leave between two endpoints.
                let Some(dj) = self.drift_scratch[j] else {
                    continue;
                };
                let reach = sum_r + di.length + dj.length;
                if dist2 > reach * reach {
                    continue;
                }
                let drift = dj.delta - di.delta;
                if let Some((entry, velocity_step, first)) =
                    Drift::entry(diff, drift, dj.second - di.second, sum_r)
                {
                    if self.preview {
                        return true;
                    }
                    let velocity = velocity_step / dt_orb;
                    let clip = record.then(|| {
                        self.recorder.begin_hit(
                            [&self.bodies[i], &self.bodies[j]],
                            [self.phys_rad_scratch[i], self.phys_rad_scratch[j]],
                            (self.age_myr, self.orbital_years),
                            entry,
                            velocity,
                            (drift, dj.second - di.second, dt_orb, first),
                        )
                    });
                    let result = self.resolve_pair_collision(i, j, entry, velocity);
                    if let Some(clip) = clip {
                        self.recorder
                            .finish_hit(clip, &self.bodies[i], &self.bodies[j], result);
                    }
                    // Neither survivor followed its old drift after contact. Do
                    // not replay either path against a third body in this step.
                    self.drift_scratch[j] = None;
                    self.refresh_single_collision_radius(i);
                    self.refresh_single_collision_radius(j);
                    any_changed = true;
                    break;
                }
            }
        }

        if record {
            self.recorder.finish_step(self.orbital_years, &self.bodies);
        }
        self.set_step_limit(limit2);
        any_changed
    }

    // Relative energy at a finite separation already includes part of
    // gravitational focusing. At a physical intersection h = R v sin(theta).
    // The accelerated encounter sampler also admits near misses. For those
    // retain a statistical angle on the enlarged sphere, never clamp all
    // of them to a tangential strike at the physical radius.
    pub(super) fn contact(rel_pos: DVec3, rel_vel: DVec3, radius: f64, escape: f64) -> Contact {
        let r = rel_pos.length().max(radius);
        let v = rel_vel.length();
        let speed = (v * v + escape * escape * (1. - radius / r)).sqrt();
        let h = rel_pos.cross(rel_vel).length();
        let b = h / (radius * speed).max(1e-30);
        let sampled = b > 1. + 1e-12;
        Contact {
            v_imp: speed,
            v_esc: escape,
            sampled,
            b_param: if sampled {
                (h / (r * v).max(1e-30)).min(1.)
            } else {
                b.min(1.)
            },
        }
    }

    fn resolve_pair_collision(
        &mut self,
        i: usize,
        j: usize,
        entry: DVec3,
        velocity: DVec3,
    ) -> (ImpactRegime, Contact) {
        let (big, small, rel_pos, rel_vel) =
            if self.bodies[i].total_mass_me() >= self.bodies[j].total_mass_me() {
                (i, j, entry, velocity)
            } else {
                (j, i, -entry, -velocity)
            };

        let m_big = self.bodies[big].total_mass_me();
        let m_small = self.bodies[small].total_mass_me();
        let m_tot_me = (m_big + m_small).max(1e-9);
        let m_tot_sol = m_tot_me * EARTH_MASS_IN_SOLAR;
        let r_big = self.phys_rad_scratch[big].max(1e-6);
        let r_small = self.phys_rad_scratch[small].max(1e-6);
        let r_phys_sum = r_big + r_small;
        let coll_sum = self.coll_rad_scratch[big] + self.coll_rad_scratch[small];

        // Mutual surface escape velocity v_esc = sqrt(2 G (M1 + M2) / (R1 + R2))
        let v_esc = (2.0 * m_tot_sol / r_phys_sum).sqrt();
        let contact = Self::contact(rel_pos, rel_vel, r_phys_sum, v_esc);
        let Contact { v_imp, b_param, .. } = contact;
        let b_crit = (r_big / r_phys_sum).clamp(0.45, 0.85);
        let mass_ratio = (m_small / m_big.max(1e-9)).clamp(0.0, 1.0);

        // Leinhardt & Stewart (2012) Universal Law: specific impact energy Q_R vs oblique disruption Q*_RD(b)
        let mu_red = (m_big * m_small) / m_tot_me;
        let q_r = 0.5 * (mu_red / m_tot_me) * v_imp * v_imp;
        let q_rd_0 = 0.57 * v_esc * v_esc; // c* = 1.9 equivalent-sphere head-on disruption energy
        let l_overlap = (r_phys_sum * (1.0 - b_param)).clamp(0.0, 2.0 * r_small);
        let alpha_int = ((3.0 * r_small * l_overlap * l_overlap - l_overlap.powi(3))
            / (4.0 * r_small.powi(3)).max(1e-18))
        .clamp(0.05, 1.0);
        let mu_alpha = (alpha_int * m_big * m_small) / (alpha_int * m_small + m_big).max(1e-12);
        let q_rd = (q_rd_0 * libm::pow(mu_red / mu_alpha.max(1e-12), 1.5)).max(1e-9);
        let q_ratio = q_r / q_rd;

        if b_param > b_crit && v_imp > 1.18 * v_esc && mass_ratio > 0.10 && m_big < 25.0 {
            self.apply_hit_and_run(big, small, rel_pos, rel_vel, contact, coll_sum);
            (ImpactRegime::HitAndRun, contact)
        } else {
            let regime = if q_ratio >= 0.80 && m_big < 20.0 {
                ImpactRegime::ErosiveShatter
            } else if b_param >= 0.24 && q_ratio >= 0.18 && mass_ratio >= 0.08 && m_big < 25.0 {
                ImpactRegime::ObliqueGiant
            } else {
                ImpactRegime::Accretion
            };
            self.merge_bodies(big, small, rel_pos, rel_vel, contact, q_ratio, regime);
            (regime, contact)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_hit_and_run(
        &mut self,
        big: usize,
        small: usize,
        rel_pos: DVec3,
        rel_vel: DVec3,
        contact: Contact,
        coll_sum: f64,
    ) {
        let Contact {
            v_imp,
            v_esc,
            b_param,
            sampled,
        } = contact;
        let m_big = self.bodies[big].total_mass_me();
        let m_small = self.bodies[small].total_mass_me();
        let m_tot = (m_big + m_small).max(1e-9);
        let radius_ratio =
            self.bodies[small].physical_radius_earth() / self.bodies[big].physical_radius_earth();
        let n_hat = rel_pos.normalize_or_zero();
        let v_n = rel_vel.dot(n_hat);

        // The last kick can change the normal speed after the drift.
        // Set the outgoing component from the entry speed and preserve COM momentum.
        let end_v_n = (self.bodies[small].vel - self.bodies[big].vel).dot(n_hat);
        let impulse = (-0.30 * v_n - end_v_n) / (1.0 / m_big + 1.0 / m_small);
        self.bodies[big].vel -= (impulse / m_big) * n_hat;
        self.bodies[small].vel += (impulse / m_small) * n_hat;

        // Restore the inbound side even if the runner has already crossed
        // the target. Preserve the drifted centre of mass.
        let offset = n_hat * (coll_sum * 1.02) - (self.bodies[small].pos - self.bodies[big].pos);
        self.bodies[big].pos -= offset * (m_small / m_tot);
        self.bodies[small].pos += offset * (m_big / m_tot);

        // Mantle & volatile stripping on the smaller runner (Reinhardt et al. 2022: forms 55-70% Fe Mercury analogs!)
        let v_ratio = v_imp / v_esc.max(1e-5);
        let strip_frac = (0.16 + 0.22 * (v_ratio - 1.15)).clamp(0.14, 0.55);
        let stripped_si = self.bodies[small].silicate_me * strip_frac;
        let stripped_h2o = self.bodies[small].water_me * (strip_frac * 1.45).min(0.75);
        let runner =
            evolution::retention(&self.bodies[small], &self.bodies[big], v_imp, b_param, 0.35);
        let survivor =
            evolution::retention(&self.bodies[big], &self.bodies[small], v_imp, b_param, 1.);
        let stripped_gas = self.bodies[small].gas_me * (1. - runner);
        let target_loss = self.bodies[big].gas_me * (1. - survivor);
        self.bodies[big].gas_me -= target_loss;
        self.bodies[big].vapor_me *= survivor;
        self.bodies[big].impact_loss_me += target_loss;
        self.bodies[small].impact_loss_me += stripped_gas;

        let ice_lost =
            self.bodies[small].ice_me * stripped_h2o / self.bodies[small].water_me.max(1e-30);
        self.bodies[small].ice_me -= ice_lost;
        self.bodies[small].vapor_me *= runner;
        self.bodies[small].silicate_me -= stripped_si;
        self.bodies[small].water_me -= stripped_h2o;
        self.bodies[small].gas_me -= stripped_gas;
        self.monitor.transfers.stripped_me += stripped_gas + target_loss;

        // Return stripped rocky/icy mantle debris into the 1D DiskGrid pebble reservoir!
        let mid_pos = (self.bodies[big].pos * m_big + self.bodies[small].pos * m_small) / m_tot;
        let mid_vel = (self.bodies[big].vel * m_big + self.bodies[small].vel * m_small) / m_tot;
        let ejecta_solids = stripped_si + stripped_h2o;
        self.disk
            .return_debris(mid_pos.xz().length(), ejecta_solids, ice_lost);

        // Energy-conserving grazing tidal/shock heating (exact 0.5*Q_R factor + mass-weighted silicate/H2 c_p!)
        let mu_frac = (m_big * m_small) / (m_tot * m_tot);
        let c_p_big = ((self.bodies[big].solid_mass_me() * 1200.0
            + self.bodies[big].gas_me * 14300.0)
            / m_big.max(1e-9))
        .max(1200.0);
        let dt_global =
            (1.035e5 * (1200.0 / c_p_big) * mu_frac * v_imp * v_imp).clamp(80.0, 2600.0);
        self.bodies[big].excess_heat_k = libm::pow(
            self.bodies[big].excess_heat_k.powi(4) + (dt_global * 0.65).powi(4),
            0.25,
        )
        .min(3400.0);
        self.bodies[small].excess_heat_k = libm::pow(
            self.bodies[small].excess_heat_k.powi(4) + (dt_global * 1.15).powi(4),
            0.25,
        )
        .min(3500.0);
        self.bodies[big].impact_count += 1;
        self.bodies[small].impact_count += 1;
        self.bodies[big].giant_impact_count += 1;
        self.bodies[small].giant_impact_count += 1;
        self.bodies[big].last_impact_age_myr = self.age_myr;
        self.bodies[small].last_impact_age_myr = self.age_myr;

        let host = self.host_mass_solar();
        self.bodies[big].mark_impact(rel_pos, m_small / m_big);
        self.bodies[small].mark_impact(-rel_pos, m_big / m_small);
        for (i, j, previous_mass, other_mass) in
            [(big, small, m_big, m_small), (small, big, m_small, m_big)]
        {
            let other = self.bodies[j].id;
            self.bodies[i].record_encounter(
                self.age_myr,
                self.snow_line,
                host,
                ImpactRegime::HitAndRun,
                Encounter {
                    other,
                    previous_mass,
                    other_mass,
                    other_radius_ratio: if i == big {
                        radius_ratio
                    } else {
                        1. / radius_ratio
                    },
                    speed_ratio: v_imp / v_esc,
                    angle_deg: libm::asin(b_param).to_degrees(),
                    sampled,
                    transferred: 0.,
                },
            );
        }
        self.hit_and_run_count += 1;
        self.total_impacts += 1;
        self.last_major_impact_myr = self.age_myr;

        let ice_frac = if ejecta_solids > 1e-9 {
            (stripped_h2o / ejecta_solids).clamp(0.0, 1.0)
        } else {
            (self.bodies[small].water_me / m_small.max(1e-9)).clamp(0.0, 1.0)
        };
        let peak_temp_k =
            (self.bodies[big].eq_temp_k + 1.8 * dt_global + 1400.0 * (v_ratio - 0.9).max(0.0))
                .clamp(1700.0, 7200.0);
        let big_id = self.bodies[big].id;

        self.push_impact_event(
            mid_pos,
            mid_vel,
            rel_pos,
            rel_vel,
            ImpactRegime::HitAndRun,
            b_param,
            v_ratio,
            v_imp,
            ejecta_solids + stripped_gas + target_loss,
            m_tot,
            peak_temp_k,
            ice_frac,
            big_id,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn merge_bodies(
        &mut self,
        big: usize,
        small: usize,
        rel_pos: DVec3,
        rel_vel: DVec3,
        contact: Contact,
        q_ratio: f64,
        regime: ImpactRegime,
    ) {
        let Contact {
            v_imp,
            v_esc,
            b_param,
            sampled,
        } = contact;
        if self.bodies[small].classify() == BodyKind::GasGiant
            && self.bodies[big].classify() == BodyKind::GasGiant
        {
            self.giant_mergers += 1;
        }
        let b_pos = self.bodies[big].pos;
        let b_vel = self.bodies[big].vel;
        let s_pos = self.bodies[small].pos;
        let s_vel = self.bodies[small].vel;

        let m_big = self.bodies[big].total_mass_me();
        let m_small = self.bodies[small].total_mass_me();
        let m_tot = (m_big + m_small).max(1e-9);
        let radius_ratio =
            self.bodies[small].physical_radius_earth() / self.bodies[big].physical_radius_earth();

        // Conserve center of mass and linear momentum exactly!
        let new_pos = (b_pos * m_big + s_pos * m_small) / m_tot;
        let new_vel = (b_vel * m_big + s_vel * m_small) / m_tot;

        let mass_ratio = (m_small / m_big.max(1e-9)).clamp(0.0, 1.0);
        let v_ratio = v_imp / v_esc.max(1e-5);
        let energy_ratio = v_ratio * v_ratio;

        // Energy-conserving thermodynamic global heating Delta T = f_heat * Q_R / c_p_eff
        // (Q_R = 0.5 * mu_frac * v_imp^2, silicate c_p = 1200 J/kg/K, H2/He c_p = 14,300 J/kg/K, zero 45 K floor!)
        let mu_frac = (m_big * m_small) / (m_tot * m_tot);
        let m_gas_tot = self.bodies[big].gas_me + self.bodies[small].gas_me;
        let m_sol_tot = (m_tot - m_gas_tot).max(0.0);
        let c_p_eff = ((m_sol_tot * 1200.0 + m_gas_tot * 14300.0) / m_tot).max(1200.0);
        let raw_temp_boost = 1.035e5 * (1200.0 / c_p_eff) * mu_frac * v_imp * v_imp;
        let is_gas_dom = (m_gas_tot / m_tot) > 0.15;
        // For H2/He giants, Stefan-Boltzmann photospheric excess radiates kinetic energy over ~1 Myr
        // (capped <= 550 K so a 1 M_earth hit on a Hot Jupiter warms T_eff by ~150-300 K, NOT 4,148 K!)
        let impact_temp_boost = if is_gas_dom {
            (raw_temp_boost * 0.72).clamp(0.0, 550.0)
        } else {
            raw_temp_boost.clamp(0.0, 3500.0)
        };

        // Physical impact atmospheric stripping (Inamdar & Schlichting 2015; Biersteker & Schlichting 2019):
        // Tiny planetesimals hitting a Gas Giant strip 0% of its massive envelope! Only comparable-mass
        // giant impacts on lower-gravity worlds strip significant H2/He.
        let gas_retention = if m_tot >= 28.0 && mass_ratio < 0.18 {
            1.0
        } else {
            let strip = (0.82
                * libm::pow(mass_ratio, 0.75)
                * energy_ratio.min(2.0)
                * libm::pow(10.0 / m_tot.max(0.5), 0.35))
            .clamp(0.0, 0.72);
            1.0 - strip
        };

        let target_keep = evolution::retention(
            &self.bodies[big],
            &self.bodies[small],
            v_imp,
            b_param,
            gas_retention,
        );
        let incoming_keep = evolution::retention(
            &self.bodies[small],
            &self.bodies[big],
            v_imp,
            b_param,
            gas_retention,
        );
        let incoming_epoch = self.bodies[small].envelope_epoch;
        let s_iron = self.bodies[small].iron_me;
        let s_silicate = self.bodies[small].silicate_me;
        let s_ice = self.bodies[small].ice_me;
        let s_vapor = self.bodies[small].vapor_me;
        let mut ejected_ice = 0.;
        let s_water = self.bodies[small].water_me;
        let s_gas = self.bodies[small].gas_me;
        let s_impacts = self.bodies[small].impact_count;
        let small_id = self.bodies[small].id;
        let big_id = self.bodies[big].id;

        // Oblique impact transfers spin & axial obliquity tilt!
        let l_imp = rel_pos.cross(rel_vel);
        let tilt_kick = ((l_imp.x + l_imp.z).signum() as f32) * (mass_ratio.sqrt() as f32) * 0.48;

        let mut ejecta_solids = 0.0_f64;
        let mut ejecta_water = 0.0_f64;
        let eq_temp_big = self.bodies[big].eq_temp_k;

        {
            let target = &mut self.bodies[big];
            target.pos = new_pos;
            target.vel = new_vel;
            target.iron_me += s_iron;
            target.silicate_me += s_silicate;
            target.water_me += s_water;
            target.ice_me += s_ice;
            target.delivered_h2o_me += s_ice + s_vapor;
            let gas_before = target.gas_me + s_gas;
            if let (Some(epoch), Some(incoming)) = (&mut target.envelope_epoch, incoming_epoch) {
                let retained = target.gas_me * target_keep;
                let added = s_gas * incoming_keep;
                *epoch = evolution::mix_epoch(*epoch, retained, incoming, added);
                target.gas_me = retained + added;
                target.vapor_me = target.vapor_me * target_keep + s_vapor * incoming_keep;
            } else {
                target.vapor_me = (target.vapor_me + s_vapor) * gas_retention;
                target.gas_me = gas_before * gas_retention;
            }
            let loss = if target.envelope_epoch.is_some() {
                (gas_before - target.gas_me).max(0.)
            } else {
                gas_before * (1. - gas_retention)
            };
            self.monitor.transfers.stripped_me += loss;
            target.impact_loss_me += loss;

            // Leinhardt & Stewart (2012) Eq. 44 continuous Erosive Shatter remnant law (continuous at q_ratio = 1.8 -> 0.10!)
            if regime == ImpactRegime::ErosiveShatter {
                let lr_frac = if q_ratio >= 1.8 {
                    (0.10 * libm::pow(q_ratio / 1.8, -1.5)).clamp(0.03, 0.10)
                } else {
                    (1.0 - 0.5 * q_ratio).clamp(0.10, 0.85)
                };
                let strip_total =
                    (m_tot * (1.0 - lr_frac)).min(target.silicate_me + target.water_me);
                let mut rem = strip_total;
                let w_lost = rem.min(target.water_me * 0.75);
                ejected_ice = target.ice_me * w_lost / target.water_me.max(1e-30);
                target.ice_me -= ejected_ice;
                target.water_me -= w_lost;
                rem -= w_lost;
                let si_lost = rem.min(target.silicate_me * 0.65);
                target.silicate_me -= si_lost;
                ejecta_water = w_lost;
                ejecta_solids = w_lost + si_lost;
            }

            target.impact_count += s_impacts + 1;
            let is_giant_impact = matches!(
                regime,
                ImpactRegime::ObliqueGiant | ImpactRegime::ErosiveShatter
            ) || (mass_ratio >= 0.08 && m_tot >= 0.15);
            if is_giant_impact {
                target.giant_impact_count += 1;
                target.debris_epoch_myr = if regime == ImpactRegime::ObliqueGiant {
                    self.age_myr
                } else {
                    -100.
                };
            }
            target.last_impact_age_myr = self.age_myr;
            // Radiative flux combination (T_old^4 + T_imp^4)^0.25 avoids linear stacking of tiny impacts!
            let max_ex = if is_gas_dom { 550.0 } else { 3500.0 };
            target.excess_heat_k = libm::pow(
                target.excess_heat_k.powi(4) + impact_temp_boost.powi(4),
                0.25,
            )
            .min(max_ex);
            target.spin_rate = (target.spin_rate + 0.65 * mass_ratio.sqrt()).min(4.8);
            target.axial_tilt = (target.axial_tilt + tilt_kick).clamp(-1.35, 1.35);

            // Canup & Asphaug (2001) / Lock et al. (2018): Hill-stable oblique giant-impact moons
            let r_orbit = new_pos.xz().length();
            let r_host = target.physical_radius_earth();
            let host_m = if self.config.star_architecture.is_circumbinary() && self.stars.len() >= 2
            {
                self.stars[0].mass_solar + self.stars[1].mass_solar
            } else {
                self.config.star_mass_solar
            };
            let rh_host = hill_radius_au(r_orbit.max(0.015), m_tot, host_m);
            let max_moon_rp = 0.42 * rh_host / (r_host * EARTH_RADIUS_IN_AU).max(1e-7);
            if (0.22..=12.0).contains(&m_tot)
                && target.moons.len() < 2
                && max_moon_rp >= 5.5
                && (regime == ImpactRegime::ObliqueGiant || (b_param >= 0.34 && mass_ratio >= 0.10))
            {
                let m_rad = (r_host * (0.18 + 0.12 * mass_ratio.sqrt())).clamp(0.14, 0.38);
                let is_icy = target.water_me / target.total_mass_me().max(1e-6) > 0.15;
                let m_seed =
                    ((target.seed * 13.7 + (target.impact_count as f32) * 0.618).fract()).abs();
                let raw_orb = if target.moons.is_empty() {
                    12.0 + 14.0 * m_seed as f64
                } else {
                    28.0 + 16.0 * m_seed as f64
                };
                let clamped_orb = raw_orb.min(max_moon_rp).max(3.6);
                // A merger can fall between disk updates. The inspector can
                // sample this moon before its first tidal evolution step.
                let orbit_au = clamped_orb * r_host * EARTH_RADIUS_IN_AU;
                target.moons.push(Moon {
                    name_suffix: "I".into(),
                    radius_re: m_rad,
                    orbit_rp: clamped_orb,
                    free_orbit_au: Some(orbit_au),
                    phase: f64::from(m_seed) * 2. * PI,
                    period_days: crate::satellites::period_days(orbit_au, target.total_mass_me()),
                    origin: MoonOrigin::ImpactForged,
                    composition: if is_icy {
                        MoonComposition::Icy
                    } else {
                        MoonComposition::Rocky
                    },
                    seed: m_seed,
                });
                Self::sort_and_label_moons(&mut target.moons);
            }
        }
        if ejecta_solids > 0.0 {
            self.disk
                .return_debris(new_pos.xz().length(), ejecta_solids, ejected_ice);
        }

        let host = self.host_mass_solar();
        self.bodies[big].mark_impact(rel_pos, mass_ratio);
        self.bodies[big].record_encounter(
            self.age_myr,
            self.snow_line,
            host,
            regime,
            Encounter {
                other: small_id,
                previous_mass: m_big,
                other_mass: m_small,
                other_radius_ratio: radius_ratio,
                speed_ratio: v_imp / v_esc,
                angle_deg: libm::asin(b_param).to_degrees(),
                sampled,
                transferred: s_ice + s_vapor,
            },
        );
        self.bodies[small].alive = false;
        self.total_impacts += 1;

        // Seamless follow-cam survivor handoff!
        if self.selected_body_id == Some(small_id) {
            let from = self.selection_merger.map_or(small_id, |(id, _)| id);
            self.selection_merger = Some((from, big_id));
            self.selected_body_id = Some(big_id);
        }

        if m_small >= 0.015 || m_tot >= 0.12 {
            if m_tot >= 0.15 {
                self.last_major_impact_myr = self.age_myr;
            }
            let est_ejecta = ejecta_solids.max(
                m_small
                    * if regime == ImpactRegime::ObliqueGiant {
                        0.14
                    } else {
                        0.05
                    },
            );
            let total_ice = (self.bodies[big].water_me + ejecta_water)
                / (self.bodies[big].total_mass_me() + ejecta_solids).max(1e-9);
            let peak_temp_k =
                (eq_temp_big + 1.9 * impact_temp_boost + 1500.0 * (v_ratio - 0.9).max(0.0))
                    .clamp(1600.0, 7500.0);
            self.push_impact_event(
                new_pos,
                new_vel,
                rel_pos,
                rel_vel,
                regime,
                b_param,
                v_ratio,
                v_imp,
                est_ejecta,
                m_tot,
                peak_temp_k,
                total_ice.clamp(0.0, 1.0),
                big_id,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_impact_event(
        &mut self,
        pos: DVec3,
        vel: DVec3,
        rel_pos: DVec3,
        rel_vel: DVec3,
        regime: ImpactRegime,
        b_param: f64,
        v_ratio: f64,
        v_imp: f64,
        ejecta_mass_me: f64,
        m_tot: f64,
        peak_temp_k: f64,
        ice_fraction: f64,
        survivor_id: u32,
    ) {
        let impact_axis = if rel_pos.length_squared() > 1e-12 {
            rel_pos.normalize()
        } else {
            vel.normalize_or_zero()
        };
        // Reconstruct the contact tangent in the encounter plane. This
        // directs the plume without feeding a visual velocity back into Verlet.
        let tangent = (rel_vel - impact_axis * rel_vel.dot(impact_axis)).normalize_or_zero();
        let rel_vel_dir = tangent * b_param - impact_axis * (1. - b_param * b_param).max(0.).sqrt();
        let plane_normal = {
            let n = rel_pos.cross(rel_vel);
            if n.length_squared() > 1e-12 {
                n.normalize()
            } else {
                DVec3::Y
            }
        };

        let regime_boost = match regime {
            ImpactRegime::Accretion => 0.85,
            ImpactRegime::ObliqueGiant => 1.25,
            ImpactRegime::HitAndRun => 1.15,
            ImpactRegime::ErosiveShatter => 1.40,
        };
        let intensity = ((0.55 + 0.42 * libm::log(1.0 + ejecta_mass_me * 22.0)) * regime_boost)
            .clamp(0.50, 2.5) as f32;
        // Tight proportionate physical plume base radius (0.045 - 0.24 AU — never a giant tennis ball!)
        let radius_au = (0.045 + 0.056 * libm::log(1.0 + m_tot * 2.5)).clamp(0.045, 0.24) as f32;
        // Local orbital speed scaling so ejecta shears gracefully along orbits instead of flying off hyperbolically
        let v_k = (self.host_mass_solar() / pos.length().max(0.06)).sqrt();
        let ejecta_speed_code = (v_imp * 0.42).clamp(0.04 * v_k, 0.34 * v_k) as f32;
        let duration_sec = (2.8 + 1.6 * (intensity / 2.5)).clamp(2.8, 4.8);
        let seed = ((self.total_impacts as f32) * 0.618_034).fract();

        self.impact_events.push(ImpactEvent {
            pos,
            vel,
            impact_axis,
            rel_vel_dir,
            plane_normal,
            regime,
            impact_param_b: b_param as f32,
            v_ratio: v_ratio as f32,
            ejecta_mass_me: ejecta_mass_me as f32,
            ejecta_speed_code,
            peak_temp_k: peak_temp_k as f32,
            ice_fraction: ice_fraction as f32,
            intensity,
            radius_au,
            survivor_id,
            age_t: 0.0,
            duration_sec,
            seed,
            ejecta_spawned: false,
        });
        if self.impact_events.len() > 16 {
            self.impact_events.remove(0);
        }
    }
}
