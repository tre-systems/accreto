//! Single-star gravity with two forward drifts and a force-gradient kick.
//! See Rantala, Naab & Springel (2021), <https://arxiv.org/abs/2011.14984>.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Gradient {
    pos: DVec3,
    acc: DVec3,
    mass: f64,
    minor: bool,
    value: DVec3,
}

impl Simulation {
    // The force gradient includes the motion of a single bound host. For more
    // stars or an active flyby use the full multi-star Verlet equations.
    pub(super) fn forward_gravity(&self) -> bool {
        !self.verlet_control && self.stars.len() == 1 && !self.flyby_star.active
    }

    #[inline]
    pub(super) fn preview_motion(&self, b: &Body, dt: f64) -> (DVec3, DVec3) {
        if dt == 0. {
            return (b.pos, b.vel);
        }
        if !self.forward_gravity() {
            return (b.display_position(dt), b.vel + b.acc * dt);
        }
        // Reproduce the curved central orbit between physics updates. Hold
        // other accelerations fixed to avoid a second all-pairs solve per
        // display sample. This estimate never feeds the physical trajectory.
        let mu = self.host_mass_solar() + b.total_mass_solar();
        let field = |p: DVec3| {
            let r2 = p.length_squared() + self.stellar_softening2();
            p * (-mu / (r2 * r2.sqrt()))
        };
        let other = b.acc - field(b.pos);
        let v = b.vel + b.acc * (dt / 6.);
        let mid = b.pos + v * (dt * 0.5);
        let a = field(mid) + other;
        let corrected =
            a - mu * (dt * dt / 24.) * Self::field_derivative(mid, a, self.stellar_softening2());
        let outgoing = v + corrected * (dt * (2. / 3.));
        let end = mid + outgoing * (dt * 0.5);
        (end, outgoing + (field(end) + other) * (dt / 6.))
    }

    // Directional derivative of the softened field, applied to the
    // relative acceleration. The full gradient of |a|² has a factor of 2.
    #[inline]
    fn field_derivative(r: DVec3, a: DVec3, eps2: f64) -> DVec3 {
        let d2 = r.length_squared() + eps2;
        (a - r * (3. * r.dot(a) / d2)) / (d2 * d2.sqrt())
    }

    // Differentiate the same pairs and the same stellar reflex as the
    // acceleration solve. Relative accelerations cancel the frame term.
    fn force_gradient(&mut self) {
        let m = self.host_mass_solar();
        let bodies = &self.bodies;
        let n = bodies.len();
        let eps2 = self.pair_softening2();
        let star_eps2 = self.stellar_softening2();
        let grad = &mut self.gradient;
        grad.clear();
        let mut origin = DVec3::ZERO;
        for b in bodies {
            let g = Self::field_derivative(b.pos, b.acc, star_eps2);
            let mass = b.total_mass_solar();
            origin += mass * g;
            grad.push(Gradient {
                pos: b.pos,
                acc: b.acc,
                mass,
                minor: n > 24 && b.is_minor(),
                value: -m * g,
            });
        }
        for g in grad.iter_mut() {
            g.value -= origin;
        }
        // Use the sources from the midpoint solve. Preserve the order of
        // major and minor contributions to each gradient.
        for a in &self.gravity_sources {
            let i = a.index;
            let mut gi = grad[i].value;
            for (j, b) in grad.iter_mut().enumerate() {
                if j <= i && !b.minor {
                    continue;
                }
                let g = Self::field_derivative(b.pos - a.pos, b.acc - a.acc, eps2);
                gi += b.mass * g;
                b.value -= a.mass * g;
            }
            grad[i].value = gi;
        }
    }

