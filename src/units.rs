//! Physical constants, stellar scaling laws, Kopparapu (2014) habitable zone,
//! continuous Zeng / Lopez-Fortney mass-radius relation, blackbody emission,
//! and right-handed Keplerian orbital elements.
//!
//! Dynamical units:
//! - Length: 1 AU
//! - Mass:   1 Solar mass (M_sun)
//! - Time:   1 yr / (2 * pi), so G = 1 and a circular orbit at 1 AU around 1 M_sun has v = 1, P = 2*pi.
//! - Right-handed frame: +X right, +Y up (prograde angular momentum +Y), +Z toward viewer.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Visual display scaling mode for planets and the host star in the 3D WebGPU viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanetScaleMode {
    /// Sublinear distance-adaptive representative sizing in free-cam (planets stay a readable,
    /// comfortable screen size across zoom while shrinking toward physical AU as you zoom in)
    /// and smooth semantic-zoom handoff to close-up perspective when inspecting a planet.
    #[default]
    Adaptive,
    /// Physically faithful 1:1 planetary and stellar radii relative to AU, assisted by crisp
    /// starlit photometric glints at system distances and smooth close-up inspection on click.
    TrueScale,
}

impl PlanetScaleMode {
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "adaptive" => Some(Self::Adaptive),
            "true_scale" | "true-scale" | "true" => Some(Self::TrueScale),
            _ => None,
        }
    }

    pub fn as_str_id(self) -> &'static str {
        match self {
            Self::Adaptive => "adaptive",
            Self::TrueScale => "true_scale",
        }
    }
}

/// Earth mass expressed in Solar masses (M_earth / M_sun).
pub const EARTH_MASS_IN_SOLAR: f64 = 3.003_489_6e-6;

/// Jupiter mass expressed in Solar masses (M_jup / M_sun).
pub const JUPITER_MASS_IN_SOLAR: f64 = 9.545_88e-4;

/// Number of Earth masses per Jupiter mass.
pub const EARTH_MASSES_PER_JUPITER: f64 = 317.828;

/// Earth radius expressed in AU (6371 km / 1.495978707e8 km).
pub const EARTH_RADIUS_IN_AU: f64 = 4.258_75e-5;

/// Solar radius expressed in AU.
pub const SOLAR_RADIUS_IN_AU: f64 = 0.004_650_47;

/// Dynamical time units per Julian year (2*pi).
pub const CODE_TIME_PER_YEAR: f64 = 2.0 * PI;

/// Conversion: 1 M_earth / AU^2 in g/cm^2 (5.9722e27 g / (1.4959787e13 cm)^2).
pub const ME_PER_AU2_TO_G_CM2: f64 = 26.685_9;

/// Four major protoplanetary condensation fronts (Kelvin, Lodders 2003 / Oberg et al. 2011).
pub const SILICATE_SUBLIMATION_K: f64 = 1450.0;
pub const SNOW_LINE_TEMP_K: f64 = 170.0;
pub const CO2_ICE_LINE_K: f64 = 70.0;
pub const CO_ICE_LINE_K: f64 = 25.0;

/// Main-sequence stellar luminosity in L_sun from mass in M_sun (piecewise empirical fit).
pub fn main_sequence_luminosity(star_mass_solar: f64) -> f64 {
    let m = star_mass_solar.clamp(0.08, 5.0);
    if m < 0.43 {
        0.23 * libm::pow(m, 2.3)
    } else if m < 2.0 {
        libm::pow(m, 4.0)
    } else {
        1.4 * libm::pow(m, 3.5)
    }
}

/// Effective luminosity including pre-main-sequence Hayashi contraction & accretion luminosity.
pub fn effective_luminosity(star_mass_solar: f64, age_myr: f64, gas_fraction: f64) -> f64 {
    let l_ms = main_sequence_luminosity(star_mass_solar);
    // Lower-mass stars stay on the Hayashi track much longer (up to ~10-12 Myr for ultra-cool dwarfs).
    let tau_hayashi = (1.6 / libm::pow(star_mass_solar.clamp(0.10, 2.0), 0.75)).clamp(0.9, 10.5);
    let hayashi_boost = 1.0 + 1.25 * libm::exp(-age_myr / tau_hayashi) + 0.35 * gas_fraction;
    l_ms * hayashi_boost
}

