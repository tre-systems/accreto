//! Conservative 128-bin 1D Eulerian Protoplanetary Disk Grid (`DiskGrid`).
//!
//! Solves coupled gas and pebble evolution in M_earth / AU^2:
//! - Gas surface density Sigma_g(r, t): implicit Thomas tridiagonal viscous diffusion
//!   (Lynden-Bell & Pringle) + Owen-Clarke-Ercolano inside-out photoevaporation
//!   + real planetary gas-accretion sinks + Kanagawa (2015) planetary gap profiles.
//! - Midplane temperature T(r, t): optical-depth-blended Chiang-Goldreich (1997) irradiation
//!   + Bitsch et al. (2015) viscous heating, solving 4 condensation fronts dynamically
//!     (Silicate 1450 K, H2O Snow Line 170 K, CO2 70 K, CO 25 K).
//! - Pebble surface density Sigma_p(r, t): Birnstiel et al. (2012) fragmentation-vs-drift
//!   Stokes number (dry fragile silicates vs. sticky water ice), Weidenschilling radial drift,
//!   conservative 1D upwind transport, snow-line ice sublimation, and automatic outer-gap
//!   pressure-bump trapping (Kruijer NC/CC pebble barrier!).

use crate::units::{
    CO_ICE_LINE_K, CO2_ICE_LINE_K, EARTH_MASS_IN_SOLAR, ME_PER_AU2_TO_G_CM2,
    SILICATE_SUBLIMATION_K, SNOW_LINE_TEMP_K, effective_luminosity, hill_radius_au,
    magnetospheric_cavity_au,
};
use std::f64::consts::PI;

pub const GRID_BINS: usize = 128;

/// 1 AU^2 / code_time expressed in AU^2 / Myr (since 1 yr = 2*pi code_time).
const CODE_TIME_PER_MYR: f64 = 2.0 * PI * 1.0e6;

/// Minimal planet descriptor passed into `DiskGrid` so disk physics stays decoupled from `Body`.
#[derive(Debug, Clone, Copy)]
pub struct DiskPerturber {
    pub r_au: f64,
    pub mass_me: f64,
}

/// Multi-field disk state sampled at a single radius with one `f64::ln()` call.
#[derive(Debug, Clone, Copy)]
pub struct DiskSample {
    pub sigma_g: f64,
    pub sigma_g_eff: f64,
    pub gap: f64,
    pub sigma_p: f64,
    pub temp_k: f64,
    pub h_over_r: f64,
    pub stokes: f64,
    pub eta: f64,
}

/// Optional multi-star tidal boundary configuration for `DiskGrid`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DiskBounds {
    /// Artymowicz & Lubow (1994) circumbinary inner tidal cavity radius (AU), or `0.0` for single/S-type.
    pub inner_cavity_au: f64,
    /// Artymowicz & Lubow (1994) / Pichardo (2005) outer companion tidal truncation radius (AU), or `0.0` for untruncated.
    pub outer_trunc_au: f64,
    /// Optional combined effective luminosity (L_sun) of disk-hosting stars at t = 0 (`0.0` = single-star default).
    pub initial_host_lum_solar: f64,
    /// Surface-density power-law slope p in Sigma_g ~ (r / r_c)^(-p) exp(-r / r_c) (`0.0` = default 1.0).
    pub sigma_slope: f64,
}

/// A temporary reduction in gas transport. Only the forcing is prescribed.
/// Gas, pressure and dust profiles emerge from the disk's existing solvers.
#[derive(Clone, bitcode::Encode, bitcode::Decode)]
struct TransportBand {
    gaussian: [f64; GRID_BINS],
    contrast: f64,
    growth_myr: f64,
    fade_start: f64,
}

impl TransportBand {
    fn strength(&self, age_myr: f64, lifetime_myr: f64) -> f64 {
        fn ramp(t: f64) -> f64 {
            let x = t.clamp(0., 1.);
            x * x * (3. - 2. * x)
        }
        let growth = ramp(age_myr / self.growth_myr);
        let fade = ramp((age_myr / lifetime_myr - self.fade_start) / 0.35);
        self.contrast * growth * (1. - fade)
    }
}

#[derive(Clone, bitcode::Encode, bitcode::Decode)]
pub struct DiskGrid {
    pub r_in: f64,
    pub r_out: f64,
    pub ln_r_in: f64,
    pub ln_r_out: f64,
    pub d_ln_r: f64,
    /// Active circumbinary inner cavity radius (AU), or 0.0 for single/S-type disks.
    pub inner_cavity_au: f64,
    /// Active outer companion tidal truncation radius (AU), or 0.0 if untruncated.
    pub outer_trunc_au: f64,

    pub r: [f64; GRID_BINS],
    pub area: [f64; GRID_BINS],

    /// Unperturbed background viscous gas surface density (M_earth / AU^2).
    pub sigma_g: [f64; GRID_BINS],
    /// Multiplicative Kanagawa planetary gap profile in [0.03, 1.0].
    pub gap: [f64; GRID_BINS],
    /// Effective local gas surface density = sigma_g * gap (M_earth / AU^2).
    pub sigma_g_eff: [f64; GRID_BINS],
    /// Conservative pebble surface density (M_earth / AU^2).
    pub sigma_p: [f64; GRID_BINS],
    // Water tags are subsets of sigma_p and sigma_g, never additional mass.
    ice: [f64; GRID_BINS],
    vapor: [f64; GRID_BINS],

    /// Midplane temperature (K), aspect ratio H/r, Birnstiel Stokes number, and pressure gradient eta.
    pub temp_k: [f64; GRID_BINS],
    pub h_over_r: [f64; GRID_BINS],
    pub stokes: [f64; GRID_BINS],
    pub eta: [f64; GRID_BINS],

    /// Initial total gas & pebble masses (M_earth) for normalized diagnostics & conservation checks.
    pub initial_gas_mass_me: f64,
    pub initial_pebble_mass_me: f64,
    pub total_gas_mass_me: f64,
    pub total_pebble_mass_me: f64,

    /// Dynamically solved condensation front radii (AU).
    pub r_silicate: f64,
    pub r_snow: f64,
    pub r_co2: f64,
    pub r_co: f64,

    /// Signed pebble transport across each outer face in Earth masses/Myr.
    /// A positive value means outward. The final outer face is closed.
    pub(crate) flux: [f64; GRID_BINS],
    pub(crate) sublimated_me_myr: f64,

    /// First bank is shared with the tracer integrator (gas, rim, eta, gap).
    /// The second stores optical inputs (H/r, pebbles, H_peb/H, kelvins).
    pub gpu_bins: [[f32; 4]; GRID_BINS * 2],
    // Optional, prescribed log-pressure perturbation for dust drift experiments.
    log_pressure_ring: Option<Box<[f64; GRID_BINS]>>,
    transport_bands: Option<Box<[TransportBand; 2]>>,
    sigma_ref_1au: f64,
    alpha_visc: f64,
    alpha_gap: f64,
}

impl DiskGrid {
    pub fn new(
        star_mass_solar: f64,
        disk_mass_mmsn: f64,
        metallicity: f64,
        alpha_visc: f64,
    ) -> Self {
        Self::new_with_bounds(
            star_mass_solar,
            disk_mass_mmsn,
            metallicity,
            alpha_visc,
            DiskBounds::default(),
        )
    }

