//! Disk torques and the optional post-gas stirring control.

use super::*;

// Masses usually stay fixed for many gravity steps. Key both inputs exactly
// so growth, mergers and changes in body order need no invalidation pass.
#[derive(Clone, Copy, Default)]
pub(super) struct MassFactors {
    mass: f64,
    host: f64,
    damping: f64,
    corotation: f64,
    q_norm: f64,
    sigma_scale: f64,
}

impl MassFactors {
    fn new(mass: f64, host: f64) -> Self {
        let m_coro = (1.15 * libm::pow(host, 0.85)).clamp(0.14, 1.35);
        Self {
            mass,
            host,
            damping: 0.32 + 0.25 * libm::pow(mass.clamp(0.05, 10.0), 0.45),
            corotation: if mass < m_coro {
                libm::pow(mass / m_coro, 1.35)
            } else {
                1.0
            },
            q_norm: (mass / (4.5 * libm::pow(host.clamp(0.12, 1.5), 0.55))).min(3.5),
            sigma_scale: 55.0 * libm::pow(host.clamp(0.10, 2.0), 0.45),
        }
    }
}

impl Simulation {
    /// Apply eccentricity and inclination damping and migration across the live gap profile.
    pub(super) fn apply_emergent_disk_torques(&mut self, dt_orb: f64, dt_myr: f64, midpoint: bool) {
        let m_star = self.host_mass_solar();
        let mig_strength = self.config.migration_strength;
        let is_cb = self.disk.inner_cavity_au > 0.0;
        let r_mag = if !is_cb && self.config.profile == FormationModel::Receding {
            torques::torque_edge(self.disk.r_in, self.gas_fraction)
        } else {
            self.disk.r_in
        };
        let alpha_rel = (self.config.alpha_visc / 4.0e-4).clamp(0.4, 3.0);
        let m_mig_min = (0.25 * libm::pow(m_star, 0.85)).clamp(0.06, 0.28);

        // Instantaneous radial spacing drives the compact-system brake. No resonant angles are tracked.
        let mmr_outer_r = (0.65 * m_star.sqrt()).max(0.26);
        let mut inner_radii = [0.0_f64; 32];
        let mut n_inner_r = 0_usize;
        let regime = torques::Regime::for_model(self.config.profile);
        let spacing_brake = regime.is_none()
            && !matches!(
                self.config.profile,
                FormationModel::Free | FormationModel::Coupled
            );
        if spacing_brake && mig_strength > 0.0 {
            for b in &self.bodies {
                if b.alive && !b.is_rogue && b.eccentricity < 0.35 && b.total_mass_me() >= 0.10 {
                    let rxz = b.pos.xz().length();
                    if rxz < mmr_outer_r && n_inner_r < 32 {
                        inner_radii[n_inner_r] = rxz;
                        n_inner_r += 1;
                    }
                }
            }
            inner_radii[..n_inner_r].sort_by(|a, b| a.total_cmp(b));
        }

        self.torque_scratch
            .resize(self.bodies.len(), MassFactors::default());
        for (b, factors) in self.bodies.iter_mut().zip(&mut self.torque_scratch) {
            // Never apply nebular gas damping or migration to unbound hyperbolic rogues!
            if !b.alive || b.is_rogue || b.eccentricity >= 0.90 {
                continue;
            }
            let r_xz = b.pos.xz().length();
            if r_xz < r_mag * 0.8 {
                // Inside the cavity the disk has no torque. Clamping r here
                // would shorten both basis vectors and drain orbital energy.
                continue;
            }
            let ds = self.disk.sample_all(r_xz);
            let sigma_g = ds.sigma_g;
            if sigma_g <= 1e-4 {
                continue;
            }

            let inv_r = 1.0 / r_xz;
            let r_hat_x = b.pos.x * inv_r;
            let r_hat_z = b.pos.z * inv_r;
            // Right-handed +Y prograde tangential unit vector: t_hat = (+r_hat_z, -r_hat_x)
            let t_hat_x = r_hat_z;
            let t_hat_z = -r_hat_x;

            let v_k = (m_star * inv_r).sqrt();
            let omega_k = v_k * inv_r;
            let h_r = ds.h_over_r;
            let h = h_r * r_xz;
            let m_me = b.total_mass_me();
            if factors.mass != m_me || factors.host != m_star {
                *factors = MassFactors::new(m_me, m_star);
            }
            let sigma_rel = (sigma_g / 63.7).clamp(0.0, 20.0);

            // 1. Eccentricity & inclination damping (adiabatically bounded <= 0.045 * Omega_K * dt_orb!)
            let g_self = ds.gap;
            let v_r = b.vel.x * r_hat_x + b.vel.z * r_hat_z;
            let v_t = b.vel.x * t_hat_x + b.vel.z * t_hat_z;

            let damp_rate_myr =
                self.damping_scale * sigma_rel * factors.damping * (0.35 + 0.65 * g_self)
                    / (h_r / 0.05);
            let decay = (damp_rate_myr * dt_myr).min(0.045 * omega_k * dt_orb);
            let damp_frac = (1.0 - libm::exp(-decay)).clamp(0.0, 0.12);

            let new_v_r = v_r * (1.0 - damp_frac);
            // At the midpoint solve the component damping at fixed position.
            // Split tangential damping evenly around the migration impulse.
            let (new_v_y, new_v_t, half_drag) = if midpoint {
                let decay = decay.min(-libm::log(0.88_f64));
                let half = libm::exp(-0.275 * decay);
                (
                    b.vel.y * libm::exp(-1.15 * decay),
                    v_t + (v_k - v_t) * (1. - half * half),
                    half,
                )
            } else {
                (
                    b.vel.y * (1. - damp_frac * 1.15),
                    v_t + (v_k - v_t) * damp_frac * 0.55,
                    1.,
                )
            };

            b.vel.x = new_v_r * r_hat_x + new_v_t * t_hat_x;
            b.vel.z = new_v_r * r_hat_z + new_v_t * t_hat_z;
            b.vel.y = new_v_y;

            // 2. Emergent Asymmetric Lindblad + Corotation Torque Migration (Paardekooper + Kanagawa)
            if mig_strength > 0.0 && m_me > m_mig_min {
                let g_in = self.disk.average_gap_in_annulus(
                    (r_xz * 0.68).min(r_xz - 2.4 * h).max(r_mag),
                    (r_xz * 0.88).min(r_xz - 1.2 * h).max(r_mag),
                );
                let g_out = self.disk.average_gap_in_annulus(
                    (r_xz * 1.14).max(r_xz + 1.2 * h),
                    (r_xz * 1.44).max(r_xz + 3.2 * h),
                );

                let inner_disk_me = 2.0 * PI * r_xz * r_xz * sigma_g * 0.45;
                // Pierens & Raymond (2011): Grand-Tack outward reversal requires low viscosity (alpha <= 5e-4);
                // in high-viscosity disks (alpha > 8e-4), viscous inflow refills gaps and drives Hot Jupiters inward!
                let visc_tack = (5.0e-4 / self.config.alpha_visc.max(2.0e-4)).clamp(0.42, 1.05);
                let inner_torque_w = ((inner_disk_me / (m_me * 0.60).max(1.0)).clamp(0.15, 1.0)
                    * visc_tack)
                    .clamp(0.12, 1.0);
                let lindblad_asym = -3.6 * g_out + 2.3 * g_in * inner_torque_w;

                // Universal magnetospheric / Artymowicz-Lubow circumbinary cavity trap (Masset et al. 2006; Pierens & Nelson 2013):
                // Smoothly zeroes inward migration approaching the inner cavity rim WITHOUT firing a hyperbolic
                // Oberth rocket at periapsis (which previously slung eccentric planets to e > 1!).
                let trap_stop = if is_cb {
                    (self.disk.inner_cavity_au * 1.12).max(r_mag * 1.25 * self.trap_scale)
                } else {
                    r_mag * 1.25 * self.trap_scale
                };
                let trap_outer = if is_cb {
                    trap_stop * 1.42
                } else {
                    r_mag * 1.95 * self.trap_scale
                };
                let mut dir_factor = (-lindblad_asym / 1.3).clamp(-1.45, 1.85);
                if r_xz < trap_outer && dir_factor > 0.0 {
                    let inward_keep =
                        ((r_xz - trap_stop) / (trap_outer - trap_stop)).clamp(0.0, 1.0);
                    dir_factor *= inward_keep * inward_keep;
                }
                if r_xz < trap_stop {
                    // Gentle circularizing restoring push ONLY on nearly-circular orbits (never Oberth-pumping!)
                    let push_t = ((trap_stop - r_xz) / (trap_stop - r_mag * 0.75)).clamp(0.0, 1.0);
                    if b.eccentricity < 0.12 {
                        dir_factor = (-0.25 * push_t).min(dir_factor);
                    } else {
                        dir_factor = 0.0;
                    }
                    // Damp radial motion only. Pulling the tangential velocity
                    // towards sqrt(M_star/r) adds a spurious torque which depends
                    // on planet mass and on the finite-step Verlet circular speed.
                    let circ = -libm::expm1(-0.30 * push_t * omega_k * dt_orb);
                    #[cfg(not(target_arch = "wasm32"))]
                    let control = self.tangential_control;
                    #[cfg(target_arch = "wasm32")]
                    let control = false;
                    if control {
                        let vr = (b.vel.x * r_hat_x + b.vel.z * r_hat_z) * (1.0 - circ);
                        let vt = b.vel.x * t_hat_x + b.vel.z * t_hat_z;
                        let vt = vt + (v_k - vt) * circ;
                        b.vel.x = vr * r_hat_x + vt * t_hat_x;
                        b.vel.z = vr * r_hat_z + vt * t_hat_z;
                    } else {
                        b.vel.x -= new_v_r * circ * r_hat_x;
                        b.vel.z -= new_v_r * circ * r_hat_z;
                    }
                }

                // Exact single-power 1/M_star Paardekooper Type I scaling (no double-counted 1/M_star^2!)
                let scaled_sigma = sigma_g * libm::pow(r_xz, 0.80);
                let sigma_local_rel = (scaled_sigma / 55.0).clamp(0.0, 20.0);
                let sigma_star_rel = (scaled_sigma / factors.sigma_scale).clamp(0.0, 30.0);
                let type_i = 0.72
                    * sigma_star_rel
                    * factors.q_norm
                    * factors.corotation
                    * (0.05 / h_r).powi(2)
                    * libm::pow(r_xz / 1.0, -0.42);

                let type_i = match self.config.profile {
                    FormationModel::Linear
                    | FormationModel::Free
                    | FormationModel::Reduced
                    | FormationModel::Coupled => {
                        // Locally isothermal Type I inverse drift time (Tanaka et al. 2002).
                        // The assumed surface density slope is -1. Taper the replacement
                        // above thermal mass, where the linear derivation ceases to apply.
                        let ratio = m_me * EARTH_MASS_IN_SOLAR / m_star;
                        let local = sigma_g * r_xz * r_xz * EARTH_MASS_IN_SOLAR / m_star;
                        let linear = 3.8 * ratio * local * (omega_k * 2.0 * PI * 1e6) / (h_r * h_r);
                        let gain = if self.config.profile == FormationModel::Reduced {
                            0.1
                        } else {
                            1.0
                        };
                        let weight = 1. / (1. + (ratio / h_r.powi(3)).powi(2));
                        type_i + weight * (gain * linear - type_i)
                    }
                    _ => type_i,
                };

                let type_ii = 0.60
                    * alpha_rel
                    * libm::pow(sigma_local_rel, 0.45)
                    * libm::pow(r_xz / 3.0, -0.45);
                let type_ii = if self.config.profile.kanagawa_migration() {
                    // Kanagawa, Tanaka & Szuszkiewicz (2018) gap-depth & Syer-Clarke inertia
                    // attenuation on Type II migration: scales linearly with local gas density
                    // (replacing Standard's sigma^0.45), with planet inertia B/(B+M_p) and
                    // gap-floor factor sqrt(g_self) so massive gap-opening giants brake naturally
                    // instead of plunging into the inner system as the disk depletes.
                    let inertia = torques::inertia_factor(m_me, sigma_g, r_xz);
                    let linear_sigma = sigma_local_rel.min(2.5);
                    0.60 * alpha_rel
                        * linear_sigma
                        * libm::pow(r_xz / 3.0, -0.45)
                        * inertia
                        * g_self.sqrt()
                } else if self.config.profile.planet_inertia() {
                    type_ii * torques::inertia_factor(m_me, sigma_g, r_xz)
                } else {
                    type_ii
                };
                let eff_dir = if self.config.profile.kanagawa_migration() {
                    dir_factor.clamp(-1.0, 1.0)
                } else {
                    dir_factor
                };
                let mut raw_mig_rate =
                    (type_i * g_self + type_ii * (1.0 - g_self)) * eff_dir * mig_strength;

                if let Some(regime) = regime {
                    // Replace only the embedded low-mass component. The signed
                    // torque already includes the wave direction. Avoid a second
                    // sign from the empirical gap asymmetry. Preserve the cavity
                    // prescription, tapering smoothly through its outer edge.
                    let q = m_me * EARTH_MASS_IN_SOLAR / m_star;
                    let local = sigma_g * r_xz * r_xz * EARTH_MASS_IN_SOLAR / m_star;
                    let coeff =
                        regime.coefficient(&self.disk, r_xz, q, h_r, self.config.alpha_visc);
                    let drift = coeff * q * local * (omega_k * 2.0 * PI * 1e6) / (h_r * h_r);
                    let rim = ((r_xz - trap_stop) / (trap_outer - trap_stop)).clamp(0.0, 1.0);
                    let weight = rim * rim * (3.0 - 2.0 * rim)
                        / ((1.0 + (q / h_r.powi(3)).powi(2))
                            * (1.0 + (b.eccentricity / h_r).powi(2)));
                    raw_mig_rate += weight * g_self * (drift - type_i * dir_factor) * mig_strength;
                }

                // Reduce convergence near nominal 4:3 and 3:2 period ratios.
                if raw_mig_rate > 0.0 && r_xz < mmr_outer_r && n_inner_r >= 2 && m_me < 15.0 {
                    let mut r_in_nb = 0.0_f64;
                    for &rk in &inner_radii[..n_inner_r] {
                        if rk < r_xz * 0.96 {
                            r_in_nb = rk;
                        }
                    }
                    if r_in_nb > 0.0 {
                        let p_ratio = libm::pow(r_xz / r_in_nb, 1.5);
                        if p_ratio < 1.38 {
                            raw_mig_rate = 0.0;
                        } else if (p_ratio - 1.500).abs() < 0.06 {
                            raw_mig_rate *= 0.04;
                        }
                    }
                }

                let max_da_over_a = (0.032 * omega_k * dt_orb).min(0.025);
                let da_over_a = (raw_mig_rate * dt_myr).clamp(-max_da_over_a, max_da_over_a);
                if m_me >= 30.0 {
                    b.migration.record(r_xz * da_over_a, self.gas_fraction);
                }
                let dv_t = -0.5 * v_k * da_over_a * half_drag;

                b.vel.x += dv_t * t_hat_x;
                b.vel.z += dv_t * t_hat_z;
            }
        }
    }

