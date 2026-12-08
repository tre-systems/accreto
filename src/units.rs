//! Physical constants, stellar scaling laws, blackbody emission, and Keplerian orbital math.
//!
//! Dynamical units:
//! - Length: 1 AU
//! - Mass:   1 Solar mass (M_sun)
//! - Time:   1 yr / (2 * pi), so G = 1 and a circular orbit at 1 AU around 1 M_sun has v = 1 and P = 2*pi.

use glam::DVec3;
use std::f64::consts::PI;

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

/// Water ice condensation temperature in a protoplanetary disk midplane (Kelvin).
pub const SNOW_LINE_TEMP_K: f64 = 170.0;

/// Silicate refractory sublimation temperature (Kelvin).
pub const SUBLIMATION_TEMP_K: f64 = 1500.0;

/// Main-sequence stellar luminosity in L_sun from mass in M_sun.
pub fn main_sequence_luminosity(star_mass_solar: f64) -> f64 {
    let m = star_mass_solar.clamp(0.08, 5.0);
    if m < 0.43 {
        0.23 * m.powf(2.3)
    } else if m < 2.0 {
        m.powf(4.0)
    } else {
        1.4 * m.powf(3.5)
    }
}

/// Effective luminosity including early pre-main-sequence Hayashi contraction & accretion luminosity.
pub fn effective_luminosity(star_mass_solar: f64, age_myr: f64, gas_fraction: f64) -> f64 {
    let l_ms = main_sequence_luminosity(star_mass_solar);
    let hayashi_boost = 1.0 + 1.55 * (-age_myr / 1.8).exp() + 0.55 * gas_fraction;
    l_ms * hayashi_boost
}

/// Main-sequence effective photosphere temperature (K) from stellar mass (M_sun).
pub fn star_effective_temp_k(star_mass_solar: f64, age_myr: f64) -> f64 {
    let m = star_mass_solar.clamp(0.1, 3.0);
    let t_ms = 5778.0 * m.powf(0.505);
    // Young protostars on the Hayashi track are cooler and redder (~0.74x) before settling onto ZAMS.
    let hayashi_cool = 1.0 - 0.24 * (-age_myr / 1.5).exp();
    (t_ms * hayashi_cool).clamp(2600.0, 11000.0)
}

/// Disk midplane temperature T(r, t) in Kelvin combining stellar irradiation and viscous accretion heating.
pub fn disk_temperature_k(
    r_au: f64,
    star_mass_solar: f64,
    age_myr: f64,
    gas_fraction: f64,
    disk_mass_scale: f64,
) -> f64 {
    let r = r_au.max(0.06);
    let l_eff = effective_luminosity(star_mass_solar, age_myr, gas_fraction);
    let t_irr = 278.0 * l_eff.powf(0.25) * r.powf(-0.5);
    let t_visc = if gas_fraction > 1e-4 {
        175.0 * (gas_fraction * disk_mass_scale.max(0.1)).powf(0.38) * r.powf(-0.75)
    } else {
        0.0
    };
    let t4 = t_irr.powi(4) + t_visc.powi(4) + 18.0_f64.powi(4);
    t4.powf(0.25)
}