    pub fn new_with_bounds(
        star_mass_solar: f64,
        disk_mass_mmsn: f64,
        metallicity: f64,
        alpha_visc: f64,
        bounds: DiskBounds,
    ) -> Self {
        let m_star = star_mass_solar.clamp(0.09, 3.5);
        let r_mag = magnetospheric_cavity_au(m_star);
        let inner_cavity_au = if bounds.inner_cavity_au > r_mag * 1.4 {
            bounds.inner_cavity_au
        } else {
            0.0
        };
        let r_in = if inner_cavity_au > 0.0 {
            (inner_cavity_au * 0.72).max(r_mag)
        } else {
            r_mag
        };
        let r_out_default = (52.0 * m_star.sqrt()).clamp(12.0, 72.0);
        let outer_trunc_au =
            if bounds.outer_trunc_au > r_in * 2.2 && bounds.outer_trunc_au < r_out_default * 0.85 {
                bounds.outer_trunc_au
            } else {
                0.0
            };
        let r_out = if outer_trunc_au > 0.0 {
            (outer_trunc_au * 2.4).clamp(12.0, r_out_default)
        } else {
            r_out_default
        };
        let ln_r_in = libm::log(r_in);
        let ln_r_out = libm::log(r_out);
        let d_ln_r = (ln_r_out - ln_r_in) / (GRID_BINS - 1) as f64;

        let mut r = [0.0; GRID_BINS];
        let mut area = [0.0; GRID_BINS];
        for k in 0..GRID_BINS {
            let rk = libm::exp(ln_r_in + k as f64 * d_ln_r);
            r[k] = rk;
            let r_lo = libm::exp(ln_r_in + (k as f64 - 0.5) * d_ln_r);
            let r_hi = libm::exp(ln_r_in + (k as f64 + 0.5) * d_ln_r);
            area[k] = PI * (r_hi * r_hi - r_lo * r_lo);
        }

        // Physical disk mass scaling (Pascucci et al. 2016: M_disk ~ 0.015 M_sun * mmsn * M_star^1.2)
        // When a wide companion tidally truncates the outer disk, retain realistic local surface density
        // rather than cramming the entire untruncated outer mass budget inside r_trunc!
        let r_c_default = (24.0 * libm::pow(m_star, 0.60)).clamp(5.8, 38.0);
        let trunc_mass_frac = if outer_trunc_au > 0.0 {
            (1.0 - libm::exp(-outer_trunc_au / r_c_default)).clamp(0.32, 1.0)
        } else {
            1.0
        };
        let target_gas_me = (0.015 / EARTH_MASS_IN_SOLAR)
            * disk_mass_mmsn.clamp(0.2, 4.0)
            * libm::pow(m_star, 1.2)
            * trunc_mass_frac;
        let r_c = if outer_trunc_au > 0.0 {
            r_c_default.min(outer_trunc_au * 0.85)
        } else {
            r_c_default
        };

        // Self-similar Lynden-Bell & Pringle surface density profile: Sigma ~ (r/r_c)^(-p) * exp(-r/r_c)
        // with smooth inner magnetospheric / Artymowicz-Lubow circumbinary cavity roll-off and
        // optional wide-companion outer tidal truncation taper.
        let p_slope = if bounds.sigma_slope > 0.0 {
            bounds.sigma_slope.clamp(0.5, 1.5)
        } else {
            1.0
        };
        let mut sigma_g = [0.0; GRID_BINS];
        let mut raw_mass = 0.0;
        for k in 0..GRID_BINS {
            let rk = r[k];
            let cavity_taper = if inner_cavity_au > 0.0 {
                // Smooth Artymowicz-Lubow (1994) tidal cavity creating a real pressure-bump trap near r_cav
                let cb = 1.0 / (1.0 + libm::pow(inner_cavity_au / rk, 6.5));
                cb.clamp(0.015, 1.0)
            } else {
                (1.0 - libm::pow(r_in / rk, 3.0)).clamp(0.04, 1.0)
            };
            let outer_taper = if outer_trunc_au > 0.0 {
                libm::exp(-libm::pow(rk / (outer_trunc_au * 1.08), 4.5))
            } else {
                1.0
            };
            let prof =
                cavity_taper * outer_taper * libm::pow(rk / r_c, -p_slope) * libm::exp(-rk / r_c);
            sigma_g[k] = prof;
            raw_mass += prof * area[k];
        }
        let norm = if raw_mass > 0.0 {
            target_gas_me / raw_mass
        } else {
            1.0
        };
        for s in &mut sigma_g {
            *s *= norm;
        }

        let mut grid = Self {
            r_in,
            r_out,
            ln_r_in,
            ln_r_out,
            d_ln_r,
            inner_cavity_au,
            outer_trunc_au,
            r,
            area,
            sigma_g,
            gap: [1.0; GRID_BINS],
            sigma_g_eff: sigma_g,
            sigma_p: [0.0; GRID_BINS],
            ice: [0.; GRID_BINS],
            vapor: [0.; GRID_BINS],
            temp_k: [200.0; GRID_BINS],
            h_over_r: [0.05; GRID_BINS],
            stokes: [0.02; GRID_BINS],
            eta: [0.003; GRID_BINS],
            initial_gas_mass_me: target_gas_me,
            initial_pebble_mass_me: 0.0,
            total_gas_mass_me: target_gas_me,
            total_pebble_mass_me: 0.0,
            r_silicate: 0.10,
            r_snow: 3.0,
            r_co2: 8.0,
            r_co: 20.0,
            flux: [0.; GRID_BINS],
            sublimated_me_myr: 0.,
            gpu_bins: [[0.0; 4]; GRID_BINS * 2],
            log_pressure_ring: None,
            transport_bands: None,
            sigma_ref_1au: 60.0,
            alpha_visc: alpha_visc.clamp(1.5e-4, 4.0e-3),
            alpha_gap: (alpha_visc * 3.5).clamp(1.0e-3, 5.0e-3),
        };

        let ref_r = if inner_cavity_au > 0.0 {
            (inner_cavity_au * 1.45).clamp(r_in, r_out)
        } else {
            1.0_f64.clamp(r_in, r_out)
        };
        grid.sigma_ref_1au = grid.sample_array(&grid.sigma_g, ref_r).max(5.0);
        let init_lum = if bounds.initial_host_lum_solar > 0.0 {
            bounds.initial_host_lum_solar
        } else {
            effective_luminosity(m_star, 0.0, 1.0)
        };
        grid.update_thermodynamics_with_lum(m_star, init_lum, metallicity);

        // Initialize conservative pebble surface density: solar Z_0 = 0.015 * metallicity,
        // with Hayashi water-ice condensation jump outside the 170 K water snow line!
        let z_base = 0.015 * metallicity.clamp(0.15, 4.0);
        let mut peb_mass = 0.0;
        for k in 0..GRID_BINS {
            let ice_boost = if grid.temp_k[k] <= SNOW_LINE_TEMP_K {
                1.35
            } else {
                0.78
            };
            grid.sigma_p[k] = grid.sigma_g[k] * z_base * ice_boost;
            if grid.temp_k[k] <= SNOW_LINE_TEMP_K {
                grid.ice[k] = grid.sigma_p[k] * 0.48;
            }
            peb_mass += grid.sigma_p[k] * grid.area[k];
        }
        grid.initial_pebble_mass_me = peb_mass;
        grid.total_pebble_mass_me = peb_mass;

        grid.update_pressure_and_stokes(m_star);
        grid.pack_gpu_bins();
        grid
    }

