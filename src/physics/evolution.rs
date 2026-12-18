//! Sensitivity experiment for differentiated planets with thin atmospheres.
//! The gas accretion epoch is a mass-weighted clock, not an entropy solver.

use super::{Body, EARTH_MASS_IN_SOLAR, EARTH_RADIUS_IN_AU, planet_radius_earth};

pub(super) fn mix_epoch(a: f64, m: f64, b: f64, n: f64) -> f64 {
    if n > 0. {
        a + (b - a) * (n / (m + n))
    } else {
        a
    }
}

// Zeng, Sasselov & Jacobsen (2016). Blend to the bulk prescription outside
// the calibration domain so the collision cross section stays continuous.
fn rocky_radius(body: &Body) -> f64 {
    let solid = body.solid_mass_me().max(1e-7);
    let bulk = planet_radius_earth(body.iron_me, body.silicate_me, body.water_me, 0., 0., 0.);
    let cmf = body.iron_me / solid;
    let weight = ((solid - 0.7) / 0.3).clamp(0., 1.)
        * ((12. - solid) / 4.).clamp(0., 1.)
        * ((0.50 - cmf) / 0.10).clamp(0., 1.)
        * (1. - body.water_me / (0.1 * solid)).clamp(0., 1.);
    let rocky = (1.07 - 0.21 * cmf.min(0.4)) * libm::pow(solid.clamp(1., 8.), 1. / 3.7);
    bulk + weight * (rocky - bulk)
}

pub(super) fn radius(body: &Body, epoch: f64) -> f64 {
    if body.gas_me <= 0. {
        return rocky_radius(body);
    }
    let envelope = planet_radius_earth(
        body.iron_me,
        body.silicate_me,
        body.water_me,
        body.gas_me,
        body.eq_temp_k,
        (body.age_myr_cache - epoch).max(0.),
    );
    let thin = (1. - body.gas_me / (0.05 * body.total_mass_me())).clamp(0., 1.);
    if thin == 0. {
        return envelope;
    }
    let bulk = planet_radius_earth(body.iron_me, body.silicate_me, body.water_me, 0., 0., 0.);
    envelope + thin * (rocky_radius(body) - bulk)
}

/// Energy-limited escape with an orbit-averaged flux and a Roche correction.
/// Irradiated at R_p. A floor on the Roche factor bounds the prescription
/// near overflow where the energy-limited approximation breaks down.
pub(super) fn escape(body: &Body, star: f64, l_sat: f64, age: f64, saturation: f64, r: f64) -> f64 {
    // Earth masses per Myr for L_XUV/L_bol=0.001, efficiency 10%.
    const RATE: f64 = 0.1 * 0.001 * 3.828e26 * 6.371e6 * 6.371e6 * 6.371e6 * 3.15576e13
        / (4. * 6.67430e-11 * 5.97217e24 * 5.97217e24 * 1.495978707e11 * 1.495978707e11);
    let mass = body.total_mass_me().max(1e-7);
    let (a, e) = if body.resolved_orbit && body.eccentricity < 1. {
        (body.semi_major_axis_au.max(1e-5), body.eccentricity)
    } else {
        (r.max(1e-5), 0.)
    };
    let xuv = l_sat * libm::pow((age / saturation).max(1.), -1.23);
    let radius = body.physical_radius_earth();
    let hill = a * libm::cbrt(mass * EARTH_MASS_IN_SOLAR / (3. * star));
    let x = (radius * EARTH_RADIUS_IN_AU / hill).min(0.5);
    let roche = 1. - 1.5 * x + 0.5 * x.powi(3);
    RATE * xuv * radius.powi(3) / (a * a * (1. - e * e).sqrt() * mass * roche)
}

// Kegerreis et al. (2020), Eq. 1 and Appendix B. Use the solid radii
// and cap the cap height at a diameter for unequal bodies.
pub(super) fn retention(target: &Body, impactor: &Body, speed: f64, b: f64, fallback: f64) -> f64 {
    let mt = target.solid_mass_me();
    let mi = impactor.solid_mass_me();
    if target.envelope_epoch.is_none()
        || target.gas_me == 0.
        || !(0.1..=3.2).contains(&mt)
        || mi < 0.01
        || mi / mt < 0.03
        || target.gas_me > 0.02 * mt
        || impactor.gas_me > 0.02 * mi
        || target.water_me > 0.1 * mt
        || impactor.water_me > 0.1 * mi
    {
        return fallback;
    }
    let rt = rocky_radius(target);
    let ri = rocky_radius(impactor);
    let d = (rt + ri) * (1. - b.clamp(0., 1.));
    let cap = |r: f64| {
        let h = (d / r).min(2.);
        h * h * (3. - h) * 0.25
    };
    let fraction = (mt * cap(rt) + mi * cap(ri)) / (mt + mi);
    let density_ratio = mi / mt * (rt / ri).powi(3);
    let escape2 = 2. * (mt + mi) * EARTH_MASS_IN_SOLAR / ((rt + ri) * EARTH_RADIUS_IN_AU);
    let scale = speed.powi(2) / escape2 * (mi / (mt + mi) * density_ratio).sqrt() * fraction;
    (1. - 0.64 * libm::pow(scale, 0.65)).max(0.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        physics::Simulation,
        scenarios::{FormationModel, SimConfig},
    };

    fn earth() -> Body {
        let sim = Simulation::new(SimConfig {
            profile: FormationModel::Evolution,
            ..Default::default()
        });
        let mut b = sim.bodies[0].clone();
        b.iron_me = 0.33;
        b.silicate_me = 0.67;
        b.water_me = 0.;
        b.gas_me = 0.;
        b.semi_major_axis_au = 1.;
        b.eccentricity = 0.;
        b.resolved_orbit = true;
        b
    }

    #[test]
    fn core_contraction_and_mixing_are_bounded() {
        let mut b = earth();
        assert!((b.physical_radius_earth() - 1.0007).abs() < 1e-12);
        assert_eq!(mix_epoch(8., 2., 5., 1.), 7.);
        assert_eq!(mix_epoch(8., 0., 5., 0.), 8.);
        b.gas_me = 300.;
        b.age_myr_cache = 40.;
        assert!(radius(&b, 30.) > radius(&b, 0.));
    }

    #[test]
    fn escape_scales_with_orbit_and_activity() {
        let mut b = earth();
        b.gas_me = 0.001;
        let rate = |b: &Body, t| escape(b, 1., 1., t, 80., 1.);
        let one = rate(&b, 10.);
        assert!((1e-6..1e-4).contains(&one));
        assert_eq!(rate(&b, 30.), one);
        assert!(rate(&b, 160.) < 0.5 * one);
        b.semi_major_axis_au = 0.5;
        assert!(rate(&b, 10.) > 4. * one);
        b.eccentricity = 0.6;
        assert!((rate(&b, 10.) / one - 5.).abs() < 0.1);
    }

    #[test]
    fn thin_air_loss_depends_on_geometry_and_reverts_for_giants() {
        let mut b = earth();
        b.gas_me = 0.001;
        let keep = |body: &Body, v, b| retention(body, body, v, b, 0.8);
        assert!(keep(&b, 0.4, 0.) < keep(&b, 0.4, 0.8));
        assert!(keep(&b, 0.4, 0.5) < keep(&b, 0.2, 0.5));
        assert_eq!(keep(&b, 0.4, 1.), 1.);
        assert_eq!(keep(&b, 2., 0.), 0.);
        b.gas_me = 20.;
        assert_eq!(keep(&b, 1., 0.), 0.8);
    }
}
