//! Dynamical state export for an independent direct integration. No camera,
//! chart cuts, orbital-element reconstruction or display extrapolation.
use super::*;
use crate::{HeadlessSystem, error::AppError};
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
struct Particle {
    id: u32,
    mass_me: f64,
    radius_au: f64,
    pos_au: [f64; 3],
    vel_au_yr: [f64; 3],
}

#[derive(Serialize)]
struct State {
    seed: String,
    // Keep the published V1 Cartesian archive byte-compatible.
    #[serde(skip_serializing_if = "Option::is_none")]
    physics_version: Option<PhysicsVersion>,
    profile: FormationModel,
    age_myr: f64,
    orbital_years: f64,
    post_gas_years: f64,
    gas_fraction: f64,
    star_solar: f64,
    star_radius_au: f64,
    earth_solar: f64,
    impacts_since_cutoff: u32,
    particles: Vec<Particle>,
}

impl Simulation {
    fn dynamical_state(&self) -> Result<String, AppError> {
        let Some(post_gas_years) = self.post_gas_years() else {
            return Err(AppError::Config("Gas torques still active".into()));
        };
        if self.stars.len() != 1 || self.flyby_star.active {
            return Err(AppError::Config("Expected an isolated single star".into()));
        }
        // The single-star frame is translating and non-rotating. The
        // independent solver must restore stellar motion (move to the COM).
        let star_solar = self.host_mass_solar();
        let particles = self
            .bodies
            .iter()
            .filter(|b| b.alive)
            .map(|b| Particle {
                id: b.id,
                mass_me: b.total_mass_me(),
                radius_au: b.physical_radius_earth() * EARTH_RADIUS_IN_AU,
                pos_au: b.pos.to_array(),
                vel_au_yr: (b.vel * CODE_TIME_PER_YEAR).to_array(),
            })
            .collect();
        let state = State {
            seed: self.config.seed.to_string(),
            physics_version: (self.config.physics_version != PhysicsVersion::V1)
                .then_some(self.config.physics_version),
            profile: self.config.profile,
            age_myr: self.age_myr,
            orbital_years: self.orbital_years,
            post_gas_years,
            gas_fraction: self.gas_fraction,
            star_solar,
            star_radius_au: star_radius_au(star_solar, self.age_myr),
            earth_solar: EARTH_MASS_IN_SOLAR,
            impacts_since_cutoff: self.post_gas_impacts(),
            particles,
        };
        serde_json::to_string(&state).map_err(|e| AppError::Config(e.to_string()))
    }

    fn export_cutoff(&mut self, max_age: f64) -> Result<String, AppError> {
        if self.age_myr != 0. || self.stars.len() != 1 || !(0. ..=100.).contains(&max_age) {
            return Err(AppError::Config(
                "Expected a fresh single star and age limit up to 100 Myr".into(),
            ));
        }
        // Only a completed disk tick can switch off the torques. Constrain
        // each request to this boundary, including on very expensive ticks.
        while self.cutoff.is_none() {
            let end = self.age_myr + self.tick_sec * MYR_PER_SEC;
            if end > max_age + 1e-8 {
                return Err(AppError::Config(
                    "No gas cutoff by the requested age".into(),
                ));
            }
            while self.age_myr < end - 1e-10 {
                self.step_until(0.05, 1., end);
            }
        }
        if self.post_gas_years() != Some(0.) || self.parts_left != 0 {
            return Err(AppError::Config("Incomplete cutoff tick".into()));
        }
        self.dynamical_state()
    }

