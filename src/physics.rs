//! Core f64 astrophysics engine for real-time solar system formation.
//!
//! Combines:
//! 1. Right-handed (+Y prograde) forward force-gradient and Verlet integration with stellar indirect
//!    acceleration (-sum G m_j r_j / r_j^3), reduced mass (M_star + m_i), and adaptive inner-orbit substeps.
//! 2. Coupled 128-bin conservative 1D Eulerian `DiskGrid` (Sigma_g Thomas viscous diffusion +
//!    Owen-Clarke-Ercolano photoevaporation + Sigma_p Birnstiel/upwind pebble drift + Kanagawa gaps).
//! 3. Conservative Ormel-Liu / Lambrechts-Johansen pebble accretion + hydrostatic envelopes ->
//!    cooling-limited envelope contraction -> Tanigawa-Tanaka gap-limited runaway gas capture.
//! 4. Parameterized asymmetric disk torques, cavity trapping and a compact-orbit spacing brake.
//! 5. Physical-contact Leinhardt & Stewart (2012) giant impacts (mergers + hit-and-run mantle stripping)
//!    and an approximate XUV envelope-loss model.

mod body;
mod collisions;
mod evolution;
#[cfg(not(target_arch = "wasm32"))]
pub mod experiments;
mod forward;
mod growth;
mod migration;
mod naming;
pub(crate) mod orrery;
mod recording;
mod seeding;
mod snapshot;
mod stability;
mod torques;

use crate::diagnostics::Monitor;
use crate::disk::{DiskBounds, DiskGrid, DiskPerturber, GRID_BINS};
use crate::history::{Encounter, History};
use crate::resonance::Resonances;
use crate::scenarios::{FormationModel, PhysicsVersion, ScenarioId, SimConfig, StarArchitecture};
use crate::units::{
    CO2_ICE_LINE_K, CODE_TIME_PER_YEAR, EARTH_MASS_IN_SOLAR, EARTH_MASSES_PER_JUPITER,
    EARTH_RADIUS_IN_AU, PlanetScaleMode, SNOW_LINE_TEMP_K, adaptive_zoom_scale,
    artymowicz_lubow_cavity_au, artymowicz_lubow_outer_trunc_au, combined_effective_luminosity,
    compute_orbital_elements, effective_luminosity, hill_radius_au, holman_wiegert_ptype_crit_au,
    multi_star_habitable_zone_au, planet_radius_earth, star_effective_temp_k, star_radius_au,
    visual_radius_au,
};
use glam::{DVec3, Vec3Swizzles};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde::Serialize;
use std::f64::consts::PI;

