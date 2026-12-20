//! Fast playback hands off complete physics states at substep boundaries.
//! The main thread keeps its last displayed state for immediate interaction.

use crate::{AccretoApp, Simulation};
use wasm_bindgen::prelude::*;

#[derive(bitcode::Encode, bitcode::Decode)]
struct Frame {
    sim: Simulation,
    elapsed: (f64, f64),
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance)]
    fn now() -> f64;
}

/// Lives in the dedicated worker. Only the first request needs a checkpoint.
#[wasm_bindgen]
pub struct OrbitWorker(Frame);

#[wasm_bindgen]
impl OrbitWorker {
    #[wasm_bindgen(constructor)]
    pub fn new(state: &[u8]) -> Result<OrbitWorker, JsError> {
        Ok(Self(Frame {
            sim: bitcode::decode(state)?,
            elapsed: (0., 0.),
        }))
    }

    pub fn advance(&mut self, dt: f64, speed: f64, stop: f64, budget_ms: f64) -> Vec<u8> {
        let deadline = now() + budget_ms;
        self.0.elapsed = self
            .0
            .sim
            .step_with_budget(dt, speed, stop, || now() >= deadline);
        bitcode::encode(&self.0)
    }
}

#[wasm_bindgen]
impl AccretoApp {
    // An intervention or reset can change the trajectory even with the same seed.
    pub(crate) fn invalidate_forecast(&mut self) {
        self.simulation_id = self.simulation_id.wrapping_add(1).max(1);
    }

    pub fn worker_session(&self) -> u32 {
        if self.preview.is_some()
            || self.paused
            || self.speed_mult < 10.
            || self.sim.selected_body_id.is_some()
        {
            0
        } else {
            self.simulation_id
        }
    }

    pub fn worker_stop_age(&self) -> f64 {
        self.stop_age.unwrap_or(f64::INFINITY)
    }

    pub fn checkpoint(&self) -> Vec<u8> {
        bitcode::encode(&self.sim)
    }

    pub fn present_frame(&mut self, dt: f64, analysis: bool, packet: &[u8]) -> bool {
        if self.graphics.is_device_lost() {
            return true;
        }
        let (orb, age) = if packet.is_empty() {
            (0., 0.)
        } else {
            let Ok(mut frame) = bitcode::decode::<Frame>(packet) else {
                return false;
            };
            // Only the renderer knows which impact bursts have already been drawn.
            for event in &mut frame.sim.impact_events {
                event.ejecta_spawned |= self
                    .sim
                    .impact_events
                    .iter()
                    .any(|old| old.seed == event.seed && old.ejecta_spawned);
            }
            self.sim = frame.sim;
            frame.elapsed
        };
        let safe_dt = if dt.is_finite() {
            dt.clamp(0., 0.05)
        } else {
            0.0
        };
        self.draw(safe_dt, analysis, orb, age);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios::{FormationModel, ScenarioId, SimConfig};

    #[test]
    fn checkpoints_resume_exactly_across_partial_ticks_and_interventions() {
        for scenario in [ScenarioId::SolarAnalog, ScenarioId::HierarchicalTrinary] {
            let mut cfg = SimConfig::for_scenario(scenario);
            cfg.profile = FormationModel::Structured;
            let mut direct = Simulation::new(cfg);
            let mut resumed = direct.clone();
            for i in 0..12 {
                if i == 4 {
                    direct.inject_rogue_planet();
                    resumed.inject_rogue_planet();
                }
                if i == 8 {
                    direct.trigger_star_flyby();
                    resumed.trigger_star_flyby();
                }
                let advance =
                    |s: &mut Simulation| s.step_with_budget(1. / 60., 100., f64::INFINITY, || true);
                let elapsed = advance(&mut direct);
                let mut worker = OrbitWorker::new(&bitcode::encode(&resumed)).unwrap();
                worker.0.elapsed = advance(&mut worker.0.sim);
                let frame: Frame = bitcode::decode(&bitcode::encode(&worker.0)).unwrap();
                assert_eq!(frame.elapsed, elapsed);
                resumed = frame.sim;
                assert!(bitcode::encode(&resumed) == bitcode::encode(&direct));
            }
        }
    }
}