/// Solve for the water frost / snow line radius (AU) where T(r) == 170 K via bisection.
pub fn snow_line_au(
    star_mass_solar: f64,
    age_myr: f64,
    gas_fraction: f64,
    disk_mass_scale: f64,
) -> f64 {
    let mut lo = 0.08_f64;
    let mut hi = 25.0_f64;
    for _ in 0..32 {
        let mid = 0.5 * (lo + hi);
        let t = disk_temperature_k(mid, star_mass_solar, age_myr, gas_fraction, disk_mass_scale);
        if t > SNOW_LINE_TEMP_K {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Conservative/optimistic liquid-water Habitable Zone (inner, outer) in AU (Kopparapu et al. scaling).
pub fn habitable_zone_au(star_mass_solar: f64) -> (f64, f64) {
    let l_sqrt = main_sequence_luminosity(star_mass_solar).sqrt();
    (0.95 * l_sqrt, 1.67 * l_sqrt)
}

/// Disk pressure scale height aspect ratio H/r = c_s / v_K.
pub fn disk_aspect_ratio(
    r_au: f64,
    star_mass_solar: f64,
    age_myr: f64,
    gas_fraction: f64,
    disk_mass_scale: f64,
) -> f64 {
    let r = r_au.max(0.08);
    let t = disk_temperature_k(r, star_mass_solar, age_myr, gas_fraction, disk_mass_scale);
    // At 1 AU around 1 M_sun with T = 280 K, c_s / v_K ~= 0.033 (mu = 2.34).
    let h_over_r = 0.033 * (t / 280.0).sqrt() * (r / star_mass_solar.max(0.1)).sqrt();
    h_over_r.clamp(0.018, 0.14)
}

/// Physical planet radius in Earth radii from differentiated mass components (in Earth masses).
pub fn planet_radius_earth(iron_me: f64, silicate_me: f64, water_me: f64, gas_me: f64) -> f64 {
    let solid = (iron_me + silicate_me + water_me).max(1e-7);
    let total = solid + gas_me.max(0.0);

    // Weighted harmonic mean density in g/cm^3 (Earth mean = 5.51 g/cm^3).
    let inv_rho = (iron_me / 8.0 + silicate_me / 3.45 + water_me / 1.25) / solid;
    let base_rho = (1.0 / inv_rho.max(0.05)).clamp(1.2, 8.2);
    // Gravitational self-compression (Seager et al. / Zeng et al. solid planet scaling).
    let compressed_rho = base_rho * (1.0 + 0.34 * solid.powf(0.35));
    let r_core = (solid / (compressed_rho / 5.51)).cbrt();

    if gas_me <= 1e-4 {
        return r_core;
    }

    let gas_frac = (gas_me / total).clamp(0.0, 1.0);
    if total >= 45.0 && gas_frac > 0.35 {
        // Gas giant regime: electron degeneracy plateaus radius around 10.5 - 12.0 R_earth.
        let jup_scale = (total / EARTH_MASSES_PER_JUPITER).clamp(0.15, 6.0);
        let r_giant = 11.2 * jup_scale.powf(0.06);
        r_core.max(r_giant)
    } else {
        // Sub-Neptune / Ice Giant H2-He envelope inflation (~3.8-4.5 R_earth at 15-20 M_earth).
        let env_boost =
            1.0 + 1.15 * gas_frac.powf(0.55) * (total / 15.0).clamp(0.25, 2.5).powf(0.18);
        (r_core * env_boost).min(11.8)
    }
}

/// Visual display radius in AU (logarithmically compressed so bodies from 0.01 M_earth to 350 M_earth
/// are all legible and proportionate in 3D space without overlapping nearby orbits).
pub fn visual_radius_au(total_me: f64, r_earth: f64) -> f64 {
    let m = total_me.max(1e-4);
    let r_log = (1.0 + r_earth.max(0.08)).ln();
    let base = 0.032 + 0.068 * r_log + 0.022 * (1.0 + m).ln().powf(0.72);
    base.clamp(0.030, 0.36)
}

/// Hill sphere radius in AU for a body of mass `mass_me` orbiting at `r_au` around `star_mass_solar`.
pub fn hill_radius_au(r_au: f64, mass_me: f64, star_mass_solar: f64) -> f64 {
    let mu = (mass_me * EARTH_MASS_IN_SOLAR) / (3.0 * star_mass_solar.max(0.05));
    r_au * mu.max(1e-15).cbrt()
}

/// Keplerian orbital elements computed from instantaneous 3D state vector (pos in AU, vel in AU/code_time).
#[derive(Debug, Clone, Copy)]
pub struct OrbitalElements {
    pub semi_major_axis_au: f64,
    pub eccentricity: f64,
    pub inclination_deg: f64,
    pub periapsis_rad: f64,
    pub specific_energy: f64,
    pub bound: bool,
}

pub fn compute_orbital_elements(pos: DVec3, vel: DVec3, star_mass_solar: f64) -> OrbitalElements {
    let mu = star_mass_solar.max(0.05);
    let r = pos.length().max(1e-6);
    let v2 = vel.length_squared();
    let energy = 0.5 * v2 - mu / r;
    let h = pos.cross(vel);
    let h_mag = h.length();

    // Eccentricity vector e = (v x h)/mu - r_hat
    let e_vec = vel.cross(h) / mu - pos / r;
    let ecc = e_vec.length();

    // Orbital plane is XZ (Y is vertical axis).
    let cos_inc = if h_mag > 1e-12 {
        (h.y / h_mag).clamp(-1.0, 1.0)
    } else {
        1.0
    };
    let inc_deg = cos_inc.acos().to_degrees();
    let periapsis_rad = e_vec.z.atan2(e_vec.x);

    let bound = energy < -1e-9 && ecc < 0.995;
    let semi_major_axis_au = if bound {
        (-mu / (2.0 * energy)).clamp(0.05, 500.0)
    } else {
        r
    };

    OrbitalElements {
        semi_major_axis_au,
        eccentricity: ecc.min(9.99),
        inclination_deg: inc_deg,
        periapsis_rad,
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
    // Approximate sRGB -> linear so HDR shaders receive physically linear color.
    [r.powf(2.2), g.powf(2.2), b.powf(2.2)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_snow_line_and_habitable_zone_are_realistic() {
        // Early hot disk has snow line farther out (~3.5-4.5 AU); cooled disk approaches ~2.7 AU.
        let r_early = snow_line_au(1.0, 0.1, 1.0, 1.0);
        let r_late = snow_line_au(1.0, 10.0, 0.0, 1.0);
        assert!(
            r_early > r_late,
            "snow line should move inward as disk cools: {r_early} vs {r_late}"
        );
        assert!(
            (2.4..=3.1).contains(&r_late),
            "cooled solar snow line should be ~2.7 AU, got {r_late}"
        );

        let (hz_in, hz_out) = habitable_zone_au(1.0);
        assert!(
            hz_in < 1.0 && hz_out > 1.0,
            "Earth (1 AU) must lie inside 1 M_sun habitable zone"
        );
    }

    #[test]
    fn circular_orbit_elements_are_exact() {
        let pos = DVec3::new(5.2, 0.0, 0.0);
        let v_circ = (1.0_f64 / 5.2).sqrt();
        // Counterclockwise in XZ (+X -> -Z gives +Y angular momentum)
        let vel = DVec3::new(0.0, 0.0, -v_circ);
        let el = compute_orbital_elements(pos, vel, 1.0);
        assert!(el.bound);
        assert!((el.semi_major_axis_au - 5.2).abs() < 1e-9);
        assert!(el.eccentricity < 1e-9);
        assert!(el.inclination_deg < 1e-6);
    }

    #[test]
    fn mass_radius_distinguishes_earth_neptune_jupiter() {
        let r_earth = planet_radius_earth(0.32, 0.68, 0.0005, 0.0);
        let r_ice = planet_radius_earth(1.5, 4.5, 8.5, 2.5);
        let r_jup = planet_radius_earth(3.0, 6.0, 6.0, 303.0);
        assert!(
            (0.85..=1.18).contains(&r_earth),
            "Earth radius ~1 R_e, got {r_earth}"
        );
        assert!(
            (3.0..=6.5).contains(&r_ice),
            "Ice giant radius ~3.5-5 R_e, got {r_ice}"
        );
        assert!(
            (10.0..=13.0).contains(&r_jup),
            "Jupiter radius ~11 R_e, got {r_jup}"
        );
    }
}
