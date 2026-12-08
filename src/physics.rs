//! Core f64 astrophysics engine for solar system formation.
//!
//! Combines:
//! 1. Symplectic Velocity Verlet N-body gravitational integration (in f64 AU/M_sun units).
//! 2. Evolving protoplanetary gas disk: radial temperature T(r, t), water snow line,
//!    disk photoevaporation, and live Kanagawa/Crida planetary gap carving.
//! 3. Pebble accretion (Lambrechts & Johansen) with the outer-giant pebble barrier effect.
//! 4. Core accretion -> Kelvin-Helmholtz cooling -> runaway H2/He gas capture.
//! 5. Type I & Type II disk migration plus gas eccentricity/inclination damping.
//! 6. Momentum-conserving giant impacts with composition tracking, magma-ocean thermal evolution,
//!    and GPU ejecta/flash event emission.

use crate::scenarios::{ScenarioId, SimConfig};
use crate::units::{
    CODE_TIME_PER_YEAR, EARTH_MASS_IN_SOLAR, EARTH_MASSES_PER_JUPITER, compute_orbital_elements,
    disk_aspect_ratio, disk_temperature_k, effective_luminosity, habitable_zone_au, hill_radius_au,
    planet_radius_earth, snow_line_au, star_effective_temp_k, visual_radius_au,
};
use glam::{DVec3, Vec3Swizzles};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde::Serialize;
use std::f64::consts::PI;

/// Maximum macro-bodies uploaded to GPU storage buffers.
pub const MAX_GPU_BODIES: usize = 256;

/// Number of radial bins in the 1D gas-disk gap profile (log-spaced from 0.15 AU to 50 AU).
pub const GAP_BINS: usize = 128;
pub const GAP_R_MIN: f64 = 0.15;
pub const GAP_R_MAX: f64 = 50.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BodyKind {
    Planetesimal,
    Embryo,
    MagmaWorld,
    Terrestrial,
    OceanWorld,
    SuperEarth,
    IceGiant,
    GasGiant,
}