    /// Export the current single-star system directly into Accreto Lab's `accreto-lab/v1` JSON schema,
    /// rotating Accreto's right-handed Y-up frame `(x, y, z)` to Lab's Z-up frame `(x, -z, y)`
    /// and transforming to the barycentric inertial frame in AU, solar masses and AU/year.
    pub(crate) fn export_lab_checkpoint(&self) -> Result<String, AppError> {
        if self.stars.len() != 1 || self.flyby_star.active {
            return Err(AppError::Config(
                "Accreto Lab export requires an isolated single-star system".into(),
            ));
        }
        let star_solar = self.host_mass_solar();
        let star_rad = star_radius_au(star_solar, self.age_myr);

        let mut kept: Vec<&Body> = self
            .bodies
            .iter()
            .filter(|b| b.alive && !b.is_rogue && b.resolved_orbit && b.total_mass_me() >= 0.12)
            .collect();
        kept.sort_by(|a, b| a.semi_major_axis_au.total_cmp(&b.semi_major_axis_au));
        kept.truncate(64);
        if kept.is_empty() {
            return Err(AppError::Config(
                "Need at least one planet (>= 0.12 M_earth) to export to Accreto Lab".into(),
            ));
        }

        let kept_ids: std::collections::HashSet<u32> = kept.iter().map(|b| b.id).collect();
        let mut omitted = 0_usize;
        let mut omitted_me = 0.0_f64;
        for b in &self.bodies {
            if b.alive && !kept_ids.contains(&b.id) {
                omitted += 1;
                omitted_me += b.total_mass_me();
            }
        }

        let major_indices: Vec<usize> = self
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| b.is_counted_planet())
            .map(|(idx, _)| idx)
            .collect();
        let (_, planet_names) =
            naming::assign_planet_names(self.config.seed, &self.bodies, &major_indices);

        // Rotate Accreto (+Y prograde normal) -> Lab (+Z prograde normal): [x, -z, y]
        let rotate = |v: DVec3| [v.x, -v.z, v.y];
        let mut rows: Vec<[f64; 7]> = Vec::with_capacity(1 + kept.len());
        let mut names: Vec<String> = Vec::with_capacity(1 + kept.len());
        let mut radii: Vec<f64> = Vec::with_capacity(1 + kept.len());

        rows.push([star_solar, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        names.push("Host".into());
        radii.push(star_rad);

        for b in &kept {
            let p = rotate(b.pos);
            let v = rotate(b.vel * CODE_TIME_PER_YEAR);
            rows.push([b.total_mass_solar(), p[0], p[1], p[2], v[0], v[1], v[2]]);
            names.push(
                planet_names
                    .get(&b.id)
                    .cloned()
                    .unwrap_or_else(|| format!("#{}", b.id)),
            );
            radii.push(b.physical_radius_earth() * EARTH_RADIUS_IN_AU);
        }

        // Shift to system barycentre so linear momentum and COM are zero
        let total_mass: f64 = rows.iter().map(|r| r[0]).sum();
        for col in 1..7 {
            let mean = rows.iter().map(|r| r[0] * r[col]).sum::<f64>() / total_mass;
            for r in &mut rows {
                r[col] -= mean;
            }
        }

        let profile = serde_json::to_value(self.config.profile)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "standard".into());

        let payload = serde_json::json!({
            "schema": "accreto-lab/v1",
            "units": "AU, solar mass, year (G=4π²)",
            "frame": "inertial XYZ, initially barycentric",
            "state": {
                "name": format!("Accreto {}", self.config.seed),
                "names": names,
                "rows": rows,
                "radii": radii,
                "epoch": 0.0,
                "source": {
                    "kind": "accreto",
                    "seed": self.config.seed.to_string(),
                    "profile": profile,
                    "age_myr": self.age_myr,
                    "orbital_years": self.orbital_years,
                    "earth_solar": EARTH_MASS_IN_SOLAR,
                    "minimumME": 0.12,
                    "omitted": omitted,
                    "omittedME": omitted_me,
                    "limitation": "Exported from Accreto interactive formation. Disk age is not elapsed orbital time; residual gas, growth and collision response are excluded in Lab."
                }
            }
        });
        serde_json::to_string_pretty(&payload).map_err(|e| AppError::Config(e.to_string()))
    }

