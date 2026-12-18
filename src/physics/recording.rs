//! Passive, bounded recordings in the relative frame of two bodies.
//! These samples never feed back into the dynamics. They cross the same
//! worker checkpoint boundary as the simulation, including unfinished passes.
use super::*;

const ACTIVE: usize = 16;
const SAMPLES: usize = 48;
const PASSES: usize = 16;
const IMPACTS: usize = 32;
const KM_S: f64 = CODE_TIME_PER_YEAR * 149_597_870.7 / (365.25 * 86400.);

#[derive(Clone, Default, bitcode::Encode, bitcode::Decode)]
pub(crate) struct Recorder {
    pub(super) enabled: bool,
    pub(super) pending: Vec<Pass>,
    pub(crate) clips: Vec<Clip>,
    pub(super) radii: Vec<f64>,
}

#[derive(Clone, bitcode::Encode, bitcode::Decode)]
pub(super) struct Pass {
    ids: [u32; 2],
    worlds: [World; 2],
    path: Vec<Sample>,
    closest: usize,
    age: f64,
    speed: f64,
    seen: f64,
    limit: f64,
}

#[derive(Clone, Serialize, bitcode::Encode, bitcode::Decode)]
struct Sample {
    year: f64,
    pos: [f32; 3],
}

impl Sample {
    fn new(year: f64, pos: DVec3) -> Self {
        Self {
            year,
            pos: pos.as_vec3().to_array(),
        }
    }

    fn position(&self) -> DVec3 {
        glam::Vec3::from_array(self.pos).as_dvec3()
    }
}

#[derive(Clone, Serialize, bitcode::Encode, bitcode::Decode)]
struct World {
    id: u32,
    mass: f64,
    radius: f64,
    gas: f64,
    ice: f64,
    heat: f64,
}

impl World {
    fn new(b: &Body, radius: f64) -> Self {
        let mass = b.total_mass_me().max(1e-15);
        Self {
            id: b.id,
            mass,
            radius,
            gas: b.gas_me / mass,
            ice: b.water_me / mass,
            heat: b.temperature_k,
        }
    }
}

#[derive(Clone, Serialize, bitcode::Encode, bitcode::Decode)]
pub(crate) struct Clip {
    age: f64,
    worlds: [World; 2],
    path: Vec<Sample>,
    closest: usize,
    speed: f64,
    impact: Option<Outcome>,
}

#[derive(Clone, Serialize, bitcode::Encode, bitcode::Decode)]
struct Outcome {
    kind: String,
    angle: f64,
    escape_ratio: f64,
    survivors: Vec<World>,
    outgoing: [f64; 3],
}

impl Recorder {
    // Capture a wider approach than the region used for accepting passes.
    pub(super) fn window(hill: f64, radius: f64) -> f64 {
        (1.5 * hill).max(30. * radius).min(0.20)
    }

    pub(crate) fn has_impact(&self, id: u32, other: u32, age: f64) -> bool {
        self.clips.iter().any(|clip| {
            let ids = clip.worlds.each_ref().map(|w| w.id);
            clip.impact.is_some()
                && (clip.age - age).abs() < 1e-10
                && ids.contains(&id)
                && ids.contains(&other)
        })
    }