/// Stellar effective photosphere temperature (K) from mass (M_sun) and age (Myr).
pub fn star_effective_temp_k(star_mass_solar: f64, age_myr: f64) -> f64 {
    let m = star_mass_solar.clamp(0.09, 3.0);
    let t_ms = if m < 0.5 {
        5778.0 * (libm::pow(0.5_f64, 0.505)) * libm::pow(m / 0.5, 0.32)
    } else {
        5778.0 * libm::pow(m, 0.505)
    };
    let hayashi_cool = 1.0 - 0.18 * libm::exp(-age_myr / 1.5);
    (t_ms * hayashi_cool).clamp(2550.0, 11000.0)
}

/// Physical stellar photosphere radius in AU from mass (M_sun) and age (Myr),
/// combining the empirical main-sequence mass-radius relation (R ~ M^0.80) with
/// pre-main-sequence Hayashi contraction inflation.
pub fn star_radius_au(star_mass_solar: f64, age_myr: f64) -> f64 {
    let m = star_mass_solar.clamp(0.09, 3.0);
    let r_ms_solar = libm::pow(m, 0.80).max(0.11);
    let tau_hayashi = (1.6 / libm::pow(m.clamp(0.10, 2.0), 0.75)).clamp(0.9, 10.5);
    let hayashi_inflate = 1.0 + 0.85 * libm::exp(-age_myr.max(0.0) / tau_hayashi);
    SOLAR_RADIUS_IN_AU * r_ms_solar * hayashi_inflate
}

/// Sublinear distance-adaptive visual scale multiplier for free-camera exploration.
/// Using exponent `0.80` around `d_ref = 26 AU`:
/// - Zooming in 10x shrinks representative planet radii ~6.3x in AU so they grow only ~1.6x on screen,
///   opening up inner orbits cleanly without losing natural 3D depth feedback.
/// - Zooming out to 60–115 AU keeps terrestrial worlds comfortably above sub-pixel aliasing.
pub fn adaptive_zoom_scale(cam_dist_au: f64) -> f64 {
    libm::pow(cam_dist_au.max(0.05) / 26.0, 0.80).clamp(0.030, 2.25)
}

/// Universal smooth inner magnetospheric truncation radius in AU (no discontinuity across 0.20 M_sun).
/// Gives ~0.019 AU at 0.12 M_sun (TRAPPIST-1), ~0.033 AU at 0.35 M_sun, and 0.055 AU at 1.0 M_sun.
pub fn magnetospheric_cavity_au(star_mass_solar: f64) -> f64 {
    (0.055 * libm::pow(star_mass_solar.clamp(0.09, 2.5), 0.50)).clamp(0.017, 0.085)
}

/// Kopparapu et al. (2014) Table 1 effective stellar flux thresholds `(S_in, S_out)` for
/// Runaway Greenhouse (inner) and Maximum Greenhouse (outer) as a function of `T_eff`.
#[inline]
fn kopparapu_s_eff(star_mass_solar: f64) -> (f64, f64) {
    let t_eff = star_effective_temp_k(star_mass_solar, 100.0).clamp(2600.0, 7200.0);
    let dt = t_eff - 5780.0;

    let s_in = 1.107 + 1.332e-4 * dt + 1.580e-8 * dt * dt
        - 8.308e-12 * dt.powi(3)
        - 1.931e-15 * dt.powi(4);
    let s_out = 0.356 + 6.171e-5 * dt + 1.698e-9 * dt * dt
        - 3.198e-12 * dt.powi(3)
        - 5.575e-16 * dt.powi(4);
    (s_in.max(0.4), s_out.max(0.15))
}

/// Kopparapu et al. (2014) T_eff-dependent liquid-water Habitable Zone (inner Runaway Greenhouse,
/// outer Maximum Greenhouse) in AU for a 1 M_earth planet on the main sequence.
pub fn habitable_zone_au(star_mass_solar: f64) -> (f64, f64) {
    let l_ms = main_sequence_luminosity(star_mass_solar);
    let (s_in, s_out) = kopparapu_s_eff(star_mass_solar);
    let r_in = (l_ms / s_in).sqrt();
    let r_out = (l_ms / s_out).sqrt();
    (r_in, r_out)
}

