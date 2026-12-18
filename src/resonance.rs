//! Finite-window diagnostics for first-order eccentricity resonances.
//! The compact-orbit migration brake never reads this module.

use crate::physics::Body;
use glam::DVec3;
use serde::Serialize;
use std::{
    collections::VecDeque,
    f64::consts::{PI, TAU},
};

#[derive(Default, Clone, bitcode::Encode, bitcode::Decode)]
pub(crate) struct Resonances {
    order: Vec<usize>,
    pairs: Vec<Pair>,
}

#[derive(Clone, bitcode::Encode, bitcode::Decode)]
struct Pair {
    ids: [u32; 2],
    indices: [usize; 2],
    impacts: [u32; 2],
    j: u8,
    ratio: f64,
    outer_period: f64,
    elapsed: f64,
    window: VecDeque<(f64, [f64; 2])>,
}

#[derive(Debug, Serialize)]
pub struct Resonance {
    pub inner: u32,
    pub outer: u32,
    pub j: u8,
    pub ratio: f64,
    pub orbits: f64,
    pub spans_deg: Option<[f64; 2]>,
    pub librating: [bool; 2],
}

// Rotate each osculating ellipse back to the reference plane about its node.
// In this engine +Y is prograde, so longitude increases from +X towards -Z.
fn longitudes(b: &Body, host: f64) -> Option<(f64, f64)> {
    let mu = host + b.total_mass_solar();
    let r = b.pos.length();
    let h = b.pos.cross(b.vel);
    let n = h.try_normalize()?;
    let e = b.vel.cross(h) / mu - b.pos / r;
    if n.y < libm::cos(10_f64.to_radians()) || !(0.001..0.4).contains(&e.length()) {
        return None;
    }
    let flat = e - (n + DVec3::Y) * (e.y / (1. + n.y));
    let peri = libm::atan2(-flat.z, flat.x);
    let a = 1. / (2. / r - b.vel.length_squared() / mu);
    let e_sin = b.pos.dot(b.vel) / (mu * a).sqrt();
    let anomaly = libm::atan2(e_sin, 1. - r / a);
    Some((peri + anomaly - e_sin, peri))
}

impl Pair {
    fn sample(&mut self, angles: [f64; 2], orbits: f64) {
        let mut unwrapped = angles;
        if let Some((_, last)) = self.window.back() {
            for k in 0..2 {
                let delta = (angles[k] - last[k] + PI).rem_euclid(TAU) - PI;
                unwrapped[k] = last[k] + delta;
            }
        }
        self.window.push_back((orbits, unwrapped));
        while self.window.front().is_some_and(|(t, _)| orbits - t > 96.) {
            self.window.pop_front();
        }
    }

    fn report(&self) -> Resonance {
        let orbits = self
            .window
            .back()
            .zip(self.window.front())
            .map_or(0., |(b, a)| b.0 - a.0);
        let mut result = Resonance {
            inner: self.ids[0],
            outer: self.ids[1],
            j: self.j,
            ratio: self.ratio,
            orbits,
            spans_deg: None,
            librating: [false; 2],
        };
        if orbits < 48. {
            return result;
        }
        let mut spans = [0.; 2];
        for (k, span) in spans.iter_mut().enumerate() {
            let values = self.window.iter().map(|(_, a)| a[k]);
            let lo = values.clone().fold(f64::INFINITY, f64::min);
            let hi = values.clone().fold(f64::NEG_INFINITY, f64::max);
            *span = (hi - lo).to_degrees();
            // Require repeated excursions through both outer quartiles. A slow
            // drift, a fixed angle or a full circulation is insufficient.
            let mut side = 0;
            let mut crossings = 0;
            for angle in values {
                let next = if angle < lo + (hi - lo) * 0.25 {
                    -1
                } else if angle > hi - (hi - lo) * 0.25 {
                    1
                } else {
                    continue;
                };
                if side != 0 && next != side {
                    crossings += 1;
                }
                side = next;
            }
            result.librating[k] = (10.0..300.0).contains(span) && crossings >= 4;
        }
        result.spans_deg = Some(spans);
        result
    }
}