    fn save(&mut self, clip: Clip) {
        let hit = clip.impact.is_some();
        // Flybys finish out of order. Evict by the age of the closest
        // sample, keeping separate allowances for passes and impacts.
        let capacity = if hit { IMPACTS } else { PASSES };
        let index = self.clips.partition_point(|c| c.age <= clip.age);
        self.clips.insert(index, clip);
        if let Some((oldest, _)) = self
            .clips
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, c)| c.impact.is_some() == hit)
            .nth(capacity)
        {
            self.clips.remove(oldest);
        }
    }

    pub(super) fn observe(
        &mut self,
        pair: [&Body; 2],
        radii: [f64; 2],
        time: f64,
        age: f64,
        limit: f64,
    ) {
        let [a, b] = pair;
        let snapshot = || [World::new(a, radii[0]), World::new(b, radii[1])];
        let ids = [a.id, b.id];
        let diff = b.pos - a.pos;
        let dv = b.vel - a.vel;
        let approaching = diff.dot(dv) < 0.;
        let pass = if let Some(index) = self.pending.iter().position(|p| p.ids == ids) {
            &mut self.pending[index]
        } else {
            if !approaching || self.pending.len() >= ACTIVE {
                return;
            }
            self.pending.push(Pass {
                ids,
                worlds: snapshot(),
                path: Vec::with_capacity(SAMPLES),
                closest: 0,
                age,
                speed: 0.,
                seen: time,
                limit,
            });
            self.pending.last_mut().unwrap()
        };
        pass.seen = time;
        let d2 = diff.length_squared();
        let closer =
            pass.path.is_empty() || d2 < pass.path[pass.closest].position().length_squared();
        if !closer
            && pass
                .path
                .last()
                .is_some_and(|s| s.position().distance_squared(diff) < 0.0025 * d2)
        {
            return;
        }
        if pass.path.len() == SAMPLES {
            // Keep the turn and the most recent approach. On a long outbound
            // leg thin both sides without removing the closest sample.
            let peak = pass.closest;
            let mut index = 0;
            pass.path.retain(|_| {
                let keep = index % 2 == 0 || index == peak;
                index += 1;
                keep
            });
            pass.closest = peak.div_ceil(2);
        }
        if closer {
            pass.worlds = snapshot();
            pass.age = age;
            pass.closest = pass.path.len();
            pass.speed = dv.length() * KM_S;
        }
        pass.path.push(Sample::new(time, diff));
    }

    pub(super) fn finish_step(&mut self, time: f64, bodies: &[Body]) {
        for index in (0..self.pending.len()).rev() {
            let pass = &self.pending[index];
            let nearest = pass.path[pass.closest].position().length_squared();
            let last = pass.path.last().unwrap().position().length_squared();
            if pass.seen == time && last < 9. * nearest {
                continue;
            }
            let p = self.pending.swap_remove(index);
            // Reject incomplete approaches, distant conjunctions and
            // paths interrupted by another collision or a removal.
            if p.closest == 0
                || p.closest + 1 >= p.path.len()
                || nearest > (p.limit * 0.50).powi(2)
                || last < 1.21 * nearest
            {
                continue;
            }
            if !p
                .ids
                .iter()
                .all(|id| bodies.iter().any(|b| b.alive && b.id == *id))
            {
                continue;
            }
            self.save(Clip {
                age: p.age,
                worlds: p.worlds,
                path: p.path,
                closest: p.closest,
                speed: p.speed,
                impact: None,
            });
        }
    }

    pub(super) fn begin_hit(
        &mut self,
        bodies: [&Body; 2],
        radii: [f64; 2],
        clocks: (f64, f64),
        entry: DVec3,
        velocity: DVec3,
        motion: (DVec3, DVec3, f64, bool),
    ) -> Clip {
        let (age, year) = clocks;
        let (total, second, dt, first) = motion;
        let end = bodies[1].pos - bodies[0].pos;
        let mid = end - second;
        let remaining = if first {
            (mid - entry).length() / velocity.length() + 0.5 * dt
        } else {
            (end - entry).length() / velocity.length()
        };
        let start = Sample::new(year - dt / CODE_TIME_PER_YEAR, end - total);
        let ids = bodies.map(|b| b.id);
        let mut path = self
            .pending
            .iter()
            .position(|p| p.ids == ids)
            .map(|i| self.pending.swap_remove(i).path)
            .unwrap_or_default();
        self.pending
            .retain(|p| !p.ids.iter().any(|id| ids.contains(id)));
        // The pair scan saw the tentative end point before testing the
        // swept path. Replace it with the actual contact on that path.
        path.retain(|p| p.year + 1e-12 < start.year);
        path.push(start);
        if second != DVec3::ZERO && !first {
            path.push(Sample::new(year - 0.5 * dt / CODE_TIME_PER_YEAR, mid));
        }
        path.push(Sample::new(
            year - remaining.clamp(0., dt) / CODE_TIME_PER_YEAR,
            entry,
        ));
        Clip {
            age,
            worlds: [
                World::new(bodies[0], radii[0]),
                World::new(bodies[1], radii[1]),
            ],
            closest: path.len() - 1,
            path,
            speed: velocity.length() * KM_S,
            impact: None,
        }
    }

    pub(super) fn finish_hit(
        &mut self,
        mut clip: Clip,
        a: &Body,
        b: &Body,
        result: (ImpactRegime, Contact),
    ) {
        let (regime, contact) = result;
        let survivors = [a, b]
            .iter()
            .filter(|b| b.alive)
            .map(|b| World::new(b, b.physical_radius_au()))
            .collect();
        clip.impact = Some(Outcome {
            kind: regime.label().into(),
            angle: libm::asin(contact.b_param).to_degrees(),
            escape_ratio: contact.v_imp / contact.v_esc,
            survivors,
            outgoing: ((b.vel - a.vel) * CODE_TIME_PER_YEAR).to_array(),
        });
        self.save(clip);
    }
}