/// Maximum macro-bodies uploaded to GPU storage buffers.
pub const MAX_GPU_BODIES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BodyKind {
    Planetesimal,
    Embryo,
    MagmaWorld,
    Terrestrial,
    OceanWorld,
    SuperEarth,
    SubNeptune,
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
            Self::SubNeptune => 6,
            Self::IceGiant => 7,
            Self::GasGiant => 8,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Planetesimal => "Planetesimal",
            Self::Embryo => "Planetary Embryo",
            Self::MagmaWorld => "Molten Magma World",
            Self::Terrestrial => "Rocky Terrestrial",
            Self::OceanWorld => "Volatile-rich World",
            Self::SuperEarth => "Super-Earth",
            Self::SubNeptune => "Sub-Neptune",
            Self::IceGiant => "Ice Giant",
            Self::GasGiant => "Gas Giant",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormationEpoch {
    EarlyDisk,
    PebbleAccretion,
    GiantFormation,
    DiskClearing,
    GiantImpactEra,
    MatureSystem,
}

impl FormationEpoch {
    pub fn roman_label(self) -> &'static str {
        match self {
            Self::EarlyDisk => "I · Early T-Tauri Disk",
            Self::PebbleAccretion => "II · Pebble Accretion",
            Self::GiantFormation => "III · Giant Planet Growth",
            Self::DiskClearing => "III · Disk Clearing",
            Self::GiantImpactEra => "IV · Giant Impact Era",
            Self::MatureSystem => "V · Mature System",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::EarlyDisk => {
                "The disk is rich in gas and dust. Beyond the snow line, water can freeze onto grains, adding solid material for growing planets."
            }
            Self::PebbleAccretion => {
                "Gas drag brings pebbles inward. Larger embryos can capture more of the passing solids. Watch which ones pull ahead."
            }
            Self::GiantFormation => {
                "The disk still contains gas. Massive cores can capture an envelope and carve gaps that change how nearby planets move."
            }
            Self::DiskClearing => {
                "Most of the gas has dispersed. Without a giant in this system, look for smaller worlds that keep their rocky cores as the disk thins."
            }
            Self::GiantImpactEra => {
                "With little gas left to settle their orbits, neighbouring worlds can cross paths, collide or scatter each other."
            }
            Self::MatureSystem => {
                "Growth has slowed. Compare the surviving planets’ masses and spacing. Further encounters are still possible."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, bitcode::Encode, bitcode::Decode)]
#[serde(rename_all = "kebab-case")]
pub enum MoonOrigin {
    ImpactForged,
    CircumplanetaryDisk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, bitcode::Encode, bitcode::Decode)]
#[serde(rename_all = "kebab-case")]
pub enum MoonComposition {
    Rocky,
    Volcanic,
    Icy,
    HazyTitan,
}

#[derive(Debug, Clone, Serialize, bitcode::Encode, bitcode::Decode)]
pub struct Moon {
    pub name_suffix: String,
    pub radius_re: f64,
    pub orbit_rp: f64,
    pub period_days: f64,
    #[serde(skip)]
    pub(crate) free_orbit_au: Option<f64>,
    #[serde(skip)]
    pub(crate) phase: f64,
    pub origin: MoonOrigin,
    pub composition: MoonComposition,
    pub seed: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeltSnapshot {
    pub label: &'static str,
    pub inner_au: f64,
    pub outer_au: f64,
    pub center_au: f64,
    pub count: usize,
    pub total_mass_me: f64,
    pub icy_frac: f64,
}

/// Signed displacement estimated from the applied tangential disk kicks.
/// This circular-orbit approximation excludes scattering and post-gas changes.
#[derive(Debug, Clone, Default, bitcode::Encode, bitcode::Decode)]
pub struct MigrationHistory {
    inward_au: f64,
    peak_inward_au: f64,
    pub reversal_au: f64,
}

impl MigrationHistory {
    fn record(&mut self, inward_au: f64, gas_fraction: f64) {
        if gas_fraction <= 0.05 {
            return;
        }
        self.inward_au += inward_au;
        self.peak_inward_au = self.peak_inward_au.max(self.inward_au);
        if self.peak_inward_au >= 0.5 {
            self.reversal_au = self.reversal_au.max(self.peak_inward_au - self.inward_au);
        }
    }
}

#[derive(Debug, Clone, bitcode::Encode, bitcode::Decode)]
pub struct Body {
    pub id: u32,
    pub pos: DVec3,
    pub vel: DVec3,
    pub acc: DVec3,
    /// Differentiated bulk composition in Earth masses (M_earth).
    pub iron_me: f64,
    pub silicate_me: f64,
    /// Bulk volatile inventory (including ices other than water).
    pub water_me: f64,
    /// Tagged water is already included in water_me (solids) or gas_me (vapor).
    pub(crate) ice_me: f64,
    pub(crate) vapor_me: f64,
    pub gas_me: f64,
    /// Equilibrium midplane/stellar temperature (K) and surface temperature including magma/accretion heat (K).
    pub eq_temp_k: f64,
    pub temperature_k: f64,
    pub excess_heat_k: f64,
    pub accretion_rate: f64,
    pub spin_angle: f64,
    pub spin_rate: f64,
    pub axial_tilt: f32,
    pub impact_count: u32,
    pub giant_impact_count: u32,
    pub last_impact_age_myr: f64,
    pub seed: f32,
    pub alive: bool,
    /// Provenance & evolutionary chronicle fields (used for emergent planet origin biographies).
    pub birth_a_au: f64,
    pub birth_beyond_snow: bool,
    pub min_a_au: f64,
    pub migration: MigrationHistory,
    pub max_a_au: f64,
    pub photoevap_lost_me: f64,
    pub xuv_tail_strength: f32,
    pub is_rogue: bool,
    /// Illustrative satellites assigned by impact and growth rules.
    pub moons: Vec<Moon>,
    /// True when the cached axis describes an ellipse within the solver's range.
    pub(crate) resolved_orbit: bool,
    /// Cached Keplerian orbital elements updated each disk tick.
    pub semi_major_axis_au: f64,
    pub eccentricity: f64,
    pub inclination_deg: f64,
    pub periapsis_rad: f64,
    pub true_anomaly_rad: f64,
    pub age_myr_cache: f64,
    /// Gas-mass-weighted accretion time in the thermal experiment.
    envelope_epoch: Option<f64>,
    /// Direct transfers along this body's surviving branch, in Earth masses.
    pub(crate) delivered_h2o_me: f64,
    pub(crate) impact_loss_me: f64,
    pub history: History,
    /// Rotating surface directions and illustrative angular radii, newest first.
    pub impact_scars: [[f32; 4]; 4],
    pub scar_ages_myr: [f64; 4],
    debris_epoch_myr: f64,
}

/// Display parameters only. A negative optical weight denotes impact debris.
#[derive(Default, Clone, Copy)]
pub struct RingProfile {
    pub strength: f32,
    pub outer_rp: f32,
    pub accreting: f32,
    pub ice: f32,
}

/// Physical Leinhardt & Stewart (2012) giant-impact outcome regimes driving GPU plumes & debris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, bitcode::Encode, bitcode::Decode)]
pub enum ImpactRegime {
    /// Head-on / low-energy accretionary merger with compact splash & shock-jetting sheet.
    Accretion = 0,
    /// High-angular-momentum oblique giant impact (Canup & Asphaug / Lock et al. 2018 synestia).
    ObliqueGiant = 1,
    /// Grazing high-velocity hit-and-run bounce with collimated molten tidal bridge & mantle stripping.
    HitAndRun = 2,
    /// Energetic erosive / catastrophic disruption ejecting a wide incandescent debris cloud.
    ErosiveShatter = 3,
}

impl ImpactRegime {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Accretion => "Accretion Impact",
            Self::ObliqueGiant => "Giant Impact",
            Self::HitAndRun => "Hit & Run",
            Self::ErosiveShatter => "Erosive Shatter",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ImpactSnapshot {
    pub semi_major_axis_au: f64,
    pub age_t: f32,
    pub intensity: f32,
    pub regime: &'static str,
    pub peak_temp_k: f32,
    pub ice_fraction: f32,
    pub survivor_id: u32,
    pub seed: f32,
}

/// Co-orbiting astrophysical giant-impact plume & GPU ejecta burst specification.
#[derive(Debug, Clone, Copy, bitcode::Encode, bitcode::Decode)]
pub struct ImpactEvent {
    pub pos: DVec3,
    pub vel: DVec3,
    /// Unit contact normal (big -> small) defining the shock-jetting / grazing plane.
    pub impact_axis: DVec3,
    /// Unit relative velocity direction defining the hit-and-run tidal tail axis.
    pub rel_vel_dir: DVec3,
    /// Unit collision-plane normal (`rel_pos x rel_vel`) defining the Moon-forming spiral plane.
    pub plane_normal: DVec3,
    pub regime: ImpactRegime,
    /// Normalized impact parameter `b` in `[0, 1]`.
    pub impact_param_b: f32,
    /// Impact velocity ratio `v_imp / v_esc`.
    pub v_ratio: f32,
    /// Actual stripped/ejected solid+vapor mass in Earth masses.
    pub ejecta_mass_me: f32,
    /// Physical ballistic ejecta speed scale in code velocity units.
    pub ejecta_speed_code: f32,
    /// Peak contact vapor temperature (1600 - 7500 K).
    pub peak_temp_k: f32,
    /// Ice/volatile mass fraction in `[0, 1]` (0 = rocky silicate magma, 1 = icy steam vapor).
    pub ice_fraction: f32,
    pub intensity: f32,
    /// Tight proportionate volumetric plume base radius (0.045 - 0.24 AU).
    pub radius_au: f32,
    pub survivor_id: u32,
    /// Normalized lifecycle age in `[0, 1]` (speed-scaled for graceful 0.30x slow motion).
    pub age_t: f32,
    pub duration_sec: f32,
    pub seed: f32,
    pub ejecta_spawned: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanetSnapshot {
    pub id: u32,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<String>,
    pub kind: BodyKind,
    pub kind_label: &'static str,
    pub mass_me: f64,
    pub mass_mj: f64,
    pub radius_re: f64,
    pub density_g_cm3: f64,
    pub semi_major_axis_au: f64,
    /// Display only. The inspector and numerical experiments keep the host-centred axis.
    pub guide_axis_au: f64,
    pub birth_a_au: f64,
    pub eccentricity: f64,
    pub inclination_deg: f64,
    pub temperature_k: f64,
    pub excess_heat_k: f64,
    pub iron_pct: f64,
    pub silicate_pct: f64,
    pub water_pct: f64,
    pub gas_pct: f64,
    pub photoevap_lost_me: f64,
    pub xuv_tail_strength: f32,
    pub has_rings: f32,
    pub synestia_strength: f32,
    pub ring_outer_rp: f32,
    pub ring_accreting: f32,
    pub air_weight: f32,
    pub envelope_opacity: f32,
    pub eq_temp_k: f64,
    pub axial_tilt: f32,
    pub seed: f32,
    pub impact_count: u32,
    pub in_habitable_zone: bool,
    pub orbit_within_hz: bool,
    pub resolved_orbit: bool,
    pub is_rogue: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_summary: Option<String>,
    pub moons: Vec<Moon>,
    pub x: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, bitcode::Encode, bitcode::Decode)]
#[serde(rename_all = "kebab-case")]
pub enum StarRole {
    Primary,
    InnerCompanion,
    OuterCompanion,
}

#[derive(Debug, Clone, Copy, bitcode::Encode, bitcode::Decode)]
pub struct StarBody {
    pub id: u32,
    pub role: StarRole,
    pub mass_solar: f64,
    pub pos: DVec3,
    pub vel: DVec3,
    pub acc: DVec3,
    pub semi_major_axis_au: f64,
    pub eccentricity: f64,
}

impl StarBody {
    pub fn display_position(&self, dt: f64) -> DVec3 {
        self.pos + (self.vel + self.acc * (0.5 * dt)) * dt
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StarSnapshot {
    pub id: u32,
    pub label: &'static str,
    pub role: StarRole,
    pub mass_solar: f64,
    pub temp_k: f64,
    pub luminosity_solar: f64,
    pub orbit_au: f64,
    pub dist_au: f64,
    pub eccentricity: f64,
    pub x: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Copy, bitcode::Encode, bitcode::Decode)]
pub struct FlybyStar {
    pub active: bool,
    pub mass_solar: f64,
    pub temp_k: f64,
    pub pos: DVec3,
    pub vel: DVec3,
    pub acc: DVec3,
    pub closest_approach_au: f64,
}

impl Default for FlybyStar {
    fn default() -> Self {
        Self {
            active: false,
            mass_solar: 0.55,
            temp_k: 4350.0,
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            acc: DVec3::ZERO,
            closest_approach_au: 16.0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemTelemetry {
    pub scenario: ScenarioId,
    pub scenario_label: &'static str,
    pub physics_version: PhysicsVersion,
    pub profile: FormationModel,
    pub fine_orbits: bool,
    pub star_architecture: StarArchitecture,
    pub star_architecture_label: &'static str,
    pub seed_str: String,
    pub naming_collection: &'static str,
    pub epoch: FormationEpoch,
    pub epoch_label: &'static str,
    pub epoch_summary: &'static str,
    pub age_myr: f64,
    pub orbital_years: f64,
    /// Orbital time integrated since the gas torque cutoff.
    pub post_gas_years: Option<f64>,
    pub gas_fraction: f64,
    pub gas_mass_me: f64,
    pub pebble_mass_me: f64,
    pub snow_line_au: f64,
    pub co2_line_au: f64,
    pub hz_inner_au: f64,
    pub hz_outer_au: f64,
    pub current_flux_au: (f64, f64),
    pub inner_cavity_au: f64,
    pub outer_trunc_au: f64,
    pub star_mass_solar: f64,
    pub host_mass_solar: f64,
    pub star_temp_k: f64,
    pub star_luminosity_solar: f64,
    pub stars: Vec<StarSnapshot>,
    pub active_bodies: usize,
    pub planet_count: usize,
    pub gas_giant_count: usize,
    pub ice_giant_count: usize,
    pub sub_neptune_count: usize,
    pub rocky_planet_count: usize,
    pub total_impacts: u32,
    pub post_gas_impacts: u32,
    pub giant_mergers: u32,
    pub hit_and_run_count: u32,
    pub ejected_count: u32,
    pub accreted_by_star_count: u32,
    pub flyby_active: bool,
    pub flyby_dist_au: f64,
    pub flyby_mass_solar: f64,
    pub rogue_active: bool,
    pub rogue_id: Option<u32>,
    pub rogue_dist_au: f64,
    pub selected_id: Option<u32>,
    pub selection_merger: Option<(u32, u32)>,
    pub selected_body: Option<PlanetSnapshot>,
    pub planet_scale_mode: PlanetScaleMode,
    pub selected_visual_scale: Option<f64>,
    pub chart_bodies: Vec<PlanetSnapshot>,
    pub belts: Vec<BeltSnapshot>,
    pub impacts: Vec<ImpactSnapshot>,
}

// A tick always covers 0.026 years of motion at the default resolution.
// After disk torques switch off, integrate more orbits per unit formation
// age without speeding up the view or lengthening a gravitational step.
const TORQUE_CUTOFF: f64 = 0.003;
const POST_GAS_FACTOR: f64 = 4.;
// Each nominal gravity step can split into aligned powers of two. The frame
// budget counts the individual steps, including those inside an encounter.
const STEP_UNITS: usize = 4096;
const TICK_SEC: f64 = 0.01;
pub(crate) const ORBIT_YR_PER_SEC: f64 = 2.6;
pub const MYR_PER_SEC: f64 = 0.185;

/// Instantaneous two-body guide in a translating frame. Never integrated.
pub(crate) struct OrbitGuide {
    pub focus: DVec3,
    pub relative_pos: DVec3,
    pub relative_vel: DVec3,
    pub mu: f64,
}

/// Anchor the long gravity run to whole ticks. Accumulating millions of
/// very short encounter steps otherwise shifts age-matched checkpoints.
#[derive(Clone, bitcode::Encode, bitcode::Decode)]
struct GasCutoff {
    age_myr: f64,
    orbital_years: f64,
    impacts: u32,
    ticks: u64,
    bodies: usize,
}

#[derive(bitcode::Encode, bitcode::Decode)]
#[cfg_attr(not(target_arch = "wasm32"), derive(Clone))]
pub struct Simulation {
    pub config: SimConfig,
    pub disk: DiskGrid,
    /// Bound stars in the system (1 for Single, 2 for Binary, 3 for Hierarchical Trinary).
    pub stars: Vec<StarBody>,
    /// Exact inertial acceleration of the disk-host frame origin (Star A for Single/WideBinary,
    /// Inner Binary COM for CloseBinary/Trinary) — uploaded to GPU compute so dust sees exact tides!
    pub origin_acc: DVec3,
    pub bodies: Vec<Body>,
    pub flyby_star: FlybyStar,
    pub age_myr: f64,
    pub orbital_years: f64,
    cutoff: Option<GasCutoff>,
    pub gas_fraction: f64,
    pub snow_line: f64,
    pub hz_inner: f64,
    pub hz_outer: f64,
    pub total_impacts: u32,
    pub hit_and_run_count: u32,
    pub ejected_count: u32,
    pub accreted_by_star_count: u32,
    pub last_major_impact_myr: f64,
    pub impact_events: Vec<ImpactEvent>,
    pub(crate) recorder: recording::Recorder,
    pub star_flare: f32,
    pub selected_body_id: Option<u32>,
    pub selection_merger: Option<(u32, u32)>,
    pub(crate) monitor: Monitor,
    pub(crate) resonances: Resonances,
    tick_sec: f64,
    orbital_factor: f64,
    orbit_rate: f64,
    // Only native sensitivity experiments override the browser prescriptions.
    physical_contact: bool,
    reference_dynamics: bool,
    verlet_control: bool,
    post_gas_factor: f64,
    step_limit2: f64,
    damping_scale: f64,
    trap_scale: f64,
    #[cfg(not(target_arch = "wasm32"))]
    tangential_control: bool,
    /// Both parents satisfied the gas giant criterion immediately before contact.
    pub giant_mergers: u32,
    close_pair: bool,
    pending_sec: f64,
    tick_parts: usize,
    parts_left: usize,
    next_id: u32,
    event_counter: u64,
    #[bitcode(skip)]
    pub(crate) preview: bool,
    // Reusable work buffers.
    #[bitcode(skip)]
    perturber_scratch: Vec<DiskPerturber>,
    #[bitcode(skip)]
    torque_scratch: Vec<migration::MassFactors>,
    #[bitcode(skip)]
    drift_scratch: Vec<Option<Drift>>,
    #[bitcode(skip)]
    star_drift: [DVec3; 3],
    coll_rad_scratch: Vec<f64>,
    phys_rad_scratch: Vec<f64>,
    #[bitcode(skip)]
    stir_scratch: Vec<(usize, f64, f64, f64)>,
    #[bitcode(skip)]
    gravity_sources: Vec<GravitySource>,
    #[bitcode(skip)]
    gradient: Vec<forward::Gradient>,
}

// Keep the inner pair loop contiguous and independent of body histories.
#[derive(Clone, Copy)]
struct GravitySource {
    index: usize,
    mass: f64,
    pos: DVec3,
    acc: DVec3,
}

impl GravitySource {
    #[inline]
    fn accumulate(&mut self, others: &mut [Self], eps2: f64) {
        let mut acc = self.acc;
        for b in others {
            let diff = b.pos - self.pos;
            let r2 = diff.length_squared() + eps2;
            let inv_r3 = 1.0 / (r2 * r2.sqrt());
            acc += (b.mass * inv_r3) * diff;
            b.acc -= (self.mass * inv_r3) * diff;
        }
        self.acc = acc;
    }
}

#[derive(Debug, Clone, Copy)]
struct Drift {
    delta: DVec3,
    second: DVec3,
    length: f64,
}

#[derive(Debug, Clone, Copy)]
struct Contact {
    v_imp: f64,
    v_esc: f64,
    b_param: f64,
    sampled: bool,
}

impl Simulation {
    /// Disk-hosting gravitational mass (`M_A` for Single/WideBinary, `M_A + M_B` for P-type circumbinary).
    #[inline]
    pub fn host_mass_solar(&self) -> f64 {
        if self.config.star_architecture.is_circumbinary() && self.stars.len() >= 2 {
            self.stars[0].mass_solar + self.stars[1].mass_solar
        } else if let Some(s0) = self.stars.first() {
            s0.mass_solar
        } else {
            self.config.star_mass_solar
        }
    }

    /// Total bound stellar mass across all 1-3 stars in the hierarchy.
    #[inline]
    pub fn total_bound_star_mass(&self) -> f64 {
        self.stars
            .iter()
            .map(|s| s.mass_solar)
            .sum::<f64>()
            .max(0.1)
    }

    /// Slice-backed list of disk-hosting star masses (1 for Single/WideBinary, 2 for CloseBinary/Trinary).
    #[inline]
    pub fn host_star_masses(&self) -> ([f64; 2], usize) {
        if self.config.star_architecture.is_circumbinary() && self.stars.len() >= 2 {
            ([self.stars[0].mass_solar, self.stars[1].mass_solar], 2)
        } else if let Some(s0) = self.stars.first() {
            ([s0.mass_solar, 0.0], 1)
        } else {
            ([self.config.star_mass_solar, 0.0], 1)
        }
    }

    /// Combined bolometric luminosity (L_sun) of the disk-hosting star(s).
    #[inline]
    pub fn host_effective_luminosity(&self) -> f64 {
        let (arr, n) = self.host_star_masses();
        combined_effective_luminosity(&arr[..n], self.age_myr, self.gas_fraction)
    }

    /// Luminosity-weighted effective color temperature (K) of the disk-hosting star(s).
    #[inline]
    pub fn host_weighted_temp_k(&self) -> f64 {
        let (arr, n) = self.host_star_masses();
        let mut num = 0.0;
        let mut den = 0.0;
        for &m in &arr[..n] {
            let l = effective_luminosity(m, self.age_myr, self.gas_fraction);
            let t = star_effective_temp_k(m, self.age_myr);
            num += l * t;
            den += l;
        }
        if den > 1e-9 {
            num / den
        } else {
            star_effective_temp_k(self.config.star_mass_solar, self.age_myr)
        }
    }

    /// Launch a rogue giant on a grazing hyperbolic orbit.
    pub fn inject_rogue_planet(&mut self) -> u32 {
        self.event_counter = self.event_counter.wrapping_add(1);
        let mut rng = StdRng::seed_from_u64(
            self.config
                .seed
                .wrapping_add(self.event_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );
        let m_star = self.host_mass_solar();
        let mass_me = 365.0 * (0.82 + 0.48 * rng.random::<f64>());
        let mu = m_star + mass_me * EARTH_MASS_IN_SOLAR;

        // Analytic inbound hyperbolic encounter with periapsis q cutting cleanly across the planetary zone
        let r0 = (22.0 * m_star.sqrt()).clamp(7.5, 24.0);
        let q = (2.4 * m_star.sqrt() * (0.75 + 0.55 * rng.random::<f64>())).clamp(0.35, 3.8);
        let e = 1.12_f64;
        let h = (mu * q * (1.0 + e)).sqrt();
        let a_hyp = q / (e - 1.0);
        let v_mag = (mu * (2.0 / r0 + 1.0 / a_hyp)).sqrt();
        let v_t = (h / r0).min(v_mag * 0.96);
        let v_r = -(v_mag * v_mag - v_t * v_t).max(0.0).sqrt();

        let ang = rng.random::<f64>() * 2.0 * PI;
        let inc =
            (0.08 + 0.12 * rng.random::<f64>()) * if rng.random::<bool>() { 1.0 } else { -1.0 };
        let r_hat = DVec3::new(libm::cos(ang), libm::sin(inc) * 0.65, libm::sin(ang)).normalize();
        let t_raw = DVec3::new(libm::sin(ang), 0.0, -libm::cos(ang));
        let t_hat = (t_raw - r_hat * t_raw.dot(r_hat)).normalize();

        let pos = r_hat * r0;
        let vel = r_hat * v_r + t_hat * v_t;
        let el = compute_orbital_elements(pos, vel, m_star, mass_me * EARTH_MASS_IN_SOLAR);
        let id = self.alloc_id();

        let rogue = Body {
            id,
            pos,
            vel,
            acc: DVec3::ZERO,
            iron_me: 3.5,
            silicate_me: 7.5,
            water_me: 8.0,
            ice_me: 0.,
            vapor_me: 0.,
            gas_me: (mass_me - 19.0).max(220.0),
            eq_temp_k: self.disk.sample_temp(r0),
            temperature_k: 480.0,
            excess_heat_k: 480.0,
            accretion_rate: 0.0,
            spin_angle: rng.random::<f64>() * 2.0 * PI,
            spin_rate: 2.2,
            axial_tilt: 0.32,
            impact_count: 0,
            giant_impact_count: 0,
            last_impact_age_myr: -100.0,
            seed: rng.random::<f32>(),
            alive: true,
            birth_a_au: r0,
            birth_beyond_snow: true,
            min_a_au: q,
            migration: MigrationHistory::default(),
            max_a_au: r0,
            photoevap_lost_me: 0.0,
            xuv_tail_strength: 0.0,
            is_rogue: true,
            moons: Vec::new(),
            semi_major_axis_au: el.semi_major_axis_au,
            resolved_orbit: el.resolved_axis(),
            eccentricity: el.eccentricity,
            inclination_deg: el.inclination_deg,
            periapsis_rad: el.periapsis_rad,
            true_anomaly_rad: el.true_anomaly_rad,
            age_myr_cache: self.age_myr,
            envelope_epoch: (self.config.profile == FormationModel::Evolution)
                .then_some(self.age_myr),
            delivered_h2o_me: 0.,
            impact_loss_me: 0.,
            history: History::default(),
            impact_scars: [[0.; 4]; 4],
            scar_ages_myr: [0.; 4],
            debris_epoch_myr: -100.,
        };

        self.monitor.transfers.injected_me += rogue.total_mass_me();
        if self.bodies.len() >= MAX_GPU_BODIES {
            // Strictly respect MAX_GPU_BODIES: replace lightest non-selected minor body (or oldest rogue)
            if let Some((min_idx, _)) = self
                .bodies
                .iter()
                .enumerate()
                .filter(|(_, b)| b.alive && !b.is_rogue && Some(b.id) != self.selected_body_id)
                .min_by(|a, b| a.1.total_mass_me().total_cmp(&b.1.total_mass_me()))
                .or_else(|| {
                    self.bodies
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| Some(b.id) != self.selected_body_id)
                        .min_by(|a, b| a.1.total_mass_me().total_cmp(&b.1.total_mass_me()))
                })
            {
                self.monitor.transfers.replaced_me += self.bodies[min_idx].total_mass_me();
                self.bodies[min_idx] = rogue;
            }
        } else {
            self.bodies.push(rogue);
        }

        self.resonances.refresh(&self.bodies, m_star);
        self.compute_accelerations();
        let before = self.step_limit2;
        self.refresh_collision_radii();
        self.prime_encounters();
        self.step_limit2 = self.step_limit2.min(before);
        id
    }

    /// Trigger a realistic field-star close hyperbolic flyby (0.55 M_sun orange K-dwarf sweeping past
    /// the outer system at q ~ 13-17 AU, inspired by open-cluster stellar encounters / Scholz's Star).
    pub fn trigger_star_flyby(&mut self) -> bool {
        self.event_counter = self.event_counter.wrapping_add(1);
        let mut rng = StdRng::seed_from_u64(
            self.config
                .seed
                .wrapping_add(self.event_counter.wrapping_mul(0xBF58_476D_1CE4_E5B9)),
        );
        let m_star = self.total_bound_star_mass();
        let m_fly = (0.55 * m_star.sqrt()).clamp(0.22, 0.72);
        let mu = m_star + m_fly;

        let r0 = (32.0 * m_star.sqrt()).clamp(13.0, 38.0);
        let q = (14.0 * m_star.sqrt() * (0.85 + 0.30 * rng.random::<f64>())).clamp(4.5, 18.0);
        let e = 1.42_f64;
        let h = (mu * q * (1.0 + e)).sqrt();
        let a_hyp = q / (e - 1.0);
        let v_mag = (mu * (2.0 / r0 + 1.0 / a_hyp)).sqrt();
        let v_t = (h / r0).min(v_mag * 0.95);
        let v_r = -(v_mag * v_mag - v_t * v_t).max(0.0).sqrt();

        let ang = rng.random::<f64>() * 2.0 * PI;
        let r_hat = DVec3::new(libm::cos(ang), 0.24, libm::sin(ang)).normalize();
        let t_raw = DVec3::new(libm::sin(ang), -0.14, -libm::cos(ang));
        let t_hat = (t_raw - r_hat * t_raw.dot(r_hat)).normalize();

        self.flyby_star = FlybyStar {
            active: true,
            mass_solar: m_fly,
            temp_k: star_effective_temp_k(m_fly, 25.0),
            pos: r_hat * r0,
            vel: r_hat * v_r + t_hat * v_t,
            acc: DVec3::ZERO,
            closest_approach_au: q,
        };
        self.compute_accelerations();
        true
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn sync_disk_perturbers(&mut self) {
        self.perturber_scratch.clear();
        for b in &self.bodies {
            if b.alive && !b.is_rogue && b.eccentricity < 0.90 && b.total_mass_me() >= 3.5 {
                self.perturber_scratch.push(DiskPerturber {
                    r_au: b.pos.xz().length(),
                    mass_me: b.total_mass_me(),
                });
            }
        }
    }

    #[inline]
    fn fine_orbits_active(&self) -> bool {
        self.preview
            || (self.config.fine_orbits && self.cutoff.is_some() && !self.reference_dynamics)
    }

    // Inside the single-star removal surface there is no long-lived orbit
    // to resolve. Use the planet-pair floor for the post-gas point-mass test.
    #[inline]
    fn stellar_softening2(&self) -> f64 {
        if self.fine_orbits_active() && self.stars.len() == 1 {
            1e-16
        } else {
            1e-8
        }
    }

    // For bound Kepler motion P_eff = P (1-e)^(3/2) / sqrt(1+e).
    // Use angular momentum to avoid subtracting nearly equal numbers
    // in q = a(1-e), especially for fresh scattering events.
    fn pericentre_scale(body: &Body, m_star: f64) -> f64 {
        let r = body.pos.length().max(1e-12);
        let mu = m_star + body.total_mass_solar();
        let energy2 = body.vel.length_squared() - 2. * mu / r;
        if energy2 >= 0. {
            return r;
        }
        let h2 = body.pos.cross(body.vel).length_squared();
        let e = (1. + energy2 * h2 / (mu * mu)).max(0.).sqrt();
        let q = h2 / (mu * (1. + e));
        // Express the target period on the host-mass scale used by the block scheduler.
        q * libm::cbrt(m_star / (mu * (1. + e)))
    }

    fn orbital_subdivisions(&self, m_star: f64) -> usize {
        // Even a low-mass seed can cross a planet's orbit. Resolve its motion
        // before it grows across the mutual-gravity mass threshold.
        let late = self.preview || (self.cutoff.is_some() && !self.reference_dynamics);
        let fine = self.fine_orbits_active();
        let mut r_min_active = 0.6_f64;
        for b in &self.bodies {
            if b.alive {
                let r = b.pos.length();
                let scale = if fine && self.stars.len() == 1 {
                    Self::pericentre_scale(b, m_star)
                } else if late {
                    r
                } else {
                    r.max(self.disk.r_in)
                };
                r_min_active = r_min_active.min(scale);
            }
        }
        let p_min_yr = (r_min_active.powi(3) / m_star.max(0.1)).sqrt();
        let mut max_safe_dt_yr = if late {
            let target = if self.forward_gravity() && !fine {
                32.
            } else {
                64.
            };
            (p_min_yr / target).clamp(0.00006, 0.014)
        } else {
            (p_min_yr / 36.).clamp(0.00022, 0.014)
        };
        // Include the binary period, using the pericentre scale for the late run.
        if self.config.star_architecture.is_circumbinary() && self.stars.len() >= 2 {
            let d_bin = (self.stars[1].pos - self.stars[0].pos).length().max(0.04);
            let m_bin = (self.stars[0].mass_solar + self.stars[1].mass_solar).max(0.1);
            let p_bin_yr = (d_bin.powi(3) / m_bin).sqrt();
            let dt_binary = if late {
                let pericentre = self.config.binary_sep_au * (1. - self.config.binary_ecc);
                ((pericentre.powi(3) / m_bin).sqrt() / 64.).clamp(0.00006, 0.010)
            } else {
                (p_bin_yr / 40.0).clamp(0.00018, 0.010)
            };
            max_safe_dt_yr = max_safe_dt_yr.min(dt_binary);
        }

        let base = (TICK_SEC * ORBIT_YR_PER_SEC / max_safe_dt_yr)
            .ceil()
            .max(3.);
        let encounter = if self.close_pair { 2. } else { 1. };
        (base * self.orbital_factor * encounter).ceil() as usize
    }

    pub fn post_gas_impacts(&self) -> u32 {
        self.cutoff
            .as_ref()
            .map_or(0, |start| self.total_impacts - start.impacts)
    }

    pub fn post_gas_years(&self) -> Option<f64> {
        self.cutoff
            .as_ref()
            .map(|start| self.orbital_years - start.orbital_years)
    }

    fn age_rate(&self) -> f64 {
        if self.cutoff.is_some() {
            MYR_PER_SEC / self.post_gas_factor
        } else {
            MYR_PER_SEC
        }
    }

    // The shorter of the crossing and gravitational timescales limits the
    // drift. Work in squared code units and reuse the collision pair scan.
    fn pair_step_limit2(&self, i: usize, j: usize, dist2: f64, contact: f64) -> f64 {
        let dv = self.bodies[j].vel - self.bodies[i].vel;
        let mu = self.bodies[i].total_mass_solar() + self.bodies[j].total_mass_solar();
        let d2 = dist2.max(contact * contact);
        // Resolve near-contact deflections more finely without slowing
        // distant approaches to the enlarged formation encounter surface.
        let physical = self.phys_rad_scratch[i] + self.phys_rad_scratch[j];
        let fraction = if dist2 < 16. * physical * physical {
            0.04
        } else {
            0.12
        };
        fraction * fraction * d2 / dv.length_squared().max(mu / d2.sqrt())
    }

    fn set_step_limit(&mut self, limit2: f64) {
        let resolution = self.orbital_factor * (TICK_SEC / self.tick_sec);
        self.step_limit2 = limit2 / (resolution * resolution);
    }

    // Seeding and rogue injection have no previous drift for the new pairs.
    fn prime_encounters(&mut self) {
        if self.reference_dynamics {
            return;
        }
        let mut limit2 = f64::INFINITY;
        let n = self.bodies.len();
        for (i, a) in self.bodies.iter().enumerate() {
            // A preview may start in the middle of a stellar encounter.
            if self.preview {
                for star in &self.stars {
                    let d2 = a.pos.distance_squared(star.pos);
                    if d2 < 0.25 {
                        let crossing = d2 / a.vel.distance_squared(star.vel).max(1e-30);
                        let orbital = d2 * d2.sqrt() / star.mass_solar;
                        limit2 = limit2.min((2. * PI / 64.).powi(2) * orbital.min(crossing));
                    }
                }
            }
            for (j, b) in self.bodies.iter().enumerate().skip(i + 1) {
                if n > 24 && a.is_minor() && b.is_minor() {
                    continue;
                }
                let d2 = a.pos.distance_squared(b.pos);
                if d2 < 0.25 {
                    let contact = self.coll_rad_scratch[i] + self.coll_rad_scratch[j];
                    limit2 = limit2.min(self.pair_step_limit2(i, j, d2, contact));
                }
            }
        }
        self.set_step_limit(limit2);
    }

    // Pick a block step from the actual state at the previous drift endpoint.
    // Coarsen only on an aligned boundary, so repeated halving always lands
    // exactly on the next disk tick, including after a pause or a slow frame.
    fn step_units(&self) -> usize {
        if self.step_limit2.is_infinite() && self.parts_left.is_multiple_of(STEP_UNITS) {
            return STEP_UNITS;
        }
        let base = self.tick_sec
            * self.orbit_rate
            * CODE_TIME_PER_YEAR
            * (STEP_UNITS as f64 / self.tick_parts as f64);
        let mut dt2 = base * base;
        let mut units = STEP_UNITS;
        while units > 1 && (dt2 > self.step_limit2 || !self.parts_left.is_multiple_of(units)) {
            units /= 2;
            dt2 *= 0.25;
        }
        units
    }

    /// Fractional motion for drawing and picking between physical updates.
    /// The interpolated positions never feed back into the dynamics.
    pub fn display_dt(&self) -> f64 {
        self.pending_sec * self.orbit_rate * CODE_TIME_PER_YEAR
    }

    /// The camera, picker, trails and GPU all use this same fractional orbit.
    pub fn display_position(&self, b: &Body) -> DVec3 {
        self.preview_motion(b, self.display_dt()).0
    }

    /// The host's reflex velocity can be a large fraction of an outer
    /// body's orbital speed. Like Jacobi elements, measure the guide from
    /// the barycentre of the host and well-separated inner bodies. Taper
    /// the contribution of neighbours so an orbit crossing cannot switch
    /// frames abruptly. The rendered planet itself stays in host coordinates.
    pub(crate) fn orbit_guide(&self, body: &Body, dt: f64) -> OrbitGuide {
        let (pos, vel) = self.preview_motion(body, dt);
        let r = pos.length().max(1e-9);
        let mut mass = self.host_mass_solar();
        let mut focus = DVec3::ZERO;
        let mut start_focus = DVec3::ZERO;
        let mut velocity = DVec3::ZERO;
        // In Orrery the drawn ellipse and measured turn share the host
        // frame used for the displayed osculating elements.
        let inner_bodies = if self.preview {
            &[][..]
        } else {
            &self.bodies[..]
        };
        for inner in inner_bodies {
            if !inner.alive || inner.id == body.id || inner.is_rogue || !inner.resolved_orbit {
                continue;
            }
            let (p, v) = self.preview_motion(inner, dt);
            // Full weight inside r/3, zero beyond 2r/3.
            if p.length_squared() >= (4. / 9.) * r * r {
                continue;
            }
            let t = (2. - 3. * p.length() / r).clamp(0., 1.);
            let weight = inner.total_mass_solar() * t * t * (3. - 2. * t);
            mass += weight;
            focus += p * weight;
            start_focus += inner.pos * weight;
            velocity += v * weight;
        }
        focus /= mass;
        let mu = mass + body.total_mass_solar();
        let relative_pos = pos - focus;
        let mut relative_vel = vel - velocity / mass;
        if dt > 0. && !self.forward_gravity() {
            // The fractional drift uses start-of-step acceleration. A velocity
            // extrapolated with that same acceleration alone jumps at the next
            // Verlet kick. Approximate the change in the guide's central field
            // without a second N-body solve or writing back to the integrator.
            let gravity = |p: DVec3| {
                let r2 = p.length_squared() + self.stellar_softening2();
                p * (-mu / (r2 * r2.sqrt()))
            };
            let start = body.pos - start_focus / mass;
            relative_vel += (gravity(relative_pos) - gravity(start)) * (0.5 * dt);
        }
        OrbitGuide {
            focus,
            relative_pos,
            relative_vel,
            mu,
        }
    }

    fn guide_axis(&self, body: &Body) -> f64 {
        if !body.alive || !body.resolved_orbit || body.is_rogue {
            return body.semi_major_axis_au;
        }
        let guide = self.orbit_guide(body, 0.);
        let el = compute_orbital_elements(guide.relative_pos, guide.relative_vel, guide.mu, 0.);
        if el.resolved_axis() {
            el.semi_major_axis_au
        } else {
            body.semi_major_axis_au
        }
    }

    /// Satellite phases are integrated once per complete disk step.
    pub(crate) fn moon_interpolation_years(&self) -> f64 {
        let partial = if self.parts_left == 0 {
            0.
        } else {
            self.tick_sec * (1. - self.parts_left as f64 / self.tick_parts as f64)
        };
        (partial + self.pending_sec) * self.orbit_rate
    }

    /// Returns the time accepted by both clocks, including fractional display motion.
    pub fn step(&mut self, real_dt_sec: f64, speed_mult: f64) -> (f64, f64) {
        self.step_until(real_dt_sec, speed_mult, f64::INFINITY)
    }

    /// End an age-matched experiment on the first physical substep at or
    /// beyond the reference age. Never shorten an integration step to fit.
    pub fn step_until(&mut self, real_dt_sec: f64, speed_mult: f64, stop_myr: f64) -> (f64, f64) {
        self.step_with_budget(real_dt_sec, speed_mult, stop_myr, || false)
    }

    pub(crate) fn step_with_budget(
        &mut self,
        real_dt_sec: f64,
        speed_mult: f64,
        stop_myr: f64,
        mut deadline_reached: impl FnMut() -> bool,
    ) -> (f64, f64) {
        let dt_real = real_dt_sec.clamp(0.0, 0.05);
        if dt_real <= 0.0 || speed_mult <= 0.0 {
            return (0.0, 0.0);
        }

        let m_star = self.host_mass_solar();
        let requested = dt_real * speed_mult;
        let start_age = self.age_myr;
        let start_fraction = self.pending_sec * self.age_rate();
        self.pending_sec += requested;
        let mut substeps = 0_usize;
        let mut out_of_time = false;
        // Fast-forward permits more complete steps, never a larger step.
        // Keep a hard bound even when the browser has no performance clock.
        let step_cap = (24. * speed_mult).clamp(240., 2400.) as usize;
        while self.pending_sec > 1e-12 && substeps < step_cap && self.age_myr + 1e-10 < stop_myr {
            if self.parts_left == 0 {
                if self.tick_parts == 0 {
                    self.prime_encounters();
                }
                // Avoid modulating the late gravity step with orbital phase.
                // Rebase on a change of membership. Close encounters and
                // inward excursions still get immediate block refinement.
                let rebase = match &mut self.cutoff {
                    Some(start) if !self.reference_dynamics => {
                        let changed = start.ticks == 0 || start.bodies != self.bodies.len();
                        start.bodies = self.bodies.len();
                        changed
                    }
                    _ => true,
                };
                if rebase {
                    self.tick_parts = self.orbital_subdivisions(m_star) * STEP_UNITS;
                }
                self.close_pair = false;
                self.parts_left = self.tick_parts;
            }
            let units = self.step_units();
            let h = self.tick_sec * units as f64 / self.tick_parts as f64;
            if self.pending_sec + 1e-12 < h {
                break;
            }
            self.pending_sec -= h;
            self.parts_left -= units;
            self.advance_orbit(h, m_star);
            substeps += 1;
            if substeps.is_multiple_of(8) && deadline_reached() {
                out_of_time = true;
                break;
            }
        }
        let accepted = if out_of_time || substeps == step_cap || self.age_myr + 1e-10 >= stop_myr {
            requested - std::mem::take(&mut self.pending_sec)
        } else {
            requested
        };
        let orb_years_total = accepted * self.orbit_rate;
        // A frame can straddle dispersal. Include fractional motion once on
        // each side of the transition, at the rate that actually applied.
        let myr_total =
            self.age_myr - start_age + self.pending_sec * self.age_rate() - start_fraction;

        // Hybrid perceptual-dynamical FX aging & Keplerian co-orbiting advection of impact plumes!
        // At 0.30x slow-motion, impacts unfold gracefully over ~5.5-7s and stay locked to their orbit!
        let fx_scale = libm::pow(speed_mult, 0.42).clamp(0.42, 2.8);
        let dt_fx = (dt_real * fx_scale) as f32;
        self.star_flare = (self.star_flare - dt_fx * 1.15).max(0.0);
        let dt_orb_frame = orb_years_total * CODE_TIME_PER_YEAR;
        let plume_sub = substeps.clamp(1, 8);
        let dt_p = dt_orb_frame / plume_sub as f64;
        for ev in &mut self.impact_events {
            ev.age_t += dt_fx / ev.duration_sec.max(1.5);
            for _ in 0..plume_sub {
                let r2_a = ev.pos.length_squared() + 1.0e-6;
                let acc_a = -(m_star / (r2_a * r2_a.sqrt())) * ev.pos;
                ev.vel += acc_a * (0.5 * dt_p);
                ev.pos += ev.vel * dt_p;
                let r2_b = ev.pos.length_squared() + 1.0e-6;
                let acc_b = -(m_star / (r2_b * r2_b.sqrt())) * ev.pos;
                ev.vel += acc_b * (0.5 * dt_p);
            }
        }
        self.impact_events.retain(|e| e.age_t < 1.0);

        // Re-anchor merger synestia plumes smoothly to their live surviving planet (zero drift under perturbation!)
        for ev in &mut self.impact_events {
            if ev.regime != ImpactRegime::HitAndRun
                && let Some(b) = self
                    .bodies
                    .iter()
                    .find(|b| b.alive && b.id == ev.survivor_id)
            {
                ev.pos = b.pos;
                ev.vel = b.vel;
            }
        }

        for b in &mut self.bodies {
            b.spin_angle = (b.spin_angle + b.spin_rate * dt_real * speed_mult.sqrt()) % (2.0 * PI);
        }

        (dt_orb_frame, myr_total)
    }

    fn evolve_disk(&mut self, m_star: f64, dt_disk: f64) -> bool {
        self.sync_disk_perturbers();
        let host_lum = self.host_effective_luminosity();
        let before = self.disk.total_gas_mass_me + self.disk.total_pebble_mass_me;
        self.disk.step_with_lum(
            dt_disk,
            m_star,
            host_lum,
            self.age_myr,
            self.config.metallicity,
            self.config.disk_lifetime_myr,
            &self.perturber_scratch,
        );
        let after = self.disk.total_gas_mass_me + self.disk.total_pebble_mass_me;
        self.monitor.transfers.disk_transport_me += before - after;
        if self.flyby_star.active && self.gas_fraction > 0.004 {
            self.disk.apply_flyby_tidal_truncation(
                self.flyby_star.pos.length(),
                self.flyby_star.mass_solar,
                dt_disk,
            );
            self.monitor.transfers.tidal_me +=
                after - (self.disk.total_gas_mass_me + self.disk.total_pebble_mass_me);
        }
        self.gas_fraction = self.disk.gas_fraction();
        self.snow_line = self.disk.r_snow;

        // Secular pebble/gas accretion, XUV photoevaporation, Hill moon pruning & thermal cooling
        let mass_changed = self.apply_accretion_photoevap_thermal(dt_disk);
        if self.reference_dynamics && self.gas_fraction < 0.12 {
            self.apply_post_gas_secular_stirring(dt_disk);
        }
        mass_changed
    }

    fn advance_orbit(&mut self, h: f64, m_star: f64) {
        let dt_orb_code = h * self.orbit_rate * CODE_TIME_PER_YEAR;
        let age_rate = self.age_rate();
        let dt_myr_sub = h * age_rate;
        if let Some(start) = &mut self.cutoff
            && !self.reference_dynamics
        {
            let fraction = 1. - self.parts_left as f64 / self.tick_parts as f64;
            let elapsed = (start.ticks as f64 + fraction) * self.tick_sec;
            self.age_myr = start.age_myr + elapsed * age_rate;
            self.orbital_years = start.orbital_years + elapsed * self.orbit_rate;
            start.ticks += u64::from(self.parts_left == 0);
        } else {
            self.age_myr += dt_myr_sub;
            self.orbital_years += h * self.orbit_rate;
        }
        // Use the same disk state throughout a tick. Sampling growth one
        // substep before its boundary makes the sampling phase depend on h.
        // Only published Verlet controls retain that ordering.
        let control = self.verlet_control;
        let mass_changed =
            control && self.parts_left == 0 && self.evolve_disk(m_star, self.tick_sec * age_rate);
        if mass_changed {
            self.refresh_collision_radii();
        }
        if self.forward_gravity() {
            self.forward_substep(dt_orb_code, dt_myr_sub);
        } else {
            self.verlet_substep(dt_orb_code, dt_myr_sub);
        }
        let collided = self.resolve_collisions_and_escapes(dt_orb_code);
        if control && (collided || mass_changed) {
            self.compute_accelerations();
        }

        // Compact dead bodies if any merged/escaped
        if self.bodies.iter().any(|b| !b.alive) {
            self.bodies.retain(|b| b.alive);
            self.resonances.refresh(&self.bodies, m_star);
            if let Some(sel) = self.selected_body_id
                && !self.bodies.iter().any(|b| b.id == sel)
            {
                self.selected_body_id = None;
            }
        }

        if !control {
            if self.parts_left == 0 {
                self.evolve_disk(m_star, self.tick_sec * age_rate);
            }
            // The next kick must see the new masses, even after small growth.
            if collided || self.parts_left == 0 {
                self.compute_accelerations();
            }
        }
        if self.parts_left != 0 {
            self.resonances
                .advance(&self.bodies, m_star, h * self.orbit_rate);
            return;
        }
        // Count from the completed cutoff tick. A collision on that tick
        // belongs to the formation interval that just ended.
        if self.gas_fraction <= TORQUE_CUTOFF && self.cutoff.is_none() {
            self.cutoff = Some(GasCutoff {
                age_myr: self.age_myr,
                orbital_years: self.orbital_years,
                impacts: self.total_impacts,
                ticks: 0,
                bodies: 0,
            });
            if self.fine_orbits_active() {
                // The first late kick must already use the late force law.
                self.compute_accelerations();
            }
        }
        // Update cached orbital elements, provenance bounds
        for b in &mut self.bodies {
            let el = b.update_elements(m_star);
            b.age_myr_cache = self.age_myr;
            b.evolve_moons(
                m_star,
                self.gas_fraction,
                self.tick_sec * age_rate,
                self.tick_sec * self.orbit_rate,
            );
            b.sample_history(self.age_myr, self.snow_line);
            if el.bound {
                b.min_a_au = b.min_a_au.min(el.semi_major_axis_au);
                b.max_a_au = b.max_a_au.max(el.semi_major_axis_au);
            }
        }
        self.refresh_collision_radii();
        self.resonances.refresh(&self.bodies, m_star);
        self.resonances
            .advance(&self.bodies, m_star, h * self.orbit_rate);
        if self.age_myr - self.monitor.latest.age_myr >= 0.1 {
            self.sample_budget();
        }
        // Final GPU disk bin sync
        self.sync_disk_perturbers();
        self.disk.recompute_gaps(m_star, &self.perturber_scratch);
        self.disk.pack_gpu_bins();
    }

    /// Exact N-body accelerations in the disk-host coordinate frame:
    /// - `Single` / `WideBinary`: Star-A-centric frame (`r_A == 0`) with exact indirect reflex `-a_A`.
    /// - `CloseBinary` / `Trinary`: Inner-Binary-COM frame (`m_A r_A + m_B r_B == 0`) with exact
    ///   indirect reflex `-a_COM = -(m_A a_A + m_B a_B) / (m_A + m_B)` from outer star(s) & planets!
    ///
    /// Mathematically equivalent to inertial barycentric N-body integration to full `f64` precision.
    pub fn compute_accelerations(&mut self) {
        let eps2 = self.stellar_softening2();
        let eps2_fly = 0.01_f64;
        let n = self.bodies.len();
        let n_stars = self.stars.len();

        // Fast exact single-star path (bit-for-bit identical for all 7 single-star presets!)
        if n_stars <= 1 {
            let m_star = self.host_mass_solar();
            let mut a_star_planets = DVec3::ZERO;
            for b in &mut self.bodies {
                if !b.alive {
                    continue;
                }
                let r2 = b.pos.length_squared() + eps2;
                let inv_r3 = 1.0 / (r2 * r2.sqrt());
                b.acc = -(m_star * inv_r3) * b.pos;
                a_star_planets += (b.total_mass_solar() * inv_r3) * b.pos;
            }
            let mut a_star = a_star_planets;
            if self.flyby_star.active {
                let pf = self.flyby_star.pos;
                let rf2 = pf.length_squared() + eps2_fly;
                let inv_rf3 = 1.0 / (rf2 * rf2.sqrt());
                a_star += (self.flyby_star.mass_solar * inv_rf3) * pf;
                self.flyby_star.acc =
                    -((m_star + self.flyby_star.mass_solar) * inv_rf3) * pf - a_star_planets;
            }
            self.origin_acc = a_star;
            if let Some(s0) = self.stars.first_mut() {
                s0.acc = DVec3::ZERO;
            }

            let flyby_active = self.flyby_star.active;
            let flyby_pos = self.flyby_star.pos;
            let flyby_mass = self.flyby_star.mass_solar;
            let mut flyby_planet_reaction = DVec3::ZERO;
            for b in &mut self.bodies {
                if !b.alive {
                    b.acc = DVec3::ZERO;
                    continue;
                }
                b.acc -= a_star;
                if flyby_active {
                    let df = flyby_pos - b.pos;
                    let df2 = df.length_squared() + eps2_fly;
                    let inv_df3 = 1.0 / (df2 * df2.sqrt());
                    b.acc += (flyby_mass * inv_df3) * df;
                    flyby_planet_reaction -= (b.total_mass_solar() * inv_df3) * df;
                }
            }
            if flyby_active {
                self.flyby_star.acc += flyby_planet_reaction;
            }
        } else {
            // General exact multi-star path (CloseBinary, WideBinary, Hierarchical Trinary)
            for s in &mut self.stars {
                s.acc = DVec3::ZERO;
            }
            for b in &mut self.bodies {
                b.acc = DVec3::ZERO;
            }
            if self.flyby_star.active {
                self.flyby_star.acc = DVec3::ZERO;
            }

            // 1. Exact pairwise mutual gravity among all bound stars
            for i in 0..n_stars {
                let pi = self.stars[i].pos;
                let mi = self.stars[i].mass_solar;
                for j in (i + 1)..n_stars {
                    let diff = self.stars[j].pos - pi;
                    let r2 = diff.length_squared() + eps2;
                    let inv_r3 = 1.0 / (r2 * r2.sqrt());
                    let mj = self.stars[j].mass_solar;
                    self.stars[i].acc += (mj * inv_r3) * diff;
                    self.stars[j].acc -= (mi * inv_r3) * diff;
                }
            }

            // 2. Exact bound-star <-> planet mutual gravity (including equal-and-opposite reaction onto stars!)
            for s in &mut self.stars {
                let ps = s.pos;
                let ms = s.mass_solar;
                let mut acc_s = DVec3::ZERO;
                for b in &mut self.bodies {
                    if !b.alive {
                        continue;
                    }
                    let diff = b.pos - ps;
                    let r2 = diff.length_squared() + eps2;
                    let inv_r3 = 1.0 / (r2 * r2.sqrt());
                    acc_s += (b.total_mass_solar() * inv_r3) * diff;
                    b.acc -= (ms * inv_r3) * diff;
                }
                s.acc += acc_s;
            }

            // 3. Optional Passing Field Star Flyby acting on all bound stars + planets
            if self.flyby_star.active {
                let pf = self.flyby_star.pos;
                let mf = self.flyby_star.mass_solar;
                let mut acc_f = DVec3::ZERO;
                for s in &mut self.stars {
                    let diff = pf - s.pos;
                    let r2 = diff.length_squared() + eps2_fly;
                    let inv_r3 = 1.0 / (r2 * r2.sqrt());
                    s.acc += (mf * inv_r3) * diff;
                    acc_f -= (s.mass_solar * inv_r3) * diff;
                }
                for b in &mut self.bodies {
                    if !b.alive {
                        continue;
                    }
                    let diff = pf - b.pos;
                    let r2 = diff.length_squared() + eps2_fly;
                    let inv_r3 = 1.0 / (r2 * r2.sqrt());
                    b.acc += (mf * inv_r3) * diff;
                    acc_f -= (b.total_mass_solar() * inv_r3) * diff;
                }
                self.flyby_star.acc = acc_f;
            }

            // 4. Subtract exact disk-host origin acceleration so the disk frame remains exact!
            let a_origin = if self.config.star_architecture.is_circumbinary() && n_stars >= 2 {
                let m0 = self.stars[0].mass_solar;
                let m1 = self.stars[1].mass_solar;
                (m0 * self.stars[0].acc + m1 * self.stars[1].acc) / (m0 + m1)
            } else {
                self.stars[0].acc
            };
            self.origin_acc = a_origin;

            for (idx, s) in self.stars.iter_mut().enumerate() {
                if !self.config.star_architecture.is_circumbinary() && idx == 0 {
                    s.acc = DVec3::ZERO;
                } else {
                    s.acc -= a_origin;
                }
            }
            for b in &mut self.bodies {
                if b.alive {
                    b.acc -= a_origin;
                }
            }
            if self.flyby_star.active {
                self.flyby_star.acc -= a_origin;
            }
        }

        // Planetary surfaces can be smaller than the stellar softening
        // length. Preserve mutual focusing down to contact.
        let eps2 = self.pair_softening2();
        // Small systems use all pairs. In larger disks only minor-minor
        // interactions are omitted. Keep the two sums in body order.
        let sources = &mut self.gravity_sources;
        sources.clear();
        for (index, b) in self.bodies.iter().enumerate() {
            if b.alive && (n <= 24 || !b.is_minor()) {
                sources.push(GravitySource {
                    index,
                    mass: b.total_mass_solar(),
                    pos: b.pos,
                    acc: b.acc,
                });
            }
        }
        for i in 0..sources.len() {
            let (left, right) = sources.split_at_mut(i + 1);
            left[i].accumulate(right, eps2);
        }
        if n > 24 {
            for (index, b) in self.bodies.iter_mut().enumerate() {
                if !b.alive || !b.is_minor() {
                    continue;
                }
                // Minor bodies sum mutual forces before adding the stellar field.
                let mut minor = GravitySource {
                    index,
                    mass: b.total_mass_solar(),
                    pos: b.pos,
                    acc: DVec3::ZERO,
                };
                minor.accumulate(sources, eps2);
                b.acc += minor.acc;
            }
        }
        for a in sources {
            self.bodies[a.index].acc = a.acc;
        }
    }

    fn pair_softening2(&self) -> f64 {
        if self.reference_dynamics { 1e-8 } else { 1e-16 }
    }

    /// Compute total system mechanical energy and angular momentum vector (in solar/AU/code units)
    /// in the true inertial barycentric frame across all bound stars and planets!
    pub fn total_energy_and_ang_mom(&self) -> (f64, DVec3) {
        let eps2 = self.stellar_softening2();

        let mut m_tot = 0.0;
        let mut sum_mr = DVec3::ZERO;
        let mut sum_mv = DVec3::ZERO;
        for s in &self.stars {
            m_tot += s.mass_solar;
            sum_mr += s.mass_solar * s.pos;
            sum_mv += s.mass_solar * s.vel;
        }
        for b in &self.bodies {
            if !b.alive {
                continue;
            }
            let m = b.total_mass_solar();
            m_tot += m;
            sum_mr += m * b.pos;
            sum_mv += m * b.vel;
        }
        let r_bary = sum_mr / m_tot.max(1e-12);
        let v_bary = sum_mv / m_tot.max(1e-12);

        let mut ke = 0.0;
        let mut pe = 0.0;
        let mut ang_mom = DVec3::ZERO;

        let ns = self.stars.len();
        for i in 0..ns {
            let mi = self.stars[i].mass_solar;
            let ri = self.stars[i].pos - r_bary;
            let vi = self.stars[i].vel - v_bary;
            ke += 0.5 * mi * vi.length_squared();
            ang_mom += mi * ri.cross(vi);

            for j in (i + 1)..ns {
                let mj = self.stars[j].mass_solar;
                let d = ((self.stars[j].pos - self.stars[i].pos).length_squared() + eps2).sqrt();
                pe -= mi * mj / d;
            }
        }

        let n = self.bodies.len();
        for i in 0..n {
            if !self.bodies[i].alive {
                continue;
            }
            let mi = self.bodies[i].total_mass_solar();
            let ri = self.bodies[i].pos - r_bary;
            let vi = self.bodies[i].vel - v_bary;
            ke += 0.5 * mi * vi.length_squared();
            ang_mom += mi * ri.cross(vi);

            for s in &self.stars {
                let ds = ((self.bodies[i].pos - s.pos).length_squared() + eps2).sqrt();
                pe -= s.mass_solar * mi / ds;
            }

            for j in (i + 1)..n {
                if !self.bodies[j].alive {
                    continue;
                }
                // Omit the same minor pairs as the force calculation.
                if n > 24 && self.bodies[i].is_minor() && self.bodies[j].is_minor() {
                    continue;
                }
                let mj = self.bodies[j].total_mass_solar();
                let d = ((self.bodies[j].pos - self.bodies[i].pos).length_squared()
                    + self.pair_softening2())
                .sqrt();
                pe -= mi * mj / d;
            }
        }
        (ke + pe, ang_mom)
    }

    fn verlet_substep(&mut self, dt_orb: f64, dt_myr: f64) {
        let half_dt = 0.5 * dt_orb;
        let is_cb = self.config.star_architecture.is_circumbinary();

        for (idx, s) in self.stars.iter_mut().enumerate() {
            if !is_cb && idx == 0 {
                continue;
            }
            s.vel += s.acc * half_dt;
            self.star_drift[idx] = s.vel * dt_orb;
            s.pos += self.star_drift[idx];
        }
        self.drift_scratch.clear();
        for b in &mut self.bodies {
            if !b.alive {
                self.drift_scratch.push(None);
                continue;
            }
            b.vel += b.acc * half_dt;
            let drift = b.vel * dt_orb;
            self.drift_scratch.push(Some(Drift {
                delta: drift,
                second: DVec3::ZERO,
                length: drift.length(),
            }));
            b.pos += drift;
        }
        let mut flyby_drift = DVec3::ZERO;
        if self.flyby_star.active {
            self.flyby_star.vel += self.flyby_star.acc * half_dt;
            flyby_drift = self.flyby_star.vel * dt_orb;
            self.flyby_star.pos += flyby_drift;
        }

        self.compute_accelerations();

        for (idx, s) in self.stars.iter_mut().enumerate() {
            if !is_cb && idx == 0 {
                continue;
            }
            s.vel += s.acc * half_dt;
        }
        for b in &mut self.bodies {
            if !b.alive {
                continue;
            }
            b.vel += b.acc * half_dt;
        }
        if self.flyby_star.active {
            self.flyby_star.vel += self.flyby_star.acc * half_dt;
            let f_pos = self.flyby_star.pos;
            let f_vel = self.flyby_star.vel;
            let f_mass = self.flyby_star.mass_solar;
            // Cull any body plunging directly into the flyby star's photosphere (< 0.008 AU)
            for (b, drift) in self.bodies.iter_mut().zip(&self.drift_scratch) {
                if b.alive && drift.is_some_and(|d| d.hits_star(b.pos - f_pos, flyby_drift, 0.008))
                {
                    self.monitor.transfers.ejected_me += b.total_mass_me();
                    b.alive = false;
                    self.ejected_count += 1;
                }
            }
            let r_fly = f_pos.length();
            let r_exit = (52.0 * self.config.star_mass_solar.sqrt()).max(26.0);
            if r_fly > r_exit && f_pos.dot(f_vel) > 0.0 {
                // Any planet captured into bound orbit around the departing field star leaves with it!
                for b in &mut self.bodies {
                    if !b.alive {
                        continue;
                    }
                    let df = (b.pos - f_pos).length().max(1e-4);
                    let dv2 = (b.vel - f_vel).length_squared();
                    if 0.5 * dv2 - (f_mass + b.total_mass_solar()) / df < 0.0 {
                        self.monitor.transfers.ejected_me += b.total_mass_me();
                        b.alive = false;
                        self.ejected_count += 1;
                    }
                }
                self.flyby_star.active = false;
            }
        }

        if dt_myr > 0. && self.gas_fraction > TORQUE_CUTOFF {
            self.apply_emergent_disk_torques(dt_orb, dt_myr, false);
        }
    }

    pub fn body_by_id(&self, id: u32) -> Option<&Body> {
        self.bodies.iter().find(|b| b.alive && b.id == id)
    }

    /// Display radius of the host star in AU at adaptive scale.
    pub fn star_visual_radius(&self, cam_dist: f64) -> f64 {
        self.star_visual_radius_for_mode(cam_dist, PlanetScaleMode::Adaptive)
    }

    /// Dynamic host-star display radius in AU for the active `PlanetScaleMode`:
    /// - `TrueScale`: physical main-sequence / Hayashi-inflated stellar photosphere (`R_star` in AU).
    /// - `Adaptive`: coherent sublinear distance-adaptive radius matching planets on free-cam zoom,
    ///   while guaranteeing clearance from the closest major planet orbit and binary companion stars.
    pub fn star_visual_radius_for_mode(&self, cam_dist: f64, mode: PlanetScaleMode) -> f64 {
        self.star_display_radius_for_mode(0, cam_dist, mode)
    }

    /// Display radius in AU for bound star `star_idx` (`0..self.stars.len()`), guaranteeing clean
    /// separation between close binary pairs and between stars and their closest major planets.
    pub fn star_display_radius_for_mode(
        &self,
        star_idx: usize,
        cam_dist: f64,
        mode: PlanetScaleMode,
    ) -> f64 {
        let Some(star) = self.stars.get(star_idx) else {
            return 0.14;
        };
        let m_s = star.mass_solar;
        let phys_star = star_radius_au(m_s, self.age_myr);

        // A selected embryo also needs clearance. In a compact disk the
        // enlarged photosphere can otherwise enclose the inspection camera.
        let star_apo = if star.role == StarRole::OuterCompanion {
            0.0
        } else {
            star.semi_major_axis_au * (1.0 + star.eccentricity.min(0.70))
        };
        let mut r_closest_major = 2.0_f64;
        for b in &self.bodies {
            if b.alive
                && !b.is_rogue
                && (b.total_mass_me() >= 0.12 || self.selected_body_id == Some(b.id))
            {
                let r_b = if star.role == StarRole::OuterCompanion {
                    (b.pos - star.pos).length().max(0.015)
                } else if b.eccentricity < 0.92 && b.semi_major_axis_au > 0.01 {
                    let q = b.semi_major_axis_au * (1.0 - b.eccentricity.min(0.85));
                    (q - star_apo).max(0.015)
                } else {
                    (b.pos - star.pos).length().max(0.015)
                };
                r_closest_major = r_closest_major.min(r_b);
            }
        }
        // Closest sibling bound star periapsis separation (keeps tight eccentric circumbinary pairs steady!)
        let mut d_closest_star = f64::INFINITY;
        for (j, other) in self.stars.iter().enumerate() {
            if j != star_idx {
                let d_s = if star.role != StarRole::OuterCompanion
                    && other.role != StarRole::OuterCompanion
                {
                    (self.config.binary_sep_au * (1.0 - self.config.binary_ecc.min(0.70))).max(0.02)
                } else {
                    let a_outer = star.semi_major_axis_au.max(other.semi_major_axis_au);
                    let e_outer = if star.role == StarRole::OuterCompanion {
                        star.eccentricity
                    } else {
                        other.eccentricity
                    };
                    (a_outer * (1.0 - e_outer.min(0.70)) - star_apo).max(0.02)
                };
                d_closest_star = d_closest_star.min(d_s);
            }
        }

        if mode == PlanetScaleMode::TrueScale {
            return phys_star
                .min(r_closest_major * 0.45)
                .min(d_closest_star * 0.36)
                .max(0.0004);
        }
        let gas_term = if star.role == StarRole::OuterCompanion {
            0.008 * self.gas_fraction
        } else {
            0.022 * self.gas_fraction
        };
        let base = (0.14 + 0.062 * libm::pow(m_s, 0.45) + gas_term).clamp(0.085, 0.23);
        let orbit_cap = (r_closest_major * 0.38).clamp(phys_star.max(0.004), 0.55);
        let pair_cap = if d_closest_star.is_finite() {
            (d_closest_star * 0.24).max(phys_star)
        } else {
            f64::INFINITY
        };
        let zoom_r = if self.selected_body_id.is_some() {
            base
        } else {
            base * adaptive_zoom_scale(cam_dist)
        };
        zoom_r.min(orbit_cap).min(pair_cap).max(phys_star)
    }

    pub fn grid_bins(&self) -> usize {
        GRID_BINS
    }
}

#[cfg(test)]
mod tests;