    /// Reference stirring preserves individual speeds, but changes angular momentum.
    pub(super) fn apply_post_gas_secular_stirring(&mut self, dt_myr: f64) {
        if dt_myr <= 0.0 {
            return;
        }
        let m_star = self.host_mass_solar();
        self.stir_scratch.clear();
        for (idx, b) in self.bodies.iter().enumerate() {
            if !b.alive || b.is_rogue || b.eccentricity >= 0.90 {
                continue;
            }
            let m = b.total_mass_me();
            if m < 0.012 {
                continue;
            }
            let a = b.semi_major_axis_au.max(self.disk.r_in);
            self.stir_scratch.push((idx, a, b.eccentricity, m));
        }
        if self.stir_scratch.len() < 2 {
            return;
        }
        self.stir_scratch.sort_by(|x, y| x.1.total_cmp(&y.1));
        let compact_r_cut = (0.48 * libm::pow(m_star, 0.35)).clamp(0.24, 0.55);

        for w_idx in 0..(self.stir_scratch.len() - 1) {
            let (i, a1, e1, m1) = self.stir_scratch[w_idx];
            let (j, a2, e2, m2) = self.stir_scratch[w_idx + 1];
            let a_mid = 0.5 * (a1 + a2);
            let rh_m = hill_radius_au(a_mid, m1 + m2, m_star).max(1e-5);
            let k_sep = (a2 - a1) / rh_m;

            let is_giant_pair = m1 >= 12.0 && m2 >= 12.0;
            let is_emb_pair = m1 < 12.0 && m2 < 12.0;
            let (k_crit, e_cap, tau_stir_myr) = if is_giant_pair {
                if m1 >= 25.0 && m2 >= 25.0 {
                    (4.8, 0.42, 4.2)
                } else {
                    (7.5, 0.24, 4.8)
                }
            } else if is_emb_pair {
                // Protect compact inner chains (< 0.35 M_star^0.5, e.g. TRAPPIST-1 & M-dwarf super-Earths)
                // once K >= 8.0 so 4:3 (K~8.9) and 3:2 (K~11.3) Laplace chains survive post-gas!
                if a_mid < compact_r_cut && m1 >= 0.14 && m2 >= 0.14 {
                    (8.0, 0.065, 6.0)
                } else if m1 >= 1.5 && m2 >= 1.5 && a_mid < 0.48 {
                    (10.0, 0.09, 5.5)
                } else if m1 < 1.2 && m2 < 1.2 {
                    (22.0, 0.13, 2.2)
                } else {
                    (17.0, 0.13, 2.6)
                }
            } else {
                continue;
            };

            if k_sep >= k_crit || (e1 >= e_cap && e2 >= e_cap) {
                continue;
            }
            let r1_hat = self.bodies[i].pos.normalize_or_zero();
            let r2_hat = self.bodies[j].pos.normalize_or_zero();
            if r1_hat.length_squared() < 0.5 || r2_hat.length_squared() < 0.5 {
                continue;
            }
            let proximity = libm::pow((k_crit - k_sep) / k_crit, 1.5);
            let v_k = (m_star / a_mid).sqrt();
            let dv_rel = (v_k * 0.24 * proximity * (dt_myr / tau_stir_myr)).min(0.020 * v_k);
            let m_tot = m1 + m2;

            // Energy-neutral epicyclic pumping: apply radial kick and renormalize |v| to keep
            // orbital energy E (and semi-major axis a = -mu / 2E) strictly invariant (zero +21% inflation)!
            if e1 < e_cap {
                let v0_sq = self.bodies[i].vel.length_squared();
                let vr1 = self.bodies[i].vel.dot(r1_hat);
                let s1 = if vr1 >= 0.0 { 1.0 } else { -1.0 };
                let v_new = self.bodies[i].vel + r1_hat * (s1 * dv_rel * (m2 / m_tot));
                let vn_sq = v_new.length_squared();
                if vn_sq > 1e-12 && v0_sq > 1e-12 {
                    self.bodies[i].vel = v_new * (v0_sq / vn_sq).sqrt();
                }
            }
            if e2 < e_cap {
                let v0_sq = self.bodies[j].vel.length_squared();
                let vr2 = self.bodies[j].vel.dot(r2_hat);
                let s2 = if vr2 >= 0.0 { 1.0 } else { -1.0 };
                let v_new = self.bodies[j].vel + r2_hat * (s2 * dv_rel * (m1 / m_tot));
                let vn_sq = v_new.length_squared();
                if vn_sq > 1e-12 && v0_sq > 1e-12 {
                    self.bodies[j].vel = v_new * (v0_sq / vn_sq).sqrt();
                }
            }
        }
    }
}