impl BodyKind {
    pub fn as_u32(self) -> u32 {
        match self {
            Self::Planetesimal => 0,
            Self::Embryo => 1,
            Self::MagmaWorld => 2,
            Self::Terrestrial => 3,
            Self::OceanWorld => 4,
            Self::SuperEarth => 5,
            Self::IceGiant => 6,
            Self::GasGiant => 7,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Planetesimal => "Planetesimal",
            Self::Embryo => "Planetary Embryo",
            Self::MagmaWorld => "Molten Magma World",
            Self::Terrestrial => "Rocky Terrestrial",
            Self::OceanWorld => "Oceanic World",
            Self::SuperEarth => "Super-Earth",
            Self::IceGiant => "Ice Giant",
            Self::GasGiant => "Gas Giant",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormationEpoch {
    ProtostellarCollapse,
    PebbleAccretion,
    GiantFormation,
    GiantImpactEra,
    MatureSystem,
}

impl FormationEpoch {
    pub fn roman_label(self) -> &'static str {
        match self {
            Self::ProtostellarCollapse => "I · Protostellar Disk",
            Self::PebbleAccretion => "II · Pebble Accretion",
            Self::GiantFormation => "III · Giant Planet Growth",
            Self::GiantImpactEra => "IV · Giant Impact Era",
            Self::MatureSystem => "V · Mature System",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::ProtostellarCollapse => {
                "Bipolar T-Tauri jets & condensing nebula establishing the water frost line."
            }
            Self::PebbleAccretion => {
                "Aerodynamic drag drifts pebbles inward; icy cores surge past the snow line."
            }
            Self::GiantFormation => {
                "Critical-mass cores ignite runaway H₂/He capture, carving ALMA disk gaps."
            }
            Self::GiantImpactEra => {
                "Gas dispersal unlocks eccentricities; rocky embryos collide into magma worlds."
            }
            Self::MatureSystem => {
                "Differentiated terrestrial, giant, and belt architecture in Keplerian equilibrium."
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Body {
    pub id: u32,
    pub pos: DVec3,
    pub vel: DVec3,
    pub acc: DVec3,
    /// Differentiated composition in Earth masses (M_earth).
    pub iron_me: f64,
    pub silicate_me: f64,
    pub water_me: f64,
    pub gas_me: f64,
    /// Surface / photosphere temperature in Kelvin.
    pub temperature_k: f64,
    /// Excess heat from recent giant impacts or rapid gas accretion (K).
    pub excess_heat_k: f64,
    /// Current total mass accretion rate (M_earth / Myr) for visual glow & telemetry.
    pub accretion_rate: f64,
    pub spin_angle: f64,
    pub spin_rate: f64,
    pub axial_tilt: f32,
    pub impact_count: u32,
    pub last_impact_age_myr: f64,
    pub seed: f32,
    pub alive: bool,
    /// Cached orbital elements updated each step.
    pub semi_major_axis_au: f64,
    pub eccentricity: f64,
    pub inclination_deg: f64,
    pub periapsis_rad: f64,
}

impl Body {
    pub fn solid_mass_me(&self) -> f64 {
        self.iron_me + self.silicate_me + self.water_me
    }

    pub fn total_mass_me(&self) -> f64 {
        self.solid_mass_me() + self.gas_me
    }

    pub fn total_mass_solar(&self) -> f64 {
        self.total_mass_me() * EARTH_MASS_IN_SOLAR
    }

    pub fn physical_radius_earth(&self) -> f64 {
        planet_radius_earth(self.iron_me, self.silicate_me, self.water_me, self.gas_me)
    }

    pub fn visual_radius(&self) -> f64 {
        visual_radius_au(self.total_mass_me(), self.physical_radius_earth())
    }

    pub fn classify(&self) -> BodyKind {
        let total = self.total_mass_me();
        let gas_frac = if total > 0.0 {
            self.gas_me / total
        } else {
            0.0
        };
        let water_frac = if total > 0.0 {
            self.water_me / total
        } else {
            0.0
        };

        if total >= 45.0 && gas_frac >= 0.35 {
            BodyKind::GasGiant
        } else if total >= 6.5 && (gas_frac >= 0.06 || water_frac >= 0.25) {
            BodyKind::IceGiant
        } else if total >= 2.2 && gas_frac < 0.35 {
            if self.temperature_k >= 1300.0 || self.excess_heat_k >= 750.0 {
                BodyKind::MagmaWorld
            } else if water_frac >= 0.03 && (225.0..=395.0).contains(&self.temperature_k) {
                BodyKind::OceanWorld
            } else {
                BodyKind::SuperEarth
            }
        } else if total >= 0.12 {
            if self.temperature_k >= 1200.0 || self.excess_heat_k >= 680.0 {
                BodyKind::MagmaWorld
            } else if water_frac >= 0.012 && (225.0..=395.0).contains(&self.temperature_k) {
                BodyKind::OceanWorld
            } else {
                BodyKind::Terrestrial
            }
        } else if total >= 0.025 {
            BodyKind::Embryo
        } else {
            BodyKind::Planetesimal
        }
    }

    pub fn has_rings(&self) -> f32 {
        let m = self.total_mass_me();
        if m >= 40.0 {
            // Gas & massive ice giants develop visible rings/circumplanetary disks (seeded variation).
            let ring_prob = ((self.seed * 17.31).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            if m > 80.0 || ring_prob > 0.42 {
                (0.35 + 0.65 * ring_prob).clamp(0.35, 1.0)
            } else {
                0.0
            }
        } else {
            0.0
        }
    }
}

/// Visual impact flash + GPU ejecta burst emitted when two macro-bodies collide.
#[derive(Debug, Clone, Copy)]
pub struct ImpactEvent {
    pub pos: DVec3,
    pub vel: DVec3,
    pub intensity: f32,
    pub radius_au: f32,
    pub age_sec: f32,
    pub ejecta_spawned: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanetSnapshot {
    pub id: u32,
    pub label: String,
    pub kind: BodyKind,
    pub kind_label: String,
    pub mass_me: f64,
    pub mass_mj: f64,
    pub radius_re: f64,
    pub semi_major_axis_au: f64,
    pub eccentricity: f64,
    pub inclination_deg: f64,
    pub temperature_k: f64,
    pub iron_pct: f64,
    pub silicate_pct: f64,
    pub water_pct: f64,
    pub gas_pct: f64,
    pub impact_count: u32,
    pub in_habitable_zone: bool,
    pub x: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemTelemetry {
    pub scenario: ScenarioId,
    pub scenario_label: String,
    pub epoch: FormationEpoch,
    pub epoch_label: String,
    pub epoch_summary: String,
    pub age_myr: f64,
    pub orbital_years: f64,
    pub gas_fraction: f64,
    pub snow_line_au: f64,
    pub hz_inner_au: f64,
    pub hz_outer_au: f64,
    pub star_mass_solar: f64,
    pub star_temp_k: f64,
    pub star_luminosity_solar: f64,
    pub active_bodies: usize,
    pub planet_count: usize,
    pub gas_giant_count: usize,
    pub ice_giant_count: usize,
    pub rocky_planet_count: usize,
    pub total_impacts: u32,
    pub ejected_count: u32,
    pub accreted_by_star_count: u32,
    pub selected_id: Option<u32>,
    pub selected_body: Option<PlanetSnapshot>,
    /// All bodies > 0.015 M_earth sorted by semi-major axis (for the live Mass-Distance chart).
    pub chart_bodies: Vec<PlanetSnapshot>,
}

pub struct Simulation {
    pub config: SimConfig,
    pub bodies: Vec<Body>,
    pub age_myr: f64,
    pub orbital_years: f64,
    pub gas_fraction: f64,
    pub snow_line: f64,
    pub hz_inner: f64,
    pub hz_outer: f64,
    /// Relative gas surface density multiplier in [0.05, 1.0] across 128 log-radial bins (planetary gaps!).
    pub gap_profile: [f32; GAP_BINS],
    pub total_impacts: u32,
    pub ejected_count: u32,
    pub accreted_by_star_count: u32,
    pub last_major_impact_myr: f64,
    pub impact_events: Vec<ImpactEvent>,
    pub star_flare: f32,
    pub selected_body_id: Option<u32>,
    next_id: u32,
}

impl Simulation {
    pub fn new(config: SimConfig) -> Self {
        let mut sim = Self {
            config: config.clone(),
            bodies: Vec::with_capacity(MAX_GPU_BODIES),
            age_myr: 0.0,
            orbital_years: 0.0,
            gas_fraction: 1.0,
            snow_line: 3.2,
            hz_inner: 0.95,
            hz_outer: 1.67,
            gap_profile: [1.0; GAP_BINS],
            total_impacts: 0,
            ejected_count: 0,
            accreted_by_star_count: 0,
            last_major_impact_myr: -100.0,
            impact_events: Vec::new(),
            star_flare: 0.0,
            selected_body_id: None,
            next_id: 1,
        };
        sim.seed_system();
        sim
    }

    pub fn reset(&mut self, config: SimConfig) {
        self.config = config;
        self.bodies.clear();
        self.age_myr = 0.0;
        self.orbital_years = 0.0;
        self.gas_fraction = 1.0;
        self.gap_profile = [1.0; GAP_BINS];
        self.total_impacts = 0;
        self.ejected_count = 0;
        self.accreted_by_star_count = 0;
        self.last_major_impact_myr = -100.0;
        self.impact_events.clear();
        self.star_flare = 0.0;
        self.selected_body_id = None;
        self.next_id = 1;
        self.seed_system();
    }

    fn seed_system(&mut self) {
        let mut rng = StdRng::seed_from_u64(self.config.seed);
        let m_star = self.config.star_mass_solar;
        let z = self.config.metallicity;
        let mmsn = self.config.disk_mass_mmsn;
        let solid_scale = (z * mmsn).clamp(0.15, 6.0);

        self.gas_fraction = 1.0;
        self.snow_line = snow_line_au(m_star, 0.0, 1.0, mmsn);
        let (hz_in, hz_out) = habitable_zone_au(m_star);
        self.hz_inner = hz_in;
        self.hz_outer = hz_out;

        let r_snow = self.snow_line;
        let (r_min, r_max): (f64, f64) = match self.config.scenario {
            ScenarioId::CompactSuperEarths => (0.09, 10.5),
            _ => (0.28, 34.0),
        };

        // 1. Seed ~210 embryos & planetesimals log-uniformly across the protoplanetary disk.
        let total_seed = 212_usize;
        let ln_min = r_min.ln();
        let ln_max = r_max.ln();

        for i in 0..total_seed {
            let u = (i as f64 + rng.random::<f64>()) / total_seed as f64;
            let r = (ln_min + u * (ln_max - ln_min)).exp();
            let angle = rng.random::<f64>() * 2.0 * PI;

            // Realistic small eccentricities & disk scale-height inclinations
            let ecc = 0.008 + 0.032 * rng.random::<f64>();
            let inc_rad = (0.006 + 0.026 * rng.random::<f64>())
                * if rng.random::<bool>() { 1.0 } else { -1.0 };

            let v_k = (m_star / r).sqrt();
            // Position & velocity in XZ plane (counter-clockwise so angular momentum is +Y)
            let x = r * angle.cos();
            let z_coord = r * angle.sin();
            let y = r * inc_rad.sin() * (rng.random::<f64>() * 2.0 - 1.0);

            let speed_mod = 1.0 + ecc * (rng.random::<f64>() * 2.0 - 1.0) * 0.5;
            let vx = -v_k * angle.sin() * speed_mod;
            let vz = v_k * angle.cos() * speed_mod;
            let vy = v_k * inc_rad * 0.65;

            // Composition depends sharply on the water snow line (170 K) and radial temperature!
            let t_mid = disk_temperature_k(r, m_star, 0.0, 1.0, mmsn);
            let outside_snow = r > r_snow;

            // Base planetesimal/embryo mass follows Hayashi MMSN scaling:
            // Inner rocky disk: ~80 Moon-to-Mars-sized embryos (0.02-0.085 M_earth) totaling ~4.5 M_earth
            // that merge via Epoch IV Giant Impacts into 3-6 terrestrial planets!
            // Outer icy disk: small Kuiper/scattered planetesimals (0.004-0.025 M_earth) alongside the oligarchic proto-cores!
            let base_mass = if outside_snow {
                let outer_taper = (-r / (26.0 * m_star.sqrt())).exp().max(0.15);
                (0.004 + 0.022 * rng.random::<f64>().powi(3)) * solid_scale * outer_taper
            } else {
                let inner_taper = (r / r_snow.max(0.4)).powf(0.35).clamp(0.35, 1.15);
                (0.018 + 0.068 * rng.random::<f64>().powi(2)) * solid_scale * inner_taper
            };

            let (fe_f, si_f, h2o_f) = if r < r_snow * 0.45 {
                // Innermost refractory zone: iron-enriched (Mercury analog chemistry!)
                (0.46, 0.539, 0.001)
            } else if !outside_snow {
                // Terrestrial zone: Earth/Mars-like silicate-iron with trace bound volatiles
                (0.31, 0.686, 0.004)
            } else if r < r_snow * 3.8 {
                // Giant planet core zone: water-ice rich
                (0.15, 0.35, 0.50)
            } else {
                // Outer CO/ice zone: volatile-rich Kuiper & ice-giant building blocks
                (0.11, 0.27, 0.62)
            };

            let mut body = Body {
                id: self.alloc_id(),
                pos: DVec3::new(x, y, z_coord),
                vel: DVec3::new(vx, vy, vz),
                acc: DVec3::ZERO,
                iron_me: base_mass * fe_f,
                silicate_me: base_mass * si_f,
                water_me: base_mass * h2o_f,
                gas_me: 0.0,
                temperature_k: t_mid,
                excess_heat_k: 0.0,
                accretion_rate: 0.0,
                spin_angle: rng.random::<f64>() * 2.0 * PI,
                spin_rate: 0.6 + 1.8 * rng.random::<f64>(),
                axial_tilt: (rng.random::<f32>() - 0.5) * 0.45,
                impact_count: 0,
                last_impact_age_myr: -100.0,
                seed: rng.random::<f32>(),
                alive: true,
                semi_major_axis_au: r,
                eccentricity: ecc,
                inclination_deg: inc_rad.abs().to_degrees(),
                periapsis_rad: 0.0,
            };
            let el = compute_orbital_elements(body.pos, body.vel, m_star);
            body.semi_major_axis_au = el.semi_major_axis_au;
            body.eccentricity = el.eccentricity;
            body.inclination_deg = el.inclination_deg;
            body.periapsis_rad = el.periapsis_rad;
            self.bodies.push(body);
        }

        // 2. Seed oligarchic "streaming-instability winner" proto-cores beyond the snow line
        // (and scenario-specific seeds like Grand Tack or Compact Super-Earths) so pebble
        // accretion realistically differentiates into giant cores before gas dispersal!
        // Scale oligarchic giant-planet cores relative to the cooled snow line (~2.7 AU * M_star^1.0)
        // so Jupiter forms around ~5.2 AU, Saturn ~9.5 AU, Uranus ~18 AU, Neptune ~28 AU!
        let r_ref = (2.7 * m_star.powf(0.85)).clamp(0.8, 6.0);
        let oligarch_radii: Vec<(f64, f64)> = match self.config.scenario {
            ScenarioId::SolarAnalog => vec![
                (r_ref * 1.95, 1.15 * solid_scale), // Proto-Jupiter core (~5.3 AU)
                (r_ref * 3.55, 0.78 * solid_scale), // Proto-Saturn core (~9.6 AU)
                (r_ref * 6.80, 0.55 * solid_scale), // Proto-Uranus core (~18.4 AU)
                (r_ref * 10.4, 0.45 * solid_scale), // Proto-Neptune core (~28.1 AU)
            ],
            ScenarioId::CompactSuperEarths => vec![
                (0.16, 0.55 * solid_scale),
                (0.30, 0.72 * solid_scale),
                (0.55, 0.88 * solid_scale),
                (1.02, 0.95 * solid_scale),
                (1.88, 0.78 * solid_scale),
            ],
            ScenarioId::HotJupiter => vec![
                (r_ref * 1.85, 1.85 * solid_scale), // Fast-growing migrating gas giant
                (r_ref * 3.85, 0.85 * solid_scale),
                (r_ref * 7.60, 0.50 * solid_scale),
            ],
            ScenarioId::HeavyMultiGiant => vec![
                (r_ref * 1.75, 1.45 * solid_scale),
                (r_ref * 3.10, 1.25 * solid_scale),
                (r_ref * 5.40, 0.95 * solid_scale),
                (r_ref * 8.90, 0.65 * solid_scale),
            ],
            ScenarioId::MetalPoorRocky => vec![
                // Low metallicity: modest cores that stay well below runaway gas threshold
                (r_ref * 2.15, 0.22 * solid_scale),
                (r_ref * 4.40, 0.16 * solid_scale),
            ],
            ScenarioId::GrandTack => vec![
                (r_ref * 1.85, 1.45 * solid_scale), // Inner giant migrates inward first
                (r_ref * 3.25, 1.05 * solid_scale), // Second giant locks into 3:2 resonance & tacks outward
                (r_ref * 6.50, 0.55 * solid_scale),
                (r_ref * 10.0, 0.44 * solid_scale),
            ],
        };

        for (r, mass_me) in oligarch_radii {
            if self.bodies.len() >= MAX_GPU_BODIES {
                break;
            }
            let angle = rng.random::<f64>() * 2.0 * PI;
            let v_k = (m_star / r).sqrt();
            let outside_snow = r >= r_snow;
            let (fe_f, si_f, h2o_f) = if outside_snow {
                (0.15, 0.35, 0.50)
            } else {
                (0.30, 0.66, 0.04)
            };
            let pos = DVec3::new(r * angle.cos(), 0.0, r * angle.sin());
            let vel = DVec3::new(-v_k * angle.sin(), 0.0, v_k * angle.cos());
            let el = compute_orbital_elements(pos, vel, m_star);
            let id = self.alloc_id();
            self.bodies.push(Body {
                id,
                pos,
                vel,
                acc: DVec3::ZERO,
                iron_me: mass_me * fe_f,
                silicate_me: mass_me * si_f,
                water_me: mass_me * h2o_f,
                gas_me: 0.0,
                temperature_k: disk_temperature_k(r, m_star, 0.0, 1.0, mmsn),
                excess_heat_k: 0.0,
                accretion_rate: 0.0,
                spin_angle: rng.random::<f64>() * 2.0 * PI,
                spin_rate: 1.4,
                axial_tilt: (rng.random::<f32>() - 0.5) * 0.25,
                impact_count: 0,
                last_impact_age_myr: -100.0,
                seed: rng.random::<f32>(),
                alive: true,
                semi_major_axis_au: el.semi_major_axis_au,
                eccentricity: el.eccentricity,
                inclination_deg: el.inclination_deg,
                periapsis_rad: el.periapsis_rad,
            });
        }

        self.compute_accelerations();
        self.recompute_gap_profile();
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Advance the entire solar system formation simulation by `real_dt_sec` seconds at `speed_mult`.
    ///
    /// - `speed_mult = 1.0` runs at ~0.18 Myr/s formation time and ~2.8 orbital years/s dynamical cadence.
    pub fn step(&mut self, real_dt_sec: f64, speed_mult: f64) {
        let dt_real = real_dt_sec.clamp(0.0, 0.05);
        if dt_real <= 0.0 || speed_mult <= 0.0 {
            return;
        }

        // Age visual impact flashes and stellar flare
        self.star_flare = (self.star_flare - (dt_real * 1.4) as f32).max(0.0);
        for ev in &mut self.impact_events {
            ev.age_sec += dt_real as f32;
        }
        self.impact_events.retain(|e| e.age_sec < 2.2);

        // Coupled orbital time & formation clock
        let orb_years_total = dt_real * 2.6 * speed_mult;
        let myr_total = dt_real * 0.185 * speed_mult;

        // Adaptive substeps to guarantee razor-sharp Keplerian integration for inner orbits down to 0.09 AU.
        let substeps = ((orb_years_total / 0.0085).ceil() as usize).clamp(3, 28);
        let dt_orb_code = (orb_years_total * CODE_TIME_PER_YEAR) / substeps as f64;
        let dt_myr_sub = myr_total / substeps as f64;

        for _ in 0..substeps {
            self.age_myr += dt_myr_sub;
            self.orbital_years += orb_years_total / substeps as f64;

            // 1. Update global protoplanetary gas disk photoevaporation & snow line
            self.update_disk_state();

            // 2. Symplectic Velocity Verlet kick-drift-kick
            self.verlet_substep(dt_orb_code, dt_myr_sub);

            // 3. Pebble accretion, core runaway H2/He gas capture & radiative cooling
            self.apply_accretion_and_thermal(dt_myr_sub);

            // 4. Close-encounter collisions, giant impacts & escape/starfall cleanup
            self.resolve_collisions_and_escapes();
        }

        // Compact dead bodies if any merged/escaped
        if self.bodies.iter().any(|b| !b.alive) {
            self.bodies.retain(|b| b.alive);
            // Update selected body if it was merged or lost
            if let Some(sel) = self.selected_body_id
                && !self.bodies.iter().any(|b| b.id == sel)
            {
                self.selected_body_id = None;
            }
        }

        // Recompute orbital elements & planetary gap profile for GPU rendering
        let m_star = self.config.star_mass_solar;
        for b in &mut self.bodies {
            let el = compute_orbital_elements(b.pos, b.vel, m_star);
            b.semi_major_axis_au = el.semi_major_axis_au;
            b.eccentricity = el.eccentricity;
            b.inclination_deg = el.inclination_deg;
            b.periapsis_rad = el.periapsis_rad;
            b.spin_angle = (b.spin_angle + b.spin_rate * dt_real * speed_mult.sqrt()) % (2.0 * PI);
        }
        self.recompute_gap_profile();
    }

    fn update_disk_state(&mut self) {
        let tau = self.config.disk_lifetime_myr.max(0.8);
        // Viscous decay followed by rapid inside-out FUV/EUV photoevaporative clearing after ~1.3 * tau.
        let viscous = (-self.age_myr / tau).exp();
        let photoevap_cutoff = 1.0 / (1.0 + ((self.age_myr - 1.45 * tau) / (0.22 * tau)).exp());
        self.gas_fraction = (viscous * photoevap_cutoff).clamp(0.0, 1.0);
        if self.gas_fraction < 0.002 {
            self.gas_fraction = 0.0;
        }

        self.snow_line = snow_line_au(
            self.config.star_mass_solar,
            self.age_myr,
            self.gas_fraction,
            self.config.disk_mass_mmsn,
        );
    }

    /// Sample local normalized gas density factor (0..1) from the carved Kanagawa gap profile.
    pub fn sample_gap_factor(&self, r_au: f64) -> f64 {
        let ln_min = GAP_R_MIN.ln();
        let ln_max = GAP_R_MAX.ln();
        let u = ((r_au.clamp(GAP_R_MIN, GAP_R_MAX).ln() - ln_min) / (ln_max - ln_min))
            * (GAP_BINS - 1) as f64;
        let i0 = (u.floor() as usize).min(GAP_BINS - 2);
        let frac = u - i0 as f64;
        let g0 = self.gap_profile[i0] as f64;
        let g1 = self.gap_profile[i0 + 1] as f64;
        g0 + (g1 - g0) * frac
    }

    fn recompute_gap_profile(&mut self) {
        let ln_min = GAP_R_MIN.ln();
        let ln_max = GAP_R_MAX.ln();
        let m_star = self.config.star_mass_solar;
        let alpha = 3e-3_f64; // Shakura-Sunyaev disk viscosity

        for i in 0..GAP_BINS {
            let u = i as f64 / (GAP_BINS - 1) as f64;
            let r = (ln_min + u * (ln_max - ln_min)).exp();
            let mut factor = 1.0_f64;

            for b in &self.bodies {
                if !b.alive {
                    continue;
                }
                let m_me = b.total_mass_me();
                if m_me < 4.5 {
                    continue;
                }
                let rp = b.pos.xz().length().max(0.08);
                let h_r = disk_aspect_ratio(
                    rp,
                    m_star,
                    self.age_myr,
                    self.gas_fraction.max(0.05),
                    self.config.disk_mass_mmsn,
                );
                let q = (m_me * EARTH_MASS_IN_SOLAR) / m_star;
                // Kanagawa et al. (2015) gap depth parameter K = q^2 * (H/r)^-5 * alpha^-1
                let k_param = q * q * h_r.powi(-5) / alpha;
                let depth_min = 1.0 / (1.0 + 0.04 * k_param);
                let rh = hill_radius_au(rp, m_me, m_star);
                let half_width = (2.1 * rh + 0.85 * h_r * rp).max(0.08 * rp);
                let dr = (r - rp) / half_width;
                let profile = 1.0 - (1.0 - depth_min) * (-0.5 * dr * dr).exp();
                factor *= profile;
            }
            self.gap_profile[i] = factor.clamp(0.04, 1.0) as f32;
        }
    }

    fn compute_accelerations(&mut self) {
        let m_star = self.config.star_mass_solar;
        let eps2 = 1.0e-8_f64; // 0.0001 AU softening
        let n = self.bodies.len();

        // Central star gravity first
        for b in &mut self.bodies {
            if !b.alive {
                b.acc = DVec3::ZERO;
                continue;
            }
            let r2 = b.pos.length_squared() + eps2;
            let inv_r3 = 1.0 / (r2 * r2.sqrt());
            b.acc = -m_star * inv_r3 * b.pos;
        }

        // Mutual pairwise N-body self-gravity (exact O(N^2) in f64; N <= 256 -> <= 32k pairs)
        for i in 0..n {
            if !self.bodies[i].alive {
                continue;
            }
            let pi = self.bodies[i].pos;
            let mi = self.bodies[i].total_mass_solar();
            for j in (i + 1)..n {
                if !self.bodies[j].alive {
                    continue;
                }
                let diff = self.bodies[j].pos - pi;
                let r2 = diff.length_squared() + eps2;
                let inv_r3 = 1.0 / (r2 * r2.sqrt());
                let mj = self.bodies[j].total_mass_solar();

                self.bodies[i].acc += (mj * inv_r3) * diff;
                self.bodies[j].acc -= (mi * inv_r3) * diff;
            }
        }
    }

    fn verlet_substep(&mut self, dt_orb: f64, dt_myr: f64) {
        let half_dt = 0.5 * dt_orb;

        // First half kick + drift
        for b in &mut self.bodies {
            if !b.alive {
                continue;
            }
            b.vel += b.acc * half_dt;
            b.pos += b.vel * dt_orb;
        }

        // Recompute gravitational forces at updated positions
        self.compute_accelerations();

        // Second half kick
        for b in &mut self.bodies {
            if !b.alive {
                continue;
            }
            b.vel += b.acc * half_dt;
        }

        // Gas-disk aerodynamic damping + Type I / Type II planetary migration
        if self.gas_fraction > 0.002 {
            self.apply_gas_disk_torques(dt_myr);
        }
    }

    fn apply_gas_disk_torques(&mut self, dt_myr: f64) {
        let m_star = self.config.star_mass_solar;
        let gas = self.gas_fraction;
        let mmsn = self.config.disk_mass_mmsn;
        let mig_strength = self.config.migration_strength;
        let is_grand_tack = self.config.scenario == ScenarioId::GrandTack;

        // Check if Grand Tack outer resonant pair has formed (2+ giants > 35 M_earth)
        let giants_formed = if is_grand_tack {
            self.bodies
                .iter()
                .filter(|b| b.alive && b.total_mass_me() > 35.0)
                .count()
        } else {
            0
        };

        for b in &mut self.bodies {
            if !b.alive {
                continue;
            }
            let r_xz = (b.pos.x * b.pos.x + b.pos.z * b.pos.z).sqrt().max(0.08);
            let inv_r = 1.0 / r_xz;
            let r_hat_x = b.pos.x * inv_r;
            let r_hat_z = b.pos.z * inv_r;
            let t_hat_x = -r_hat_z;
            let t_hat_z = r_hat_x;

            let v_k = (m_star / r_xz).sqrt();
            let h_r = disk_aspect_ratio(r_xz, m_star, self.age_myr, gas, mmsn);
            let m_me = b.total_mass_me();

            // Local gas surface density relative to 1 AU MMSN
            let sigma_rel = gas * mmsn * r_xz.powf(-1.0) * (-r_xz / 32.0).exp();

            // 1. Eccentricity & inclination damping (Tanaka & Ward 2004 tidal wave damping + gas drag)
            let v_r = b.vel.x * r_hat_x + b.vel.z * r_hat_z;
            let v_t = b.vel.x * t_hat_x + b.vel.z * t_hat_z;

            // Stronger damping for both small planetesimals (aerodynamic drag) and embryos (tidal waves)
            let damp_rate =
                sigma_rel * (0.45 + 0.35 * (m_me / 1.0).clamp(0.05, 8.0).powf(0.45)) / (h_r / 0.05);
            let damp_frac = (1.0 - (-damp_rate * dt_myr).exp()).clamp(0.0, 0.25);

            // Damp radial velocity toward 0, vertical velocity toward 0, tangential velocity toward v_K
            let new_v_r = v_r * (1.0 - damp_frac);
            let new_v_y = b.vel.y * (1.0 - damp_frac * 1.15);
            let new_v_t = v_t + (v_k - v_t) * damp_frac * 0.65;

            b.vel.x = new_v_r * r_hat_x + new_v_t * t_hat_x;
            b.vel.z = new_v_r * r_hat_z + new_v_t * t_hat_z;
            b.vel.y = new_v_y;

            // 2. Type I -> Type II planetary migration torque (changes specific angular momentum)
            if mig_strength > 0.0 && m_me > 0.35 {
                let q = (m_me * EARTH_MASS_IN_SOLAR) / m_star;
                let k_param = q * q * h_r.powi(-5) / 3e-3;
                let gap_factor = 1.0 / (1.0 + 0.04 * k_param);

                // Type I migration rate peaks for ~2-15 M_earth cores, then slows into Type II via gap_factor.
                let type_i_rate = 0.11 * sigma_rel * (m_me / 10.0).min(2.0) * gap_factor;
                let type_ii_rate = 0.055 * gas * (1.0 - gap_factor);
                let mut mig_rate = (type_i_rate + type_ii_rate) * mig_strength;

                // Inner magnetospheric cavity trap prevents planets falling straight into the star
                let inner_cavity = match self.config.scenario {
                    ScenarioId::CompactSuperEarths => 0.11,
                    ScenarioId::HotJupiter => 0.14,
                    _ => 0.30,
                };
                if r_xz < inner_cavity * 1.4 {
                    // Corotation/cavity torque halts migration cleanly at the inner edge!
                    let brake = ((r_xz - inner_cavity) / (0.4 * inner_cavity)).clamp(-0.6, 1.0);
                    mig_rate *= brake;
                }

                // Grand Tack: once Jupiter+Saturn both form and Jupiter reaches ~1.8-2.6 AU,
                // resonant 3:2 torque reverses migration gently outward back to ~4.8-5.5 AU!
                if is_grand_tack && giants_formed >= 2 && m_me > 35.0 && r_xz < 4.6 {
                    mig_rate = -0.14 * gas * mig_strength;
                }

                // Apply tangential specific torque: da/a = -mig_rate * dt -> dv_t/v_t = -0.5 * mig_rate * dt
                let dv_t = -0.5 * v_k * (mig_rate * dt_myr).clamp(-0.04, 0.04);
                b.vel.x += dv_t * t_hat_x;
                b.vel.z += dv_t * t_hat_z;
            }
        }
    }

    fn apply_accretion_and_thermal(&mut self, dt_myr: f64) {
        let m_star = self.config.star_mass_solar;
        let gas = self.gas_fraction;
        let mmsn = self.config.disk_mass_mmsn;
        let z = self.config.metallicity;
        let r_snow = self.snow_line;

        // Detect innermost outer giant core that has reached pebble isolation mass (Kruijer et al. pebble barrier!).
        // Once a giant core beyond `r_snow` exceeds ~11 M_earth, its pressure bump traps inward-drifting
        // icy pebbles outside its orbit, keeping inner rocky planets dry and terrestrial!
        let mut pebble_barrier_r: Option<f64> = None;
        for b in &self.bodies {
            if !b.alive {
                continue;
            }
            let r = b.pos.xz().length();
            if r < r_snow * 0.9 {
                continue;
            }
            let h_r = disk_aspect_ratio(r, m_star, self.age_myr, gas.max(0.05), mmsn);
            let m_iso = (12.0 * (h_r / 0.05).powi(3) * m_star).clamp(8.0, 20.0);
            if b.solid_mass_me() >= m_iso * 0.85 || b.total_mass_me() >= 18.0 {
                pebble_barrier_r = Some(match pebble_barrier_r {
                    Some(prev) => prev.min(r),
                    None => r,
                });
            }
        }

        // Pre-sample gap factors so we don't borrow `self` while mutating `self.bodies`.
        let gap_factors: Vec<f64> = self
            .bodies
            .iter()
            .map(|b| self.sample_gap_factor(b.pos.xz().length()))
            .collect();

        for (idx, b) in self.bodies.iter_mut().enumerate() {
            if !b.alive {
                continue;
            }
            let r = b.pos.xz().length().max(0.08);
            let h_r = disk_aspect_ratio(r, m_star, self.age_myr, gas.max(0.05), mmsn);
            let m_solid = b.solid_mass_me();
            let m_total = b.total_mass_me();

            let mut dm_solid = 0.0_f64;
            let mut dm_gas = 0.0_f64;

            if gas > 0.01 {
                // 1. PEBBLE ACCRETION (Lambrechts & Johansen 2012/2014 + Birnstiel fragmentation barrier!)
                // Only bodies above the pebble-accretion onset mass (~0.08 M_earth) enter efficient
                // Hill-regime pebble capture; smaller planetesimals stay in the slow ballistic regime.
                // Furthermore, dry silicate pebbles inside the snow line fragment at low velocities
                // (small Stokes number), so inner rocky worlds grow primarily via N-body Giant Impacts,
                // whereas icy pebbles outside the snow line rapidly grow giant planet cores to M_iso!
                let m_iso =
                    (13.5 * (h_r / 0.05).powi(3) * m_star * (0.85 + 0.22 * z)).clamp(4.0, 22.0);
                let outside_snow = r >= r_snow;

                // Kruijer et al. (2017) Jupiter pebble barrier: once an outer giant core reaches M_iso,
                // its pressure bump blocks inward icy pebble drift to the inner solar system!
                let barrier_atten = match pebble_barrier_r {
                    Some(rb) if r < rb * 0.92 => 0.06,
                    _ => 1.0,
                };

                // Smooth onset threshold: tiny planetesimals (< 0.14 M_earth) barely accrete pebbles
                // while oligarchic proto-cores (> 0.35 M_earth) enter full Hill-regime runaway!
                let onset = if m_solid < 0.10 {
                    0.012
                } else {
                    ((m_solid - 0.10) / 0.28).clamp(0.012, 1.0).powi(2)
                };

                if m_solid < m_iso {
                    let regime_eff = if outside_snow {
                        // Sticky water-ice pebbles: high Stokes number -> rapid core growth!
                        2.15
                    } else if self.config.scenario == ScenarioId::CompactSuperEarths {
                        // Compact M-dwarf inner disk has denser pebble flux
                        0.95
                    } else {
                        // Dry fragile silicate pebbles inside snow line: modest pebble efficiency
                        0.32
                    };
                    let radial_flux = (r / 5.0).powf(-0.48) * (-r / 36.0).exp().max(0.18);
                    let pebble_supply =
                        gas.powf(0.8) * mmsn * z * regime_eff * radial_flux * barrier_atten * onset;
                    // Hill-regime pebble capture scales as M^(2/3)
                    let growth_rate = 1.65 * pebble_supply * m_solid.max(0.01).powf(0.66);
                    dm_solid = (growth_rate * dt_myr).min((m_iso - m_solid).max(0.0));

                    if dm_solid > 0.0 {
                        if outside_snow {
                            b.iron_me += dm_solid * 0.14;
                            b.silicate_me += dm_solid * 0.34;
                            b.water_me += dm_solid * 0.52;
                        } else {
                            b.iron_me += dm_solid * 0.31;
                            b.silicate_me += dm_solid * 0.684;
                            b.water_me += dm_solid * 0.006;
                        }
                    }
                }

                // 2. CORE ACCRETION -> KELVIN-HELMHOLTZ COOLING -> RUNAWAY H2/He GAS CAPTURE
                // Pollack et al. (1996) / Ikoma et al.: once a core exceeds ~7.5 M_earth before
                // photoevaporation clears the disk, envelope cooling accelerates into runaway gas capture!
                let core_after = b.solid_mass_me();
                let critical_core = 7.5_f64;
                if core_after >= critical_core {
                    let local_gap = gap_factors[idx];
                    let radial_gas =
                        gas * mmsn * (r / 5.2).powf(-0.65) * (-r / 22.0).exp().max(0.08);
                    // Local Hill feeding-zone mass cap peaks around Jupiter-Saturn distances (4-12 AU)
                    // and drops in the cold outer disk (Uranus/Neptune stay as Ice Giants!).
                    let outer_ice_giant_limit = if r > 13.5 {
                        (26.0 * (13.5 / r).powf(0.8)).clamp(12.0, 32.0)
                    } else {
                        (310.0 * mmsn * (5.2 / r.max(1.5)).powf(0.32)).clamp(85.0, 950.0)
                    };

                    if b.total_mass_me() < outer_ice_giant_limit {
                        let gas_to_core = b.gas_me / core_after.max(1.0);
                        let kh_rate = 6.2 * (core_after / 9.5).powf(3.0) * radial_gas;
                        let runaway_rate = if gas_to_core > 0.22 {
                            // Hydrodynamic runaway H2/He capture bounded by gap depletion & feeding cap
                            420.0 * radial_gas * local_gap.powf(0.45) * (m_total / 15.0).powf(0.55)
                        } else {
                            0.0
                        };
                        let cap_taper = ((outer_ice_giant_limit - b.total_mass_me())
                            / (0.22 * outer_ice_giant_limit))
                            .clamp(0.0, 1.0);
                        dm_gas = ((kh_rate + runaway_rate) * cap_taper * dt_myr).max(0.0);
                        b.gas_me += dm_gas;
                    }
                }
            }

            // 3. THERMAL EVOLUTION: equilibrium temperature + accretion luminosity + magma-ocean cooling
            let dm_tot = dm_solid + dm_gas;
            b.accretion_rate = if dt_myr > 1e-9 { dm_tot / dt_myr } else { 0.0 };

            // Accretion heats newborn giants & actively bombarded cores
            let accretion_heat = (b.accretion_rate * 12.0).min(1900.0);
            if accretion_heat > b.excess_heat_k {
                b.excess_heat_k =
                    b.excess_heat_k + (accretion_heat - b.excess_heat_k) * (dt_myr * 2.5).min(1.0);
            }

            // Radiative cooling of magma oceans & Kelvin-Helmholtz contraction of young giants
            // Smaller rocky worlds cool faster (~2-4 Myr); giant planets retain internal heat longer (~15-30 Myr).
            let cooling_tau_myr = if b.gas_me > 15.0 {
                18.0
            } else {
                2.2 + 1.8 * b.total_mass_me().clamp(0.05, 10.0).cbrt()
            };
            b.excess_heat_k *= (-dt_myr / cooling_tau_myr).exp();
            if b.excess_heat_k < 1.0 {
                b.excess_heat_k = 0.0;
            }

            let t_eq = disk_temperature_k(r, m_star, self.age_myr, gas, mmsn);
            b.temperature_k = (t_eq.powi(4) + b.excess_heat_k.powi(4)).powf(0.25);
        }
    }

    fn resolve_collisions_and_escapes(&mut self) {
        let m_star = self.config.star_mass_solar;
        let n = self.bodies.len();

        // Check starfall and hyperbolic ejections
        for b in &mut self.bodies {
            if !b.alive {
                continue;
            }
            let r = b.pos.length();
            if r < 0.075 {
                b.alive = false;
                self.accreted_by_star_count += 1;
                self.star_flare = (self.star_flare + 0.55).min(1.8);
                continue;
            }
            if r > 78.0 {
                let energy = 0.5 * b.vel.length_squared() - m_star / r;
                if energy > 0.0 {
                    b.alive = false;
                    self.ejected_count += 1;
                }
            }
        }

        // Pairwise collision detection using Kokubo-Ida radius expansion (accelerates real-time mergers
        // while keeping collision radius strictly smaller than the Hill sphere so gravitational scattering works!).
        let expansion = if self.gas_fraction > 0.08 { 18.0 } else { 44.0 };

        for i in 0..n {
            if !self.bodies[i].alive {
                continue;
            }
            for j in (i + 1)..n {
                if !self.bodies[j].alive {
                    continue;
                }
                let diff = self.bodies[j].pos - self.bodies[i].pos;
                let dist2 = diff.length_squared();

                // Quick bounding filter before sqrt
                if dist2 > 0.35 {
                    continue;
                }

                let ri_phys =
                    self.bodies[i].physical_radius_earth() * crate::units::EARTH_RADIUS_IN_AU;
                let rj_phys =
                    self.bodies[j].physical_radius_earth() * crate::units::EARTH_RADIUS_IN_AU;
                let ri_hill = hill_radius_au(
                    self.bodies[i].pos.length(),
                    self.bodies[i].total_mass_me(),
                    m_star,
                );
                let rj_hill = hill_radius_au(
                    self.bodies[j].pos.length(),
                    self.bodies[j].total_mass_me(),
                    m_star,
                );

                // Collision capture radius: enhanced physical radius capped at 0.38 * Hill radius
                let ri_coll = (ri_phys * expansion)
                    .max(0.008)
                    .min((ri_hill * 0.38).max(0.008));
                let rj_coll = (rj_phys * expansion)
                    .max(0.008)
                    .min((rj_hill * 0.38).max(0.008));
                let sum_r = ri_coll + rj_coll;

                if dist2 < sum_r * sum_r {
                    self.merge_bodies(i, j);
                    if !self.bodies[i].alive {
                        break;
                    }
                }
            }
        }
    }

    fn merge_bodies(&mut self, i: usize, j: usize) {
        let mi = self.bodies[i].total_mass_me();
        let mj = self.bodies[j].total_mass_me();
        let (big, small) = if mi >= mj { (i, j) } else { (j, i) };

        let b_pos = self.bodies[big].pos;
        let b_vel = self.bodies[big].vel;
        let s_pos = self.bodies[small].pos;
        let s_vel = self.bodies[small].vel;

        let m_big = self.bodies[big].total_mass_me();
        let m_small = self.bodies[small].total_mass_me();
        let m_tot = (m_big + m_small).max(1e-9);

        // Conserve center of mass and linear momentum exactly!
        let new_pos = (b_pos * m_big + s_pos * m_small) / m_tot;
        let new_vel = (b_vel * m_big + s_vel * m_small) / m_tot;

        // Relative impact velocity & impact energy -> magma ocean heating!
        let v_rel = (b_vel - s_vel).length();
        let mass_ratio = (m_small / m_big.max(1e-9)).clamp(0.0, 1.0);
        let impact_temp_boost =
            (550.0 + 3600.0 * mass_ratio.sqrt() * (0.5 + 1.8 * v_rel)).min(4200.0);

        // High-energy giant impacts on rocky bodies can partially blow off tenuous primordial gas envelopes.
        let gas_retention = if m_tot < 8.0 && mass_ratio > 0.25 {
            0.45
        } else {
            0.95
        };

        let s_iron = self.bodies[small].iron_me;
        let s_silicate = self.bodies[small].silicate_me;
        let s_water = self.bodies[small].water_me;
        let s_gas = self.bodies[small].gas_me;
        let s_impacts = self.bodies[small].impact_count;
        let small_id = self.bodies[small].id;
        let big_id = self.bodies[big].id;

        {
            let target = &mut self.bodies[big];
            target.pos = new_pos;
            target.vel = new_vel;
            target.iron_me += s_iron;
            target.silicate_me += s_silicate;
            target.water_me += s_water;
            target.gas_me = (target.gas_me + s_gas) * gas_retention;
            target.impact_count += s_impacts + 1;
            target.last_impact_age_myr = self.age_myr;
            target.excess_heat_k = (target.excess_heat_k + impact_temp_boost).min(4200.0);
            // Giant impacts spin up the survivor
            target.spin_rate = (target.spin_rate + 0.6 * mass_ratio).min(4.5);
        }
        self.bodies[small].alive = false;
        self.total_impacts += 1;

        // If user was inspecting the smaller impactor, seamlessly follow the merged survivor!
        if self.selected_body_id == Some(small_id) {
            self.selected_body_id = Some(big_id);
        }

        // Emit visual shockwave & GPU magma ejecta for significant collisions!
        if m_small >= 0.025 || m_tot >= 0.12 {
            if m_tot >= 0.15 {
                self.last_major_impact_myr = self.age_myr;
            }
            let intensity = (0.45 + 0.42 * (1.0 + m_small * 8.0).ln()).clamp(0.45, 2.5) as f32;
            let radius_au = (0.14 + 0.18 * (1.0 + m_tot).ln()).clamp(0.14, 0.95) as f32;
            self.impact_events.push(ImpactEvent {
                pos: new_pos,
                vel: new_vel,
                intensity,
                radius_au,
                age_sec: 0.0,
                ejecta_spawned: false,
            });
            if self.impact_events.len() > 16 {
                self.impact_events.remove(0);
            }
        }
    }

    pub fn current_epoch(&self) -> FormationEpoch {
        let has_giant = self
            .bodies
            .iter()
            .any(|b| b.alive && b.total_mass_me() >= 18.0);
        if self.age_myr < 0.75 && self.gas_fraction > 0.76 {
            FormationEpoch::ProtostellarCollapse
        } else if self.gas_fraction > 0.24 && !has_giant {
            FormationEpoch::PebbleAccretion
        } else if self.gas_fraction > 0.06 {
            FormationEpoch::GiantFormation
        } else if self.age_myr < 32.0 || (self.age_myr - self.last_major_impact_myr) < 7.5 {
            FormationEpoch::GiantImpactEra
        } else {
            FormationEpoch::MatureSystem
        }
    }

    pub fn body_by_id(&self, id: u32) -> Option<&Body> {
        self.bodies.iter().find(|b| b.alive && b.id == id)
    }

    pub fn snapshot(&self) -> SystemTelemetry {
        let epoch = self.current_epoch();
        let m_star = self.config.star_mass_solar;
        let l_eff = effective_luminosity(m_star, self.age_myr, self.gas_fraction);
        let t_star = star_effective_temp_k(m_star, self.age_myr);

        // Assign clean astronomical designations (`Accreto b`, `c`, `d`, ...) to major planets (> 0.12 M_earth) sorted by semi-major axis!
        let mut major_indices: Vec<usize> = self
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| b.alive && b.total_mass_me() >= 0.12)
            .map(|(idx, _)| idx)
            .collect();
        major_indices.sort_by(|&a, &b| {
            self.bodies[a]
                .semi_major_axis_au
                .total_cmp(&self.bodies[b].semi_major_axis_au)
        });

        let mut planet_count = 0usize;
        let mut gas_giant_count = 0usize;
        let mut ice_giant_count = 0usize;
        let mut rocky_planet_count = 0usize;

        let make_snapshot = |b: &Body, rank: Option<usize>| -> PlanetSnapshot {
            let kind = b.classify();
            let total = b.total_mass_me().max(1e-9);
            let label = match rank {
                Some(r) if r < 25 => {
                    let letter = (b'b' + r as u8) as char;
                    format!("Accreto {letter}")
                }
                _ => format!("Embryo #{:03}", b.id),
            };
            let in_hz = b.semi_major_axis_au >= self.hz_inner
                && b.semi_major_axis_au <= self.hz_outer
                && matches!(
                    kind,
                    BodyKind::Terrestrial
                        | BodyKind::OceanWorld
                        | BodyKind::SuperEarth
                        | BodyKind::MagmaWorld
                );
            PlanetSnapshot {
                id: b.id,
                label,
                kind,
                kind_label: kind.label().to_string(),
                mass_me: b.total_mass_me(),
                mass_mj: b.total_mass_me() / EARTH_MASSES_PER_JUPITER,
                radius_re: b.physical_radius_earth(),
                semi_major_axis_au: b.semi_major_axis_au,
                eccentricity: b.eccentricity,
                inclination_deg: b.inclination_deg,
                temperature_k: b.temperature_k,
                iron_pct: 100.0 * b.iron_me / total,
                silicate_pct: 100.0 * b.silicate_me / total,
                water_pct: 100.0 * b.water_me / total,
                gas_pct: 100.0 * b.gas_me / total,
                impact_count: b.impact_count,
                in_habitable_zone: in_hz,
                x: b.pos.x,
                z: b.pos.z,
            }
        };

        let mut rank_map = std::collections::HashMap::with_capacity(major_indices.len());
        for (rank, &idx) in major_indices.iter().enumerate() {
            let b = &self.bodies[idx];
            rank_map.insert(b.id, rank);
            planet_count += 1;
            match b.classify() {
                BodyKind::GasGiant => gas_giant_count += 1,
                BodyKind::IceGiant => ice_giant_count += 1,
                BodyKind::Terrestrial
                | BodyKind::OceanWorld
                | BodyKind::SuperEarth
                | BodyKind::MagmaWorld => {
                    rocky_planet_count += 1;
                }
                _ => {}
            }
        }

        let mut chart_bodies: Vec<PlanetSnapshot> = self
            .bodies
            .iter()
            .filter(|b| b.alive && b.total_mass_me() >= 0.015)
            .map(|b| make_snapshot(b, rank_map.get(&b.id).copied()))
            .collect();
        chart_bodies.sort_by(|a, b| a.semi_major_axis_au.total_cmp(&b.semi_major_axis_au));

        let selected_body = self
            .selected_body_id
            .and_then(|id| self.body_by_id(id))
            .map(|b| make_snapshot(b, rank_map.get(&b.id).copied()));

        SystemTelemetry {
            scenario: self.config.scenario,
            scenario_label: self.config.scenario.label().to_string(),
            epoch,
            epoch_label: epoch.roman_label().to_string(),
            epoch_summary: epoch.summary().to_string(),
            age_myr: self.age_myr,
            orbital_years: self.orbital_years,
            gas_fraction: self.gas_fraction,
            snow_line_au: self.snow_line,
            hz_inner_au: self.hz_inner,
            hz_outer_au: self.hz_outer,
            star_mass_solar: m_star,
            star_temp_k: t_star,
            star_luminosity_solar: l_eff,
            active_bodies: self.bodies.iter().filter(|b| b.alive).count(),
            planet_count,
            gas_giant_count,
            ice_giant_count,
            rocky_planet_count,
            total_impacts: self.total_impacts,
            ejected_count: self.ejected_count,
            accreted_by_star_count: self.accreted_by_star_count,
            selected_id: self.selected_body_id,
            selected_body,
            chart_bodies,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_analog_forms_gas_giants_and_rocky_planets_over_time() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        assert!(sim.bodies.len() > 180);
        assert_eq!(sim.current_epoch(), FormationEpoch::ProtostellarCollapse);

        // Simulate ~12 Myr of formation in steps
        for _ in 0..800 {
            sim.step(0.05, 1.6);
        }
        let snap = sim.snapshot();
        assert!(
            snap.age_myr > 10.0,
            "expected >10 Myr elapsed, got {}",
            snap.age_myr
        );
        assert!(
            snap.gas_fraction < 0.15,
            "gas disk should have largely dispersed, got {}",
            snap.gas_fraction
        );
        let summary: Vec<String> = snap
            .chart_bodies
            .iter()
            .filter(|b| b.mass_me >= 0.08)
            .map(|b| {
                format!(
                    "{}({:?} a={:.2}AU m={:.2}Me gas={:.0}%)",
                    b.label, b.kind, b.semi_major_axis_au, b.mass_me, b.gas_pct
                )
            })
            .collect();
        assert!(
            snap.gas_giant_count >= 1,
            "solar analog should form true gas giants (>45 M_earth) beyond snow line; got gas={}, ice={}, planets={}, ejected={}, starfall={}, bodies={:?}",
            snap.gas_giant_count,
            snap.ice_giant_count,
            snap.planet_count,
            snap.ejected_count,
            snap.accreted_by_star_count,
            summary
        );
        assert!(
            snap.ice_giant_count >= 1,
            "solar analog should form outer ice giants; got gas={}, ice={}",
            snap.gas_giant_count,
            snap.ice_giant_count
        );
        assert!(
            snap.planet_count <= 45,
            "solar analog should consolidate into distinct planets rather than 100+ runaway embryos; got {}",
            snap.planet_count
        );
        assert!(
            snap.rocky_planet_count >= 1,
            "solar analog should retain rocky planets inside snow line"
        );
        assert!(
            snap.total_impacts > 0,
            "planetesimals/embryos should collide & accrete"
        );
    }

    #[test]
    fn metal_poor_disk_suppresses_gas_giant_runaway() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::MetalPoorRocky));
        for _ in 0..550 {
            sim.step(0.05, 1.6);
        }
        let snap = sim.snapshot();
        assert_eq!(
            snap.gas_giant_count, 0,
            "metal-poor low-mass disk should not form massive gas giants, got {}",
            snap.gas_giant_count
        );
    }

    #[test]
    fn massive_planet_carves_deep_kanagawa_gap() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        // Place a Jupiter-mass planet at 5.2 AU
        sim.bodies[0].pos = DVec3::new(5.2, 0.0, 0.0);
        sim.bodies[0].gas_me = 300.0;
        sim.bodies[0].silicate_me = 10.0;
        sim.recompute_gap_profile();

        let gap_at_jup = sim.sample_gap_factor(5.2);
        let gap_far = sim.sample_gap_factor(1.0);
        assert!(
            gap_at_jup < 0.25,
            "Jupiter at 5.2 AU should carve a deep gap (<0.25), got {gap_at_jup}"
        );
        assert!(
            gap_far > 0.9,
            "Disk at 1.0 AU should remain unperturbed (>0.9), got {gap_far}"
        );
    }
}