    /// Forward fourth-order gravity (Chin 4A, Rantala et al. 2021).
    /// All drifts move forward. Gas is a separate second-order midpoint
    /// operation. Variable steps and disk updates are not symplectic.
    pub(super) fn forward_substep(&mut self, h: f64, dt_myr: f64) {
        let gas = self.gas_fraction > TORQUE_CUTOFF && dt_myr > 0.;
        self.drift_scratch.clear();
        for b in &mut self.bodies {
            b.vel += b.acc * (h / 6.);
            let delta = b.vel * (0.5 * h);
            b.pos += delta;
            self.drift_scratch.push(Some(Drift {
                delta,
                second: DVec3::ZERO,
                length: delta.length(),
            }));
        }
        self.compute_accelerations();
        self.force_gradient();
        let scale = h * h / 24.;
        for (b, g) in self.bodies.iter_mut().zip(&self.gradient) {
            b.vel += (b.acc + g.value * scale) * (h / 3.);
        }
        if gas {
            self.apply_emergent_disk_torques(h, dt_myr, true);
        }
        for ((b, g), drift) in self
            .bodies
            .iter_mut()
            .zip(&self.gradient)
            .zip(&mut self.drift_scratch)
        {
            b.vel += (b.acc + g.value * scale) * (h / 3.);
            let delta = b.vel * (0.5 * h);
            b.pos += delta;
            let d = drift.as_mut().unwrap();
            d.delta += delta;
            d.second = delta;
            d.length += delta.length();
        }
        self.compute_accelerations();
        for b in &mut self.bodies {
            b.vel += b.acc * (h / 6.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn force_gradient_matches_differentiated_gravity_including_host_reflex() {
        for n in [3, 25] {
            let mut sim = Simulation::new(SimConfig::default());
            sim.bodies.truncate(n);
            sim.bodies[1].gas_me = 300.;
            sim.bodies[n - 1].gas_me = 120.;
            sim.compute_accelerations();
            sim.force_gradient();
            // Differentiate along the acceleration of each body in the moving
            // host frame. This tests both branches of the minor-body partition.
            let delta = 1e-9;
            let displaced = |sign: f64| {
                let mut copy = sim.clone();
                for b in &mut copy.bodies {
                    b.pos += sign * delta * b.acc;
                }
                copy.compute_accelerations();
                copy.bodies
            };
            let plus = displaced(1.);
            let minus = displaced(-1.);
            for ((a, b), Gradient { value: g, .. }) in plus.iter().zip(&minus).zip(&sim.gradient) {
                let fd = (a.acc - b.acc) / (2. * delta);
                assert!(
                    fd.distance(*g) < 1e-5 * g.length().max(1.),
                    "{fd:?} vs {g:?}"
                );
            }
        }
    }

    #[test]
    fn late_gravity_tracks_a_kepler_orbit_for_a_thousand_periods() {
        let mut initial = Simulation::new(SimConfig::default());
        initial.bodies.truncate(1);
        initial.gas_fraction = 0.;
        initial.bodies[0].gas_me = 300.;
        let star = initial.host_mass_solar();
        let mu = star + initial.bodies[0].total_mass_solar();
        let a: f64 = 0.072;
        let period = (a.powi(3) / mu).sqrt();
        for e in [0.2, 0.6] {
            let run = |fine| {
                let mut sim = initial.clone();
                sim.config.fine_orbits = fine;
                let p0 = DVec3::X * (a * (1. - e));
                sim.bodies[0].pos = p0;
                sim.bodies[0].vel = -DVec3::Z * (mu * (1. + e) / p0.length()).sqrt();
                assert_eq!(sim.stellar_softening2(), 1e-8);
                sim.cutoff = Some(GasCutoff {
                    age_myr: 0.,
                    orbital_years: 0.,
                    impacts: 0,
                    ticks: 0,
                    bodies: 1,
                });
                let subdivisions = sim.orbital_subdivisions(star);
                if fine {
                    // The initial phase should not change a bound orbit's timestep.
                    sim.bodies[0].pos = -DVec3::X * (a * (1. + e));
                    sim.bodies[0].vel =
                        DVec3::Z * (mu * (1. - e) / sim.bodies[0].pos.length()).sqrt();
                    assert_eq!(sim.orbital_subdivisions(star), subdivisions);
                    sim.bodies[0].pos = p0;
                    sim.bodies[0].vel = -DVec3::Z * (mu * (1. + e) / p0.length()).sqrt();
                }
                // Round up to a whole number of uniform steps per orbit. This
                // isolates the base step and force law from encounters and growth.
                let n =
                    (period * subdivisions as f64 / (TICK_SEC * ORBIT_YR_PER_SEC)).ceil() as usize;
                let h = period * CODE_TIME_PER_YEAR / n as f64;
                sim.compute_accelerations();
                for _ in 0..1000 * n {
                    sim.forward_substep(h, 0.);
                }
                let b = &sim.bodies[0];
                let apsis = b.vel.cross(b.pos.cross(b.vel)) / mu - b.pos.normalize();
                let error = b.pos.distance(p0) / a;
                let angle = apsis.z.atan2(apsis.x).abs().to_degrees();
                println!("e={e} fine={fine} steps={n} offset/a={error:.6e} apsis_deg={angle:.6e}");
                (error, angle)
            };
            let normal = run(false);
            let fine = run(true);
            assert!(fine.0 < normal.0 && fine.1 < normal.1);
        }
    }

    #[test]
    fn eccentric_giant_phase_and_precession_converge_at_fourth_order() {
        // Nominal Kepler elements. Compare against the same softened potential
        // so that true precession in that potential isn't called a step error.
        let mut initial = Simulation::new(SimConfig::default());
        initial.bodies.truncate(1);
        initial.gas_fraction = 0.;
        let star = initial.host_mass_solar();
        let b = &mut initial.bodies[0];
        b.iron_me = 6.;
        b.silicate_me = 12.;
        b.water_me = 0.;
        b.gas_me = 300.;
        let mu = star + b.total_mass_solar();
        let a: f64 = 0.072;
        // Positive starts at pericentre, negative at apocentre, both at e = 0.2.
        for signed_e in [0.2, -0.2] {
            let mut initial = initial.clone();
            let b = &mut initial.bodies[0];
            let period = 2. * PI * (a.powi(3) / mu).sqrt();
            let p0 = DVec3::X * (a * (1. - signed_e));
            let v0 = -DVec3::Z * (mu * (1. + signed_e) / p0.length()).sqrt();
            b.pos = p0;
            b.vel = v0;
            initial.compute_accelerations();
            let apsis = |p: DVec3, v: DVec3| v.cross(p.cross(v)) / mu - p.normalize();
            const ORBITS: usize = 100;
            // Independent classical RK4 in relative coordinates, checked at two resolutions.
            let rk4 = |steps: usize| {
                let f = |p: DVec3| -mu * p / (p.length_squared() + 1e-8).powf(1.5);
                let h = period / steps as f64;
                let (mut p, mut v) = (p0, v0);
                for _ in 0..steps * ORBITS {
                    let a1 = f(p);
                    let v2 = v + a1 * (0.5 * h);
                    let a2 = f(p + v * (0.5 * h));
                    let v3 = v + a2 * (0.5 * h);
                    let a3 = f(p + v2 * (0.5 * h));
                    let v4 = v + a3 * h;
                    let a4 = f(p + v3 * h);
                    p += (v + 2. * (v2 + v3) + v4) * (h / 6.);
                    v += (a1 + 2. * (a2 + a3) + a4) * (h / 6.);
                }
                (p, apsis(p, v))
            };
            let angle = |u: DVec3, v: DVec3| u.cross(v).length().atan2(u.dot(v)).to_degrees();
            let (p_ref, e_ref) = rk4(4096);
            let (p_check, e_check) = rk4(2048);
            assert!(angle(p_ref, p_check) < 1e-6 && angle(e_ref, e_check) < 1e-6);
            let run = |steps: usize, forward: bool| {
                let mut sim = initial.clone();
                let h = period / steps as f64;
                for _ in 0..steps * ORBITS {
                    if forward {
                        sim.forward_substep(h, 0.);
                    } else {
                        sim.verlet_substep(h, 0.);
                    }
                }
                let b = &sim.bodies[0];
                let errors = [angle(p_ref, b.pos), angle(e_ref, apsis(b.pos, b.vel))];
                eprintln!("steps={steps} forward={forward} phase/apsis error (degrees) {errors:?}");
                errors
            };
            let control = run(64, false);
            let coarse = run(32, true);
            let fine = run(64, true);
            let adaptive = |forward: bool| {
                let mut sim = initial.clone();
                sim.verlet_control = !forward;
                sim.cutoff = Some(GasCutoff {
                    age_myr: 0.,
                    orbital_years: 0.,
                    impacts: 0,
                    bodies: 1,
                    ticks: 0,
                });
                sim.tick_parts = sim.orbital_subdivisions(star) * STEP_UNITS;
                sim.refresh_collision_radii();
                let mut elapsed = 0.;
                let mut steps = 0;
                let t = period * ORBITS as f64;
                while elapsed < t {
                    if sim.parts_left == 0 {
                        sim.parts_left = sim.tick_parts;
                    }
                    let units = sim.step_units();
                    let dt = sim.tick_sec * sim.orbit_rate * CODE_TIME_PER_YEAR * units as f64
                        / sim.tick_parts as f64;
                    // Finish the isolated test at exactly 100 periods using
                    // each method's own integration, without display prediction.
                    let dt = dt.min(t - elapsed);
                    sim.parts_left -= units;
                    if forward {
                        sim.forward_substep(dt, 0.);
                    } else {
                        sim.verlet_substep(dt, 0.);
                    }
                    assert!(!sim.resolve_collisions_and_escapes(dt));
                    elapsed += dt;
                    steps += 1;
                }
                let b = &sim.bodies[0];
                let errors = [angle(p_ref, b.pos), angle(e_ref, apsis(b.pos, b.vel))];
                eprintln!(
                    "adaptive signed_e={signed_e} steps={steps} forward={forward} phase/apsis errors {errors:?}"
                );
                errors
            };
            let old = adaptive(false);
            let actual = adaptive(true);
            for i in 0..2 {
                assert!(fine[i] < 0.5 && fine[i] < 0.01 * control[i]);
                assert!((14.0..18.).contains(&(coarse[i] / fine[i])));
                assert!(actual[i] < 1. && actual[i] < 0.02 * old[i]);
            }
        }
    }
}