/// Spectrally weighted multi-star Habitable Zone (Haghighipour & Kaltenegger 2013, ApJ 777, 166;
/// Kopparapu et al. 2014): sums `L_k / S_eff(T_k)` across every disk-hosting star so a cool M-dwarf
/// companion contributes more weighted IR heating per unit luminosity than a hotter G/F primary.
/// Reduces identically to `habitable_zone_au` for a single star.
pub fn multi_star_habitable_zone_au(host_star_masses: &[f64]) -> (f64, f64) {
    weighted_flux_distances(host_star_masses, main_sequence_luminosity)
}

/// Flux-equivalent distances only. The spectral weights still use mature stars.
pub fn weighted_flux_distances(
    host_star_masses: &[f64],
    luminosity: impl Fn(f64) -> f64,
) -> (f64, f64) {
    let host_star_masses = if host_star_masses.is_empty() {
        &[1.][..]
    } else {
        host_star_masses
    };
    let mut sum_in = 0.0;
    let mut sum_out = 0.0;
    for &m in host_star_masses {
        let l_ms = luminosity(m);
        let (s_in, s_out) = kopparapu_s_eff(m);
        sum_in += l_ms / s_in;
        sum_out += l_ms / s_out;
    }
    (sum_in.max(1e-6).sqrt(), sum_out.max(1e-6).sqrt())
}

/// Combined effective bolometric luminosity (L_sun) across all disk-hosting stars.
pub fn combined_effective_luminosity(
    host_star_masses: &[f64],
    age_myr: f64,
    gas_fraction: f64,
) -> f64 {
    if host_star_masses.is_empty() {
        return effective_luminosity(1.0, age_myr, gas_fraction);
    }
    host_star_masses
        .iter()
        .map(|&m| effective_luminosity(m, age_myr, gas_fraction))
        .sum()
}

/// Holman & Wiegert (1999, AJ 117, 621, Eq. 3) P-type (circumbinary) critical stability semi-major axis (AU).
/// Orbits with `a < a_crit` are dynamically cleared by overlapping binary mean-motion resonances.
pub fn holman_wiegert_ptype_crit_au(a_bin: f64, e_bin: f64, m1: f64, m2: f64) -> f64 {
    let m_tot = (m1 + m2).max(0.05);
    let mu = (m1.min(m2) / m_tot).clamp(0.0, 0.5);
    let e = e_bin.clamp(0.0, 0.65);
    let ratio = 1.60 + 5.10 * e - 2.22 * e * e + 4.12 * mu - 4.27 * e * mu - 5.09 * mu * mu
        + 4.61 * e * e * mu * mu;
    (a_bin.max(0.02) * ratio.max(1.5)).max(a_bin * 1.5)
}

/// Holman & Wiegert (1999, AJ 117, 621, Eq. 1) S-type (circumstellar) outer critical stability semi-major axis (AU)
/// around `m_host` perturbed by a bound companion `m_perturber` at `(a_bin, e_bin)`.
pub fn holman_wiegert_stype_crit_au(a_bin: f64, e_bin: f64, m_host: f64, m_perturber: f64) -> f64 {
    let m_tot = (m_host + m_perturber).max(0.05);
    let mu = (m_perturber / m_tot).clamp(0.0, 0.9);
    let e = e_bin.clamp(0.0, 0.70);
    let ratio =
        0.464 - 0.380 * mu - 0.631 * e + 0.586 * mu * e + 0.150 * e * e - 0.198 * mu * e * e;
    a_bin.max(0.5) * ratio.clamp(0.06, 0.48)
}

/// Artymowicz & Lubow (1994, ApJ 421, 651) circumbinary inner tidal cavity edge (AU).
/// Sits slightly inside `holman_wiegert_ptype_crit_au` so the positive pressure gradient peaks
/// near `a_crit`, parking migrating planets at the Kepler-16b / Kepler-47b stability rim.
pub fn artymowicz_lubow_cavity_au(a_bin: f64, e_bin: f64, m1: f64, m2: f64) -> f64 {
    let a_hw = holman_wiegert_ptype_crit_au(a_bin, e_bin, m1, m2);
    let al_raw = a_bin.max(0.02) * (1.70 + 1.45 * e_bin.clamp(0.0, 0.65).sqrt());
    (0.55 * al_raw + 0.45 * (a_hw * 0.86)).max(a_bin * 1.65)
}