    /// Export surviving bodies (>= 0.015 M_earth) as a clean CSV table for spreadsheet/script analysis.
    pub(crate) fn export_planets_csv(&self) -> String {
        let snap = self.snapshot();
        let profile = serde_json::to_value(self.config.profile)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "standard".into());
        let mut out = String::with_capacity(2048);
        out.push_str(&format!(
            "# Accreto CSV · scenario={} · seed={} · collection={} · physics=V{} · model={} · age_myr={:.4} · orbital_yr={:.2} · gas_frac={:.5} · star_msun={:.3} · disk_mmsn={:.3} · slope={:.2} · z_solar={:.3} · lt_myr={:.2} · mig={:.2} · alpha={:.6}\n",
            snap.scenario.as_str(),
            snap.seed_str,
            snap.naming_collection,
            match self.config.physics_version {
                PhysicsVersion::V1 => 1,
                PhysicsVersion::V2 => 2,
            },
            profile,
            snap.age_myr,
            snap.orbital_years,
            snap.gas_fraction,
            self.config.star_mass_solar,
            self.config.disk_mass_mmsn,
            self.config.sigma_slope,
            self.config.metallicity,
            self.config.disk_lifetime_myr,
            self.config.migration_strength,
            self.config.alpha_visc,
        ));
        out.push_str("id,label,kind,mass_me,mass_mj,radius_re,density_g_cm3,a_au,e,i_deg,birth_a_au,temp_k,iron_pct,silicate_pct,water_pct,gas_pct,impacts,in_hz,orbit_in_hz\n");
        for b in &snap.chart_bodies {
            out.push_str(&format!(
                "{},\"{}\",{},{:.6},{:.6},{:.4},{:.3},{:.6},{:.5},{:.3},{:.5},{:.1},{:.2},{:.2},{:.2},{:.2},{},{},{}\n",
                b.id,
                b.label.replace('"', "\"\""),
                b.kind_label,
                b.mass_me,
                b.mass_mj,
                b.radius_re,
                b.density_g_cm3,
                b.semi_major_axis_au,
                b.eccentricity,
                b.inclination_deg,
                b.birth_a_au,
                b.temperature_k,
                b.iron_pct,
                b.silicate_pct,
                b.water_pct,
                b.gas_pct,
                b.impact_count,
                b.in_habitable_zone,
                b.orbit_within_hz,
            ));
        }
        out
    }
}

#[wasm_bindgen]
impl HeadlessSystem {
    /// Start a fresh single-star run, stopping on the first gas torque cutoff tick.
    pub fn cutoff_state(&mut self, max_age: f64) -> Result<String, JsValue> {
        Ok(self.0.export_cutoff(max_age)?)
    }

