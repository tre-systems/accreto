//! Controlled changes to one assumption at a time, confined to native diagnostics.
use super::*;

impl Simulation {
    /// Finish the current disk tick and stop on the first tick without
    /// gas torques. A clone at this boundary includes the complete history.
    pub fn run_to_cutoff(&mut self) {
        while self.cutoff.is_none() {
            assert!(self.age_myr < 100.);
            let end = self.age_myr + self.tick_sec * MYR_PER_SEC;
            while self.age_myr < end - 1e-8 {
                self.step_until(0.05, 1., end - 1e-8);
            }
            assert_eq!(self.parts_left, 0);
        }
    }

    /// Refine only the continuation, with no change to disk cadence or age.
    pub fn refined_continuation(&self) -> Self {
        assert_eq!(self.post_gas_years(), Some(0.));
        assert_eq!(self.parts_left, 0);
        let mut fine = self.clone();
        fine.orbital_factor *= 2.;
        fine.step_limit2 *= 0.25;
        fine
    }

    /// Physical-contact Verlet comparison, independent of the older migration controls.
    pub fn use_verlet_control(&mut self) {
        self.verlet_control = true;
    }

    /// Isolate collision cross-sections without changing the integration scheme.
    pub fn use_enlarged_radii(&mut self) {
        self.physical_contact = false;
        self.refresh_collision_radii();
    }

    /// Continue at the formation clock ratio after disk torques switch off.
    pub fn use_short_clock(&mut self) {
        self.post_gas_factor = 1.;
    }

    /// Keep the published migration controls reproducible. These use the
    /// fixed clock ratio, softened pairs, synthetic stirring and enlarged radii.
    pub fn use_migration_reference(&mut self) {
        self.use_verlet_control();
        self.reference_dynamics = true;
        self.physical_contact = false;
        self.post_gas_factor = 1.;
        self.refresh_collision_radii();
        self.compute_accelerations();
        self.monitor = Monitor::default();
        self.sample_budget();
    }