/// Artymowicz & Lubow (1994) / Pichardo et al. (2005) outer tidal truncation radius (AU) of a disk
/// hosted by `m_host` under an outer bound companion `m_perturber` at `(a_out, e_out)`.
pub fn artymowicz_lubow_outer_trunc_au(
    a_out: f64,
    e_out: f64,
    m_host: f64,
    m_perturber: f64,
) -> f64 {
    let a_hw = holman_wiegert_stype_crit_au(a_out, e_out, m_host, m_perturber);
    let q_fac = libm::pow(
        (m_host / (m_host + m_perturber).max(0.05)).clamp(0.15, 0.98),
        0.18,
    );
    let al_raw = 0.34 * a_out.max(1.0) * (1.0 - e_out.clamp(0.0, 0.70)) * q_fac;
    al_raw.max(a_hw * 1.08)
}

/// Continuous mass-radius relation (Zeng et al. 2019 solid EOS + Lopez & Fortney 2014 H2/He envelope
/// + Fortney/Thorngren giant plateau & Hot Jupiter thermal inflation). Smooth across all masses!
pub fn planet_radius_earth(
    iron_me: f64,
    silicate_me: f64,
    water_me: f64,
    gas_me: f64,
    eq_temp_k: f64,
    age_myr: f64,
) -> f64 {
    let solid = (iron_me + silicate_me + water_me).max(1e-7);
    let gas = gas_me.max(0.0);
    let total = solid + gas;

    // 1. Compressed solid core radius (Zeng et al. 2016/2019 scaling)
    let inv_rho = (iron_me / 8.05 + silicate_me / 3.45 + water_me / 1.25) / solid;
    let base_rho = (1.0 / inv_rho.max(0.05)).clamp(1.2, 8.2);
    let compressed_rho = base_rho * (1.0 + 0.34 * libm::pow(solid, 0.35));
    let r_core = libm::cbrt(solid / (compressed_rho / 5.51));

    if gas <= 1e-6 * total {
        return r_core;
    }

    let f_env = (gas / total).clamp(0.0, 0.99);
    // Relative bolometric flux (Earth ~ 255 K equilibrium -> T^4 scaling)
    let f_rel = (eq_temp_k.max(40.0) / 255.0).powi(4).clamp(1e-3, 1e4);
    // Lopez & Fortney (2014) Eq. 4 thermal contraction applies cleanly from 100 Myr to 5 Gyr
    let age_gyr = (age_myr / 1000.0).clamp(0.10, 5.0);

    // 2. Lopez & Fortney (2014) sub-Neptune / ice-giant envelope thickness
    let dr_env = 2.06
        * libm::pow(total, -0.21)
        * libm::pow(f_env / 0.05, 0.59)
        * libm::pow(f_rel, 0.044)
        * libm::pow(age_gyr / 5.0, -0.11);
    let r_sub = (r_core + dr_env).min(13.5);

    // 3. Electron-degeneracy giant-planet plateau (~11.1 R_earth at 1 M_J, compressing above ~2.5 M_J; Fortney et al. 2007)
    let jup_scale = (total / EARTH_MASSES_PER_JUPITER).clamp(0.08, 12.0);
    let degen_mass_factor = if jup_scale <= 2.5 {
        libm::pow(jup_scale, 0.04)
    } else {
        libm::pow(2.5_f64, 0.04) * libm::pow(jup_scale / 2.5, -0.045)
    };
    let hot_inflation = if eq_temp_k > 1000.0 {
        1.0 + 0.34 * libm::pow(((eq_temp_k - 1000.0) / 1000.0).clamp(0.0, 1.5), 0.75)
    } else {
        1.0
    };
    let young_puff = 1.0 + 0.14 * libm::exp(-age_myr / 25.0);
    let r_giant = (10.9 * degen_mass_factor * hot_inflation * young_puff).clamp(8.0, 17.5);

    // Smooth C-infinity blend centered around M = 35 M_earth & gas_frac > 0.30 (eliminates 45 M_e cliff!)
    let w_mass = 0.5 + 0.5 * libm::tanh((libm::log(total) - libm::log(35.0_f64)) / 0.55);
    let w_gas = 0.5 + 0.5 * libm::tanh((f_env - 0.30) / 0.12);
    let blend = (w_mass * w_gas).clamp(0.0, 1.0);

    r_sub * (1.0 - blend) + r_giant * blend
}