impl Resonances {
    pub fn refresh(&mut self, bodies: &[Body], host: f64) {
        self.order.clear();
        self.order.extend(
            bodies
                .iter()
                .enumerate()
                .filter_map(|(i, b)| b.is_counted_planet().then_some(i)),
        );
        self.order.sort_unstable_by(|&i, &j| {
            bodies[i]
                .semi_major_axis_au
                .total_cmp(&bodies[j].semi_major_axis_au)
        });
        for pair in &mut self.pairs {
            pair.outer_period = 0.;
        }
        for w in self.order.windows(2) {
            let [a, b] = [&bodies[w[0]], &bodies[w[1]]];
            let period = |body: &Body| {
                (body.semi_major_axis_au.powi(3) / (host + body.total_mass_solar())).sqrt()
            };
            let outer_period = period(b);
            let ratio = outer_period / period(a);
            let Some(j) =
                (2u8..=4).find(|&j| (ratio / (j as f64 / (j - 1) as f64) - 1.).abs() <= 0.035)
            else {
                continue;
            };
            let ids = [a.id, b.id];
            let indices = [w[0], w[1]];
            let impacts = [a.impact_count, b.impact_count];
            if let Some(pair) = self
                .pairs
                .iter_mut()
                .find(|p| p.ids == ids && p.j == j && p.impacts == impacts)
            {
                pair.indices = indices;
                pair.outer_period = outer_period;
                pair.ratio = ratio;
            } else {
                self.pairs.push(Pair {
                    ids,
                    indices,
                    impacts,
                    j,
                    ratio,
                    outer_period,
                    elapsed: 0.,
                    window: VecDeque::new(),
                });
            }
        }
        self.pairs.retain(|p| p.outer_period > 0.);
    }

    pub fn advance(&mut self, bodies: &[Body], host: f64, dt_years: f64) {
        for pair in &mut self.pairs {
            let dt = dt_years / pair.outer_period;
            pair.elapsed += dt;
            if dt > 0.125 {
                pair.window.clear();
                continue;
            }
            if pair
                .window
                .back()
                .is_some_and(|(t, _)| pair.elapsed - t < 0.125)
            {
                continue;
            }
            let [i, k] = pair.indices;
            let (Some((li, pi)), Some((lo, po))) =
                (longitudes(&bodies[i], host), longitudes(&bodies[k], host))
            else {
                pair.window.clear();
                continue;
            };
            let j = pair.j as f64;
            let phase = j * lo - (j - 1.) * li;
            pair.sample([phase - pi, phase - po], pair.elapsed);
        }
    }

    pub fn reports(&self, id: u32) -> Vec<Resonance> {
        self.pairs
            .iter()
            .filter(|pair| pair.ids.contains(&id))
            .map(Pair::report)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{physics::Simulation, scenarios::SimConfig};

    #[test]
    fn unwrapping_distinguishes_libration_from_drift_and_circulation() {
        let mut pair = Pair {
            ids: [1, 2],
            indices: [0, 1],
            impacts: [0, 0],
            j: 3,
            ratio: 1.5,
            outer_period: 1.,
            elapsed: 0.,
            window: VecDeque::new(),
        };
        for i in 0..801 {
            let t = i as f64 / 8.;
            pair.sample(
                [
                    (PI + (t * 0.4).sin()).rem_euclid(TAU),
                    (0.15 * t).rem_euclid(TAU),
                ],
                t,
            );
            if i == 320 {
                assert!(pair.report().spans_deg.is_none());
            }
        }
        assert_eq!(pair.report().librating, [true, false]);
        assert!(pair.window.len() <= 769);
        pair.window.clear();
        for i in 0..500 {
            pair.sample([0., i as f64 * 0.005], i as f64 / 8.);
        }
        assert_eq!(pair.report().librating, [false, false]);
    }

    #[test]
    fn adjacent_pair_resets_on_collision_and_leaving_ratio_band() {
        let mut sim = Simulation::new(SimConfig::default());
        sim.bodies.truncate(2);
        for (b, period) in sim.bodies.iter_mut().zip([1.0_f64, 1.5]) {
            b.iron_me = 1.;
            b.semi_major_axis_au = period.powf(2. / 3.);
        }
        let mut detector = Resonances::default();
        detector.refresh(&sim.bodies, 1.);
        assert_eq!(detector.pairs[0].j, 3);
        detector.pairs[0].sample([0., 0.], 1.);
        sim.bodies[1].impact_count += 1;
        detector.refresh(&sim.bodies, 1.);
        assert!(detector.pairs[0].window.is_empty());
        sim.bodies[1].semi_major_axis_au *= 2.;
        detector.refresh(&sim.bodies, 1.);
        assert!(detector.pairs.is_empty());
    }

    #[test]
    fn prograde_ellipse_has_correct_mean_longitude_and_rejects_circular_limit() {
        let mut b = Simulation::new(SimConfig::default()).bodies.remove(0);
        let mu = 1. + b.total_mass_solar();
        // At eccentric anomaly pi/2, a=1, e=0.2, longitude of periapsis zero.
        b.pos = DVec3::new(-0.2, 0., -0.96_f64.sqrt());
        b.vel = DVec3::new(-mu.sqrt(), 0., 0.);
        let (longitude, peri) = longitudes(&b, 1.).unwrap();
        assert!(peri.abs() < 1e-10 && (longitude - PI / 2. + 0.2).abs() < 1e-10);
        b.pos = -DVec3::Z;
        assert!(longitudes(&b, 1.).is_none());
    }
}