impl Simulation {
    pub(crate) fn enable_recording(&mut self) {
        self.recorder.enabled = true;
        self.refresh_collision_radii();
    }
}

#[cfg(test)]
impl Clip {
    pub(super) fn assert_path(&self) {
        assert!(self.closest < self.path.len());
        assert!(self.path.len() <= SAMPLES + 3);
        assert!(self.path.windows(2).all(|w| w[1].year >= w[0].year));
        let sep = self.path[self.closest].position().length();
        let contact = self.worlds[0].radius + self.worlds[1].radius;
        if let Some(hit) = &self.impact {
            assert!((sep / contact - 1.).abs() < 1e-5);
            assert!(!hit.survivors.is_empty());
            assert_eq!(self.path.len(), self.closest + 1);
        } else {
            assert!(sep > contact);
            assert!(self.closest > 0 && self.closest + 1 < self.path.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinning_preserves_the_turn_and_the_state_at_that_sample() {
        let mut recorder = Recorder::default();
        let mut bodies = Simulation::new(Default::default()).bodies;
        bodies.truncate(2);
        bodies[0].pos = DVec3::ZERO;
        bodies[0].vel = DVec3::ZERO;
        bodies[1].vel = DVec3::X;
        for i in -197..=200 {
            let x = i as f64 * 0.0001;
            bodies[1].pos = DVec3::new(x, 0.01, 0.);
            bodies[1].temperature_k = 300. + i as f64;
            let time = (i + 197) as f64;
            recorder.observe([&bodies[0], &bodies[1]], [0.001; 2], time, time, 0.04);
            recorder.finish_step(time, &bodies);
        }
        recorder.finish_step(398., &bodies);
        let c = recorder.clips.first().unwrap().clone();
        assert_eq!(c.age, 197.);
        assert_eq!(c.path[c.closest].year, c.age);
        assert_eq!(c.worlds[1].heat, 300.);
        assert!(c.path.len() <= SAMPLES);
        for age in (0..30).rev() {
            recorder.save(Clip {
                age: age as f64,
                ..c.clone()
            });
        }
        assert_eq!(recorder.clips.len(), PASSES);
        assert_eq!(recorder.clips[0].age, 15.);
        assert_eq!(recorder.clips.last().unwrap().age, 197.);
    }

    #[test]
    fn recordings_survive_checkpoints_and_leave_the_trajectory_unchanged() {
        let mut recorded = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let mut control = recorded.clone();
        recorded.enable_recording();
        for s in [&mut control, &mut recorded] {
            while s.age_myr < 5. - 1e-9 {
                s.step_until(0.05, 4., 5.);
            }
        }
        assert_eq!(control.total_impacts, recorded.total_impacts);
        let bytes = bitcode::encode(&recorded);
        let mut resumed: Simulation = bitcode::decode(&bytes).unwrap();
        let clips = &resumed.recorder.clips;
        assert!(clips.len() <= PASSES + IMPACTS);
        // The chaotic disk can have different encounter counts across
        // targets. Compare the library to the actual events in this run.
        assert_eq!(
            clips.iter().filter(|c| c.impact.is_some()).count(),
            IMPACTS.min(recorded.total_impacts as usize)
        );
        assert_eq!(clips.len(), recorded.recorder.clips.len());
        for clip in clips {
            clip.assert_path();
        }
        recorded.recorder = Recorder::default();
        assert_eq!(bitcode::encode(&recorded), bitcode::encode(&control));
        resumed.reset(SimConfig::default());
        assert!(resumed.recorder.enabled);
        assert!(resumed.recorder.clips.is_empty() && resumed.recorder.pending.is_empty());
    }
}