/// Smooth C-infinity 3D display radius in AU (zero popping discontinuity as embryos grow into planets!):
/// - Ceres/Moon planetesimals (~0.001-0.01 M_earth): 0.009-0.015 AU
/// - Emerging protoplanets (~0.05-0.20 M_earth): smoothly swells 0.023-0.035 AU
/// - True planets: Earth ~0.054 AU, Ice Giant ~0.102 AU, Jupiter ~0.158 AU (nesting cleanly inside ALMA gaps).
pub fn visual_radius_au(total_me: f64, r_earth: f64) -> f64 {
    let m = total_me.max(1e-4);
    let r_e = r_earth.max(0.06);
    let tiny = 0.0075 + 0.026 * libm::pow(m / (m + 0.08), 0.55);
    let r_log = libm::log(1.0 + r_e);
    let macro_r = 0.016 + 0.044 * r_log + 0.009 * libm::pow(libm::log(1.0 + m), 0.70);
    let w = 0.5 + 0.5 * libm::tanh((libm::log(m) - libm::log(0.18_f64)) / 0.85);
    (tiny * (1.0 - w) + macro_r * w).clamp(0.0075, 0.185)
}

/// Hill sphere radius in AU for a body of mass `mass_me` orbiting at `r_au` around `star_mass_solar`.
pub fn hill_radius_au(r_au: f64, mass_me: f64, star_mass_solar: f64) -> f64 {
    let mu = (mass_me * EARTH_MASS_IN_SOLAR) / (3.0 * star_mass_solar.max(0.05));
    r_au * libm::cbrt(mu.max(1e-15))
}

/// Keplerian orbital elements computed from instantaneous 3D state vector (pos in AU, vel in AU/code_time).
/// Uses reduced gravitational parameter `mu = M_star + m_body` in a right-handed +Y prograde frame.
#[derive(Debug, Clone, Copy)]
pub struct OrbitalElements {
    pub semi_major_axis_au: f64,
    pub eccentricity: f64,
    pub inclination_deg: f64,
    pub periapsis_rad: f64,
    pub true_anomaly_rad: f64,
    pub specific_energy: f64,
    pub bound: bool,
}

const MIN_AXIS_AU: f64 = 0.008;
const MAX_AXIS_AU: f64 = 500.;

impl OrbitalElements {
    /// Exclude fallback distances and clipped axes from orbital statistics.
    pub(crate) fn resolved_axis(&self) -> bool {
        self.bound && self.semi_major_axis_au > MIN_AXIS_AU && self.semi_major_axis_au < MAX_AXIS_AU
    }
}

pub fn compute_orbital_elements(
    pos: DVec3,
    vel: DVec3,
    star_mass_solar: f64,
    body_mass_solar: f64,
) -> OrbitalElements {
    let mu = (star_mass_solar + body_mass_solar).max(0.05);
    let r = pos.length().max(1e-6);
    let v2 = vel.length_squared();
    let energy = 0.5 * v2 - mu / r;
    let h = pos.cross(vel);
    let h_mag = h.length();

    // Eccentricity vector e = (v x h)/mu - r_hat
    let e_vec = vel.cross(h) / mu - pos / r;
    let ecc = e_vec.length();

    // Prograde orbits in XZ (+X -> -Z) have h pointing along +Y -> inc_deg ≈ 0°!
    let cos_inc = if h_mag > 1e-12 {
        (h.y / h_mag).clamp(-1.0, 1.0)
    } else {
        1.0
    };
    let inc_deg = libm::acos(cos_inc).to_degrees();
    let periapsis_rad = libm::atan2(e_vec.z, e_vec.x);

    // True anomaly nu measured from e_vec in the orbital plane
    let true_anomaly_rad = if ecc > 1e-6 {
        let e_hat = e_vec / ecc;
        let cos_nu = (pos.dot(e_hat) / r).clamp(-1.0, 1.0);
        let nu = libm::acos(cos_nu);
        if pos.dot(vel) >= 0.0 {
            nu
        } else {
            2.0 * PI - nu
        }
    } else {
        libm::atan2(-pos.z, pos.x).rem_euclid(2.0 * PI)
    };

    let bound = energy < -1e-9 && ecc < 0.995;
    let semi_major_axis_au = if bound {
        (-mu / (2.0 * energy)).clamp(MIN_AXIS_AU, MAX_AXIS_AU)
    } else {
        r
    };

    OrbitalElements {
        semi_major_axis_au,
        eccentricity: ecc.min(9.99),
        inclination_deg: inc_deg,
        periapsis_rad,
        true_anomaly_rad,
        specific_energy: energy,
        bound,
    }
}