    /// Static gas background for the native Scenario I migration experiment.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn prepare_sweep(&mut self) {
        use crate::units::EARTH_MASSES_PER_JUPITER;
        self.ice.fill(0.);
        self.vapor.fill(0.);
        self.sigma_p.fill(0.);
        self.total_pebble_mass_me = 0.;
        self.initial_pebble_mass_me = 0.;
        let mut total = 0.;
        for i in 0..GRID_BINS {
            self.sigma_g[i] = if self.r[i] <= 33. {
                libm::pow(self.r[i], -1.5)
            } else {
                0.
            };
            total += self.area[i] * self.sigma_g[i];
        }
        self.total_gas_mass_me = 30. * EARTH_MASSES_PER_JUPITER;
        for s in &mut self.sigma_g {
            *s *= self.total_gas_mass_me / total;
        }
        self.sigma_g_eff = self.sigma_g;
        let removed = self.withdraw_gas(5., 2., 0.4 * EARTH_MASSES_PER_JUPITER);
        assert!((removed / EARTH_MASSES_PER_JUPITER - 0.4).abs() < 1e-10);
        self.initial_gas_mass_me = self.total_gas_mass_me;
        self.update_thermodynamics_with_lum(1., effective_luminosity(1., 0.1, 1.), 1.);
    }

    pub fn gas_fraction(&self) -> f64 {
        if self.initial_gas_mass_me <= 1e-9 {
            return 0.0;
        }
        (self.total_gas_mass_me / self.initial_gas_mass_me).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn bin_index_f(&self, r_au: f64) -> f64 {
        let rc = r_au.clamp(self.r_in, self.r_out);
        ((libm::log(rc) - self.ln_r_in) / (self.ln_r_out - self.ln_r_in)) * (GRID_BINS - 1) as f64
    }

    #[inline]
    pub fn bin_index(&self, r_au: f64) -> usize {
        (self.bin_index_f(r_au).round() as usize).min(GRID_BINS - 1)
    }

    #[inline]
    pub fn sample_array(&self, arr: &[f64; GRID_BINS], r_au: f64) -> f64 {
        let u = self.bin_index_f(r_au);
        let i0 = (u.floor() as usize).min(GRID_BINS - 2);
        let frac = u - i0 as f64;
        arr[i0] + (arr[i0 + 1] - arr[i0]) * frac
    }

    pub fn sample_sigma_g(&self, r_au: f64) -> f64 {
        self.sample_array(&self.sigma_g, r_au)
    }

    pub fn sample_sigma_g_eff(&self, r_au: f64) -> f64 {
        self.sample_array(&self.sigma_g_eff, r_au)
    }

    pub fn sample_gap(&self, r_au: f64) -> f64 {
        self.sample_array(&self.gap, r_au)
    }

    pub fn sample_sigma_p(&self, r_au: f64) -> f64 {
        self.sample_array(&self.sigma_p, r_au)
    }

    pub fn sample_temp(&self, r_au: f64) -> f64 {
        self.sample_array(&self.temp_k, r_au)
    }

    pub fn sample_h_over_r(&self, r_au: f64) -> f64 {
        self.sample_array(&self.h_over_r, r_au)
    }

    pub fn sample_stokes(&self, r_au: f64) -> f64 {
        self.sample_array(&self.stokes, r_au)
    }

    pub fn sample_eta(&self, r_au: f64) -> f64 {
        self.sample_array(&self.eta, r_au)
    }

    /// Single-`ln(r)` multi-field disk lookup (eliminates 7x redundant `f64::ln()` per body!).
    #[inline(always)]
    pub fn sample_all(&self, r_au: f64) -> DiskSample {
        let u = self.bin_index_f(r_au);
        let i0 = (u.floor() as usize).min(GRID_BINS - 2);
        let i1 = i0 + 1;
        let f = u - i0 as f64;
        let lerp = |arr: &[f64; GRID_BINS]| arr[i0] + (arr[i1] - arr[i0]) * f;
        DiskSample {
            sigma_g: lerp(&self.sigma_g),
            sigma_g_eff: lerp(&self.sigma_g_eff),
            gap: lerp(&self.gap),
            sigma_p: lerp(&self.sigma_p),
            temp_k: lerp(&self.temp_k),
            h_over_r: lerp(&self.h_over_r),
            stokes: lerp(&self.stokes),
            eta: lerp(&self.eta),
        }
    }

    /// Tidal outer-disk truncation during a close passing star flyby (Clarke & Pringle 1993: strips r > 0.40 r_fly).
    pub fn apply_flyby_tidal_truncation(&mut self, r_fly_au: f64, m_fly_solar: f64, dt_myr: f64) {
        if dt_myr <= 0.0 || (self.total_gas_mass_me <= 1e-4 && self.total_pebble_mass_me <= 1e-6) {
            return;
        }
        let r_trunc = (0.40 * r_fly_au).max(self.r_in * 2.0);
        if r_trunc >= self.r_out {
            return;
        }
        let strength = (m_fly_solar / 0.55).clamp(0.3, 2.0) * 6.0;
        let mut tot_g = 0.0;
        let mut tot_p = 0.0;
        for k in 0..GRID_BINS {
            if self.r[k] > r_trunc {
                let excess = ((self.r[k] - r_trunc) / r_trunc.max(0.5)).clamp(0.0, 3.0);
                let atten = libm::exp(-strength * excess * dt_myr);
                self.sigma_g[k] *= atten;
                self.sigma_g_eff[k] = self.sigma_g[k] * self.gap[k];
                self.sigma_p[k] *= atten;
                self.ice[k] *= atten;
                self.vapor[k] *= atten;
            }
            tot_g += self.sigma_g[k] * self.area[k];
            tot_p += self.sigma_p[k] * self.area[k];
        }
        self.total_gas_mass_me = tot_g;
        self.total_pebble_mass_me = tot_p;
    }

    /// Average effective gap multiplier over an annulus `[r_lo, r_hi]` (used for emergent Lindblad torque asymmetry!).
    pub fn average_gap_in_annulus(&self, r_lo: f64, r_hi: f64) -> f64 {
        if r_hi <= self.r_in || r_lo >= self.r_out {
            return 0.0;
        }
        let k0 = self.bin_index(r_lo.max(self.r_in));
        let k1 = self.bin_index(r_hi.min(self.r_out)).max(k0);
        let mut sum = 0.0;
        let mut w_sum = 0.0;
        for k in k0..=k1 {
            // Weight by local background sigma_g so empty inner cavities cleanly zero out inner torque!
            let w = self.sigma_g[k].max(0.0);
            sum += self.sigma_g_eff[k];
            w_sum += w;
        }
        if w_sum > 1e-12 {
            (sum / w_sum).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Withdraw a well-mixed fraction from each contributing annulus.
    /// Returns (total, tagged water) in Earth masses, including the water in total.
    pub(crate) fn accrete(&mut self, r: f64, width: f64, request: f64, gas: bool) -> (f64, f64) {
        let lo = self.bin_index((r - width).max(self.r_in));
        let hi = self.bin_index((r + width).min(self.r_out)).max(lo);
        let (sigma, water, total, floor) = if gas {
            (
                &mut self.sigma_g,
                &mut self.vapor,
                &mut self.total_gas_mass_me,
                1e-6,
            )
        } else {
            (
                &mut self.sigma_p,
                &mut self.ice,
                &mut self.total_pebble_mass_me,
                1e-9,
            )
        };
        if request <= 0. || *total <= floor {
            return (0., 0.);
        }
        let available: f64 = (lo..=hi).map(|k| sigma[k] * self.area[k]).sum();
        if available <= floor * 0.001 {
            return (0., 0.);
        }
        let taken = request.min(available * 0.55);
        let frac = taken / available;
        let mut tagged = 0.;
        for k in lo..=hi {
            tagged += frac * water[k] * self.area[k];
            sigma[k] *= 1. - frac;
            water[k] *= 1. - frac;
            if gas {
                self.sigma_g_eff[k] = sigma[k] * self.gap[k];
            }
        }
        *total = (*total - taken).max(0.);
        (taken, tagged.min(taken))
    }

    pub fn withdraw_gas(&mut self, r_au: f64, half_width_au: f64, requested_me: f64) -> f64 {
        self.accrete(r_au, half_width_au, requested_me, true).0
    }

    pub fn withdraw_pebbles(&mut self, r_au: f64, half_width_au: f64, requested_me: f64) -> f64 {
        self.accrete(r_au, half_width_au, requested_me, false).0
    }

    pub fn deposit_debris(&mut self, r_au: f64, mass_me: f64) {
        self.return_debris(r_au, mass_me, 0.);
    }

    pub(crate) fn return_debris(&mut self, r_au: f64, mass_me: f64, water_me: f64) {
        if mass_me <= 0. {
            return;
        }
        let k = self.bin_index(r_au);
        self.sigma_p[k] += mass_me / self.area[k];
        self.ice[k] += water_me.clamp(0., mass_me) / self.area[k];
        self.total_pebble_mass_me += mass_me;
        self.exchange_water(k);
    }

    // Instantaneous equilibrium at the moving front. Transfer exactly the
    // same column between reservoirs, including newly condensed pebbles.
    fn exchange_water(&mut self, k: usize) {
        let transfer = if self.temp_k[k] > SNOW_LINE_TEMP_K {
            self.ice[k]
        } else {
            -self.vapor[k]
        };
        if transfer == 0. {
            return;
        }
        self.sublimated_me_myr += transfer.max(0.) * self.area[k];
        self.ice[k] -= transfer;
        self.vapor[k] += transfer;
        self.sigma_p[k] -= transfer;
        self.sigma_g[k] += transfer;
        self.sigma_g_eff[k] = self.sigma_g[k] * self.gap[k];
        self.total_pebble_mass_me -= transfer * self.area[k];
        self.total_gas_mass_me += transfer * self.area[k];
    }

    /// Advance the coupled 1D gas + pebble disk by `dt_myr` Myr (single-star luminosity).
    pub fn step(
        &mut self,
        dt_myr: f64,
        star_mass_solar: f64,
        age_myr: f64,
        metallicity: f64,
        disk_lifetime_myr: f64,
        perturbers: &[DiskPerturber],
    ) {
        let l_eff = effective_luminosity(star_mass_solar, age_myr, self.gas_fraction());
        self.step_with_lum(
            dt_myr,
            star_mass_solar,
            l_eff,
            age_myr,
            metallicity,
            disk_lifetime_myr,
            perturbers,
        );
    }

    /// Advance the coupled 1D gas + pebble disk with explicit combined host luminosity `host_lum_solar`.
    #[allow(clippy::too_many_arguments)]
    pub fn step_with_lum(
        &mut self,
        dt_myr: f64,
        host_mass_solar: f64,
        host_lum_solar: f64,
        age_myr: f64,
        metallicity: f64,
        disk_lifetime_myr: f64,
        perturbers: &[DiskPerturber],
    ) {
        if dt_myr <= 0.0 {
            return;
        }

        self.flux.fill(0.);
        self.sublimated_me_myr = 0.;
        // 1. Update midplane thermodynamics T(r, t), H/r, and condensation fronts
        self.update_thermodynamics_with_lum(host_mass_solar, host_lum_solar, metallicity);

        // 2. Recompute inverted O(N_giants * 128) Kanagawa planetary gaps
        self.recompute_gaps(host_mass_solar, perturbers);

        // 3. Implicit Thomas tridiagonal viscous diffusion + inside-out photoevaporation for Sigma_g
        if self.total_gas_mass_me > 1e-4 {
            self.step_gas_viscous_and_photoevap(
                dt_myr,
                host_mass_solar,
                age_myr,
                disk_lifetime_myr,
            );
        }

        for k in 0..GRID_BINS {
            self.exchange_water(k);
        }

        // 4. Refresh effective gas, pressure gradient eta(r), and Birnstiel Stokes numbers
        self.update_pressure_and_stokes(host_mass_solar);

        // 5. Conservative 1D upwind pebble drift + snow-line / silicate-front sublimation + pebble growth front
        if self.total_pebble_mass_me > 1e-6 && self.gas_fraction() > 0.004 {
            self.step_pebbles_upwind(dt_myr, host_mass_solar, age_myr);
        }

        self.sublimated_me_myr /= dt_myr;

        // 6. Pack precomputed [sigma_eff_norm, pressure_rim, eta, gap_factor] for GPU shaders
        self.pack_gpu_bins();
    }

    fn update_thermodynamics_with_lum(
        &mut self,
        star_mass_solar: f64,
        host_lum_solar: f64,
        metallicity: f64,
    ) {
        let l_eff = host_lum_solar.max(1e-4);
        let kappa_r = 0.85 * metallicity.clamp(0.2, 3.0).sqrt();
        let m_star = star_mass_solar.max(0.1);

        // These factors are shared by every annulus. Keep the multiplication
        // order in the temperature laws fixed for seeded replays.
        let thick_scale = 148.0 * libm::pow(l_eff, 2.0 / 7.0) * libm::pow(m_star, -1.0 / 7.0);
        let thin_scale = 278.0 * libm::pow(l_eff, 0.25);
        let kappa_rel = (kappa_r / 0.85).clamp(0.25, 4.0);
        let alpha_rel = (self.alpha_visc / 4.0e-4).clamp(0.25, 6.0);
        let visc_scale = 390.0 * libm::pow(kappa_rel * alpha_rel, 0.26);
        let visc_mass = libm::pow(m_star, 0.65);

        for k in 0..GRID_BINS {
            let rk = self.r[k];
            let sigma_cgs = self.sigma_g[k] * ME_PER_AU2_TO_G_CM2;
            let tau_r = 0.5 * kappa_r * sigma_cgs;

            // Optically thick flared midplane irradiation (Chiang & Goldreich 1997)
            let t_thick = thick_scale * libm::pow(rk, -3.0 / 7.0);
            // Optically thin blackbody equilibrium (once gas clears!)
            let t_thin = thin_scale * libm::pow(rk, -0.5);
            let w_thick = tau_r / (1.0 + tau_r);
            let t_irr4 = w_thick * t_thick.powi(4) + (1.0 - w_thick) * t_thin.powi(4);

            // Physical optically-thick viscous midplane heating with Bell & Lin (1994) opacity thermostat
            // and Alcalá et al. (2017) M_dot ~ M_star^1.8 accretion scaling (Bitsch et al. 2015).
            // Gives r_snow ~ 2.7 AU (1 M_sun), ~3.7 AU (Hot Jupiter high-alpha), ~0.35 AU (0.12 M_sun TRAPPIST-1)!
            let t_visc4 = if sigma_cgs > 0.1 {
                let sigma_rel = (self.sigma_g[k] / 32.0).clamp(0.0, 35.0);
                let t_v = visc_scale
                    * libm::pow(sigma_rel, 0.32)
                    * visc_mass
                    * libm::pow(rk, -0.62)
                    * libm::pow(w_thick, 0.25);
                t_v.powi(4)
            } else {
                0.0
            };

            let tk = libm::pow(t_irr4 + t_visc4 + 18.0_f64.powi(4), 0.25);
            self.temp_k[k] = tk;
            self.h_over_r[k] =
                (0.033 * (tk / 280.0).sqrt() * (rk / m_star).sqrt()).clamp(0.020, 0.14);
        }

        self.r_silicate = self.find_temp_crossing(SILICATE_SUBLIMATION_K);
        self.r_snow = self.find_temp_crossing(SNOW_LINE_TEMP_K);
        self.r_co2 = self.find_temp_crossing(CO2_ICE_LINE_K);
        self.r_co = self.find_temp_crossing(CO_ICE_LINE_K);
    }

    fn find_temp_crossing(&self, target_k: f64) -> f64 {
        if self.temp_k[0] <= target_k {
            return self.r_in;
        }
        for k in 1..GRID_BINS {
            if self.temp_k[k] <= target_k {
                let t0 = self.temp_k[k - 1];
                let t1 = self.temp_k[k];
                let frac = ((t0 - target_k) / (t0 - t1).max(1e-6)).clamp(0.0, 1.0);
                return self.r[k - 1] + (self.r[k] - self.r[k - 1]) * frac;
            }
        }
        self.r_out
    }

    pub fn recompute_gaps(&mut self, star_mass_solar: f64, perturbers: &[DiskPerturber]) {
        self.gap.fill(1.0);
        let m_star = star_mass_solar.max(0.1);
        let alpha = self.alpha_gap;

        // Inverted loop: compute h_r, K, and gap half-width ONCE per planet, then sweep bins!
        for p in perturbers {
            if p.mass_me < 3.5 || p.r_au < self.r_in || p.r_au > self.r_out {
                continue;
            }
            let rp = p.r_au;
            let h_r = self.sample_h_over_r(rp);
            let q = (p.mass_me * EARTH_MASS_IN_SOLAR) / m_star;
            let k_param = q * q * h_r.powi(-5) / alpha;
            let depth_min = (1.0 / (1.0 + 0.04 * k_param)).max(0.03);
            if depth_min > 0.992 {
                continue;
            }
            let rh = hill_radius_au(rp, p.mass_me, m_star);
            let half_width = (2.0 * rh + 0.80 * h_r * rp).max(0.065 * rp);
            let inv_2w2 = 0.5 / (half_width * half_width);

            let k_lo = self.bin_index((rp - 4.0 * half_width).max(self.r_in));
            let k_hi = self.bin_index((rp + 4.0 * half_width).min(self.r_out));
            for k in k_lo..=k_hi {
                let dr = self.r[k] - rp;
                let profile = 1.0 - (1.0 - depth_min) * libm::exp(-(dr * dr) * inv_2w2);
                self.gap[k] = (self.gap[k] * profile).clamp(0.03, 1.0);
            }
        }

        for k in 0..GRID_BINS {
            self.sigma_g_eff[k] = self.sigma_g[k] * self.gap[k];
        }
    }

    fn step_gas_viscous_and_photoevap(
        &mut self,
        dt_myr: f64,
        star_mass_solar: f64,
        age_myr: f64,
        disk_lifetime_myr: f64,
    ) {
        let m_star = star_mass_solar.max(0.1);
        let tau = disk_lifetime_myr.max(1.0);

        // 1. Implicit Thomas tridiagonal viscous diffusion on x = 2 * sqrt(r), y = r^(1/2) * nu * Sigma
        // Simplifies cleanly in log-r via conservative finite-volume flux:
        // d(Sigma_k * A_k)/dt = F_{k+1/2} - F_{k-1/2}, where F = 6*pi*sqrt(r) * d(nu*Sigma*sqrt(r))/dr.
        let mut nu = [0.0; GRID_BINS];
        for (k, nu_k) in nu.iter_mut().enumerate() {
            let hr = self.h_over_r[k];
            // Viscous diffusivity in AU^2 / Myr (tuned for low-turbulence ALMA disks ~3-6 Myr lifetime)
            *nu_k = self.alpha_visc * hr * hr * (m_star * self.r[k]).sqrt() * CODE_TIME_PER_MYR;
        }

        // Apply the same positive, time-dependent transport coefficient to gas
        // and its vapor tracer. The midplane turbulence for dust is unchanged.
        if let Some(bands) = &self.transport_bands {
            let [a, b] = bands.each_ref().map(|band| band.strength(age_myr, tau));
            if a + b > 0. {
                for (k, value) in nu.iter_mut().enumerate() {
                    *value /= 1. + a * bands[0].gaussian[k] + b * bands[1].gaussian[k];
                }
            }
        }

        let mut a_sub = [0.0_f64; GRID_BINS];
        let mut b_diag = [1.0_f64; GRID_BINS];
        let mut c_sup = [0.0_f64; GRID_BINS];
        let mut rhs = [0.0_f64; GRID_BINS];

        rhs.copy_from_slice(&self.sigma_g);

        // Innermost bin: coupled zero-torque inner accretion boundary (drains onto star)
        {
            let r_hi = 0.5 * (self.r[0] + self.r[1]);
            let dr_hi = (self.r[1] - self.r[0]).max(1e-9);
            let coeff_hi = (6.0 * PI * r_hi.sqrt() / dr_hi) * (dt_myr / self.area[0]);
            let u0 = nu[0] * self.r[0].sqrt();
            let u1 = nu[1] * self.r[1].sqrt();
            b_diag[0] = 1.0 + coeff_hi * u0 + (dt_myr / tau) * 1.4;
            c_sup[0] = -coeff_hi * u1;
        }
        // Outermost bin: coupled zero-flux outer boundary with soft outer spreading drain
        {
            let last = GRID_BINS - 1;
            let r_lo = 0.5 * (self.r[last - 1] + self.r[last]);
            let dr_lo = (self.r[last] - self.r[last - 1]).max(1e-9);
            let coeff_lo = (6.0 * PI * r_lo.sqrt() / dr_lo) * (dt_myr / self.area[last]);
            let u_prev = nu[last - 1] * self.r[last - 1].sqrt();
            let u_last = nu[last] * self.r[last].sqrt();
            a_sub[last] = -coeff_lo * u_prev;
            b_diag[last] = 1.0 + coeff_lo * u_last + (dt_myr / tau) * 0.4;
        }

        for k in 1..(GRID_BINS - 1) {
            let r_lo = 0.5 * (self.r[k - 1] + self.r[k]);
            let r_hi = 0.5 * (self.r[k] + self.r[k + 1]);
            let dr_lo = (self.r[k] - self.r[k - 1]).max(1e-9);
            let dr_hi = (self.r[k + 1] - self.r[k]).max(1e-9);

            let coeff_lo = (6.0 * PI * r_lo.sqrt() / dr_lo) * (dt_myr / self.area[k]);
            let coeff_hi = (6.0 * PI * r_hi.sqrt() / dr_hi) * (dt_myr / self.area[k]);

            // F_{k+1/2} - F_{k-1/2} = coeff_hi*(u_{k+1} - u_k) - coeff_lo*(u_k - u_{k-1}), u_j = nu_j*sqrt(r_j)*Sigma_j
            let u_prev = nu[k - 1] * self.r[k - 1].sqrt();
            let u_curr = nu[k] * self.r[k].sqrt();
            let u_next = nu[k + 1] * self.r[k + 1].sqrt();

            a_sub[k] = -coeff_lo * u_prev;
            b_diag[k] = 1.0 + (coeff_lo + coeff_hi) * u_curr;
            c_sup[k] = -coeff_hi * u_next;
        }

        // Two right-hand sides of the same implicit viscous transport
        // operator. A uniform vapor fraction stays uniform, and vapor
        // spreading across the snow line can freeze onto the outer disk.
        let mut c_prime = [0.0_f64; GRID_BINS];
        let mut d_prime = [0.0_f64; GRID_BINS];
        c_prime[0] = c_sup[0] / b_diag[0];
        d_prime[0] = rhs[0] / b_diag[0];
        self.vapor[0] /= b_diag[0];
        for k in 1..GRID_BINS {
            let denom = (b_diag[k] - a_sub[k] * c_prime[k - 1]).max(1e-12);
            c_prime[k] = c_sup[k] / denom;
            d_prime[k] = (rhs[k] - a_sub[k] * d_prime[k - 1]) / denom;
            self.vapor[k] = (self.vapor[k] - a_sub[k] * self.vapor[k - 1]) / denom;
        }
        self.sigma_g[GRID_BINS - 1] = d_prime[GRID_BINS - 1].max(0.0);
        for k in (0..(GRID_BINS - 1)).rev() {
            self.vapor[k] -= c_prime[k] * self.vapor[k + 1];
            self.sigma_g[k] = (d_prime[k] - c_prime[k] * self.sigma_g[k + 1]).max(0.0);
        }

        // 2. Viscous accretion drain + Owen, Clarke & Ercolano (2012) inside-out EUV/FUV photoevaporation
        // Gravitational radius r_g ~ 1.8 * M_star AU; photoevaporative wind opens an inner hole once
        // t approaches ~tau, then sweeps rapidly outward to disperse the remaining outer disk!
        let r_g = (1.8 * m_star).clamp(0.45, 3.6);
        let uv_switch = 1.0 / (1.0 + libm::exp(-(age_myr - 0.95 * tau) / (0.16 * tau)));
        let global_drain = libm::exp(-dt_myr / (1.35 * tau));

        let mut total_gas = 0.0;
        for k in 0..GRID_BINS {
            let rk = self.r[k];
            // Inside-out UV clearing front moves outward from r_g as age surpasses tau
            let clear_front = r_g * (1.0 + 18.0 * ((age_myr - 0.85 * tau) / tau).max(0.0).powi(2));
            let pe_profile = if rk <= clear_front {
                // Inner starved cavity + direct EUV clearing zone clears rapidly!
                2.8 / tau
            } else {
                // Outer FUV wind peaks near r_g and falls as r^-1.2
                (0.75 / tau) * libm::pow(rk / clear_front, -1.2)
            };
            let pe_decay = libm::exp(-pe_profile * uv_switch * dt_myr);
            // Ongoing Artymowicz-Lubow (1994) binary tidal clearing maintains inner circumbinary cavity
            // & outer wide-companion tidal truncation against viscous spreading!
            let cb_tidal = if self.inner_cavity_au > 0.0 && rk < self.inner_cavity_au * 1.05 {
                let depth = ((self.inner_cavity_au * 1.05 - rk) / (self.inner_cavity_au * 0.45))
                    .clamp(0.0, 2.0);
                libm::exp(-3.8 * depth * depth * dt_myr)
            } else {
                1.0
            };
            let out_tidal = if self.outer_trunc_au > 0.0 && rk > self.outer_trunc_au * 0.98 {
                let excess = ((rk - self.outer_trunc_au * 0.98) / (self.outer_trunc_au * 0.35))
                    .clamp(0.0, 3.0);
                libm::exp(-4.2 * excess * excess * dt_myr)
            } else {
                1.0
            };
            let retained = global_drain * pe_decay * cb_tidal * out_tidal;
            self.sigma_g[k] *= retained;
            self.vapor[k] = (self.vapor[k] * retained).clamp(0., self.sigma_g[k]);
            if self.sigma_g[k] < 1e-6 {
                self.sigma_g[k] = 0.0;
                self.vapor[k] = 0.;
            }
            self.sigma_g_eff[k] = self.sigma_g[k] * self.gap[k];
            total_gas += self.sigma_g[k] * self.area[k];
        }
        self.total_gas_mass_me = total_gas;
    }

    /// Opt-in, resolved variations in radial transport inspired by Stadler
    /// et al. (2022). Positions and lifetimes are experimental priors.
    pub(crate) fn enable_evolving_rings(&mut self, star_mass_solar: f64, seed: u64, contrast: f64) {
        use rand::{RngExt, SeedableRng, rngs::StdRng};
        // Separate stream so the planet and disk draws remain paired.
        let mut rng = StdRng::seed_from_u64(seed ^ 0x4f55_5445_5252_494e);
        let m_star = star_mass_solar.clamp(0.09, 3.5);
        let mut scale = (24.0 * libm::pow(m_star, 0.60)).clamp(5.8, 38.0);
        if self.outer_trunc_au > 0. {
            scale = scale.min(self.outer_trunc_au * 0.85);
        }
        let inner = self.r_in.max(self.inner_cavity_au);
        let outer = if self.outer_trunc_au > 0. {
            self.outer_trunc_au
        } else {
            self.r_out
        };
        let bands = [(0.45, 0.65), (1.0, 1.35)].map(|(lo, hi)| {
            let centre = scale * (lo + (hi - lo) * rng.random::<f64>());
            let hr = self.sample_h_over_r(centre);
            let width = (1.5 * hr).max(2. * self.d_ln_r);
            let omega = (m_star / centre.powi(3)).sqrt() * CODE_TIME_PER_MYR;
            // Grow over a local diffusion time w²/nu, with a 10 kyr floor.
            let growth_myr = ((width / hr).powi(2) / (self.alpha_visc * omega)).max(0.01);
            let gaussian = if centre > inner * libm::exp(width) && centre < outer / libm::exp(width)
            {
                self.r
                    .map(|r| libm::exp(-0.5 * (libm::log(r / centre) / width).powi(2)))
            } else {
                [0.; GRID_BINS] // no forcing in a cavity or beyond a tidal truncation
            };
            TransportBand {
                gaussian,
                contrast,
                growth_myr,
                fade_start: 0.5 + 0.75 * rng.random::<f64>(),
            }
        });
        self.transport_bands = Some(Box::new(bands));
    }

    /// Annular inventory with partial cells at both boundaries.
    pub(crate) fn pebbles_between(&self, lo: f64, hi: f64) -> f64 {
        let edge = libm::exp(0.5 * self.d_ln_r);
        self.r
            .iter()
            .zip(self.sigma_p.iter())
            .map(|(r, sigma)| {
                let a = (r / edge).clamp(lo, hi);
                let b = (r * edge).clamp(lo, hi);
                sigma * PI * (b * b - a * a)
            })
            .sum()
    }

    /// A stationary external pressure feature. Modify the pressure gradient
    /// used by the particles, without adding mass or prescribing a planet trap.
    pub(crate) fn enable_pressure_ring(&mut self, star_mass_solar: f64) {
        let centre = 0.6 * (24.0 * libm::pow(star_mass_solar, 0.60)).clamp(5.8, 38.0);
        self.log_pressure_ring = Some(Box::new(self.r.map(|r| {
            let x = libm::log(r / centre) / 0.12;
            libm::log1p(libm::exp(-0.5 * x * x))
        })));
        self.update_pressure_and_stokes(star_mass_solar);
        self.pack_gpu_bins();
    }

    fn update_pressure_and_stokes(&mut self, star_mass_solar: f64) {
        let m_star = star_mass_solar.max(0.1);
        // Compute midplane pressure P_k ~ Sigma_g_eff * c_s^2 / H ~ Sigma_g_eff * T / (H/r * r)
        let mut ln_p = [0.0_f64; GRID_BINS];
        for (k, ln_pk) in ln_p.iter_mut().enumerate() {
            let h = self.h_over_r[k] * self.r[k];
            let p_val = (self.sigma_g_eff[k].max(1e-7) * self.temp_k[k]) / h.max(1e-5);
            *ln_pk = libm::log(p_val);
        }

        if let Some(ring) = &self.log_pressure_ring {
            for (p, bump) in ln_p.iter_mut().zip(ring.iter()) {
                *p += bump;
            }
        }

        // Exact centered finite difference eta_k = -0.5 * (H/r)^2 * d(ln P) / d(ln r)
        for k in 0..GRID_BINS {
            let dlnp_dlnr = if k == 0 {
                (ln_p[1] - ln_p[0]) / self.d_ln_r
            } else if k == GRID_BINS - 1 {
                (ln_p[GRID_BINS - 1] - ln_p[GRID_BINS - 2]) / self.d_ln_r
            } else {
                (ln_p[k + 1] - ln_p[k - 1]) / (2.0 * self.d_ln_r)
            };
            let hr = self.h_over_r[k];
            self.eta[k] = (-0.5 * hr * hr * dlnp_dlnr).clamp(-0.035, 0.035);

            // Birnstiel et al. (2012) fragmentation vs. radial-drift Stokes number!
            // c_s in m/s: at 280 K, c_s = 994 m/s (mu = 2.34)
            let c_s_ms = 994.0 * (self.temp_k[k] / 280.0).sqrt();
            // Dry fragile silicates inside 170 K snow line fragment at ~1.5 m/s; sticky water ice at ~10 m/s!
            let v_frag_ms = if self.temp_k[k] > SNOW_LINE_TEMP_K {
                1.5
            } else {
                10.0
            };
            // Midplane fragmentation uses true midplane turbulence alpha_visc (not enhanced gap alpha_gap!),
            // yielding physical dry silicate St ~ 0.005-0.012 and sticky icy pebble St ~ 0.04-0.15!
            let st_frag = (v_frag_ms * v_frag_ms) / (3.0 * self.alpha_visc * c_s_ms * c_s_ms);
            let dust_to_gas = if self.sigma_g_eff[k] > 1e-6 {
                (self.sigma_p[k] / self.sigma_g_eff[k]).clamp(1e-4, 0.25)
            } else {
                0.01
            };
            let st_drift = 0.55 * dust_to_gas / self.eta[k].abs().max(0.0012);
            // Keep M_star slightly modulating outer drift floor
            let _ = m_star;
            self.stokes[k] = st_frag.min(st_drift).clamp(0.0015, 0.22);
        }
    }

    fn step_pebbles_upwind(&mut self, dt_myr: f64, star_mass_solar: f64, age_myr: f64) {
        let m_star = star_mass_solar.max(0.1);
        // Lambrechts & Johansen (2014) outward-moving pebble production front:
        // outer dust coagulates to drifting pebbles on local Keplerian timescale (~r^(3/2)),
        // sustaining outer 12-28 AU pebble supply at 1.5-4.5 Myr so Uranus/Neptune ice giants form!
        let r_peb_front = (2.2 + 16.5 * libm::pow((age_myr / 2.4).clamp(0.0, 4.0), 2.0 / 3.0))
            * libm::cbrt(m_star);

        // Weidenschilling radial drift speed v_r (AU / Myr):
        // v_r = -2 * St / (1 + St^2) * eta * v_K
        // When eta < 0 at the outer rim of a Kanagawa gap, v_r > 0 (outward!), trapping pebbles!
        let mut v_r = [0.0_f64; GRID_BINS];
        let mut max_cfl = 0.0_f64;
        for (k, vr_k) in v_r.iter_mut().enumerate() {
            let rk = self.r[k];
            let v_k_au_myr = (m_star / rk).sqrt() * CODE_TIME_PER_MYR;
            let st = self.stokes[k];
            // Grains outside the pebble production front drift slower until coagulated (~42% speed)
            let growth_factor = if rk <= r_peb_front {
                1.0
            } else {
                0.42 + 0.58 * libm::exp(-(rk - r_peb_front) / (0.35 * r_peb_front).max(1.0))
            };
            // Scaled to match Lambrechts & Johansen (2014) & ALMA ~3-4 Myr outer pebble-front supply
            let vr =
                -0.014 * growth_factor * (2.0 * st / (1.0 + st * st)) * self.eta[k] * v_k_au_myr;
            *vr_k = vr.clamp(-18.0, 18.0);
            let dr_k = rk * self.d_ln_r;
            max_cfl = max_cfl.max(vr_k.abs() * dt_myr / dr_k);
        }

        let sub = ((max_cfl / 0.4).ceil() as usize).clamp(1, 16);
        let dt_sub = dt_myr / sub as f64;

        for _ in 0..sub {
            // Compute conservative, positivity-preserving cell-interface pebble fluxes (M_earth / Myr).
            // Outgoing mass from any cell is capped to 45% of available pebble mass per substep
            // so even huge CFL steps stay strictly mass-conserving without creating negative-clamped mass!
            let mut dm_cell = [0.0_f64; GRID_BINS];
            let mut dm_ice = [0.; GRID_BINS];
            let ice_fraction = |k: usize| self.ice[k] / self.sigma_p[k].max(1e-30);

            // Inner boundary: inward-drifting pebbles accrete into star / sublimate
            if v_r[0] < 0.0 {
                let raw_out = (-2.0 * PI * self.r[0] * self.sigma_p[0] * v_r[0]) * dt_sub;
                let capped = raw_out.min(self.sigma_p[0] * self.area[0] * 0.45);
                dm_cell[0] -= capped;
                dm_ice[0] -= capped * ice_fraction(0);
            }

            for k in 0..(GRID_BINS - 1) {
                let r_face = 0.5 * (self.r[k] + self.r[k + 1]);
                let v_face = 0.5 * (v_r[k] + v_r[k + 1]);
                let upwind_idx = if v_face >= 0.0 { k } else { k + 1 };
                let avail_upwind = self.sigma_p[upwind_idx] * self.area[upwind_idx] * 0.45;
                let mass_move =
                    (2.0 * PI * r_face * self.sigma_p[upwind_idx] * v_face.abs() * dt_sub)
                        .min(avail_upwind);

                let downstream = if v_face >= 0. { k + 1 } else { k };
                self.flux[k] += mass_move.copysign(v_face);
                let frozen = mass_move * ice_fraction(upwind_idx);
                dm_cell[upwind_idx] -= mass_move;
                dm_cell[downstream] += mass_move;
                dm_ice[upwind_idx] -= frozen;
                dm_ice[downstream] += frozen;
            }

            for k in 0..GRID_BINS {
                self.sigma_p[k] = (self.sigma_p[k] + dm_cell[k] / self.area[k]).max(0.);
                self.ice[k] = (self.ice[k] + dm_ice[k] / self.area[k]).clamp(0., self.sigma_p[k]);
                self.exchange_water(k);
                let mut sp = self.sigma_p[k];
                // Silicate sublimation inside the 1450 K inner front (prevents artificial k=0 pileup!)
                if self.temp_k[k] >= SILICATE_SUBLIMATION_K && sp > 0.0 {
                    let sub_frac = (1.0 - libm::exp(-8.0 * dt_sub)).clamp(0.0, 0.85);
                    let vapor_me = sp * sub_frac * self.area[k];
                    sp *= 1.0 - sub_frac;
                    self.sigma_g[k] += vapor_me / self.area[k];
                    self.sigma_g_eff[k] = self.sigma_g[k] * self.gap[k];
                    self.total_gas_mass_me += vapor_me;
                }
                self.sigma_p[k] = sp;
            }
        }

        let mut total_p = 0.0;
        for k in 0..GRID_BINS {
            self.flux[k] /= dt_myr;
            total_p += self.sigma_p[k] * self.area[k];
        }
        self.total_pebble_mass_me = total_p;
    }

    pub(crate) fn trap_at(&self, k: usize) -> bool {
        k > 0 && self.flux[k - 1] > 0. && self.flux[k] < 0.
    }

    pub fn pack_gpu_bins(&mut self) {
        let ref_s = self.sigma_ref_1au.max(1.0);
        for k in 0..GRID_BINS {
            let sigma_norm = (self.sigma_g_eff[k] / ref_s).clamp(0.0, 6.0) as f32;
            let g_curr = self.gap[k];
            let g_in = self.gap[k.saturating_sub(2)];
            let g_out = self.gap[(k + 2).min(GRID_BINS - 1)];
            // Sharp ALMA pressure-bump rim highlight right outside/inside carved gaps + pebble pileup
            let gap_edge = ((g_curr - g_in).max(0.0) + (g_curr - g_out).max(0.0)) as f32;
            let peb_pile = ((self.sigma_p[k] / (ref_s * 0.015)).clamp(0.0, 4.0) * 0.25) as f32;
            // Subtle warm ALMA dust-pileup glow along a circumbinary cavity edge (GG Tau / GW Ori ring!)
            let cb_rim = if self.inner_cavity_au > 0.0 {
                let dr = (self.r[k] - self.inner_cavity_au * 1.18) / (self.inner_cavity_au * 0.26);
                (0.55 * libm::exp(-0.5 * dr * dr)) as f32
            } else {
                0.0
            };
            let pressure_rim =
                (gap_edge * 2.5 + peb_pile * (1.0 - g_in.min(g_out) as f32) + cb_rim)
                    .clamp(0.0, 2.0);
            self.gpu_bins[k] = [sigma_norm, pressure_rim, self.eta[k] as f32, g_curr as f32];
            // Approximate settling against turbulent diffusion, assuming Schmidt number 1.
            let settling = (self.alpha_visc / (self.alpha_visc + self.stokes[k]).max(1e-12)).sqrt();
            self.gpu_bins[GRID_BINS + k] = [
                self.h_over_r[k] as f32,
                peb_pile * 4.0,
                settling as f32,
                self.temp_k[k] as f32,
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_bands_have_finite_lifetimes_and_respect_disk_edges() {
        let mut disk = DiskGrid::new(1., 1., 1., 4e-4);
        let control = disk.clone();
        disk.enable_evolving_rings(1., 321, 2.);
        assert_eq!(disk.sigma_g, control.sigma_g);
        assert_eq!(disk.sigma_p, control.sigma_p);
        assert_eq!(disk.eta, control.eta);
        let bands = disk.transport_bands.clone().unwrap();
        for band in bands.iter() {
            assert_eq!(band.strength(0., 3.), 0.);
            assert_eq!(band.strength(band.growth_myr / 2., 3.), 1.);
            assert_eq!(band.strength(1., 3.), 2.);
            assert_eq!(band.strength(5., 3.), 0.);
            assert!(band.gaussian.iter().any(|g| *g > 0.95));
        }
        disk.enable_evolving_rings(1., 321, 2.);
        assert_eq!(
            disk.transport_bands.as_ref().unwrap()[0].gaussian,
            bands[0].gaussian
        );
        disk.enable_evolving_rings(1., 322, 2.);
        assert_ne!(
            disk.transport_bands.as_ref().unwrap()[0].gaussian,
            bands[0].gaussian
        );
        let mut truncated = DiskGrid::new_with_bounds(
            1.,
            1.,
            1.,
            4e-4,
            DiskBounds {
                outer_trunc_au: 6.,
                ..DiskBounds::default()
            },
        );
        truncated.enable_evolving_rings(1., 321, 2.);
        for band in truncated.transport_bands.unwrap().iter() {
            for (r, g) in truncated.r.iter().zip(band.gaussian) {
                if g > 0.95 {
                    assert!(*r < 6.);
                }
            }
        }
    }

    #[test]
    fn structured_transport_conserves_gas_and_water_in_the_closed_disk_limit() {
        // Keep only radial transport by taking the loss timescale to infinity.
        // Track a nonuniform vapor pulse separately from the total gas mass.
        for star in [0.2, 1., 1.4] {
            let mut disk = DiskGrid::new(star, 1., 1., 4e-4);
            disk.enable_evolving_rings(star, 321, 2.);
            for k in 0..GRID_BINS {
                if (4.0..15.0).contains(&disk.r[k]) {
                    disk.vapor[k] = 0.02 * disk.sigma_g[k];
                }
            }
            let water = |d: &DiskGrid| d.vapor.iter().zip(d.area).map(|(v, a)| v * a).sum::<f64>();
            let initial = water(&disk);
            for i in 1..=100 {
                disk.step_gas_viscous_and_photoevap(0.00185, star, i as f64 * 0.00185, 1e16);
            }
            assert!((disk.total_gas_mass_me / disk.initial_gas_mass_me - 1.).abs() < 1e-10);
            assert!((water(&disk) / initial - 1.).abs() < 1e-10);
            assert!(
                disk.vapor
                    .iter()
                    .zip(disk.sigma_g)
                    .all(|(&v, g)| (0.0..=g).contains(&v))
            );
        }
    }

    #[test]
    fn pebble_inventory_partitions_even_at_partial_cells() {
        let d = DiskGrid::new(1., 1., 1., 4e-4);
        let edges = [0., 2., 8., 32., 1e6];
        let sum = edges
            .windows(2)
            .map(|p| d.pebbles_between(p[0], p[1]))
            .sum::<f64>();
        assert!((sum - d.total_pebble_mass_me).abs() < 1e-10);
        assert_eq!(d.pebbles_between(8., 8.), 0.);
    }

    #[test]
    fn evolving_rings_redistribute_pebbles() {
        let mut control = DiskGrid::new(1., 1., 1., 4e-4);
        let mut disk = control.clone();
        disk.enable_evolving_rings(1., 321, 2.);
        let mut fine = disk.clone();
        let mut previous = disk.total_gas_mass_me + disk.total_pebble_mass_me;
        let mass = |d: &DiskGrid| d.pebbles_between(8., 32.);
        let traps = |d: &DiskGrid| {
            d.eta
                .windows(2)
                .enumerate()
                .filter(|(_, e)| e[0] < 0. && e[1] >= 0.)
                .map(|(k, e)| d.r[k] * (d.d_ln_r * e[0] / (e[0] - e[1])).exp())
                .filter(|r| (8.0..32.0).contains(r))
                .collect::<Vec<_>>()
        };
        for i in 1..=3000 {
            let age = i as f64 * 0.00185;
            control.step(0.00185, 1., age, 1., 3., &[]);
            disk.step(0.00185, 1., age, 1., 3., &[]);
            for t in [age - 0.000925, age] {
                fine.step(0.000925, 1., t, 1., 3., &[]);
            }
            let total = disk.total_gas_mass_me + disk.total_pebble_mass_me;
            assert!(total <= previous + 1e-9);
            previous = total;
            if [100, 500, 1000, 2000, 3000].contains(&i) {
                let peaks = traps(&disk);
                println!(
                    "{age:.3} Myr, 8–32 AU, {:.4?} Earth masses, {peaks:.2?} AU",
                    [mass(&control), mass(&disk), mass(&fine)]
                );
                assert!(traps(&control).is_empty());
                assert_eq!(peaks.len(), traps(&fine).len());
                assert!(mass(&disk) > mass(&control));
                assert!((mass(&fine) / mass(&disk) - 1.).abs() < 0.01);
                if i == 1000 {
                    assert_eq!(peaks.len(), 2);
                    assert!(mass(&disk) > 2. * mass(&control));
                    // Insert a giant at the first maximum. Its gap must
                    // modify the same pressure field sampled by pebbles.
                    let mut with_giant = disk.clone();
                    let giant = DiskPerturber {
                        r_au: peaks[0],
                        mass_me: 300.,
                    };
                    with_giant.recompute_gaps(1., &[giant]);
                    with_giant.update_pressure_and_stokes(1.);
                    let shifted = traps(&with_giant);
                    println!(
                        "After imposing a gap at {:.2} AU, peaks at {shifted:.2?} AU",
                        peaks[0]
                    );
                    assert!(
                        shifted
                            .iter()
                            .any(|r| *r > 1.1 * peaks[0] && *r < peaks[1] * 0.9)
                    );
                    assert_eq!(disk.sigma_g, with_giant.sigma_g);
                }
                if i == 3000 {
                    assert!(peaks.is_empty());
                }
            }
        }
    }

    #[test]
    fn pressure_ring_alters_drift_without_creating_a_mass_reservoir() {
        let mut disk = DiskGrid::new(1., 1., 1., 4e-4);
        let before = (disk.sigma_g, disk.sigma_p, disk.ice, disk.vapor, disk.eta);
        disk.enable_pressure_ring(1.);
        assert_eq!(before.0, disk.sigma_g);
        assert_eq!(before.1, disk.sigma_p);
        assert_eq!(before.2, disk.ice);
        assert_eq!(before.3, disk.vapor);
        let inner = disk.bin_index(12.4);
        let outer = disk.bin_index(16.7);
        assert!(disk.eta[inner] < before.4[inner] * 0.4);
        assert!(disk.eta[outer] > before.4[outer]);
        let eta = disk.eta;
        disk.update_pressure_and_stokes(1.);
        assert_eq!(disk.eta, eta);
    }

    #[test]
    fn optical_bins_follow_settling_without_changing_tracer_inputs() {
        let mut disk = DiskGrid::new(1.0, 1.15, 1.05, 4.0e-4);
        let k = GRID_BINS / 2;
        let gas = disk.gpu_bins[k];
        let dust = disk.gpu_bins[k + GRID_BINS];
        assert_eq!(dust[0], disk.h_over_r[k] as f32);
        assert_eq!(dust[3], disk.temp_k[k] as f32);
        assert!((0.0..1.0).contains(&dust[2]));
        disk.stokes[k] *= 2.;
        disk.pack_gpu_bins();
        assert!(disk.gpu_bins[k + GRID_BINS][2] < dust[2]);
        assert_eq!(disk.gpu_bins[k], gas);
    }

    #[test]
    fn disk_grid_conserves_gas_and_pebbles_under_withdrawals() {
        let mut disk = DiskGrid::new(1.0, 1.15, 1.05, 4.0e-4);
        assert!(disk.initial_gas_mass_me > 3000.0);
        assert!(disk.initial_pebble_mass_me > 40.0);
        // Initial cooled-to-early snow line around 2.6 - 3.9 AU (NOT 4.75 AU!)
        assert!(
            (2.2..=4.1).contains(&disk.r_snow),
            "initial solar snow line should be ~2.8-3.7 AU, got {}",
            disk.r_snow
        );

        let before_g = disk.total_gas_mass_me;
        let taken_g = disk.withdraw_gas(5.2, 0.8, 100.0);
        assert!(taken_g > 0.0 && taken_g <= 100.0);
        assert!((disk.total_gas_mass_me - (before_g - taken_g)).abs() < 1e-6);

        let before_p = disk.total_pebble_mass_me;
        let taken_p = disk.withdraw_pebbles(5.2, 0.8, 5.0);
        assert!(taken_p > 0.0 && taken_p <= 5.0);
        assert!((disk.total_pebble_mass_me - (before_p - taken_p)).abs() < 1e-6);
    }

    #[test]
    fn massive_planet_reverses_pressure_gradient_into_pebble_trap() {
        let mut disk = DiskGrid::new(1.0, 1.15, 1.05, 4.0e-4);
        let jupiter = [DiskPerturber {
            r_au: 5.2,
            mass_me: 300.0,
        }];
        disk.step(0.01, 1.0, 0.5, 1.05, 4.5, &jupiter);

        let gap_at_jup = disk.sample_gap(5.2);
        assert!(
            gap_at_jup < 0.15,
            "Jupiter must carve a deep Kanagawa gap, got {gap_at_jup}"
        );

        // Outside Jupiter's gap (around 5.6 - 7.5 AU), dlnP/dlnr > 0 -> eta MUST flip negative (pebble trap)!
        let mut min_eta = f64::INFINITY;
        for r_test in [5.6, 6.0, 6.4, 6.8, 7.2] {
            min_eta = min_eta.min(disk.sample_eta(r_test));
        }
        assert!(
            min_eta < -0.001,
            "outer gap edge must flip eta < 0 to trap pebbles (Kruijer barrier), got min_eta={min_eta}"
        );
    }

    #[test]
    fn birnstiel_stokes_number_jumps_across_snow_line() {
        let disk = DiskGrid::new(1.0, 1.15, 1.05, 4.0e-4);
        let st_inner = disk.sample_stokes(1.0);
        let st_outer = disk.sample_stokes(disk.r_snow * 1.5);
        assert!(
            st_outer > st_inner * 4.0,
            "icy outer pebbles must have much larger Stokes number than dry inner silicates: inner={st_inner}, outer={st_outer}"
        );
    }

    #[test]
    fn water_tags_survive_moving_front_diffusion_and_withdrawals() {
        let mut d = DiskGrid::new(1., 1., 1., 4e-4);
        let k = d
            .temp_k
            .iter()
            .position(|t| *t <= SNOW_LINE_TEMP_K)
            .unwrap();
        let before = d.total_pebble_mass_me + d.total_gas_mass_me;
        let ice = d.ice[k];
        d.temp_k[k] = 200.;
        d.exchange_water(k);
        assert_eq!(d.vapor[k], ice);
        assert_eq!(d.ice[k], 0.);
        assert!((d.total_pebble_mass_me + d.total_gas_mass_me - before).abs() < 1e-9);
        let (mass, vapor) = d.accrete(d.r[k], 0., 1., true);
        assert!(vapor > 0. && vapor < mass);
        assert!(((ice - d.vapor[k]) * d.area[k] - vapor).abs() < 1e-12);
        d.step_gas_viscous_and_photoevap(0.001, 1., 0.1, 4.);
        assert!(d.vapor[k + 1] > 0.);
        let frozen = d.ice[k + 1] + d.vapor[k + 1];
        d.exchange_water(k + 1);
        assert_eq!(d.ice[k + 1], frozen);
        assert_eq!(d.vapor[k + 1], 0.);
        let (mass, ice) = d.accrete(d.r[k + 1], 0., 1., false);
        assert!(ice > 0. && ice < mass);
        assert!(((frozen - d.ice[k + 1]) * d.area[k + 1] - ice).abs() < 1e-12);
    }

    #[test]
    fn flow_reports_conservative_flux_and_converging_transport() {
        let mut d = DiskGrid::new(1., 1., 1., 4e-4);
        d.temp_k.fill(100.);
        d.eta[..61].fill(-0.01);
        d.eta[61..].fill(0.01);
        let before = d.sigma_p;
        let dt = 0.01;
        d.step_pebbles_upwind(dt, 1., 1.);
        assert!(d.flux[50] > 0. && d.flux[70] < 0.);
        for (k, old) in before.iter().enumerate().skip(1) {
            let change = (d.sigma_p[k] - old) * d.area[k];
            let balance = dt * (d.flux[k - 1] - d.flux[k]);
            assert!((change - balance).abs() < 1e-11, "cell {k}");
        }
        d.step(
            0.001,
            1.,
            1.,
            1.,
            3.,
            &[DiskPerturber {
                r_au: 5.2,
                mass_me: 320.,
            }],
        );
        assert!((1..GRID_BINS).any(|k| d.r[k] > 5.2 && d.trap_at(k)));
        d.total_pebble_mass_me = 0.;
        d.total_gas_mass_me = 0.;
        d.step(0.001, 1., 1., 1., 3., &[]);
        assert!(d.flux.iter().all(|f| *f == 0.));
    }

    #[test]
    fn drifting_ice_sublimates_into_gas() {
        let mut disk = DiskGrid::new(1.0, 1.2, 1.1, 4.0e-4);
        let gas_before = disk.total_gas_mass_me;
        let peb_before = disk.total_pebble_mass_me;
        disk.step_pebbles_upwind(0.25, 1.0, 1.0);
        assert!(
            disk.total_gas_mass_me > gas_before,
            "icy pebbles crossing inward past 170 K snow line must release H2O vapor into gas disk"
        );
        assert!(
            disk.total_pebble_mass_me < peb_before,
            "sublimation + inner drift must reduce pebble mass conservatively"
        );
    }

    #[test]
    fn circumbinary_cavity_creates_pressure_bump_and_outer_truncation_clears_rim() {
        let cb_disk = DiskGrid::new_with_bounds(
            1.42,
            1.5,
            1.25,
            4.0e-4,
            DiskBounds {
                inner_cavity_au: 0.90,
                outer_trunc_au: 0.0,
                initial_host_lum_solar: 1.5,
                sigma_slope: 1.0,
            },
        );
        // Inside the Artymowicz-Lubow cavity edge, pressure rises outward -> eta < 0 (parking trap!)
        let mut min_eta_cav = f64::INFINITY;
        for r_test in [0.75, 0.85, 0.95, 1.05] {
            min_eta_cav = min_eta_cav.min(cb_disk.sample_eta(r_test));
        }
        assert!(
            min_eta_cav < -0.001,
            "circumbinary cavity edge must produce a negative-eta pressure trap, got {min_eta_cav}"
        );

        let wb_disk = DiskGrid::new_with_bounds(
            1.05,
            1.35,
            1.25,
            4.0e-4,
            DiskBounds {
                inner_cavity_au: 0.0,
                outer_trunc_au: 6.2,
                initial_host_lum_solar: 0.0,
                sigma_slope: 1.0,
            },
        );
        let sigma_inner = wb_disk.sample_sigma_g(1.5);
        let sigma_outside = wb_disk.sample_sigma_g(11.0);
        assert!(
            sigma_outside < sigma_inner * 0.01,
            "wide binary outer tidal truncation must clear outer gas disk: inner={sigma_inner:.2}, outside={sigma_outside:.4}"
        );
    }
}