    /// Native comparison only. Also relax the azimuthal speed towards a test
    /// particle's circular speed in the cavity, introducing an additional torque.
    pub fn enable_tangential_control(&mut self) {
        self.tangential_control = true;
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Trial {
    Reference,
    QuarterMigration,
    PhysicalContact,
    HalfDamping,
    WiderTrap,
    TwiceOrbitalTime,
    HalfStep,
}

impl Trial {
    pub fn start(self, mut cfg: SimConfig) -> Simulation {
        if matches!(self, Self::QuarterMigration) {
            cfg.migration_strength *= 0.25;
        }
        let mut sim = Simulation::with_refinement(cfg, u8::from(matches!(self, Self::HalfStep)));
        sim.use_migration_reference();
        match self {
            Self::PhysicalContact => {
                sim.physical_contact = true;
                sim.refresh_collision_radii();
            }
            Self::HalfDamping => sim.damping_scale = 0.5,
            Self::WiderTrap => sim.trap_scale = 1.25,
            Self::TwiceOrbitalTime => {
                sim.orbit_rate *= 2.;
                sim.orbital_factor *= 2.;
            }
            _ => {}
        }
        sim
    }
}

/// Fogg & Nelson (2007), arXiv:0707.2674, Tables 1–3, Scenario I with Type I.
/// This is a forced sweep through a synthetic aged disk, not a replication.
pub const INITIAL_ME: f64 = 24.81;
const GIANT_ME: f64 = 0.5 * EARTH_MASSES_PER_JUPITER;
const END_AU: f64 = 0.1;
const SWEEP_MYR: f64 = 0.114;
const PROTOPLANETS: usize = 51;

#[derive(Debug, Default, Serialize)]
pub struct Fate {
    pub interior: f64,
    pub exterior: f64,
    pub giant: f64,
    pub star: f64,
    pub ejected: f64,
    pub unresolved: f64,
    pub debris: f64,
}

impl Fate {
    pub fn residual(&self) -> f64 {
        INITIAL_ME
            - (self.interior
                + self.exterior
                + self.giant
                + self.star
                + self.ejected
                + self.unresolved
                + self.debris)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub seed: u64,
    pub giants: usize,
    pub planetesimals: usize,
    pub orbital_years: f64,
    pub steps_per_orbit: usize,
    pub physical_contact: bool,
}

// Integrate n(a) for a linear sweep. Both paths use the same leading-giant
// endpoint. The outer companion is a controlled perturbation, not in the paper.
fn path(fraction: f64, years: f64, index: usize) -> DVec3 {
    let start = if index == 0 { 5. } else { 8. };
    let end = start * (END_AU / 5.);
    let r = start * (1. - fraction) + end * fraction;
    let angle = PI * index as f64
        + 2. * CODE_TIME_PER_YEAR
            * years
            * (1. + GIANT_ME * EARTH_MASS_IN_SOLAR).sqrt()
            * (1. / r.sqrt() - 1. / start.sqrt())
            / (start - end);
    let (sin, cos) = libm::sincos(angle);
    DVec3::new(r * cos, 0., -r * sin)
}

impl Sweep {
    fn setup(self) -> Simulation {
        assert!(
            (1..=2).contains(&self.giants) && self.planetesimals > 0 && self.steps_per_orbit >= 36
        );
        assert!(self.orbital_years.is_finite() && self.orbital_years > 0.);
        let mut sim = Simulation::new(SimConfig {
            seed: self.seed,
            star_mass_solar: 1.,
            disk_mass_mmsn: 3.,
            alpha_visc: 0.002,
            migration_strength: 1.,
            ..SimConfig::default()
        });
        sim.use_migration_reference();
        sim.disk.prepare_sweep();
        sim.physical_contact = self.physical_contact;
        let mut rng = StdRng::seed_from_u64(self.seed);
        let template = sim.bodies[0].clone();
        sim.bodies.clear();
        sim.monitor = Monitor::default();
        // Match Table 2's mass fraction and largest embryo. Sample the original
        // two-zone surface density, since the aged state vectors are unavailable.
        for i in 0..PROTOPLANETS + self.planetesimals {
            let mut b = template.clone();
            b.id = i as u32 + 1;
            let mass = match i {
                0 => 0.55,
                1..PROTOPLANETS => (0.20 * INITIAL_ME - 0.55) / (PROTOPLANETS - 1) as f64,
                _ => 0.80 * INITIAL_ME / self.planetesimals as f64,
            };
            let u = rng.random::<f64>();
            let split = 9.99 / 24.81;
            let (lo, hi, f): (f64, f64, f64) = if u < split {
                (0.4, 2.7, u / split)
            } else {
                (2.7, 4., (u - split) / (1. - split))
            };
            let r = (lo.sqrt() + f * (hi.sqrt() - lo.sqrt())).powi(2);
            let (sin, cos) = libm::sincos(rng.random::<f64>() * 2. * PI);
            let (tilt, flat) = libm::sincos((rng.random::<f64>() - 0.5) * 0.02);
            b.pos = r * DVec3::new(cos, 0., -sin);
            b.vel = ((1. + mass * EARTH_MASS_IN_SOLAR) / r).sqrt()
                * DVec3::new(-sin * flat, tilt, -cos * flat);
            b.iron_me = 0.3 * mass;
            b.silicate_me = 0.7 * mass;
            b.gas_me = 0.;
            b.water_me = 0.;
            b.ice_me = 0.;
            b.vapor_me = 0.;
            b.history = History::default();
            b.eccentricity = 0.;
            b.birth_a_au = r;
            b.semi_major_axis_au = r;
            b.eq_temp_k = sim.disk.sample_temp(r);
            sim.bodies.push(b);
        }
        // Append after the solids so both experiments start with identical orbits.
        for k in 0..self.giants {
            let mut b = sim.bodies[0].clone();
            b.id = sim.bodies.len() as u32 + 1;
            b.iron_me = 0.;
            b.silicate_me = 0.;
            b.gas_me = GIANT_ME;
            b.pos = path(0., self.orbital_years, k);
            b.semi_major_axis_au = b.pos.length();
            b.eq_temp_k = sim.disk.sample_temp(b.semi_major_axis_au);
            sim.bodies.push(b);
        }
        sim.compute_accelerations();
        sim.refresh_collision_radii();
        sim
    }

    pub fn measure(self, tangential_control: bool) -> Fate {
        let mut sim = self.setup();
        sim.tangential_control = tangential_control;
        let first = PROTOPLANETS + self.planetesimals;
        let duration = self.orbital_years * CODE_TIME_PER_YEAR;
        let mut elapsed = 0.;
        let mut refresh = 0.;
        while elapsed < duration {
            let mut fastest = 1.0_f64;
            for b in &sim.bodies[..first] {
                if !b.alive {
                    continue;
                }
                fastest = fastest.min(b.pos.length_squared() * b.pos.length());
                for g in &sim.bodies[first..] {
                    let d2 = b.pos.distance_squared(g.pos);
                    if d2 < 0.04 {
                        fastest = fastest.min(d2 * d2.sqrt() / g.total_mass_solar());
                    }
                }
            }
            let radius = sim.bodies[first].pos.length();
            let dt = (CODE_TIME_PER_YEAR / self.steps_per_orbit as f64
                * fastest.min(radius.powi(3)).sqrt())
            .min(duration - elapsed);
            assert!(elapsed + dt > elapsed);
            let t = ((elapsed + dt) / duration).min(1.);
            if elapsed >= refresh {
                for b in sim.bodies.iter_mut().filter(|b| b.alive) {
                    let el = compute_orbital_elements(b.pos, b.vel, 1., b.total_mass_solar());
                    b.eccentricity = el.eccentricity;
                    b.semi_major_axis_au = el.semi_major_axis_au;
                }
                for g in &mut sim.bodies[first..] {
                    g.eccentricity = 0.;
                }
                sim.sync_disk_perturbers();
                sim.disk.recompute_gaps(1., &sim.perturber_scratch);
                sim.refresh_collision_radii();
                refresh = elapsed + duration / 1000.;
            }
            // Set the half-kick velocity so Verlet drifts each forced giant to its
            // exact target. Gravity, gas forces and impacts on the solids are live.
            for (k, g) in sim.bodies[first..].iter_mut().enumerate() {
                g.vel = (path(t, self.orbital_years, k) - g.pos) / dt - 0.5 * dt * g.acc;
            }
            sim.age_myr = t * SWEEP_MYR;
            sim.verlet_substep(dt, dt / duration * SWEEP_MYR);
            if sim.resolve_collisions_and_escapes(dt) {
                for (k, g) in sim.bodies[first..].iter_mut().enumerate() {
                    assert!(g.alive);
                    g.pos = path(t, self.orbital_years, k);
                }
                sim.compute_accelerations();
            }
            elapsed += dt;
        }
        let mut fate = Fate {
            giant: sim.bodies[first..].iter().map(Body::solid_mass_me).sum(),
            star: sim.monitor.transfers.stellar_me,
            ejected: sim.monitor.transfers.ejected_me,
            debris: sim.disk.total_pebble_mass_me,
            ..Fate::default()
        };
        // Count each original solid exactly once. A large instantaneous radius
        // is not evidence of escape. Keep unclassified orbits separate.
        for b in sim.bodies[..first].iter().filter(|b| b.alive) {
            let el = compute_orbital_elements(b.pos, b.vel, 1., b.total_mass_solar());
            let m = b.solid_mass_me();
            if !el.resolved_axis() {
                fate.unresolved += m;
            } else if el.semi_major_axis_au < END_AU {
                fate.interior += m;
            } else {
                fate.exterior += m;
            }
        }
        assert!(fate.residual().abs() < 1e-8, "{self:?} {fate:?}");
        fate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_i_uses_common_solids_and_closes_its_inventory() {
        let sweep = Sweep {
            seed: 7007,
            giants: 1,
            planetesimals: 64,
            orbital_years: 1.,
            steps_per_orbit: 48,
            physical_contact: false,
        };
        let pair = Sweep { giants: 2, ..sweep };
        let one = sweep.setup();
        let two = pair.setup();
        assert_eq!(one.bodies.len(), 116);
        assert_eq!(two.bodies.len(), 117);
        assert!((one.disk.total_gas_mass_me / EARTH_MASSES_PER_JUPITER - 29.6).abs() < 1e-10);
        assert!(
            (one.bodies.iter().map(Body::solid_mass_me).sum::<f64>() - INITIAL_ME).abs() < 1e-10
        );
        for (a, b) in one.bodies.iter().zip(two.bodies.iter()) {
            assert_eq!(a.pos, b.pos);
            assert_eq!(a.solid_mass_me(), b.solid_mass_me());
        }
        assert_eq!(one.bodies.last().unwrap().pos.length(), 5.);
        assert!((path(1., 114., 0).length() - 0.1).abs() < 1e-12);
        for trial in [sweep, pair] {
            assert!(trial.measure(false).residual().abs() < 1e-8);
        }
    }

    #[test]
    fn cavity_drag_removes_radial_speed_without_torque() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
        sim.bodies.truncate(1);
        let r = sim.disk.r_in;
        let b = &mut sim.bodies[0];
        b.pos = DVec3::new(r, 0., 0.);
        b.vel = DVec3::new(0.1, 0., -4.);
        b.gas_me = 2500.;
        // Shut off ordinary damping and the low-e restoring torque.
        b.eccentricity = 0.2;
        sim.damping_scale = 0.;
        let before = b.pos.cross(b.vel);
        sim.apply_emergent_disk_torques(0.001, 0.0001, true);
        let b = &sim.bodies[0];
        assert!(b.vel.x > 0. && b.vel.x < 0.1);
        assert_eq!(b.pos.cross(b.vel), before);
    }
}