/// Convert blackbody temperature (Kelvin) to linear RGB color for stars and incandescent magma.
pub fn blackbody_rgb(temp_k: f64) -> [f32; 3] {
    let t = (temp_k.clamp(800.0, 14000.0) / 100.0) as f32;
    let r = if t <= 66.0 {
        1.0
    } else {
        (1.292_936_2 * (t - 60.0).powf(-0.133_204_76)).clamp(0.0, 1.0)
    };
    let g = if t <= 66.0 {
        (0.390_081_58 * t.ln() - 0.631_841_4).clamp(0.0, 1.0)
    } else {
        (1.129_890_9 * (t - 60.0).powf(-0.075_514_85)).clamp(0.0, 1.0)
    };
    let b = if t >= 66.0 {
        1.0
    } else if t <= 19.0 {
        0.0
    } else {
        (0.543_206_8 * (t - 10.0).ln() - 1.196_254).clamp(0.0, 1.0)
    };
    [r.powf(2.2), g.powf(2.2), b.powf(2.2)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kopparapu_hz_scales_with_stellar_mass() {
        let (in_sol, out_sol) = habitable_zone_au(1.0);
        assert!(
            in_sol < 1.0 && out_sol > 1.0,
            "Earth must be inside Solar HZ: ({in_sol}, {out_sol})"
        );

        let (in_mdwarf, out_mdwarf) = habitable_zone_au(0.35);
        let (in_fstar, out_fstar) = habitable_zone_au(1.4);
        assert!(in_mdwarf < in_sol && in_sol < in_fstar);
        assert!(out_mdwarf < out_sol && out_sol < out_fstar);
    }

    #[test]
    fn multi_star_hz_and_holman_wiegert_match_published_relations() {
        // Single-star multi_star_habitable_zone_au matches habitable_zone_au identically
        let (in1, out1) = habitable_zone_au(0.96);
        let (in_m1, out_m1) = multi_star_habitable_zone_au(&[0.96]);
        assert!((in1 - in_m1).abs() < 1e-12 && (out1 - out_m1).abs() < 1e-12);

        // Adding a secondary star pushes the circumbinary HZ strictly outward
        let (bright_in, bright_out) =
            weighted_flux_distances(&[0.96], |m| 4. * main_sequence_luminosity(m));
        assert!((bright_in - 2. * in1).abs() < 1e-10);
        assert!((bright_out - 2. * out1).abs() < 1e-10);
        let (in_cb, out_cb) = multi_star_habitable_zone_au(&[0.96, 0.46]);
        assert!(in_cb > in1 && out_cb > out1);

        // Holman & Wiegert (1999) P-type: equal-mass circular binary has a_crit / a_bin ~ 2.39
        let a_p_circ = holman_wiegert_ptype_crit_au(1.0, 0.0, 0.5, 0.5);
        assert!(
            (2.25..=2.50).contains(&a_p_circ),
            "equal-mass circular P-type a_crit/a_b ~ 2.39, got {a_p_circ:.3}"
        );
        // Higher eccentricity widens the unstable zone
        let a_p_ecc = holman_wiegert_ptype_crit_au(1.0, 0.25, 0.5, 0.5);
        assert!(a_p_ecc > a_p_circ + 0.5);

        // Holman & Wiegert (1999) S-type: Alpha Cen-like (a=24, e=0.20, 1.05+0.78) ~ 5.5 AU
        let a_s = holman_wiegert_stype_crit_au(24.0, 0.20, 1.05, 0.78);
        assert!(
            (4.5..=6.5).contains(&a_s),
            "Wide binary S-type stability boundary should be ~5.5 AU, got {a_s:.2}"
        );
    }

    #[test]
    fn fallback_distances_are_not_orbital_axes() {
        let orbit = |r: f64, speed: f64| {
            compute_orbital_elements(DVec3::X * r, -DVec3::Z * (speed / r.sqrt()), 1., 0.)
        };
        assert!(orbit(1., 1.).resolved_axis());
        assert!(!orbit(1., 1.5).resolved_axis()); // Hyperbolic
        assert!(!orbit(1., 1.997_f64.sqrt()).resolved_axis()); // Near parabolic
        assert!(!orbit(600., 1.).resolved_axis());
        assert!(!orbit(0.006, 1.).resolved_axis());
    }

    #[test]
    fn right_handed_prograde_orbit_has_zero_inclination() {
        // Angle theta = 0.7 rad: pos = (r cos, 0, r sin), prograde vel = (+v sin, 0, -v cos) -> h = +Y!
        let r = 5.2_f64;
        let theta = 0.7_f64;
        let v_circ = (1.0 / r).sqrt();
        let pos = DVec3::new(r * theta.cos(), 0.0, r * theta.sin());
        let vel = DVec3::new(v_circ * theta.sin(), 0.0, -v_circ * theta.cos());
        let el = compute_orbital_elements(pos, vel, 1.0, 0.0);
        assert!(el.bound);
        assert!((el.semi_major_axis_au - r).abs() < 1e-9);
        assert!(el.eccentricity < 1e-9);
        assert!(
            el.inclination_deg < 1e-6,
            "prograde orbit must report ~0° inclination, got {}",
            el.inclination_deg
        );
    }

    #[test]
    fn continuous_mass_radius_has_no_45_me_cliff_and_matches_solar_planets() {
        let r_earth = planet_radius_earth(0.32, 0.68, 0.0005, 0.0, 255.0, 4500.0);
        let r_subnep = planet_radius_earth(1.5, 3.0, 0.3, 0.25, 450.0, 1000.0);
        let r_nep = planet_radius_earth(1.5, 4.5, 8.5, 2.5, 55.0, 4500.0);
        let r_jup = planet_radius_earth(3.0, 6.0, 6.0, 303.0, 110.0, 4500.0);
        assert!(
            (0.88..=1.15).contains(&r_earth),
            "Earth ~1 R_e, got {r_earth}"
        );
        assert!(
            (2.0..=3.8).contains(&r_subnep),
            "Sub-Neptune ~2.5 R_e, got {r_subnep}"
        );
        assert!(
            (3.2..=5.4).contains(&r_nep),
            "Neptune ~3.9 R_e, got {r_nep}"
        );
        assert!(
            (9.8..=13.0).contains(&r_jup),
            "Jupiter ~11 R_e, got {r_jup}"
        );

        // Verify continuity across 45 M_earth (no 2x step jump!)
        let r_44 = planet_radius_earth(4.0, 8.0, 10.0, 22.0, 120.0, 50.0);
        let r_46 = planet_radius_earth(4.0, 8.0, 10.0, 24.0, 120.0, 50.0);
        assert!(
            (r_46 - r_44).abs() / r_44 < 0.08,
            "mass-radius must be continuous across 45 M_e: r(44)={r_44}, r(46)={r_46}"
        );
    }

    #[test]
    fn visual_radius_grows_smoothly_without_popping_discontinuities() {
        let mut prev = visual_radius_au(0.001, 0.12);
        let mut m = 0.001_f64;
        while m <= 500.0 {
            let next_m = m * 1.08;
            let re = planet_radius_earth(
                0.31 * next_m,
                0.68 * next_m,
                0.01 * next_m,
                0.0,
                260.0,
                10.0,
            );
            let cur = visual_radius_au(next_m, re);
            let rel_jump = (cur - prev).abs() / prev.max(1e-6);
            assert!(
                rel_jump < 0.05,
                "visual_radius_au jumped {:.1}% from m={m:.4} ({prev:.4}) to m={next_m:.4} ({cur:.4})",
                rel_jump * 100.0
            );
            assert!(
                cur >= prev - 1e-9,
                "visual_radius_au must be non-decreasing"
            );
            prev = cur;
            m = next_m;
        }
    }
}