    /// Instantaneous host-relative coordinates in AU and AU/year, including minors.
    pub fn cartesian_state(&self) -> Result<String, JsValue> {
        Ok(self.0.dynamical_state()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutoff_export_is_on_a_tick_and_keeps_minor_bodies() {
        for level in 0..=2 {
            let mut sim = Simulation::with_refinement(SimConfig::default(), level);
            sim.disk.total_gas_mass_me = 0.;
            sim.disk.sigma_g.fill(0.);
            sim.disk.sigma_g_eff.fill(0.);
            sim.gas_fraction = 0.;
            let result = sim.export_cutoff(0.1).unwrap();
            let exported: serde_json::Value = serde_json::from_str(&result).unwrap();
            assert_eq!(sim.post_gas_years(), Some(0.));
            assert_eq!(sim.parts_left, 0);
            assert!((sim.orbital_years - sim.tick_sec * ORBIT_YR_PER_SEC).abs() < 1e-10);
            let ps = exported["particles"].as_array().unwrap();
            assert_eq!(ps.len(), sim.bodies.len());
            assert!(sim.bodies.iter().any(Body::is_minor));
            for (body, row) in sim.bodies.iter().zip(ps) {
                assert_eq!(row["id"], body.id);
                let v = row["vel_au_yr"][0].as_f64().unwrap();
                assert!((v - body.vel.x * CODE_TIME_PER_YEAR).abs() < 1e-12);
                let r = row["radius_au"].as_f64().unwrap();
                assert!((r - body.physical_radius_earth() * EARTH_RADIUS_IN_AU).abs() < 1e-15);
            }
            assert!(sim.export_cutoff(0.1).is_err());
        }
    }

    #[test]
    fn cutoff_rejects_a_binary_or_an_unreached_boundary() {
        let mut sim = Simulation::new(SimConfig::default());
        assert!(sim.dynamical_state().is_err());
        assert!(sim.export_cutoff(f64::NAN).is_err());
        assert!(sim.export_cutoff(1e-6).is_err());
        let binary = Simulation::new(SimConfig::for_scenario(ScenarioId::Circumbinary));
        assert!(binary.export_lab_checkpoint().is_err());
        let mut binary = binary;
        assert!(binary.export_cutoff(30.).is_err());
        assert_eq!(binary.age_myr, 0.);
    }

    #[test]
    fn lab_export_preserves_right_handed_elements_and_zero_barycentre() {
        let mut sim = Simulation::new(SimConfig::default());
        sim.bodies.truncate(1);
        let b = &mut sim.bodies[0];
        b.iron_me = 1.0;
        b.silicate_me = 0.0;
        b.water_me = 0.0;
        b.gas_me = 0.0;
        // Inclined prograde orbit in Accreto's internal Y-up frame
        let inc = 20.0_f64.to_radians();
        b.pos = DVec3::new(1.5, 0.0, 0.0);
        let v = (1.0 / 1.5_f64).sqrt();
        b.vel = DVec3::new(0.0, v * inc.sin(), -v * inc.cos());
        b.update_elements(1.0);

        let json: serde_json::Value =
            serde_json::from_str(&sim.export_lab_checkpoint().unwrap()).unwrap();
        assert_eq!(json["schema"], "accreto-lab/v1");
        let rows = json["state"]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        // Check zero barycentric position & momentum
        for col in 1..7 {
            let sum: f64 = rows
                .iter()
                .map(|r| r[0].as_f64().unwrap() * r[col].as_f64().unwrap())
                .sum();
            assert!(sum.abs() < 1e-14, "col {col} non-zero barycentre: {sum}");
        }
        // Check angular momentum direction in Lab Z-up frame matches 20 deg inclination
        let host = &rows[0];
        let body = &rows[1];
        let r = DVec3::new(
            body[1].as_f64().unwrap() - host[1].as_f64().unwrap(),
            body[2].as_f64().unwrap() - host[2].as_f64().unwrap(),
            body[3].as_f64().unwrap() - host[3].as_f64().unwrap(),
        );
        let vel = DVec3::new(
            body[4].as_f64().unwrap() - host[4].as_f64().unwrap(),
            body[5].as_f64().unwrap() - host[5].as_f64().unwrap(),
            body[6].as_f64().unwrap() - host[6].as_f64().unwrap(),
        );
        let h = r.cross(vel);
        let lab_inc_deg = (h.z / h.length()).acos().to_degrees();
        assert!(
            (lab_inc_deg - 20.0).abs() < 1e-9,
            "expected 20 deg in Lab Z-up frame, got {lab_inc_deg}"
        );
    }

    #[test]
    fn lab_export_excludes_unbound_bodies_and_csv_uses_canonical_model_slug() {
        let mut cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
        cfg.profile = crate::scenarios::FormationModel::Kanagawa;
        let mut sim = Simulation::new(cfg);
        sim.bodies.truncate(2);
        // Body 0: bound 1 M_E planet at 1 AU
        sim.bodies[0].iron_me = 1.0;
        sim.bodies[0].silicate_me = 0.0;
        sim.bodies[0].water_me = 0.0;
        sim.bodies[0].gas_me = 0.0;
        sim.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
        sim.bodies[0].vel = DVec3::new(0.0, 0.0, -1.0);
        sim.bodies[0].update_elements(1.0);
        // Body 1: hyperbolic unbound body (e >= 1, resolved_orbit = false)
        sim.bodies[1].iron_me = 1.0;
        sim.bodies[1].silicate_me = 0.0;
        sim.bodies[1].water_me = 0.0;
        sim.bodies[1].gas_me = 0.0;
        sim.bodies[1].pos = DVec3::new(1.0, 0.0, 0.0);
        sim.bodies[1].vel = DVec3::new(0.0, 0.0, -2.5);
        sim.bodies[1].update_elements(1.0);
        assert!(sim.bodies[0].resolved_orbit);
        assert!(!sim.bodies[1].resolved_orbit);

        let json: serde_json::Value =
            serde_json::from_str(&sim.export_lab_checkpoint().unwrap()).unwrap();
        let rows = json["state"]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "only star + bound body should be exported");

        let csv = sim.export_planets_csv();
        let header = csv.lines().next().unwrap_or("");
        assert!(
            header.contains("model=kanagawa")
                && header.contains("lt_myr=4.80")
                && header.contains("mig=0.55"),
            "CSV header must include canonical model slug, lifetime, and migration, got: {header}",
        );
    }
}
