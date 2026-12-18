//! A bounded record of each surviving body's own branch of the merger tree.
//! Tracks follow immutable body IDs, never changing distance ranks.
use crate::physics::{Body, BodyKind, ImpactRegime, Simulation};
use crate::resonance::Resonance;
use crate::units::compute_orbital_elements;
use serde::Serialize;

#[derive(Debug, Clone, Default, bitcode::Encode, bitcode::Decode)]
pub struct History {
    points: Vec<Point>,
    first_gas: bool,
    crossover: bool,
    giant: bool,
    last_regular: f64,
    spacing: f64,
    omitted_impacts: usize,
}

#[derive(Debug, Clone, Serialize, bitcode::Encode, bitcode::Decode)]
pub struct Point {
    pub age: f64,
    pub mass: f64,
    pub radius: f64,
    pub heat: f64,
    pub orbit: Option<f64>,
    pub gas: f64,
    pub iron: f64,
    pub volatiles: f64,
    pub ice: f64,
    pub vapor: f64,
    pub snow: f64,
    pub event: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter: Option<Encounter>,
}

#[derive(Debug, Clone, Serialize, bitcode::Encode, bitcode::Decode)]
pub struct Encounter {
    pub other: u32,
    pub other_mass: f64,
    pub previous_mass: f64,
    pub other_radius_ratio: f64,
    pub speed_ratio: f64,
    pub angle_deg: f64,
    pub sampled: bool,
    /// Tagged H2O carried in by a merging body, before any losses.
    pub transferred: f64,
}

#[derive(Serialize)]
pub struct Track<'a> {
    pub id: u32,
    pub beyond_snow: bool,
    pub delivered_h2o_me: f64,
    pub impact_loss_me: f64,
    pub points: &'a [Point],
    pub now: Point,
    pub omitted_impacts: usize,
    pub pairs: Vec<Resonance>,
}

impl Point {
    fn new(b: &Body, age: f64, snow: f64, event: Option<&'static str>) -> Self {
        Self {
            age,
            mass: b.total_mass_me(),
            radius: b.physical_radius_earth(),
            heat: b.temperature_k,
            orbit: b.resolved_orbit.then_some(b.semi_major_axis_au),
            gas: b.gas_me,
            iron: b.iron_me,
            volatiles: b.water_me,
            ice: b.ice_me,
            vapor: b.vapor_me,
            snow,
            event: event.map(str::to_owned),
            encounter: None,
        }
    }
}

impl Body {
    pub(crate) fn record_birth(&mut self, snow: f64) {
        self.history.spacing = 0.1;
        self.history
            .points
            .push(Point::new(self, 0., snow, Some("Seed formed")));
    }

    pub(crate) fn record_growth(&mut self, age: f64, snow: f64, captured: f64) {
        if self.is_rogue {
            return;
        }
        if !self.history.first_gas && captured > 0. {
            self.history.first_gas = true;
            self.history
                .points
                .push(Point::new(self, age, snow, Some("First disk gas captured")));
        }
        // Only mark direct gas capture. A merger can deliver a pre-existing
        // envelope without this branch ever crossing over by cooling.
        if !self.history.crossover && captured > 0. {
            let core = self.solid_mass_me();
            if self.gas_me >= core && self.gas_me - captured < core {
                self.history.crossover = true;
                self.history
                    .points
                    .push(Point::new(self, age, snow, Some("Envelope crossover")));
            }
        }
        if !self.history.giant
            && self.total_mass_me() >= 30.
            && self.classify() == BodyKind::GasGiant
        {
            self.history.giant = true;
            self.history
                .points
                .push(Point::new(self, age, snow, Some("Gas giant threshold")));
        }
    }

    pub(crate) fn sample_history(&mut self, age: f64, snow: f64) {
        if self.is_rogue || age - self.history.last_regular < self.history.spacing {
            return;
        }
        let point = Point::new(self, age, snow, None);
        let h = &mut self.history;
        if h.points.len() >= 128 {
            // Thin only regular samples. Preserve birth, milestones and up to
            // the most recent 32 direct encounters, independent of run length.
            let mut keep = false;
            h.points.retain(|p| {
                if p.event.is_some() {
                    return true;
                }
                keep = !keep;
                keep
            });
            h.spacing *= 2.;
        }
        h.points.push(point);
        h.last_regular = age;
    }

    pub(crate) fn record_encounter(
        &mut self,
        age: f64,
        snow: f64,
        host: f64,
        regime: ImpactRegime,
        encounter: Encounter,
    ) {
        if self.is_rogue {
            return;
        }
        let mut point = Point::new(self, age, snow, Some(regime.label()));
        // Sample post-impact velocity directly, before the next element cache refresh.
        let el = compute_orbital_elements(self.pos, self.vel, host, self.total_mass_solar());
        point.orbit = el.resolved_axis().then_some(el.semi_major_axis_au);
        point.encounter = Some(encounter);
        let h = &mut self.history;
        if h.points.iter().filter(|p| p.encounter.is_some()).count() >= 32
            && let Some(i) = h.points.iter().position(|p| p.encounter.is_some())
        {
            h.points.remove(i);
            h.omitted_impacts += 1;
        }
        let orbit = point.orbit;
        h.points.push(point);
        // A merger itself can cross the threshold, even in a dispersed disk.
        if !self.history.giant && self.classify() == BodyKind::GasGiant {
            self.history.giant = true;
            let mut milestone = Point::new(self, age, snow, Some("Gas giant threshold"));
            milestone.orbit = orbit;
            self.history.points.push(milestone);
        }
    }
}

impl Simulation {
    pub fn formation_track(&self, id: u32) -> Option<Track<'_>> {
        let b = self.body_by_id(id)?;
        if b.is_rogue {
            return None;
        }
        Some(Track {
            id,
            beyond_snow: b.birth_beyond_snow,
            delivered_h2o_me: b.delivered_h2o_me,
            impact_loss_me: b.impact_loss_me,
            points: &b.history.points,
            now: Point::new(b, self.age_myr, self.snow_line, Some("Now")),
            omitted_impacts: b.history.omitted_impacts,
            pairs: self.resonances.reports(id),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios::SimConfig;

    #[test]
    fn collision_history_preserves_birth_and_threshold_when_old_hits_expire() {
        let mut sim = Simulation::new(SimConfig::default());
        let b = &mut sim.bodies[0];
        b.gas_me = 32.;
        for i in 1..=40 {
            b.record_encounter(
                i as f64,
                2.,
                1.,
                ImpactRegime::Accretion,
                Encounter {
                    other: 1000 + i,
                    other_mass: 1.,
                    previous_mass: 31.,
                    other_radius_ratio: 0.5,
                    speed_ratio: 1.,
                    angle_deg: 0.,
                    sampled: false,
                    transferred: 0.,
                },
            );
        }
        let track = sim.formation_track(sim.bodies[0].id).unwrap();
        assert_eq!(track.omitted_impacts, 8);
        assert_eq!(track.points.len(), 34);
        assert_eq!(track.points[0].event.as_deref(), Some("Seed formed"));
        assert_eq!(
            track.points[1].event.as_deref(),
            Some("Gas giant threshold")
        );
        assert_eq!(track.points[2].encounter.as_ref().unwrap().other, 1009);
    }

    #[test]
    fn gas_capture_marks_crossover_once_and_separately_from_classification() {
        let mut sim = Simulation::new(SimConfig::default());
        let b = &mut sim.bodies[0];
        b.iron_me = 3.;
        b.silicate_me = 7.;
        b.water_me = 0.;
        for (age, gas, captured) in [(1., 9., 9.), (2., 10., 1.), (3., 20., 10.)] {
            b.gas_me = gas;
            b.record_growth(age, 2., captured);
        }
        let events: Vec<_> = b
            .history
            .points
            .iter()
            .filter_map(|p| p.event.as_deref())
            .collect();
        assert_eq!(
            events,
            [
                "Seed formed",
                "First disk gas captured",
                "Envelope crossover",
                "Gas giant threshold"
            ]
        );
        let other = &mut sim.bodies[1];
        other.gas_me = 10.;
        other.record_growth(3., 2., 0.1);
        assert!(!other.history.crossover);
    }

    #[test]
    fn tracks_are_bounded_keep_milestones_and_reset() {
        let mut sim = Simulation::new(SimConfig::default());
        let b = &mut sim.bodies[0];
        let id = b.id;
        let initial = b.total_mass_me();
        b.gas_me = 0.002;
        b.record_growth(0.05, 2.5, 0.002);
        for n in 1..5000 {
            b.sample_history(n as f64, 2.);
        }
        let points = sim.formation_track(id).unwrap().points;
        assert!(points.len() <= 128);
        assert_eq!(points[0].mass, initial);
        assert_eq!(points[1].event.as_deref(), Some("First disk gas captured"));
        assert!(points.windows(2).all(|p| p[0].age <= p[1].age));
        let rogue = sim.inject_rogue_planet();
        assert!(sim.formation_track(rogue).is_none());
        sim.reset(SimConfig::default());
        assert_eq!(sim.formation_track(id).unwrap().points.len(), 1);
    }
}
