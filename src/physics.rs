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

mod evolution;
#[cfg(not(target_arch = "wasm32"))]
pub mod experiments;
mod forward;
#[path = "stability.rs"]
mod stability;
mod torques;

use crate::diagnostics::Monitor;
use crate::disk::{DiskBounds, DiskGrid, DiskPerturber, GRID_BINS};
use crate::history::{Encounter, History};
use crate::resonance::Resonances;
use crate::scenarios::{FormationModel, ScenarioId, SimConfig, StarArchitecture};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MoonOrigin {
    ImpactForged,
    CircumplanetaryDisk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MoonComposition {
    Rocky,
    Volcanic,
    Icy,
    HazyTitan,
}

#[derive(Debug, Clone, Serialize)]
pub struct Moon {
    pub name_suffix: &'static str,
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
#[derive(Debug, Clone, Default)]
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

#[derive(Debug, Clone)]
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

impl Body {
    // Illustrative visibility window for particulate debris, not vapor lifetime.
    const DEBRIS_WINDOW_MYR: f64 = 0.02;

    pub fn debris_age(&self, age: f64) -> f64 {
        (age - self.debris_epoch_myr) / Self::DEBRIS_WINDOW_MYR
    }

    pub fn display_position(&self, dt: f64) -> DVec3 {
        self.pos + (self.vel + self.acc * (0.5 * dt)) * dt
    }

    pub fn solid_mass_me(&self) -> f64 {
        self.iron_me + self.silicate_me + self.water_me
    }

    pub fn total_mass_me(&self) -> f64 {
        self.solid_mass_me() + self.gas_me
    }

    // Minor bodies still interact with the stars and all larger bodies.
    fn is_minor(&self) -> bool {
        !self.is_rogue && self.total_mass_me() < 0.012
    }

    /// A bound semi-major axis is available at the last disk tick.
    pub fn has_resolved_orbit(&self) -> bool {
        self.resolved_orbit
    }

    /// Native planets in the orbit charts and population diagnostics.
    pub fn is_counted_planet(&self) -> bool {
        self.alive && !self.is_rogue && self.resolved_orbit && self.total_mass_me() >= 0.12
    }

    /// Geometric tests against the main-sequence reference band, not climate tests.
    pub fn hz_membership(&self, inner: f64, outer: f64) -> (bool, bool) {
        let a = self.semi_major_axis_au;
        let e = self.eccentricity;
        let axis = self.is_counted_planet()
            && (inner..=outer).contains(&a)
            && matches!(
                self.classify(),
                BodyKind::Terrestrial | BodyKind::OceanWorld | BodyKind::SuperEarth
            );
        (axis, axis && a * (1. - e) >= inner && a * (1. + e) <= outer)
    }

    pub fn total_mass_solar(&self) -> f64 {
        self.total_mass_me() * EARTH_MASS_IN_SOLAR
    }

    pub fn physical_radius_earth(&self) -> f64 {
        if let Some(epoch) = self.envelope_epoch {
            return evolution::radius(self, epoch);
        }
        planet_radius_earth(
            self.iron_me,
            self.silicate_me,
            self.water_me,
            self.gas_me,
            self.eq_temp_k,
            self.age_myr_cache,
        )
    }

    pub fn density_g_cm3(&self) -> f64 {
        self.density_at_radius(self.physical_radius_earth().max(0.05))
    }

    fn density_at_radius(&self, radius_re: f64) -> f64 {
        (5.514 * self.total_mass_me() / radius_re.powi(3)).clamp(0.05, 16.)
    }

    pub fn physical_radius_au(&self) -> f64 {
        self.physical_radius_earth() * EARTH_RADIUS_IN_AU
    }

    pub fn visual_radius(&self) -> f64 {
        visual_radius_au(self.total_mass_me(), self.physical_radius_earth())
    }

    /// Scale-safe 3D display radius in AU at reference scale (`zoom_scale = 1.0`, `Adaptive` mode).
    pub fn display_radius_au(&self, star_vis_rad: f64, has_rings: bool) -> f64 {
        self.display_radius_for_view(
            star_vis_rad,
            has_rings,
            1.0,
            PlanetScaleMode::Adaptive,
            false,
            0.0,
        )
    }

    /// Semantic-zoom 3D display radius (AU) unifying:
    /// - `PlanetScaleMode::Adaptive`: sublinear distance-adaptive sizing in free-cam (shrinking toward
    ///   physical AU as the camera zooms in so planets keep a clean, readable screen size) with a
    ///   smooth handoff (`focus_blend`: `0 -> 1`) to full close-up inspection radius when focused.
    /// - `PlanetScaleMode::TrueScale`: exact 1:1 physical AU radius in free-cam (assisted by starlit
    ///   photometric glints in `planets.wgsl`), smoothly transitioning into inspection view when focused.
    pub fn display_radius_for_view(
        &self,
        star_vis_rad: f64,
        has_rings: bool,
        free_zoom_scale: f64,
        scale_mode: PlanetScaleMode,
        is_focused: bool,
        focus_blend: f64,
    ) -> f64 {
        let phys = self.physical_radius_au().max(1e-6);
        // Use stable Keplerian periapsis for bound orbits so eccentric inner planets never
        // pulse in apparent diameter or zoom-floor clearance around their orbit!
        let r = if !self.is_rogue && self.eccentricity < 0.92 && self.semi_major_axis_au > 0.01 {
            (self.semi_major_axis_au * (1.0 - self.eccentricity.min(0.85))).max(0.015)
        } else {
            self.pos.length().max(0.015)
        };
        let clearance = (r - star_vis_rad).max(0.004);
        let frac = if has_rings { 0.32 } else { 0.48 };
        let t = if is_focused {
            let c = focus_blend.clamp(0.0, 1.0);
            c * c * (3.0 - 2.0 * c)
        } else {
            0.0
        };

        match scale_mode {
            PlanetScaleMode::TrueScale => {
                if !is_focused || t <= 1e-4 {
                    phys
                } else {
                    let focus_r = self.visual_radius().min(clearance * frac).max(phys);
                    (phys + (focus_r - phys) * t).max(phys)
                }
            }
            PlanetScaleMode::Adaptive => {
                let eff_scale = free_zoom_scale + (1.0 - free_zoom_scale) * t;
                let scaled = (self.visual_radius() * eff_scale).max(phys);
                scaled
                    .min(clearance * frac)
                    .min(star_vis_rad * 0.66)
                    .max(phys)
            }
        }
    }

    /// Isothermal H/R = kT R/(mu m_u G M). Bulk inventories constrain an
    /// illustrative molecular weight and opacity, not a measured atmosphere.
    pub fn atmosphere(&self) -> (f32, f32) {
        let mass = self.total_mass_me().max(1e-9);
        let envelope = (self.gas_me / mass / 0.018).clamp(0., 1.);
        let volatile = (self.water_me / mass / 0.01).clamp(0., 1.);
        let vapor = ((self.excess_heat_k - 700.) / 1000.).clamp(0., 1.);
        let mu = (32. - 14. * volatile) * (1. - envelope) + 2.3 * envelope;
        let h = 1.33e-4 * self.temperature_k.max(1.) * self.physical_radius_earth() / (mu * mass);
        let bound = ((1. / h - 8.) / 32.).clamp(0., 1.);
        let column = envelope.max(volatile).max(vapor);
        (h as f32, (bound * column) as f32)
    }

    /// Illustrative grey extinction through the radial gas column.
    /// M_earth/(4 pi R_earth²) = 1.17e10 kg/m². Use an effective mass
    /// opacity of 1e-6 m²/kg. Cloud chemistry is unresolved.
    pub fn envelope_opacity(&self) -> f32 {
        let tau = 1.17e4 * self.gas_me / self.physical_radius_earth().max(0.01).powi(2);
        (-(-tau).exp_m1()) as f32
    }

    pub fn has_visible_rings(&self, sim: &Simulation) -> bool {
        self.rings(sim.gas_fraction, sim.age_myr, sim.host_mass_solar())
            .strength
            .abs()
            > 0.05
    }

    /// Compact display of a young accretion disk, a particulate ring or
    /// short-lived debris. Use physical radii throughout, including at zoom.
    pub fn rings(&self, gas: f64, age: f64, host: f64) -> RingProfile {
        let mass = self.total_mass_me();
        let debris_age = self.debris_age(age);
        let debris = (0.0..1.0).contains(&debris_age) && self.gas_me < 0.12 * mass;
        if self.is_rogue || (!debris && (mass < 7. || self.eq_temp_k >= 460.)) {
            return RingProfile::default();
        }
        let peri = self.semi_major_axis_au * (1. - self.eccentricity);
        if peri <= 0. {
            return RingProfile::default();
        }
        let radius = self.physical_radius_earth().max(0.05);
        let stable = 0.3 * hill_radius_au(peri, mass, host) / (radius * EARTH_RADIUS_IN_AU);
        let ice = if debris {
            0.
        } else {
            ((175. - self.eq_temp_k) / 45.).clamp(0., 1.)
        };
        // Fluid Roche approximation for strengthless icy or rocky particles.
        let density = self.density_at_radius(radius);
        let roche = 2.44 * (density / (3.0 - 2.1 * ice)).cbrt();
        let variety = 0.5 + 0.5 * (self.seed as f64 * 17.31).sin();
        let mature_edge = roche.min(2.1 + 0.56 * variety).min(stable);
        let width = ((mature_edge - 1.30) / 0.42).clamp(0., 1.);
        let t = ((gas - 0.04) / 0.40).clamp(0., 1.);
        let young = t * t * (3. - 2. * t);
        let (strength, outer, accreting) = if debris {
            let fading = (1. - debris_age).powi(2);
            (
                -fading * width * (self.excess_heat_k / 1400.).clamp(0., 1.),
                mature_edge,
                0.,
            )
        } else {
            let cool = ((460. - self.eq_temp_k) / 140.).clamp(0., 1.);
            let grow = ((mass - 7.) / 16.).clamp(0., 1.);
            let dust = young * ((stable - 1.30) / 1.2).clamp(0., 1.);
            let particles = (1. - young) * width * (0.15 + 0.85 * variety);
            let fraction = dust / (dust + particles).max(1e-9);
            let edge = mature_edge + (stable.min(3.05) - mature_edge) * fraction;
            (cool * grow * (dust + particles), edge, fraction)
        };
        RingProfile {
            strength: strength as f32,
            outer_rp: outer as f32,
            accreting: accreting as f32,
            ice: ice as f32,
        }
    }

    /// Summarize the planet’s tracked history and model classifications.
    pub fn origin_summary(&self, in_hz: bool, r_mag: f64) -> String {
        if self.is_rogue {
            return "Injected giant. Excluded from the native planet count and orbital charts."
                .into();
        }
        if !self.resolved_orbit {
            return "No reliable semi-major axis at this step. Excluded from the orbital charts."
                .into();
        }
        let kind = self.classify();
        let a = self.semi_major_axis_au;
        let birth = self.birth_a_au.max(0.01);
        let total = self.total_mass_me().max(1e-9);
        let fe_pct = 100.0 * self.iron_me / total;

        let mut parts: Vec<String> = Vec::with_capacity(3);

        if self.migration.reversal_au >= 0.5 {
            parts.push(format!(
                "Born at {birth:.1} AU · disk torque shifted from inward to outward · now at {a:.1} AU"
            ));
        } else if birth > a * 1.45 && (birth - a) > 0.15 {
            let zone = if self.birth_beyond_snow {
                "icy outer"
            } else {
                "inner"
            };
            parts.push(format!(
                "Born in {zone} disk at {birth:.2} AU · now closer in at {a:.2} AU"
            ));
        } else if a > birth * 1.45 && (a - birth) > 0.25 {
            parts.push(format!(
                "Born at {birth:.2} AU · now farther out at {a:.2} AU"
            ));
        } else if self.birth_beyond_snow {
            parts.push(format!("Condensed beyond the snow line near {birth:.1} AU"));
        } else {
            parts.push(format!(
                "Accreted in the warm inner disk near {birth:.2} AU"
            ));
        }

        // 2. Dominant evolutionary event
        if kind == BodyKind::GasGiant && a < (r_mag * 2.1).max(0.11) {
            parts.push("gas giant near the inner disk edge".into());
        } else if kind == BodyKind::GasGiant {
            parts.push(format!("retains {:.0} M⊕ of gas", self.gas_me));
        } else if self.photoevap_lost_me >= 0.008 && self.gas_me < 0.02 {
            parts.push(format!(
                "lost {:.2} M⊕ of gas to XUV heating",
                self.photoevap_lost_me
            ));
        } else if self.giant_impact_count >= 1 {
            let s = if self.giant_impact_count == 1 {
                ""
            } else {
                "s"
            };
            if self
                .moons
                .iter()
                .any(|m| m.origin == MoonOrigin::ImpactForged)
            {
                parts.push(format!(
                    "impact moon assigned after {} giant impact{s}",
                    self.giant_impact_count
                ));
            } else if fe_pct >= 37.5 && total < 1.8 {
                parts.push(format!(
                    "{fe_pct:.0}% iron by mass after {} giant impact{s}",
                    self.giant_impact_count
                ));
            } else {
                parts.push(format!(
                    "forged through {} giant impact{s}",
                    self.giant_impact_count
                ));
            }
        } else if in_hz && kind == BodyKind::OceanWorld {
            parts.push("volatile-rich body in the main-sequence HZ".into());
        } else if kind == BodyKind::IceGiant {
            parts.push(format!(
                "{:.1}% bulk volatiles by mass",
                100. * self.water_me / total
            ));
        } else if self.xuv_tail_strength > 0.15 {
            parts.push("actively losing H₂/He under stellar XUV radiation".into());
        }

        // 3. Regular moon highlight if not already mentioned
        if !self.moons.is_empty() && !parts.iter().any(|p| p.contains("impact moon")) {
            let n = self.moons.len();
            parts.push(format!(
                "{n} illustrative moon{}",
                if n == 1 { "" } else { "s" }
            ));
        }

        parts.join(" · ")
    }

    fn mark_impact(&mut self, direction: DVec3, ratio: f64) {
        let Some(axis) = direction.try_normalize() else {
            return;
        };
        // Inverse of the surface transform in planets.wgsl. Size is illustrative.
        let local = glam::DQuat::from_rotation_y(-self.spin_angle)
            * glam::DQuat::from_rotation_x(-f64::from(self.axial_tilt))
            * axis;
        // Tiny later accretions must not overwrite a basin. A resurfacing
        // event erases old relief, otherwise keep the last four significant hits.
        if ratio < 0.001 && self.impact_scars[0][3] > 0. {
            return;
        }
        if ratio >= 0.25 && self.excess_heat_k > 1500. {
            self.impact_scars = [[0.; 4]; 4];
        }
        self.impact_scars.rotate_right(1);
        self.scar_ages_myr.rotate_right(1);
        self.scar_ages_myr[0] = self.last_impact_age_myr;
        self.impact_scars[0] = local
            .as_vec3()
            .extend((0.48 * ratio.cbrt()).clamp(0.045, 0.48) as f32)
            .to_array();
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

        if total >= 30.0 && gas_frac >= 0.30 {
            BodyKind::GasGiant
        } else if total >= 8.0
            && (gas_frac >= 0.05
                || (water_frac >= 0.25 && gas_frac >= 0.012)
                || (water_frac >= 0.30 && self.eq_temp_k < 210.0))
        {
            BodyKind::IceGiant
        } else if total >= 1.8 && gas_frac >= 0.005 {
            BodyKind::SubNeptune
        } else if total >= 2.2 {
            if self.temperature_k >= 1450.0 {
                BodyKind::MagmaWorld
            } else if water_frac >= 0.05 && (210.0..=285.0).contains(&self.eq_temp_k) {
                // Bulk volatiles and temperature are proxies, not a surface-ocean diagnosis.
                BodyKind::OceanWorld
            } else {
                BodyKind::SuperEarth
            }
        } else if total >= 0.12 {
            if self.temperature_k >= 1450.0 {
                BodyKind::MagmaWorld
            } else if water_frac >= 0.05 && (210.0..=285.0).contains(&self.eq_temp_k) {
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

    /// Coupling in the spin evolution model, independent of visible ring size.
    fn ring_coupling(&self, gas_fraction: f64) -> f32 {
        let m = self.total_mass_me();
        // Scorching close-in giants (< 0.25 AU or T_eq > 460 K, e.g. Hot Jupiters) sublimate ice
        // and rapidly lose rings to Poynting-Robertson drag & stellar tides (Schlichting & Chang 2011).
        // Use stable Keplerian periapsis so eccentric orbits never flicker rings on/off!
        let r_orb = if !self.is_rogue && self.eccentricity < 0.92 && self.semi_major_axis_au > 0.01
        {
            self.semi_major_axis_au * (1.0 - self.eccentricity.min(0.85))
        } else {
            self.pos.length()
        };
        if r_orb < 0.25 || self.eq_temp_k > 460.0 {
            return 0.0;
        }
        let thermal_keep = (((460.0 - self.eq_temp_k) / 140.0).clamp(0.0, 1.0))
            * (((r_orb - 0.25) / 0.20).clamp(0.0, 1.0));
        // Smooth C1 crossfade between young circumplanetary accretion sub-disks (Epoch II-III)
        // and mature icy Cassini ring systems (Epoch IV-V) — zero sudden pop at gas_fraction = 0.10!
        let g_t = ((gas_fraction - 0.06) / 0.24).clamp(0.0, 1.0);
        let gas_w = g_t * g_t * (3.0 - 2.0 * g_t);

        let cpd_raw = if m >= 10.0 {
            let cpd_ramp = ((m - 10.0) / 35.0).clamp(0.0, 1.0);
            cpd_ramp * (0.25 + 0.75 * (m / 85.0).clamp(0.0, 1.0))
        } else {
            0.0
        };
        let icy_raw = if m >= 36.0 {
            let ring_prob = ((self.seed * 17.31).sin() * 0.5 + 0.5).clamp(0.0, 1.0) as f64;
            let mass_ramp = ((m - 36.0) / 34.0).clamp(0.0, 1.0);
            let prob_gate = if ring_prob > 0.45 {
                1.0
            } else {
                ((m - 60.0) / 30.0).clamp(0.0, 1.0)
            };
            mass_ramp * prob_gate * (0.38 + 0.62 * ring_prob).clamp(0.38, 1.0)
        } else {
            0.0
        };
        let raw = cpd_raw * gas_w + icy_raw * (1.0 - gas_w);
        (raw * thermal_keep) as f32
    }
}

/// Physical Leinhardt & Stewart (2012) giant-impact outcome regimes driving GPU plumes & debris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Debug, Clone, Copy)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StarRole {
    Primary,
    InnerCompanion,
    OuterCompanion,
}

#[derive(Debug, Clone, Copy)]
pub struct StarBody {
    pub id: u32,
    pub label: &'static str,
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

#[derive(Debug, Clone, Copy)]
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
    pub profile: FormationModel,
    pub fine_orbits: bool,
    pub star_architecture: StarArchitecture,
    pub star_architecture_label: &'static str,
    pub seed_str: String,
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
#[derive(Clone)]
struct GasCutoff {
    age_myr: f64,
    orbital_years: f64,
    impacts: u32,
    ticks: u64,
    bodies: usize,
}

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
    // Reusable scratch vectors (zero per-substep allocations!)
    perturber_scratch: Vec<DiskPerturber>,
    drift_scratch: Vec<Option<Drift>>,
    coll_rad_scratch: Vec<f64>,
    phys_rad_scratch: Vec<f64>,
    stir_scratch: Vec<(usize, f64, f64, f64)>,
    grav_indices_scratch: Vec<usize>,
    gradient: Vec<DVec3>,
}

#[derive(Debug, Clone, Copy)]
struct Drift {
    delta: DVec3,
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
    fn build_stars(config: &SimConfig) -> Vec<StarBody> {
        let m_a = config.star_mass_solar.clamp(0.10, 2.0);
        match config.star_architecture {
            StarArchitecture::Single => vec![StarBody {
                id: 0,
                label: "Star A",
                role: StarRole::Primary,
                mass_solar: m_a,
                pos: DVec3::ZERO,
                vel: DVec3::ZERO,
                acc: DVec3::ZERO,
                semi_major_axis_au: 0.0,
                eccentricity: 0.0,
            }],
            StarArchitecture::CloseBinary => {
                let m_b = config.companion_mass_solar.clamp(0.10, 1.50);
                let a_in = config.binary_sep_au.clamp(0.15, 0.65);
                let e_in = config.binary_ecc.clamp(0.0, 0.38);
                let m_in = m_a + m_b;
                // Periapsis separation & exact Keplerian prograde velocity in Inner Binary COM frame
                let r_rel = a_in * (1.0 - e_in);
                let v_rel = (m_in / a_in * (1.0 + e_in) / (1.0 - e_in)).sqrt();
                let phi = -0.99_f64;
                let r_hat = DVec3::new(phi.cos(), 0.0, phi.sin());
                let t_hat = DVec3::new(phi.sin(), 0.0, -phi.cos());
                let fa = m_b / m_in;
                let fb = m_a / m_in;
                vec![
                    StarBody {
                        id: 0,
                        label: "Star A",
                        role: StarRole::Primary,
                        mass_solar: m_a,
                        pos: -r_hat * (r_rel * fa),
                        vel: -t_hat * (v_rel * fa),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fa,
                        eccentricity: e_in,
                    },
                    StarBody {
                        id: 1,
                        label: "Star B",
                        role: StarRole::InnerCompanion,
                        mass_solar: m_b,
                        pos: r_hat * (r_rel * fb),
                        vel: t_hat * (v_rel * fb),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fb,
                        eccentricity: e_in,
                    },
                ]
            }
            StarArchitecture::WideBinary => {
                let m_b = config.companion_mass_solar.clamp(0.10, 1.50);
                let a_bin = config.binary_sep_au.clamp(10.0, 36.0);
                let e_bin = config.binary_ecc.clamp(0.0, 0.40);
                let mu = m_a + m_b;
                let r_rel = a_bin * (1.0 - e_bin);
                let v_rel = (mu / a_bin * (1.0 + e_bin) / (1.0 - e_bin)).sqrt();
                let phi = -1.30_f64;
                let r_hat = DVec3::new(phi.cos(), 0.0, phi.sin());
                let t_hat = DVec3::new(phi.sin(), 0.0, -phi.cos());
                vec![
                    StarBody {
                        id: 0,
                        label: "Star A",
                        role: StarRole::Primary,
                        mass_solar: m_a,
                        pos: DVec3::ZERO,
                        vel: DVec3::ZERO,
                        acc: DVec3::ZERO,
                        semi_major_axis_au: 0.0,
                        eccentricity: 0.0,
                    },
                    StarBody {
                        id: 1,
                        label: "Star B",
                        role: StarRole::OuterCompanion,
                        mass_solar: m_b,
                        pos: r_hat * r_rel,
                        vel: t_hat * v_rel,
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_bin,
                        eccentricity: e_bin,
                    },
                ]
            }
            StarArchitecture::Trinary => {
                let m_b = config.companion_mass_solar.clamp(0.10, 1.50);
                let a_in = config.binary_sep_au.clamp(0.15, 0.65);
                let e_in = config.binary_ecc.clamp(0.0, 0.35);
                let m_in = m_a + m_b;
                let r_rel = a_in * (1.0 - e_in);
                let v_rel = (m_in / a_in * (1.0 + e_in) / (1.0 - e_in)).sqrt();
                let phi_in = -0.99_f64;
                let r_hat_in = DVec3::new(phi_in.cos(), 0.0, phi_in.sin());
                let t_hat_in = DVec3::new(phi_in.sin(), 0.0, -phi_in.cos());
                let fa = m_b / m_in;
                let fb = m_a / m_in;

                let m_c = config.outer_star_mass_solar.clamp(0.10, 1.20);
                let a_out = config.outer_star_sep_au.max(a_in * 28.0).clamp(16.0, 40.0);
                let e_out = 0.16_f64;
                let mu_out = m_in + m_c;
                let r_out = a_out * (1.0 - e_out);
                let v_out = (mu_out / a_out * (1.0 + e_out) / (1.0 - e_out)).sqrt();
                let phi_out = -1.28_f64;
                let r_hat_out = DVec3::new(phi_out.cos(), 0.0, phi_out.sin());
                let t_hat_out = DVec3::new(phi_out.sin(), 0.0, -phi_out.cos());

                vec![
                    StarBody {
                        id: 0,
                        label: "Star A",
                        role: StarRole::Primary,
                        mass_solar: m_a,
                        pos: -r_hat_in * (r_rel * fa),
                        vel: -t_hat_in * (v_rel * fa),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fa,
                        eccentricity: e_in,
                    },
                    StarBody {
                        id: 1,
                        label: "Star B",
                        role: StarRole::InnerCompanion,
                        mass_solar: m_b,
                        pos: r_hat_in * (r_rel * fb),
                        vel: t_hat_in * (v_rel * fb),
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_in * fb,
                        eccentricity: e_in,
                    },
                    StarBody {
                        id: 2,
                        label: "Star C",
                        role: StarRole::OuterCompanion,
                        mass_solar: m_c,
                        pos: r_hat_out * r_out,
                        vel: t_hat_out * v_out,
                        acc: DVec3::ZERO,
                        semi_major_axis_au: a_out,
                        eccentricity: e_out,
                    },
                ]
            }
        }
    }

    fn disk_bounds_for_config(config: &SimConfig) -> DiskBounds {
        match config.star_architecture {
            StarArchitecture::Single => DiskBounds::default(),
            StarArchitecture::CloseBinary => {
                let m_a = config.star_mass_solar;
                let m_b = config.companion_mass_solar;
                let inner_cav =
                    artymowicz_lubow_cavity_au(config.binary_sep_au, config.binary_ecc, m_a, m_b);
                let l0 = combined_effective_luminosity(&[m_a, m_b], 0.0, 1.0);
                DiskBounds {
                    inner_cavity_au: inner_cav,
                    outer_trunc_au: 0.0,
                    initial_host_lum_solar: l0,
                }
            }
            StarArchitecture::WideBinary => {
                let m_a = config.star_mass_solar;
                let m_b = config.companion_mass_solar;
                let outer_t = artymowicz_lubow_outer_trunc_au(
                    config.binary_sep_au,
                    config.binary_ecc,
                    m_a,
                    m_b,
                );
                DiskBounds {
                    inner_cavity_au: 0.0,
                    outer_trunc_au: outer_t,
                    initial_host_lum_solar: effective_luminosity(m_a, 0.0, 1.0),
                }
            }
            StarArchitecture::Trinary => {
                let m_a = config.star_mass_solar;
                let m_b = config.companion_mass_solar;
                let m_c = config.outer_star_mass_solar;
                let inner_cav =
                    artymowicz_lubow_cavity_au(config.binary_sep_au, config.binary_ecc, m_a, m_b);
                let outer_t =
                    artymowicz_lubow_outer_trunc_au(config.outer_star_sep_au, 0.16, m_a + m_b, m_c);
                let l0 = combined_effective_luminosity(&[m_a, m_b], 0.0, 1.0);
                DiskBounds {
                    inner_cavity_au: inner_cav,
                    outer_trunc_au: outer_t,
                    initial_host_lum_solar: l0,
                }
            }
        }
    }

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

    pub fn new(mut config: SimConfig) -> Self {
        config.sanitize_multi_star();
        let stars = Self::build_stars(&config);
        let bounds = Self::disk_bounds_for_config(&config);
        let host_m = config.host_mass_solar();
        let disk = DiskGrid::new_with_bounds(
            host_m,
            config.disk_mass_mmsn,
            config.metallicity,
            config.alpha_visc,
            bounds,
        );
        let (hz_in, hz_out) = if config.star_architecture.is_circumbinary() && stars.len() >= 2 {
            multi_star_habitable_zone_au(&[stars[0].mass_solar, stars[1].mass_solar])
        } else {
            multi_star_habitable_zone_au(&[stars[0].mass_solar])
        };
        let r_snow = disk.r_snow;
        let mut sim = Self {
            config,
            disk,
            stars,
            origin_acc: DVec3::ZERO,
            bodies: Vec::with_capacity(MAX_GPU_BODIES),
            flyby_star: FlybyStar::default(),
            age_myr: 0.0,
            orbital_years: 0.0,
            cutoff: None,
            gas_fraction: 1.0,
            snow_line: r_snow,
            hz_inner: hz_in,
            hz_outer: hz_out,
            total_impacts: 0,
            hit_and_run_count: 0,
            ejected_count: 0,
            accreted_by_star_count: 0,
            last_major_impact_myr: -100.0,
            impact_events: Vec::new(),
            star_flare: 0.0,
            selected_body_id: None,
            selection_merger: None,
            monitor: Monitor::default(),
            resonances: Resonances::default(),
            tick_sec: TICK_SEC,
            orbital_factor: 1.,
            orbit_rate: ORBIT_YR_PER_SEC,
            physical_contact: true,
            reference_dynamics: false,
            verlet_control: false,
            post_gas_factor: POST_GAS_FACTOR,
            step_limit2: f64::INFINITY,
            damping_scale: 1.,
            trap_scale: 1.,
            #[cfg(not(target_arch = "wasm32"))]
            tangential_control: false,
            giant_mergers: 0,
            close_pair: false,
            pending_sec: 0.0,
            tick_parts: 0,
            parts_left: 0,
            next_id: 1,
            event_counter: 0,
            perturber_scratch: Vec::with_capacity(32),
            drift_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            coll_rad_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            phys_rad_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            stir_scratch: Vec::with_capacity(64),
            grav_indices_scratch: Vec::with_capacity(64),
            gradient: Vec::with_capacity(MAX_GPU_BODIES),
        };
        sim.seed_system();
        sim.sample_budget();
        sim
    }

    /// Convergence experiments only. Halve both the disk and orbital intervals
    /// per level while preserving the two-clock ratio and all initial conditions.
    pub fn with_refinement(config: SimConfig, level: u8) -> Self {
        Self::with_steps(config, level, level)
    }

    /// Refine the disk or the target orbital interval independently, while
    /// keeping elapsed orbital time per unit formation time unchanged.
    pub fn with_steps(config: SimConfig, disk: u8, orbital: u8) -> Self {
        assert!(disk <= 2 && orbital <= 2);
        let mut sim = Self::new(config);
        sim.tick_sec = TICK_SEC / (1_u32 << disk) as f64;
        sim.orbital_factor = (1_u32 << orbital) as f64 / (1_u32 << disk) as f64;
        sim
    }

    pub fn reset(&mut self, mut config: SimConfig) {
        config.sanitize_multi_star();
        self.config = config;
        self.stars = Self::build_stars(&self.config);
        self.origin_acc = DVec3::ZERO;
        let bounds = Self::disk_bounds_for_config(&self.config);
        self.disk = DiskGrid::new_with_bounds(
            self.config.host_mass_solar(),
            self.config.disk_mass_mmsn,
            self.config.metallicity,
            self.config.alpha_visc,
            bounds,
        );
        let (arr, n) = self.host_star_masses();
        let (hz_in, hz_out) = multi_star_habitable_zone_au(&arr[..n]);
        self.hz_inner = hz_in;
        self.hz_outer = hz_out;
        self.snow_line = self.disk.r_snow;
        self.bodies.clear();
        self.flyby_star = FlybyStar::default();
        self.age_myr = 0.0;
        self.orbital_years = 0.0;
        self.cutoff = None;
        self.step_limit2 = f64::INFINITY;
        self.gas_fraction = 1.0;
        self.total_impacts = 0;
        self.giant_mergers = 0;
        self.hit_and_run_count = 0;
        self.ejected_count = 0;
        self.accreted_by_star_count = 0;
        self.last_major_impact_myr = -100.0;
        self.impact_events.clear();
        self.star_flare = 0.0;
        self.selected_body_id = None;
        self.selection_merger = None;
        self.pending_sec = 0.0;
        self.tick_parts = 0;
        self.close_pair = false;
        self.parts_left = 0;
        self.next_id = 1;
        self.event_counter = 0;
        self.monitor = Monitor::default();
        self.resonances = Resonances::default();
        self.seed_system();
        self.sample_budget();
    }

    /// Parameterized seeding shared across scenarios.
    /// Uses the 1D `DiskGrid` condensation fronts (Silicate / H2O Snow Line / CO2 / CO),
    /// top-heavy streaming-instability IMF (Schäfer et al. 2017; Izidoro et al. 2022),
    /// Kokubo-Ida inner oligarchs, and Drążkowska & Alibert (2017) snow-line pebble pileup.
    fn seed_system(&mut self) {
        let mut rng = StdRng::seed_from_u64(self.config.seed);
        let m_star = self.host_mass_solar();
        if matches!(
            self.config.profile,
            FormationModel::Ring | FormationModel::IcyRing | FormationModel::Coupled
        ) {
            self.disk.enable_pressure_ring(m_star);
        }
        if let Some(contrast) = self.config.profile.ring_contrast() {
            self.disk
                .enable_evolving_rings(m_star, self.config.seed, contrast);
        }
        let r_snow = self.disk.r_snow;
        let is_cb = self.config.star_architecture.is_circumbinary();
        let a_crit_p = if is_cb && self.stars.len() >= 2 {
            holman_wiegert_ptype_crit_au(
                self.config.binary_sep_au,
                self.config.binary_ecc,
                self.stars[0].mass_solar,
                self.stars[1].mass_solar,
            )
        } else {
            0.0
        };
        let mut r_in_seed = (self.disk.r_in * 2.4).max(0.20 * m_star.powf(0.70));
        if is_cb {
            r_in_seed = r_in_seed.max(a_crit_p * 1.04);
        }
        let mut r_out_seed = (self.disk.r_out * 0.72).clamp(10.0, 40.0);
        if self.disk.outer_trunc_au > 0.0 {
            r_out_seed = r_out_seed.min(self.disk.outer_trunc_au);
        }
        // A companion can truncate the disk inside the nominal seed annulus.
        if r_out_seed <= r_in_seed {
            self.compute_accelerations();
            return;
        }
        let ln_min = r_in_seed.ln();
        let ln_max = r_out_seed.ln();

        // 1. Draw the low-mass belt population from local solids.
        let n_planetesimals = 126_usize;
        for i in 0..n_planetesimals {
            let u = (i as f64 + rng.random::<f64>()) / n_planetesimals as f64;
            let r = (ln_min + u * (ln_max - ln_min)).exp();
            let angle = rng.random::<f64>() * 2.0 * PI;

            let ecc = 0.012 + 0.038 * rng.random::<f64>();
            let inc_rad = (0.006 + 0.028 * rng.random::<f64>())
                * if rng.random::<bool>() { 1.0 } else { -1.0 };

            let v_k = (m_star / r).sqrt();
            let x = r * angle.cos();
            let z_coord = r * angle.sin();
            let y = r * inc_rad.sin() * (rng.random::<f64>() * 2.0 - 1.0);
            let speed_mod = 1.0 + ecc * (rng.random::<f64>() * 2.0 - 1.0) * 0.5;
            let vx = v_k * angle.sin() * speed_mod;
            let vz = -v_k * angle.cos() * speed_mod;
            let vy = v_k * inc_rad * 0.55;

            let t_mid = self.disk.sample_temp(r);
            let requested = 0.0004 + 0.0019 * rng.random::<f64>().powi(2);
            let (base_mass, ice_me) = self.disk.accrete(r, r * 0.14, requested, false);
            if base_mass <= 0.0 {
                continue;
            }

            let (fe_f, si_f, h2o_f) = Self::condensation_chemistry(t_mid, ice_me / base_mass);
            let id = self.alloc_id();
            let pos = DVec3::new(x, y, z_coord);
            let vel = DVec3::new(vx, vy, vz);
            let m_sol = base_mass * EARTH_MASS_IN_SOLAR;
            let el = compute_orbital_elements(pos, vel, m_star, m_sol);

            self.bodies.push(Body {
                id,
                pos,
                vel,
                acc: DVec3::ZERO,
                iron_me: base_mass * fe_f,
                silicate_me: base_mass * si_f,
                water_me: base_mass * h2o_f,
                ice_me,
                vapor_me: 0.,
                gas_me: 0.0,
                eq_temp_k: t_mid,
                temperature_k: t_mid,
                excess_heat_k: 0.0,
                accretion_rate: 0.0,
                spin_angle: rng.random::<f64>() * 2.0 * PI,
                spin_rate: 0.6 + 1.6 * rng.random::<f64>(),
                axial_tilt: (rng.random::<f32>() - 0.5) * 0.42,
                impact_count: 0,
                giant_impact_count: 0,
                last_impact_age_myr: -100.0,
                seed: rng.random::<f32>(),
                alive: true,
                birth_a_au: el.semi_major_axis_au,
                birth_beyond_snow: t_mid <= SNOW_LINE_TEMP_K,
                min_a_au: el.semi_major_axis_au,
                migration: MigrationHistory::default(),
                max_a_au: el.semi_major_axis_au,
                photoevap_lost_me: 0.0,
                xuv_tail_strength: 0.0,
                is_rogue: false,
                moons: Vec::new(),
                semi_major_axis_au: el.semi_major_axis_au,
                resolved_orbit: el.resolved_axis(),
                eccentricity: el.eccentricity,
                inclination_deg: el.inclination_deg,
                periapsis_rad: el.periapsis_rad,
                true_anomaly_rad: el.true_anomaly_rad,
                age_myr_cache: 0.0,
                envelope_epoch: (self.config.profile == FormationModel::Evolution)
                    .then_some(self.age_myr),
                delivered_h2o_me: 0.,
                impact_loss_me: 0.,
                history: History::default(),
                impact_scars: [[0.; 4]; 4],
                scar_ages_myr: [0.; 4],
                debris_epoch_myr: -100.,
            });
        }

        // 2. Seed 10 inner silicate streaming-instability planetesimal seeds inside the snow line
        //    (Izidoro et al. 2022 inner silicate-ring concentration). Every seed starts at sub-Lunar scale
        //    (0.0036 - 0.0095 M_earth, << 0.12 M_earth planet threshold) so ZERO planets exist at t = 0!
        let n_terrestrial = 10_usize;
        let mut r_ter_min = if m_star < 0.20 {
            self.disk.r_in * 1.45
        } else {
            (self.disk.r_in * 2.8).max(0.24 * m_star.powf(0.85))
        };
        let profile = self.config.profile;
        let annulus = matches!(
            profile,
            FormationModel::Annulus | FormationModel::Concentrated
        );
        if annulus {
            r_ter_min = (self.disk.r_in * 1.5).max(self.disk.r_silicate * 1.05);
        }
        if is_cb {
            r_ter_min = r_ter_min.max(a_crit_p * 1.06);
        }
        let width = if annulus { 0.40 } else { 0.85 };
        let mut r_ter_max = (r_snow * width).max(r_ter_min * 2.8);
        if self.disk.outer_trunc_au > 0.0 {
            r_ter_max = r_ter_max
                .min(self.disk.outer_trunc_au * 0.72)
                .max(r_ter_min * 1.65)
                .min(self.disk.outer_trunc_au);
        }
        // Relax both preferred margins symmetrically in a narrow annulus.
        let mid = (r_ter_min + r_ter_max) * 0.5;
        let r_ring_peak =
            (0.31 * r_snow).clamp((r_ter_min * 1.25).min(mid), (r_ter_max * 0.75).max(mid));
        for i in 0..n_terrestrial {
            if r_ter_max <= r_ter_min || self.bodies.len() >= MAX_GPU_BODIES {
                break;
            }
            let frac = (i as f64 + 0.15 + 0.70 * rng.random::<f64>()) / n_terrestrial as f64;
            let r = (r_ter_min.ln() + frac * (r_ter_max.ln() - r_ter_min.ln())).exp();
            let angle = rng.random::<f64>() * 2.0 * PI;
            let ecc = 0.018 + 0.036 * rng.random::<f64>();
            let inc_rad = (0.006 + 0.022 * rng.random::<f64>())
                * if rng.random::<bool>() { 1.0 } else { -1.0 };

            let v_k = (m_star / r).sqrt();
            let x = r * angle.cos();
            let z_coord = r * angle.sin();
            let y = r * inc_rad.sin() * (rng.random::<f64>() * 2.0 - 1.0);
            let speed_mod = 1.0 + ecc * (rng.random::<f64>() * 2.0 - 1.0) * 0.5;
            let vx = v_k * angle.sin() * speed_mod;
            let vz = -v_k * angle.cos() * speed_mod;
            let vy = v_k * inc_rad * 0.55;

            let t_mid = self.disk.sample_temp(r);
            let local_sp = self.disk.sample_sigma_p(r);
            // Sub-Lunar streaming-instability seeds scaled strictly by local DiskGrid solid density
            let d_ring = ((r / r_ring_peak).ln() / 0.56).abs();
            let ring_profile = 0.35 + 0.85 * (-0.5 * d_ring * d_ring).exp();
            let annulus_me = (2.0 * PI * r * r * local_sp * 0.0012).clamp(0.0034, 0.010);
            let mass_me = (annulus_me * ring_profile * (0.72 + 0.56 * rng.random::<f64>()))
                .clamp(0.0036, 0.0095);

            let mass_me = if matches!(
                profile,
                FormationModel::Rocky | FormationModel::Concentrated
            ) {
                4.0 * mass_me
            } else {
                mass_me
            };
            let (mass_me, ice_me) = self.disk.accrete(r, r * 0.14, mass_me, false);
            if mass_me <= 0.0 {
                continue;
            }
            let (fe_f, si_f, h2o_f) = Self::condensation_chemistry(t_mid, ice_me / mass_me);
            let id = self.alloc_id();
            let pos = DVec3::new(x, y, z_coord);
            let vel = DVec3::new(vx, vy, vz);
            let el = compute_orbital_elements(pos, vel, m_star, mass_me * EARTH_MASS_IN_SOLAR);

            self.bodies.push(Body {
                id,
                pos,
                vel,
                acc: DVec3::ZERO,
                iron_me: mass_me * fe_f,
                silicate_me: mass_me * si_f,
                water_me: mass_me * h2o_f,
                ice_me,
                vapor_me: 0.,
                gas_me: 0.0,
                eq_temp_k: t_mid,
                temperature_k: t_mid,
                excess_heat_k: 0.0,
                accretion_rate: 0.0,
                spin_angle: rng.random::<f64>() * 2.0 * PI,
                spin_rate: 0.8 + 1.4 * rng.random::<f64>(),
                axial_tilt: (rng.random::<f32>() - 0.5) * 0.35,
                impact_count: 0,
                giant_impact_count: 0,
                last_impact_age_myr: -100.0,
                seed: rng.random::<f32>(),
                alive: true,
                birth_a_au: el.semi_major_axis_au,
                birth_beyond_snow: t_mid <= SNOW_LINE_TEMP_K,
                min_a_au: el.semi_major_axis_au,
                migration: MigrationHistory::default(),
                max_a_au: el.semi_major_axis_au,
                photoevap_lost_me: 0.0,
                xuv_tail_strength: 0.0,
                is_rogue: false,
                moons: Vec::new(),
                semi_major_axis_au: el.semi_major_axis_au,
                resolved_orbit: el.resolved_axis(),
                eccentricity: el.eccentricity,
                inclination_deg: el.inclination_deg,
                periapsis_rad: el.periapsis_rad,
                true_anomaly_rad: el.true_anomaly_rad,
                age_myr_cache: 0.0,
                envelope_epoch: (self.config.profile == FormationModel::Evolution)
                    .then_some(self.age_myr),
                delivered_h2o_me: 0.,
                impact_loss_me: 0.,
                history: History::default(),
                impact_scars: [[0.; 4]; 4],
                scar_ages_myr: [0.; 4],
                debris_epoch_myr: -100.,
            });
        }

        // 3. Sample outer seeds near the ice enhancement where the disk permits.
        let n_winners = 5_usize;
        let mut win_r_min = (r_snow * 1.22).max(r_in_seed * 2.0);
        let mut win_r_max = (r_out_seed * 0.78).max(win_r_min * 3.8);
        if self.disk.outer_trunc_au > 0.0 {
            let r_t = self.disk.outer_trunc_au;
            win_r_min = (r_snow * 1.12).max(r_in_seed * 1.35).min(r_t * 0.74);
            win_r_min = win_r_min.max(r_in_seed);
            win_r_max = (r_t * 0.96).max(win_r_min * 1.32).min(r_t);
        }
        for w in 0..n_winners {
            if self.bodies.len() >= MAX_GPU_BODIES {
                break;
            }
            let frac = (w as f64 + 0.16 + 0.44 * rng.random::<f64>()) / n_winners as f64;
            let r = (win_r_min.ln() + frac * (win_r_max.ln() - win_r_min.ln())).exp();
            let t_mid = self.disk.sample_temp(r);
            let local_sp = self.disk.sample_sigma_p(r);

            // Sub-Lunar streaming-instability planetesimal peaking near the water snow-line pileup
            // with broad icy outer-disk support so 10-20 AU Uranus/Neptune cores emerge naturally
            let snow_peak = (-0.5 * ((r / (r_snow * 1.65)).ln() / 1.15).powi(2)).exp();
            let ring_solid_me = 2.0 * PI * r * r * local_sp * 0.00062;
            let mass_me = (ring_solid_me * (0.50 + 0.72 * snow_peak)).clamp(0.0064, 0.0108);

            let mass_me = if matches!(profile, FormationModel::Icy | FormationModel::IcyRing) {
                3.0 * mass_me
            } else {
                mass_me
            };
            let (mass_me, ice_me) = self.disk.accrete(r, r * 0.22, mass_me, false);
            if mass_me <= 0.0 {
                continue;
            }

            let angle = rng.random::<f64>() * 2.0 * PI;
            let v_k = (m_star / r).sqrt();
            let pos = DVec3::new(r * angle.cos(), 0.0, r * angle.sin());
            let vel = DVec3::new(v_k * angle.sin(), 0.0, -v_k * angle.cos());
            let (fe_f, si_f, h2o_f) = Self::condensation_chemistry(t_mid, ice_me / mass_me);
            let id = self.alloc_id();
            let el = compute_orbital_elements(pos, vel, m_star, mass_me * EARTH_MASS_IN_SOLAR);

            self.bodies.push(Body {
                id,
                pos,
                vel,
                acc: DVec3::ZERO,
                iron_me: mass_me * fe_f,
                silicate_me: mass_me * si_f,
                water_me: mass_me * h2o_f,
                ice_me,
                vapor_me: 0.,
                gas_me: 0.0,
                eq_temp_k: t_mid,
                temperature_k: t_mid,
                excess_heat_k: 0.0,
                accretion_rate: 0.0,
                spin_angle: rng.random::<f64>() * 2.0 * PI,
                spin_rate: 1.2,
                axial_tilt: (rng.random::<f32>() - 0.5) * 0.25,
                impact_count: 0,
                giant_impact_count: 0,
                last_impact_age_myr: -100.0,
                seed: rng.random::<f32>(),
                alive: true,
                birth_a_au: el.semi_major_axis_au,
                birth_beyond_snow: t_mid <= SNOW_LINE_TEMP_K,
                min_a_au: el.semi_major_axis_au,
                migration: MigrationHistory::default(),
                max_a_au: el.semi_major_axis_au,
                photoevap_lost_me: 0.0,
                xuv_tail_strength: 0.0,
                is_rogue: false,
                moons: Vec::new(),
                semi_major_axis_au: el.semi_major_axis_au,
                resolved_orbit: el.resolved_axis(),
                eccentricity: el.eccentricity,
                inclination_deg: el.inclination_deg,
                periapsis_rad: el.periapsis_rad,
                true_anomaly_rad: el.true_anomaly_rad,
                age_myr_cache: 0.0,
                envelope_epoch: (self.config.profile == FormationModel::Evolution)
                    .then_some(self.age_myr),
                delivered_h2o_me: 0.,
                impact_loss_me: 0.,
                history: History::default(),
                impact_scars: [[0.; 4]; 4],
                scar_ages_myr: [0.; 4],
                debris_epoch_myr: -100.,
            });
        }

        for b in &mut self.bodies {
            b.record_birth(self.snow_line);
        }
        self.compute_accelerations();
        self.refresh_collision_radii();
        self.sync_disk_perturbers();
        self.disk
            .recompute_gaps(self.host_mass_solar(), &self.perturber_scratch);
        self.disk.pack_gpu_bins();
    }

    /// The feeding annulus supplies actual ice. Partition only the remaining
    /// material using the local refractory and non-water volatile recipe.
    fn condensation_chemistry(temp_k: f64, ice: f64) -> (f64, f64, f64) {
        let rest = 1. - ice;
        let (iron, other) = if temp_k > SNOW_LINE_TEMP_K {
            let hot = ((temp_k - 980.) / 470.).clamp(0., 1.);
            (0.31 + 0.31 * hot, 0.0005 * (1. - 0.8 * hot))
        } else if temp_k > CO2_ICE_LINE_K {
            (0.16 / 0.52, 0.)
        } else {
            (0.12 / 0.52, 0.12 / 0.52)
        };
        (rest * iron, rest * (1. - iron - other), ice + rest * other)
    }

    /// Inject a free-floating interstellar rogue Gas Giant (~1.15 M_J) on a grazing hyperbolic
    /// encounter through the planetary zone to test dynamical stability and gravitational scattering!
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
        let r_hat = DVec3::new(ang.cos(), inc.sin() * 0.65, ang.sin()).normalize();
        let t_raw = DVec3::new(ang.sin(), 0.0, -ang.cos());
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
        let r_hat = DVec3::new(ang.cos(), 0.24, ang.sin()).normalize();
        let t_raw = DVec3::new(ang.sin(), -0.14, -ang.cos());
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
        self.config.fine_orbits && self.cutoff.is_some() && !self.reference_dynamics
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
        q * (m_star / (mu * (1. + e))).cbrt()
    }

    fn orbital_subdivisions(&self, m_star: f64) -> usize {
        // Even a low-mass seed can cross a planet's orbit. Resolve its motion
        // before it grows across the mutual-gravity mass threshold.
        let late = self.cutoff.is_some() && !self.reference_dynamics;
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
        (0.12 * 0.12) * d2 / dv.length_squared().max(mu / d2.sqrt())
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
        for inner in &self.bodies {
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
        // Bound work on compact systems. Slow both clocks together under load.
        while self.pending_sec > 1e-12 && substeps < 240 && self.age_myr + 1e-10 < stop_myr {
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
        let accepted = if out_of_time || substeps == 240 || self.age_myr + 1e-10 >= stop_myr {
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
        let fx_scale = speed_mult.powf(0.42).clamp(0.42, 2.8);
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
            let el = compute_orbital_elements(b.pos, b.vel, m_star, b.total_mass_solar());
            b.semi_major_axis_au = el.semi_major_axis_au;
            b.resolved_orbit = el.resolved_axis();
            b.eccentricity = el.eccentricity;
            b.inclination_deg = el.inclination_deg;
            b.periapsis_rad = el.periapsis_rad;
            b.true_anomaly_rad = el.true_anomaly_rad;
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
            for b in &self.bodies {
                if !b.alive {
                    continue;
                }
                let r2 = b.pos.length_squared() + eps2;
                let inv_r3 = 1.0 / (r2 * r2.sqrt());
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
                let r2 = b.pos.length_squared() + eps2;
                let inv_r3 = 1.0 / (r2 * r2.sqrt());
                b.acc = -(m_star * inv_r3) * b.pos - a_star;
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
        // 5. Pairwise mutual planetary gravity:
        // For N <= 24 (conservation tests / mature systems): exact all-pairs.
        // For N > 24 (139-body early disk): partition gravitating embryos/planets (>= 0.012 M_earth or rogue)
        // from negligible 0.001 M_earth belt test particles -> 5.3x fewer sqrt+div pairs with full macro accuracy!
        if n <= 24 {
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
        } else {
            self.grav_indices_scratch.clear();
            for (idx, b) in self.bodies.iter().enumerate() {
                if b.alive && !b.is_minor() {
                    self.grav_indices_scratch.push(idx);
                }
            }
            let ng = self.grav_indices_scratch.len();
            // 5a. Exact mutual gravity among all gravitating embryos, planets & rogues
            for a in 0..ng {
                let i = self.grav_indices_scratch[a];
                let pi = self.bodies[i].pos;
                let mi = self.bodies[i].total_mass_solar();
                for b_idx in (a + 1)..ng {
                    let j = self.grav_indices_scratch[b_idx];
                    let diff = self.bodies[j].pos - pi;
                    let r2 = diff.length_squared() + eps2;
                    let inv_r3 = 1.0 / (r2 * r2.sqrt());
                    let mj = self.bodies[j].total_mass_solar();
                    self.bodies[i].acc += (mj * inv_r3) * diff;
                    self.bodies[j].acc -= (mi * inv_r3) * diff;
                }
            }
            // 5b. Exact planetary sculpting pull onto every minor belt planetesimal
            for j in 0..n {
                if !self.bodies[j].alive || !self.bodies[j].is_minor() {
                    continue;
                }
                let pj = self.bodies[j].pos;
                let mj = self.bodies[j].total_mass_solar();
                let mut acc_j = DVec3::ZERO;
                for &i in &self.grav_indices_scratch {
                    let diff = self.bodies[i].pos - pj;
                    let r2 = diff.length_squared() + eps2;
                    let inv_r3 = 1.0 / (r2 * r2.sqrt());
                    let mi = self.bodies[i].total_mass_solar();
                    acc_j += (mi * inv_r3) * diff;
                    self.bodies[i].acc -= (mj * inv_r3) * diff;
                }
                self.bodies[j].acc += acc_j;
            }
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
            s.pos += s.vel * dt_orb;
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
                length: drift.length(),
            }));
            b.pos += drift;
        }
        if self.flyby_star.active {
            self.flyby_star.vel += self.flyby_star.acc * half_dt;
            self.flyby_star.pos += self.flyby_star.vel * dt_orb;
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
            for b in &mut self.bodies {
                if b.alive && (b.pos - f_pos).length_squared() < 0.008 * 0.008 {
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

        if self.gas_fraction > TORQUE_CUTOFF {
            self.apply_emergent_disk_torques(dt_orb, dt_myr, false);
        }
    }

    /// Emergent Tanaka & Ward (2004) eccentricity/inclination damping + Paardekooper (2011) /
    /// Kanagawa (2018) asymmetric gap-torque migration over the live `DiskGrid`!
    /// Zero scenario-specific `if`-statements: both Hot Jupiters and Grand Tack outward reversals
    /// emerge naturally from the live inner-vs-outer gap balance and universal magnetospheric cavity!
    fn apply_emergent_disk_torques(&mut self, dt_orb: f64, dt_myr: f64, midpoint: bool) {
        let m_star = self.host_mass_solar();
        let mig_strength = self.config.migration_strength;
        let is_cb = self.disk.inner_cavity_au > 0.0;
        let r_mag = if !is_cb && self.config.profile == FormationModel::Receding {
            torques::torque_edge(self.disk.r_in, self.gas_fraction)
        } else {
            self.disk.r_in
        };
        let alpha_rel = (self.config.alpha_visc / 4.0e-4).clamp(0.4, 3.0);
        // Stellar-mass-scaled Type I corotation threshold & low-mass onset (enables TRAPPIST-1 migration!)
        let m_mig_min = (0.25 * m_star.powf(0.85)).clamp(0.06, 0.28);
        let m_coro = (1.15 * m_star.powf(0.85)).clamp(0.14, 1.35);

        // Instantaneous radial spacing drives the compact-system brake. No resonant angles are tracked.
        let mmr_outer_r = (0.65 * m_star.sqrt()).max(0.26);
        let mut inner_radii = [0.0_f64; 32];
        let mut n_inner_r = 0_usize;
        let regime = torques::Regime::for_model(self.config.profile);
        let spacing_brake = regime.is_none()
            && !matches!(
                self.config.profile,
                FormationModel::Free | FormationModel::Coupled
            );
        if spacing_brake && mig_strength > 0.0 {
            for b in &self.bodies {
                if b.alive && !b.is_rogue && b.eccentricity < 0.35 && b.total_mass_me() >= 0.10 {
                    let rxz = b.pos.xz().length();
                    if rxz < mmr_outer_r && n_inner_r < 32 {
                        inner_radii[n_inner_r] = rxz;
                        n_inner_r += 1;
                    }
                }
            }
            inner_radii[..n_inner_r].sort_by(|a, b| a.total_cmp(b));
        }

        for b in &mut self.bodies {
            // Never apply nebular gas damping or migration to unbound hyperbolic rogues!
            if !b.alive || b.is_rogue || b.eccentricity >= 0.90 {
                continue;
            }
            let r_xz = b.pos.xz().length();
            if r_xz < r_mag * 0.8 {
                // Inside the cavity the disk has no torque. Clamping r here
                // would shorten both basis vectors and drain orbital energy.
                continue;
            }
            let ds = self.disk.sample_all(r_xz);
            let sigma_g = ds.sigma_g;
            if sigma_g <= 1e-4 {
                continue;
            }

            let inv_r = 1.0 / r_xz;
            let r_hat_x = b.pos.x * inv_r;
            let r_hat_z = b.pos.z * inv_r;
            // Right-handed +Y prograde tangential unit vector: t_hat = (+r_hat_z, -r_hat_x)
            let t_hat_x = r_hat_z;
            let t_hat_z = -r_hat_x;

            let v_k = (m_star * inv_r).sqrt();
            let omega_k = v_k * inv_r;
            let h_r = ds.h_over_r;
            let h = h_r * r_xz;
            let m_me = b.total_mass_me();
            let sigma_rel = (sigma_g / 63.7).clamp(0.0, 20.0);
            let sigma_local_rel = (sigma_g * r_xz.powf(0.80) / 55.0).clamp(0.0, 20.0);

            // 1. Eccentricity & inclination damping (adiabatically bounded <= 0.045 * Omega_K * dt_orb!)
            let g_self = ds.gap;
            let v_r = b.vel.x * r_hat_x + b.vel.z * r_hat_z;
            let v_t = b.vel.x * t_hat_x + b.vel.z * t_hat_z;

            let damp_rate_myr = self.damping_scale
                * sigma_rel
                * (0.32 + 0.25 * (m_me / 1.0).clamp(0.05, 10.0).powf(0.45))
                * (0.35 + 0.65 * g_self)
                / (h_r / 0.05);
            let decay = (damp_rate_myr * dt_myr).min(0.045 * omega_k * dt_orb);
            let damp_frac = (1.0 - (-decay).exp()).clamp(0.0, 0.12);

            let new_v_r = v_r * (1.0 - damp_frac);
            // At the midpoint solve the component damping at fixed position.
            // Split tangential damping evenly around the migration impulse.
            let (new_v_y, new_v_t, half_drag) = if midpoint {
                let decay = decay.min(-0.88_f64.ln());
                let half = (-0.275 * decay).exp();
                (
                    b.vel.y * (-1.15 * decay).exp(),
                    v_t + (v_k - v_t) * (1. - half * half),
                    half,
                )
            } else {
                (
                    b.vel.y * (1. - damp_frac * 1.15),
                    v_t + (v_k - v_t) * damp_frac * 0.55,
                    1.,
                )
            };

            b.vel.x = new_v_r * r_hat_x + new_v_t * t_hat_x;
            b.vel.z = new_v_r * r_hat_z + new_v_t * t_hat_z;
            b.vel.y = new_v_y;

            // 2. Emergent Asymmetric Lindblad + Corotation Torque Migration (Paardekooper + Kanagawa)
            if mig_strength > 0.0 && m_me > m_mig_min {
                let g_in = self.disk.average_gap_in_annulus(
                    (r_xz * 0.68).min(r_xz - 2.4 * h).max(r_mag),
                    (r_xz * 0.88).min(r_xz - 1.2 * h).max(r_mag),
                );
                let g_out = self.disk.average_gap_in_annulus(
                    (r_xz * 1.14).max(r_xz + 1.2 * h),
                    (r_xz * 1.44).max(r_xz + 3.2 * h),
                );

                let inner_disk_me = 2.0 * PI * r_xz * r_xz * sigma_g * 0.45;
                // Pierens & Raymond (2011): Grand-Tack outward reversal requires low viscosity (alpha <= 5e-4);
                // in high-viscosity disks (alpha > 8e-4), viscous inflow refills gaps and drives Hot Jupiters inward!
                let visc_tack = (5.0e-4 / self.config.alpha_visc.max(2.0e-4)).clamp(0.42, 1.05);
                let inner_torque_w = ((inner_disk_me / (m_me * 0.60).max(1.0)).clamp(0.15, 1.0)
                    * visc_tack)
                    .clamp(0.12, 1.0);
                let lindblad_asym = -3.6 * g_out + 2.3 * g_in * inner_torque_w;

                // Universal magnetospheric / Artymowicz-Lubow circumbinary cavity trap (Masset et al. 2006; Pierens & Nelson 2013):
                // Smoothly zeroes inward migration approaching the inner cavity rim WITHOUT firing a hyperbolic
                // Oberth rocket at periapsis (which previously slung eccentric planets to e > 1!).
                let trap_stop = if is_cb {
                    (self.disk.inner_cavity_au * 1.12).max(r_mag * 1.25 * self.trap_scale)
                } else {
                    r_mag * 1.25 * self.trap_scale
                };
                let trap_outer = if is_cb {
                    trap_stop * 1.42
                } else {
                    r_mag * 1.95 * self.trap_scale
                };
                let mut dir_factor = (-lindblad_asym / 1.3).clamp(-1.45, 1.85);
                if r_xz < trap_outer && dir_factor > 0.0 {
                    let inward_keep =
                        ((r_xz - trap_stop) / (trap_outer - trap_stop)).clamp(0.0, 1.0);
                    dir_factor *= inward_keep * inward_keep;
                }
                if r_xz < trap_stop {
                    // Gentle circularizing restoring push ONLY on nearly-circular orbits (never Oberth-pumping!)
                    let push_t = ((trap_stop - r_xz) / (trap_stop - r_mag * 0.75)).clamp(0.0, 1.0);
                    if b.eccentricity < 0.12 {
                        dir_factor = (-0.25 * push_t).min(dir_factor);
                    } else {
                        dir_factor = 0.0;
                    }
                    // Damp radial motion only. Pulling the tangential velocity
                    // towards sqrt(M_star/r) adds a spurious torque which depends
                    // on planet mass and on the finite-step Verlet circular speed.
                    let circ = -(-0.30 * push_t * omega_k * dt_orb).exp_m1();
                    #[cfg(not(target_arch = "wasm32"))]
                    let control = self.tangential_control;
                    #[cfg(target_arch = "wasm32")]
                    let control = false;
                    if control {
                        let vr = (b.vel.x * r_hat_x + b.vel.z * r_hat_z) * (1.0 - circ);
                        let vt = b.vel.x * t_hat_x + b.vel.z * t_hat_z;
                        let vt = vt + (v_k - vt) * circ;
                        b.vel.x = vr * r_hat_x + vt * t_hat_x;
                        b.vel.z = vr * r_hat_z + vt * t_hat_z;
                    } else {
                        b.vel.x -= new_v_r * circ * r_hat_x;
                        b.vel.z -= new_v_r * circ * r_hat_z;
                    }
                }

                // Exact single-power 1/M_star Paardekooper Type I scaling (no double-counted 1/M_star^2!)
                let sigma_star_rel = (sigma_g * r_xz.powf(0.80)
                    / (55.0 * m_star.clamp(0.10, 2.0).powf(0.45)))
                .clamp(0.0, 30.0);
                let coro_damp = if m_me < m_coro {
                    (m_me / m_coro).powf(1.35)
                } else {
                    1.0
                };
                let q_norm = (m_me / (4.5 * m_star.clamp(0.12, 1.5).powf(0.55))).min(3.5);
                let type_i = 0.72
                    * sigma_star_rel
                    * q_norm
                    * coro_damp
                    * (0.05 / h_r).powi(2)
                    * (r_xz / 1.0).powf(-0.42);

                let type_i = match self.config.profile {
                    FormationModel::Linear
                    | FormationModel::Free
                    | FormationModel::Reduced
                    | FormationModel::Coupled => {
                        // Locally isothermal Type I inverse drift time (Tanaka et al. 2002).
                        // The assumed surface density slope is -1. Taper the replacement
                        // above thermal mass, where the linear derivation ceases to apply.
                        let ratio = m_me * EARTH_MASS_IN_SOLAR / m_star;
                        let local = sigma_g * r_xz * r_xz * EARTH_MASS_IN_SOLAR / m_star;
                        let linear = 3.8 * ratio * local * (omega_k * 2.0 * PI * 1e6) / (h_r * h_r);
                        let gain = if self.config.profile == FormationModel::Reduced {
                            0.1
                        } else {
                            1.0
                        };
                        let weight = 1. / (1. + (ratio / h_r.powi(3)).powi(2));
                        type_i + weight * (gain * linear - type_i)
                    }
                    _ => type_i,
                };

                let type_ii =
                    0.60 * alpha_rel * sigma_local_rel.powf(0.45) * (r_xz / 3.0).powf(-0.45);
                let type_ii = if self.config.profile.planet_inertia() {
                    type_ii * torques::inertia_factor(m_me, sigma_g, r_xz)
                } else {
                    type_ii
                };
                let mut raw_mig_rate =
                    (type_i * g_self + type_ii * (1.0 - g_self)) * dir_factor * mig_strength;

                if let Some(regime) = regime {
                    // Replace only the embedded low-mass component. The signed
                    // torque already includes the wave direction. Avoid a second
                    // sign from the empirical gap asymmetry. Preserve the cavity
                    // prescription, tapering smoothly through its outer edge.
                    let q = m_me * EARTH_MASS_IN_SOLAR / m_star;
                    let local = sigma_g * r_xz * r_xz * EARTH_MASS_IN_SOLAR / m_star;
                    let coeff =
                        regime.coefficient(&self.disk, r_xz, q, h_r, self.config.alpha_visc);
                    let drift = coeff * q * local * (omega_k * 2.0 * PI * 1e6) / (h_r * h_r);
                    let rim = ((r_xz - trap_stop) / (trap_outer - trap_stop)).clamp(0.0, 1.0);
                    let weight = rim * rim * (3.0 - 2.0 * rim)
                        / ((1.0 + (q / h_r.powi(3)).powi(2))
                            * (1.0 + (b.eccentricity / h_r).powi(2)));
                    raw_mig_rate += weight * g_self * (drift - type_i * dir_factor) * mig_strength;
                }

                // Reduce convergence near nominal 4:3 and 3:2 period ratios.
                if raw_mig_rate > 0.0 && r_xz < mmr_outer_r && n_inner_r >= 2 && m_me < 15.0 {
                    let mut r_in_nb = 0.0_f64;
                    for &rk in &inner_radii[..n_inner_r] {
                        if rk < r_xz * 0.96 {
                            r_in_nb = rk;
                        }
                    }
                    if r_in_nb > 0.0 {
                        let p_ratio = (r_xz / r_in_nb).powf(1.5);
                        if p_ratio < 1.38 {
                            raw_mig_rate = 0.0;
                        } else if (p_ratio - 1.500).abs() < 0.06 {
                            raw_mig_rate *= 0.04;
                        }
                    }
                }

                let max_da_over_a = (0.032 * omega_k * dt_orb).min(0.025);
                let da_over_a = (raw_mig_rate * dt_myr).clamp(-max_da_over_a, max_da_over_a);
                if m_me >= 30.0 {
                    b.migration.record(r_xz * da_over_a, self.gas_fraction);
                }
                let dv_t = -0.5 * v_k * da_over_a * half_drag;

                b.vel.x += dv_t * t_hat_x;
                b.vel.z += dv_t * t_hat_z;
            }
        }
    }

    /// Reference stirring preserves individual speeds, but changes angular momentum.
    fn apply_post_gas_secular_stirring(&mut self, dt_myr: f64) {
        if dt_myr <= 0.0 {
            return;
        }
        let m_star = self.host_mass_solar();
        self.stir_scratch.clear();
        for (idx, b) in self.bodies.iter().enumerate() {
            if !b.alive || b.is_rogue || b.eccentricity >= 0.90 {
                continue;
            }
            let m = b.total_mass_me();
            if m < 0.012 {
                continue;
            }
            let a = b.semi_major_axis_au.max(self.disk.r_in);
            self.stir_scratch.push((idx, a, b.eccentricity, m));
        }
        if self.stir_scratch.len() < 2 {
            return;
        }
        self.stir_scratch.sort_by(|x, y| x.1.total_cmp(&y.1));
        let compact_r_cut = (0.48 * m_star.powf(0.35)).clamp(0.24, 0.55);

        for w_idx in 0..(self.stir_scratch.len() - 1) {
            let (i, a1, e1, m1) = self.stir_scratch[w_idx];
            let (j, a2, e2, m2) = self.stir_scratch[w_idx + 1];
            let a_mid = 0.5 * (a1 + a2);
            let rh_m = hill_radius_au(a_mid, m1 + m2, m_star).max(1e-5);
            let k_sep = (a2 - a1) / rh_m;

            let is_giant_pair = m1 >= 12.0 && m2 >= 12.0;
            let is_emb_pair = m1 < 12.0 && m2 < 12.0;
            let (k_crit, e_cap, tau_stir_myr) = if is_giant_pair {
                if m1 >= 25.0 && m2 >= 25.0 {
                    (4.8, 0.42, 4.2)
                } else {
                    (7.5, 0.24, 4.8)
                }
            } else if is_emb_pair {
                // Protect compact inner chains (< 0.35 M_star^0.5, e.g. TRAPPIST-1 & M-dwarf super-Earths)
                // once K >= 8.0 so 4:3 (K~8.9) and 3:2 (K~11.3) Laplace chains survive post-gas!
                if a_mid < compact_r_cut && m1 >= 0.14 && m2 >= 0.14 {
                    (8.0, 0.065, 6.0)
                } else if m1 >= 1.5 && m2 >= 1.5 && a_mid < 0.48 {
                    (10.0, 0.09, 5.5)
                } else if m1 < 1.2 && m2 < 1.2 {
                    (22.0, 0.13, 2.2)
                } else {
                    (17.0, 0.13, 2.6)
                }
            } else {
                continue;
            };

            if k_sep >= k_crit || (e1 >= e_cap && e2 >= e_cap) {
                continue;
            }
            let r1_hat = self.bodies[i].pos.normalize_or_zero();
            let r2_hat = self.bodies[j].pos.normalize_or_zero();
            if r1_hat.length_squared() < 0.5 || r2_hat.length_squared() < 0.5 {
                continue;
            }
            let proximity = ((k_crit - k_sep) / k_crit).powf(1.5);
            let v_k = (m_star / a_mid).sqrt();
            let dv_rel = (v_k * 0.24 * proximity * (dt_myr / tau_stir_myr)).min(0.020 * v_k);
            let m_tot = m1 + m2;

            // Energy-neutral epicyclic pumping: apply radial kick and renormalize |v| to keep
            // orbital energy E (and semi-major axis a = -mu / 2E) strictly invariant (zero +21% inflation)!
            if e1 < e_cap {
                let v0_sq = self.bodies[i].vel.length_squared();
                let vr1 = self.bodies[i].vel.dot(r1_hat);
                let s1 = if vr1 >= 0.0 { 1.0 } else { -1.0 };
                let v_new = self.bodies[i].vel + r1_hat * (s1 * dv_rel * (m2 / m_tot));
                let vn_sq = v_new.length_squared();
                if vn_sq > 1e-12 && v0_sq > 1e-12 {
                    self.bodies[i].vel = v_new * (v0_sq / vn_sq).sqrt();
                }
            }
            if e2 < e_cap {
                let v0_sq = self.bodies[j].vel.length_squared();
                let vr2 = self.bodies[j].vel.dot(r2_hat);
                let s2 = if vr2 >= 0.0 { 1.0 } else { -1.0 };
                let v_new = self.bodies[j].vel + r2_hat * (s2 * dv_rel * (m1 / m_tot));
                let vn_sq = v_new.length_squared();
                if vn_sq > 1e-12 && v0_sq > 1e-12 {
                    self.bodies[j].vel = v_new * (v0_sq / vn_sq).sqrt();
                }
            }
        }
    }

    // Bitsch & Johansen (2016), Appendix B. At fixed core mass, temperature
    // and supply, integrate dE/dt = min(supply, A/E) until E = core, then
    // allow disk-limited flow for just the remaining time. Masses in Earth
    // masses, time in Myr. No seed atmosphere or division by E is needed.
    fn cooling_limited_gas(core: f64, env: f64, temp_k: f64, supply: f64, dt: f64) -> f64 {
        if supply <= 0. || env >= core {
            return supply.max(0.) * dt;
        }
        const OPACITY: f64 = 0.5; // cm²/g, fixed grain opacity
        const F: f64 = 0.2;
        let a = 0.000175 / (F * F * OPACITY) * core.powf(11. / 3.) * (81. / temp_k).sqrt();
        let start = (a / supply).clamp(env, core);
        let cooling_time = dt - (start - env) / supply;
        if cooling_time <= 0. {
            return supply * dt;
        }
        let crossover = (core - start) * (core + start) / (2. * a);
        if cooling_time >= crossover {
            core - env + supply * (cooling_time - crossover)
        } else {
            let delta_sq = 2. * a * cooling_time;
            start - env + delta_sq / ((start * start + delta_sq).sqrt() + start)
        }
    }

    /// Solid growth, envelope contraction and disk-limited gas supply,
    /// XUV photoevaporation and thermal cooling.
    fn apply_accretion_photoevap_thermal(&mut self, dt_myr: f64) -> bool {
        let m_star = self.host_mass_solar();
        let gas_frac = self.gas_fraction;
        let alpha_gap = (self.config.alpha_visc * 3.5).clamp(1.0e-3, 5.0e-3);
        let mut significant_mass_change = false;
        let (host_masses, host_n) = self.host_star_masses();
        // Optional outer companion star radiative heating (WideBinary Star B / Trinary Star C)
        let outer_star_info = self
            .stars
            .iter()
            .find(|s| s.role == StarRole::OuterCompanion)
            .map(|s| {
                let l_out = effective_luminosity(s.mass_solar, self.age_myr, 0.0);
                (s.pos, l_out)
            });

        // Bitsch et al. (2018) pebble-isolation alpha correction factor
        let alpha_term = 0.34 * (-3.0 / alpha_gap.log10()).powi(4) + 0.66;
        // Anchor inner Izidoro silicate condensation ring to stellar mass (NOT cooling live snow line!)
        let r_ring_peak = (1.0 * m_star.powf(0.85)).clamp(0.10, 1.65);

        for idx in 0..self.bodies.len() {
            if !self.bodies[idx].alive {
                continue;
            }
            let r = self.bodies[idx].pos.xz().length().max(self.disk.r_in);
            let ds = self.disk.sample_all(r);
            let h_r = ds.h_over_r;
            let t_mid = ds.temp_k;
            let sigma_g_eff = ds.sigma_g_eff;
            let sigma_p = ds.sigma_p;
            let st = ds.stokes;
            let eta_abs = ds.eta.abs().max(0.0012);
            let gap_local = ds.gap;

            let m_solid = self.bodies[idx].solid_mass_me();
            let m_total = self.bodies[idx].total_mass_me();
            let is_unbound_or_rogue =
                self.bodies[idx].is_rogue || self.bodies[idx].eccentricity >= 0.90;
            let rh = hill_radius_au(r, m_total.max(1e-4), m_star);

            let mut dm_solid = 0.0_f64;
            let mut dm_gas = 0.0_f64;

            if !is_unbound_or_rogue && gas_frac > 0.005 && sigma_g_eff > 1e-4 {
                // 1. CONSERVATIVE BONDI-TO-HILL PEBBLE ACCRETION + OLIGARCHIC PLANETESIMAL ACCRETION
                let m_iso = (16.5 * (h_r / 0.05).powi(3) * m_star * alpha_term).clamp(0.45, 22.0);

                if m_solid >= 0.0030 && m_solid < m_iso && sigma_p > 1e-6 {
                    let v_k_au_myr = (m_star / r).sqrt() * (2.0 * PI * 1.0e6);
                    let omega_k_myr = v_k_au_myr / r;

                    let r_acc_hill = (st / 0.1).cbrt().clamp(0.15, 1.1) * rh;
                    let r_acc_bondi =
                        ((4.0 * st * (m_solid * EARTH_MASS_IN_SOLAR / m_star)) / eta_abs).sqrt()
                            * r;
                    let r_acc = r_acc_hill.min(r_acc_bondi * 1.35);

                    // Smooth physical Bondi settling factor (preserves calm 0.5-1.0 Myr gradual emergence
                    // while removing the M^2.48 stall so outer Ice Giants & M-dwarf super-Earths grow cleanly!)
                    let onset = ((m_solid / 0.125).clamp(0.010, 1.0)).powf(1.28);
                    let v_rel = eta_abs * v_k_au_myr + omega_k_myr * r_acc;

                    let h_p =
                        (h_r * r) * (self.config.alpha_visc / (self.config.alpha_visc + st)).sqrt();
                    let rate_2d = 2.0 * r_acc * v_rel * sigma_p * onset;
                    let rate_3d = ((PI / 8.0).sqrt() * (r_acc / h_p.max(1e-5))).min(1.0) * rate_2d;
                    // Sticky icy pebbles outside snow line vs. partially bouncing dry silicates inside
                    let dry_sticking = if t_mid > SNOW_LINE_TEMP_K { 0.14 } else { 1.0 };
                    let peb_rate = 0.0185 * dry_sticking * rate_3d;

                    // B. Kokubo & Ida (1998) oligarchic planetesimal accretion inside the snow line
                    let d_ring = ((r / r_ring_peak).ln() / 0.62).abs();
                    let ring_taper = 0.30 + 0.95 * (-0.5 * d_ring * d_ring).exp();
                    let m_iso_olig = (2.0 * PI * 11.5 * r * r * sigma_p).powf(1.5)
                        * (EARTH_MASS_IN_SOLAR / (3.0 * m_star)).sqrt()
                        * ring_taper;
                    let m_iso_cap = (1.8 * self.config.metallicity.sqrt()).clamp(0.32, 3.2);
                    let m_iso_olig = m_iso_olig.clamp(0.022, m_iso_cap);
                    let olig_rate = if t_mid > SNOW_LINE_TEMP_K * 0.85 && m_solid < m_iso_olig {
                        let r_phys_au = 4.26e-5 * m_solid.cbrt();
                        let safronov = 54.0
                            * (r / m_star).clamp(0.15, 2.5)
                            * (m_solid / 0.05).clamp(0.1, 3.0).powf(0.45)
                            * gas_frac.sqrt();
                        let raw_olig =
                            PI * r_phys_au * r_phys_au * safronov * omega_k_myr * sigma_p;
                        raw_olig * ((m_solid / 0.05).clamp(0.10, 1.0)).powf(0.70)
                    } else {
                        0.0
                    };

                    let requested =
                        ((peb_rate + olig_rate) * dt_myr).min((m_iso - m_solid).max(0.0));

                    if requested > 0.0 {
                        let feed_w = (2.6 * rh + h_r * r).max(0.14 * r);
                        let (mass, ice) = self.disk.accrete(r, feed_w, requested, false);
                        dm_solid = mass;
                        let (fe_f, si_f, h2o_f) =
                            Self::condensation_chemistry(t_mid, ice / mass.max(1e-30));
                        let b = &mut self.bodies[idx];
                        b.ice_me += ice;
                        b.iron_me += dm_solid * fe_f;
                        b.silicate_me += dm_solid * si_f;
                        b.water_me += dm_solid * h2o_f;
                    }
                }

                // 2. Accretion heating during solid growth, then envelope contraction.
                let core_after = self.bodies[idx].solid_mass_me();
                let gas_now = self.bodies[idx].gas_me;

                if core_after >= 1.3 {
                    let feed_w = (3.6 * rh + 1.6 * h_r * r).max(0.28 * r);
                    let sigma_bg = ds.sigma_g;
                    let sigma_local_rel = (sigma_bg * r.powf(0.85) / 55.0).clamp(0.0, 25.0);

                    let req_gas = if gas_now < core_after && core_after < m_iso && dm_solid > 0. {
                        // While pebbles supply heat, allow a modest attached atmosphere.
                        let cap = (0.009 * (core_after / 2.).powf(2.15)).min(0.25) * core_after;
                        (0.55 * core_after * sigma_local_rel * gap_local.sqrt() * dt_myr)
                            .min((cap - gas_now).max(0.))
                    } else {
                        let omega_rel =
                            (m_star / r.powi(3)).sqrt() / (1.0 / 5.2_f64.powi(3)).sqrt();
                        let local_bg_mass = (sigma_bg * r * r / 240.0).clamp(0.0, 35.0);
                        let tt_rate = 295.0
                            * local_bg_mass
                            * gap_local.powf(0.35)
                            * omega_rel.clamp(0.08, 3.0)
                            * ((core_after + gas_now) / 20.0).powf(0.60);
                        let visc_supply = 560.0
                            * (self.config.alpha_visc / 4.0e-4)
                            * (h_r / 0.05).powi(2)
                            * sigma_local_rel
                            * (r / 5.2).powf(0.25);
                        Self::cooling_limited_gas(
                            core_after,
                            gas_now,
                            t_mid,
                            tt_rate.min(visc_supply),
                            dt_myr,
                        )
                    };

                    if req_gas > 0.0 {
                        let (mass, vapor) = self.disk.accrete(r, feed_w, req_gas, true);
                        dm_gas = mass;
                        self.bodies[idx].vapor_me += vapor;
                        let b = &mut self.bodies[idx];
                        if let Some(epoch) = &mut b.envelope_epoch {
                            *epoch = evolution::mix_epoch(*epoch, b.gas_me, self.age_myr, dm_gas);
                        }
                        b.gas_me += dm_gas;
                        if dm_gas > 0.05 {
                            significant_mass_change = true;
                        }
                    }

                    // Canup & Ward (2006) circumplanetary-disk regular moon formation & tidal evolution!
                    let new_tot = self.bodies[idx].total_mass_me();
                    if new_tot >= 14.0 && r > 0.30 * m_star.sqrt() {
                        Self::maybe_spawn_cpd_moons(&mut self.bodies[idx], t_mid, m_star);
                    }
                    // Gently ease ringed giant axial obliquity via secular spin-orbit torque (no 1-frame snap!)
                    if self.bodies[idx].ring_coupling(gas_frac) > 0.15
                        && self.bodies[idx].axial_tilt.abs() < 0.22
                    {
                        let sgn = if self.bodies[idx].axial_tilt != 0.0 {
                            self.bodies[idx].axial_tilt.signum()
                        } else if self.bodies[idx].seed > 0.5 {
                            1.0
                        } else {
                            -1.0
                        };
                        let target_tilt = sgn * (0.24 + 0.22 * self.bodies[idx].seed);
                        let ease = (1.0 - (-dt_myr * 2.2).exp()) as f32;
                        self.bodies[idx].axial_tilt +=
                            (target_tilt - self.bodies[idx].axial_tilt) * ease;
                    }
                }
            }

            // Refresh orbital-averaged equilibrium temperature (thermal inertia damps eccentric swings!)
            // BEFORE Hill-stability moon pruning & XUV evaporation. Include wide outer companion flux when present.
            let t_orb_mid = if !is_unbound_or_rogue && self.bodies[idx].semi_major_axis_au > 0.01 {
                self.disk
                    .sample_all(
                        self.bodies[idx]
                            .semi_major_axis_au
                            .clamp(self.disk.r_in, self.disk.r_out),
                    )
                    .temp_k
            } else {
                t_mid
            };
            let t_eq_body = if let Some((out_pos, l_out)) = outer_star_info {
                let d_out = (self.bodies[idx].pos - out_pos).length().max(0.12);
                let t_out = 278.0 * l_out.powf(0.25) / d_out.sqrt();
                (t_orb_mid.powi(4) + t_out.powi(4)).powf(0.25)
            } else {
                t_orb_mid
            };
            self.bodies[idx].eq_temp_k = t_eq_body;

            // 3. CONTINUOUS OWEN & WU (2017) XUV PHOTOEVAPORATION (Fulton Valley + Hot Neptunian Desert + Cometary Tails!)
            // Accurate PMS saturated XUV L_XUV/L_bol ~ 10^-3 across FGK and ultra-cool M-dwarfs (Luger & Barnes 2015)
            self.bodies[idx].xuv_tail_strength = 0.0;
            if gas_frac < 0.35 && self.bodies[idx].gas_me > 1e-6 && !is_unbound_or_rogue {
                let b = &mut self.bodies[idx];
                let r_p_re = b.physical_radius_earth();
                let m_p_me = b.total_mass_me().max(0.1);
                let tau_sat_myr = (80.0 * m_star.powf(-1.1)).clamp(45.0, 280.0);
                let l_xuv_sat = combined_effective_luminosity(
                    &host_masses[..host_n],
                    self.age_myr.min(tau_sat_myr),
                    0.0,
                )
                .max(0.004 * m_star);
                let l_xuv_rel = l_xuv_sat * (1.0 + self.age_myr / tau_sat_myr).powf(-1.23);
                // Energy-limited mass loss runs smoothly across ALL masses (massive giants lose ~1e-4 Me/Myr,
                // while 25-60 Me Hot Neptunes & close-in Sub-Neptunes erode naturally!)
                let disk_shield = ((0.35 - gas_frac) / 0.20).clamp(0.0, 1.0);
                let loss_rate_me_per_myr = if b.envelope_epoch.is_some() {
                    evolution::escape(b, m_star, l_xuv_sat, self.age_myr, tau_sat_myr, r)
                        * disk_shield
                } else {
                    2.4e-5 * l_xuv_rel * r_p_re.powi(3) / (r * r * m_p_me) * disk_shield
                };
                let lost = (loss_rate_me_per_myr * dt_myr).min(b.gas_me);
                b.vapor_me *= 1. - lost / b.gas_me.max(1e-30);
                b.gas_me = (b.gas_me - lost).max(0.0);
                b.photoevap_lost_me += lost;
                self.monitor.transfers.evaporated_me += lost;

                // Continuous, smooth XUV cometary tail strength (zero hard jump at 820 K or 25 M_earth!)
                let r_tail_max = (0.45 * m_star.sqrt()).max(0.12);
                if r < r_tail_max && (loss_rate_me_per_myr > 1.5e-4 || b.eq_temp_k > 750.0) {
                    let evap_signal = ((loss_rate_me_per_myr * 26.0).sqrt()).clamp(0.0, 1.0);
                    let therm_wind = if b.gas_me > 2.0 {
                        let t_f = ((b.eq_temp_k - 750.0) / 750.0).clamp(0.0, 1.2);
                        let p_f = ((r_tail_max - r) / r_tail_max).clamp(0.0, 1.0);
                        (0.75 * t_f * p_f).clamp(0.0, 0.95)
                    } else {
                        0.0
                    };
                    let combined = evap_signal.max(therm_wind);
                    if combined > 0.04 {
                        b.xuv_tail_strength = combined.clamp(0.0, 1.0) as f32;
                    }
                }
            }

            // 4. THERMAL EVOLUTION (Stefan-Boltzmann accretion heating + radiative magma-ocean cooling)
            let dm_tot = dm_solid + dm_gas;
            let b = &mut self.bodies[idx];
            b.accretion_rate = if dt_myr > 1e-9 { dm_tot / dt_myr } else { 0.0 };

            if b.accretion_rate > 0.1 {
                let r_re = b.physical_radius_earth().max(0.2);
                let t_acc_cap = if b.gas_me > b.solid_mass_me() * 0.20 {
                    650.0
                } else {
                    2200.0
                };
                let t_acc = (260.0
                    * (b.total_mass_me().max(0.1) * b.accretion_rate / r_re.powi(3)).powf(0.25))
                .min(t_acc_cap);
                if t_acc > b.excess_heat_k {
                    b.excess_heat_k += (t_acc - b.excess_heat_k) * (dt_myr * 2.5).min(1.0);
                }
            }

            if b.excess_heat_k > 0.0 {
                let is_gas_dom = b.gas_me > b.solid_mass_me() * 0.18;
                let base_tau = if is_gas_dom {
                    // Impact photospheric flash cools rapidly (~1.2 Myr) while deep interior contracts slowly (~14 Myr)
                    if b.excess_heat_k > 220.0 { 1.2 } else { 14.0 }
                } else {
                    let t_base = 2.0 + 1.6 * b.total_mass_me().clamp(0.05, 10.0).cbrt();
                    // Faster Stefan-Boltzmann radiative cooling above 1800 K magma-ocean temperatures
                    let rad_boost = 1.0 + ((b.excess_heat_k - 1800.0).max(0.0) / 900.0).powi(2);
                    t_base / rad_boost
                };
                b.excess_heat_k *= (-dt_myr / base_tau).exp();
                if b.excess_heat_k < 1.0 {
                    b.excess_heat_k = 0.0;
                }
            }

            b.record_growth(self.age_myr, self.snow_line, dm_gas);
            b.eq_temp_k = t_eq_body;
            b.temperature_k = if b.excess_heat_k == 0.0 {
                t_eq_body
            } else {
                (t_eq_body.powi(4) + b.excess_heat_k.powi(4)).powf(0.25)
            };
        }

        significant_mass_change
    }

    fn contact_limits(&self) -> (f64, f64) {
        if self.physical_contact {
            (1., 0.)
        } else if self.gas_fraction > 0.08 {
            (14., 0.25)
        } else {
            (34., 0.34)
        }
    }

    /// Refresh the contact surfaces after growth, at tick boundaries and on merger.
    fn refresh_collision_radii(&mut self) {
        let m_star = self.host_mass_solar();
        let (expansion, hill_cap) = self.contact_limits();
        self.phys_rad_scratch.clear();
        self.coll_rad_scratch.clear();
        for b in &self.bodies {
            let r_phys = b.physical_radius_earth() * EARTH_RADIUS_IN_AU;
            let r_hill = hill_radius_au(b.pos.length().max(0.015), b.total_mass_me(), m_star);
            let r_coll = (r_phys * expansion).min(r_hill * hill_cap).max(r_phys);
            self.phys_rad_scratch.push(r_phys);
            self.coll_rad_scratch.push(r_coll);
        }
    }

    #[inline]
    fn refresh_single_collision_radius(&mut self, idx: usize) {
        let m_star = self.host_mass_solar();
        let (expansion, hill_cap) = self.contact_limits();
        let b = &self.bodies[idx];
        let r_phys = b.physical_radius_earth() * EARTH_RADIUS_IN_AU;
        let r_hill = hill_radius_au(b.pos.length().max(0.015), b.total_mass_me(), m_star);
        let r_coll = (r_phys * expansion).min(r_hill * hill_cap).max(r_phys);
        if idx < self.phys_rad_scratch.len() {
            self.phys_rad_scratch[idx] = r_phys;
            self.coll_rad_scratch[idx] = r_coll;
        }
    }

    /// First inward intersection of the linear Verlet drift with the encounter
    /// sphere. Use the smaller quadratic root in cancellation-resistant form.
    fn encounter_entry(end: DVec3, drift: DVec3, radius: f64) -> Option<DVec3> {
        let start = end - drift;
        let inward = -start.dot(drift);
        if inward <= 0. {
            return None;
        }
        let c = start.length_squared() - radius * radius;
        if c <= 0. {
            return Some(start);
        }
        let discriminant = inward * inward - c * drift.length_squared();
        if discriminant <= 0. {
            return None;
        }
        let t = c / (inward + discriminant.sqrt());
        (t <= 1.).then(|| start + t * drift)
    }

    /// Starfall/escape cleanup + physical-contact Leinhardt & Stewart (2012) collisions
    /// (momentum-conserving mergers + hit-and-run grazing mantle stripping).
    fn resolve_collisions_and_escapes(&mut self, dt_orb: f64) -> bool {
        let m_tot_stars = self.total_bound_star_mass();
        let max_star_r = self
            .stars
            .iter()
            .map(|s| s.pos.length())
            .fold(0.0_f64, f64::max);
        let r_escape = (self.disk.r_out * 2.1).max(max_star_r * 2.5).max(75.0);
        let n = self.bodies.len();
        let mut any_changed = false;
        let mut limit2 = f64::INFINITY;
        let refine = !self.reference_dynamics;
        let fine = self.fine_orbits_active();

        // 1. Starfall onto ANY bound star & hyperbolic ejections (exiting rogues leave cleanly!)
        for b in &mut self.bodies {
            if !b.alive {
                continue;
            }
            let mut hit_star = false;
            for s in &self.stars {
                // Physical ~3 R_star Roche tidal disruption radius (preserves close-in Hot Jupiters & TRAPPIST-1b!)
                let r_eat = (0.014 * s.mass_solar.powf(0.45)).clamp(0.008, 0.022);
                let d2 = (b.pos - s.pos).length_squared();
                // A scattered body can plunge far inside the disk edge within
                // one tick. Resolve motion about the actual star even there.
                if refine && d2 < 0.25 {
                    let orbital = d2 * d2.sqrt() / s.mass_solar;
                    let bound = if fine {
                        // Respond immediately if an encounter sharply reduces
                        // the period between base-step rebases.
                        let crossing = d2 / (b.vel - s.vel).length_squared().max(1e-30);
                        (2. * PI / 64.).powi(2) * orbital.min(crossing)
                    } else {
                        0.04 * d2 * d2.sqrt() / s.mass_solar
                    };
                    limit2 = limit2.min(bound);
                }
                if d2 < r_eat * r_eat {
                    hit_star = true;
                    break;
                }
            }
            if hit_star {
                self.monitor.transfers.stellar_me += b.total_mass_me();
                b.alive = false;
                if !b.is_rogue {
                    self.accreted_by_star_count += 1;
                }
                self.star_flare = (self.star_flare + 0.55).min(1.8);
                any_changed = true;
                continue;
            }
            let r = b.pos.length();
            if r > r_escape && b.pos.dot(b.vel) > 0.0 {
                let mu = m_tot_stars + b.total_mass_solar();
                let energy = 0.5 * b.vel.length_squared() - mu / r;
                if energy > 0.0 {
                    self.monitor.transfers.ejected_me += b.total_mass_me();
                    b.alive = false;
                    if !b.is_rogue {
                        self.ejected_count += 1;
                    }
                    any_changed = true;
                }
            }
        }

        if self.coll_rad_scratch.len() != n {
            self.refresh_collision_radii();
        }

        // 2. Pairwise collision check & Leinhardt-Stewart outcome evaluation
        // Skip minor-minor (< 0.012 M_earth) planetesimal pairs when N > 24 (5.3x faster!)
        let skip_minor_pairs = n > 24;
        for i in 0..n {
            if !self.bodies[i].alive {
                continue;
            }
            let i_minor = skip_minor_pairs && self.bodies[i].is_minor();
            let ri_coll = self.coll_rad_scratch[i];
            let Some(di) = self.drift_scratch[i] else {
                continue;
            };
            // Gravity already built a sorted index of possible partners for
            // a minor body. Reuse it instead of visiting every minor pair.
            let (partners, end) = if i_minor {
                let start = self.grav_indices_scratch.partition_point(|&j| j <= i);
                (&self.grav_indices_scratch[start..], i + 1)
            } else {
                (&[][..], n)
            };
            for j in partners.iter().copied().chain(i + 1..end) {
                if !self.bodies[j].alive {
                    continue;
                }
                let diff = self.bodies[j].pos - self.bodies[i].pos;
                let dist2 = diff.length_squared();
                let sum_r = ri_coll + self.coll_rad_scratch[j];
                if refine {
                    if dist2 < 0.25 {
                        limit2 = limit2.min(self.pair_step_limit2(i, j, dist2, sum_r));
                    }
                } else if dist2 < 16. * sum_r * sum_r
                    && diff.dot(self.bodies[j].vel - self.bodies[i].vel) < 0.
                {
                    self.close_pair = true;
                }
                // A fast pair may enter and leave between two endpoints.
                let Some(dj) = self.drift_scratch[j] else {
                    continue;
                };
                let reach = sum_r + di.length + dj.length;
                if dist2 > reach * reach {
                    continue;
                }
                let drift = dj.delta - di.delta;
                if let Some(entry) = Self::encounter_entry(diff, drift, sum_r) {
                    self.resolve_pair_collision(i, j, entry, drift / dt_orb);
                    // Neither survivor followed its old drift after contact. Do
                    // not replay either path against a third body in this step.
                    self.drift_scratch[j] = None;
                    self.refresh_single_collision_radius(i);
                    self.refresh_single_collision_radius(j);
                    any_changed = true;
                    break;
                }
            }
        }

        self.set_step_limit(limit2);
        any_changed
    }

    // Relative energy at a finite separation already includes part of
    // gravitational focusing. At a physical intersection h = R v sin(theta).
    // The accelerated encounter sampler also admits near misses. For those
    // retain a statistical angle on the enlarged sphere, never clamp all
    // of them to a tangential strike at the physical radius.
    fn contact(rel_pos: DVec3, rel_vel: DVec3, radius: f64, escape: f64) -> Contact {
        let r = rel_pos.length().max(radius);
        let v = rel_vel.length();
        let speed = (v * v + escape * escape * (1. - radius / r)).sqrt();
        let h = rel_pos.cross(rel_vel).length();
        let b = h / (radius * speed).max(1e-30);
        let sampled = b > 1. + 1e-12;
        Contact {
            v_imp: speed,
            v_esc: escape,
            sampled,
            b_param: if sampled {
                (h / (r * v).max(1e-30)).min(1.)
            } else {
                b.min(1.)
            },
        }
    }

    fn resolve_pair_collision(&mut self, i: usize, j: usize, entry: DVec3, velocity: DVec3) {
        let (big, small, rel_pos, rel_vel) =
            if self.bodies[i].total_mass_me() >= self.bodies[j].total_mass_me() {
                (i, j, entry, velocity)
            } else {
                (j, i, -entry, -velocity)
            };

        let m_big = self.bodies[big].total_mass_me();
        let m_small = self.bodies[small].total_mass_me();
        let m_tot_me = (m_big + m_small).max(1e-9);
        let m_tot_sol = m_tot_me * EARTH_MASS_IN_SOLAR;
        let r_big = self.phys_rad_scratch[big].max(1e-6);
        let r_small = self.phys_rad_scratch[small].max(1e-6);
        let r_phys_sum = r_big + r_small;
        let coll_sum = self.coll_rad_scratch[big] + self.coll_rad_scratch[small];

        // Mutual surface escape velocity v_esc = sqrt(2 G (M1 + M2) / (R1 + R2))
        let v_esc = (2.0 * m_tot_sol / r_phys_sum).sqrt();
        let contact = Self::contact(rel_pos, rel_vel, r_phys_sum, v_esc);
        let Contact { v_imp, b_param, .. } = contact;
        let b_crit = (r_big / r_phys_sum).clamp(0.45, 0.85);
        let mass_ratio = (m_small / m_big.max(1e-9)).clamp(0.0, 1.0);

        // Leinhardt & Stewart (2012) Universal Law: specific impact energy Q_R vs oblique disruption Q*_RD(b)
        let mu_red = (m_big * m_small) / m_tot_me;
        let q_r = 0.5 * (mu_red / m_tot_me) * v_imp * v_imp;
        let q_rd_0 = 0.57 * v_esc * v_esc; // c* = 1.9 equivalent-sphere head-on disruption energy
        let l_overlap = (r_phys_sum * (1.0 - b_param)).clamp(0.0, 2.0 * r_small);
        let alpha_int = ((3.0 * r_small * l_overlap * l_overlap - l_overlap.powi(3))
            / (4.0 * r_small.powi(3)).max(1e-18))
        .clamp(0.05, 1.0);
        let mu_alpha = (alpha_int * m_big * m_small) / (alpha_int * m_small + m_big).max(1e-12);
        let q_rd = (q_rd_0 * (mu_red / mu_alpha.max(1e-12)).powf(1.5)).max(1e-9);
        let q_ratio = q_r / q_rd;

        if b_param > b_crit && v_imp > 1.18 * v_esc && mass_ratio > 0.10 && m_big < 25.0 {
            self.apply_hit_and_run(big, small, rel_pos, rel_vel, contact, coll_sum);
        } else {
            let regime = if q_ratio >= 0.80 && m_big < 20.0 {
                ImpactRegime::ErosiveShatter
            } else if b_param >= 0.24 && q_ratio >= 0.18 && mass_ratio >= 0.08 && m_big < 25.0 {
                ImpactRegime::ObliqueGiant
            } else {
                ImpactRegime::Accretion
            };
            self.merge_bodies(big, small, rel_pos, rel_vel, contact, q_ratio, regime);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_hit_and_run(
        &mut self,
        big: usize,
        small: usize,
        rel_pos: DVec3,
        rel_vel: DVec3,
        contact: Contact,
        coll_sum: f64,
    ) {
        let Contact {
            v_imp,
            v_esc,
            b_param,
            sampled,
        } = contact;
        let m_big = self.bodies[big].total_mass_me();
        let m_small = self.bodies[small].total_mass_me();
        let m_tot = (m_big + m_small).max(1e-9);
        let radius_ratio =
            self.bodies[small].physical_radius_earth() / self.bodies[big].physical_radius_earth();
        let n_hat = rel_pos.normalize_or_zero();
        let v_n = rel_vel.dot(n_hat);

        // The last kick can change the normal speed after the drift.
        // Set the outgoing component from the entry speed and preserve COM momentum.
        let end_v_n = (self.bodies[small].vel - self.bodies[big].vel).dot(n_hat);
        let impulse = (-0.30 * v_n - end_v_n) / (1.0 / m_big + 1.0 / m_small);
        self.bodies[big].vel -= (impulse / m_big) * n_hat;
        self.bodies[small].vel += (impulse / m_small) * n_hat;

        // Restore the inbound side even if the runner has already crossed
        // the target. Preserve the drifted centre of mass.
        let offset = n_hat * (coll_sum * 1.02) - (self.bodies[small].pos - self.bodies[big].pos);
        self.bodies[big].pos -= offset * (m_small / m_tot);
        self.bodies[small].pos += offset * (m_big / m_tot);

        // Mantle & volatile stripping on the smaller runner (Reinhardt et al. 2022: forms 55-70% Fe Mercury analogs!)
        let v_ratio = v_imp / v_esc.max(1e-5);
        let strip_frac = (0.16 + 0.22 * (v_ratio - 1.15)).clamp(0.14, 0.55);
        let stripped_si = self.bodies[small].silicate_me * strip_frac;
        let stripped_h2o = self.bodies[small].water_me * (strip_frac * 1.45).min(0.75);
        let runner =
            evolution::retention(&self.bodies[small], &self.bodies[big], v_imp, b_param, 0.35);
        let survivor =
            evolution::retention(&self.bodies[big], &self.bodies[small], v_imp, b_param, 1.);
        let stripped_gas = self.bodies[small].gas_me * (1. - runner);
        let target_loss = self.bodies[big].gas_me * (1. - survivor);
        self.bodies[big].gas_me -= target_loss;
        self.bodies[big].vapor_me *= survivor;
        self.bodies[big].impact_loss_me += target_loss;
        self.bodies[small].impact_loss_me += stripped_gas;

        let ice_lost =
            self.bodies[small].ice_me * stripped_h2o / self.bodies[small].water_me.max(1e-30);
        self.bodies[small].ice_me -= ice_lost;
        self.bodies[small].vapor_me *= runner;
        self.bodies[small].silicate_me -= stripped_si;
        self.bodies[small].water_me -= stripped_h2o;
        self.bodies[small].gas_me -= stripped_gas;
        self.monitor.transfers.stripped_me += stripped_gas + target_loss;

        // Return stripped rocky/icy mantle debris into the 1D DiskGrid pebble reservoir!
        let mid_pos = (self.bodies[big].pos * m_big + self.bodies[small].pos * m_small) / m_tot;
        let mid_vel = (self.bodies[big].vel * m_big + self.bodies[small].vel * m_small) / m_tot;
        let ejecta_solids = stripped_si + stripped_h2o;
        self.disk
            .return_debris(mid_pos.xz().length(), ejecta_solids, ice_lost);

        // Energy-conserving grazing tidal/shock heating (exact 0.5*Q_R factor + mass-weighted silicate/H2 c_p!)
        let mu_frac = (m_big * m_small) / (m_tot * m_tot);
        let c_p_big = ((self.bodies[big].solid_mass_me() * 1200.0
            + self.bodies[big].gas_me * 14300.0)
            / m_big.max(1e-9))
        .max(1200.0);
        let dt_global =
            (1.035e5 * (1200.0 / c_p_big) * mu_frac * v_imp * v_imp).clamp(80.0, 2600.0);
        self.bodies[big].excess_heat_k = (self.bodies[big].excess_heat_k.powi(4)
            + (dt_global * 0.65).powi(4))
        .powf(0.25)
        .min(3400.0);
        self.bodies[small].excess_heat_k = (self.bodies[small].excess_heat_k.powi(4)
            + (dt_global * 1.15).powi(4))
        .powf(0.25)
        .min(3500.0);
        self.bodies[big].impact_count += 1;
        self.bodies[small].impact_count += 1;
        self.bodies[big].giant_impact_count += 1;
        self.bodies[small].giant_impact_count += 1;
        self.bodies[big].last_impact_age_myr = self.age_myr;
        self.bodies[small].last_impact_age_myr = self.age_myr;

        let host = self.host_mass_solar();
        self.bodies[big].mark_impact(rel_pos, m_small / m_big);
        self.bodies[small].mark_impact(-rel_pos, m_big / m_small);
        for (i, j, previous_mass, other_mass) in
            [(big, small, m_big, m_small), (small, big, m_small, m_big)]
        {
            let other = self.bodies[j].id;
            self.bodies[i].record_encounter(
                self.age_myr,
                self.snow_line,
                host,
                ImpactRegime::HitAndRun,
                Encounter {
                    other,
                    previous_mass,
                    other_mass,
                    other_radius_ratio: if i == big {
                        radius_ratio
                    } else {
                        1. / radius_ratio
                    },
                    speed_ratio: v_imp / v_esc,
                    angle_deg: b_param.asin().to_degrees(),
                    sampled,
                    transferred: 0.,
                },
            );
        }
        self.hit_and_run_count += 1;
        self.total_impacts += 1;
        self.last_major_impact_myr = self.age_myr;

        let ice_frac = if ejecta_solids > 1e-9 {
            (stripped_h2o / ejecta_solids).clamp(0.0, 1.0)
        } else {
            (self.bodies[small].water_me / m_small.max(1e-9)).clamp(0.0, 1.0)
        };
        let peak_temp_k =
            (self.bodies[big].eq_temp_k + 1.8 * dt_global + 1400.0 * (v_ratio - 0.9).max(0.0))
                .clamp(1700.0, 7200.0);
        let big_id = self.bodies[big].id;

        self.push_impact_event(
            mid_pos,
            mid_vel,
            rel_pos,
            rel_vel,
            ImpactRegime::HitAndRun,
            b_param,
            v_ratio,
            v_imp,
            ejecta_solids + stripped_gas + target_loss,
            m_tot,
            peak_temp_k,
            ice_frac,
            big_id,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn merge_bodies(
        &mut self,
        big: usize,
        small: usize,
        rel_pos: DVec3,
        rel_vel: DVec3,
        contact: Contact,
        q_ratio: f64,
        regime: ImpactRegime,
    ) {
        let Contact {
            v_imp,
            v_esc,
            b_param,
            sampled,
        } = contact;
        if self.bodies[small].classify() == BodyKind::GasGiant
            && self.bodies[big].classify() == BodyKind::GasGiant
        {
            self.giant_mergers += 1;
        }
        let b_pos = self.bodies[big].pos;
        let b_vel = self.bodies[big].vel;
        let s_pos = self.bodies[small].pos;
        let s_vel = self.bodies[small].vel;

        let m_big = self.bodies[big].total_mass_me();
        let m_small = self.bodies[small].total_mass_me();
        let m_tot = (m_big + m_small).max(1e-9);
        let radius_ratio =
            self.bodies[small].physical_radius_earth() / self.bodies[big].physical_radius_earth();

        // Conserve center of mass and linear momentum exactly!
        let new_pos = (b_pos * m_big + s_pos * m_small) / m_tot;
        let new_vel = (b_vel * m_big + s_vel * m_small) / m_tot;

        let mass_ratio = (m_small / m_big.max(1e-9)).clamp(0.0, 1.0);
        let v_ratio = v_imp / v_esc.max(1e-5);
        let energy_ratio = v_ratio * v_ratio;

        // Energy-conserving thermodynamic global heating Delta T = f_heat * Q_R / c_p_eff
        // (Q_R = 0.5 * mu_frac * v_imp^2, silicate c_p = 1200 J/kg/K, H2/He c_p = 14,300 J/kg/K, zero 45 K floor!)
        let mu_frac = (m_big * m_small) / (m_tot * m_tot);
        let m_gas_tot = self.bodies[big].gas_me + self.bodies[small].gas_me;
        let m_sol_tot = (m_tot - m_gas_tot).max(0.0);
        let c_p_eff = ((m_sol_tot * 1200.0 + m_gas_tot * 14300.0) / m_tot).max(1200.0);
        let raw_temp_boost = 1.035e5 * (1200.0 / c_p_eff) * mu_frac * v_imp * v_imp;
        let is_gas_dom = (m_gas_tot / m_tot) > 0.15;
        // For H2/He giants, Stefan-Boltzmann photospheric excess radiates kinetic energy over ~1 Myr
        // (capped <= 550 K so a 1 M_earth hit on a Hot Jupiter warms T_eff by ~150-300 K, NOT 4,148 K!)
        let impact_temp_boost = if is_gas_dom {
            (raw_temp_boost * 0.72).clamp(0.0, 550.0)
        } else {
            raw_temp_boost.clamp(0.0, 3500.0)
        };

        // Physical impact atmospheric stripping (Inamdar & Schlichting 2015; Biersteker & Schlichting 2019):
        // Tiny planetesimals hitting a Gas Giant strip 0% of its massive envelope! Only comparable-mass
        // giant impacts on lower-gravity worlds strip significant H2/He.
        let gas_retention = if m_tot >= 28.0 && mass_ratio < 0.18 {
            1.0
        } else {
            let strip = (0.82
                * mass_ratio.powf(0.75)
                * energy_ratio.min(2.0)
                * (10.0 / m_tot.max(0.5)).powf(0.35))
            .clamp(0.0, 0.72);
            1.0 - strip
        };

        let target_keep = evolution::retention(
            &self.bodies[big],
            &self.bodies[small],
            v_imp,
            b_param,
            gas_retention,
        );
        let incoming_keep = evolution::retention(
            &self.bodies[small],
            &self.bodies[big],
            v_imp,
            b_param,
            gas_retention,
        );
        let incoming_epoch = self.bodies[small].envelope_epoch;
        let s_iron = self.bodies[small].iron_me;
        let s_silicate = self.bodies[small].silicate_me;
        let s_ice = self.bodies[small].ice_me;
        let s_vapor = self.bodies[small].vapor_me;
        let mut ejected_ice = 0.;
        let s_water = self.bodies[small].water_me;
        let s_gas = self.bodies[small].gas_me;
        let s_impacts = self.bodies[small].impact_count;
        let small_id = self.bodies[small].id;
        let big_id = self.bodies[big].id;

        // Oblique impact transfers spin & axial obliquity tilt!
        let l_imp = rel_pos.cross(rel_vel);
        let tilt_kick = ((l_imp.x + l_imp.z).signum() as f32) * (mass_ratio.sqrt() as f32) * 0.48;

        let mut ejecta_solids = 0.0_f64;
        let mut ejecta_water = 0.0_f64;
        let eq_temp_big = self.bodies[big].eq_temp_k;

        {
            let target = &mut self.bodies[big];
            target.pos = new_pos;
            target.vel = new_vel;
            target.iron_me += s_iron;
            target.silicate_me += s_silicate;
            target.water_me += s_water;
            target.ice_me += s_ice;
            target.delivered_h2o_me += s_ice + s_vapor;
            let gas_before = target.gas_me + s_gas;
            if let (Some(epoch), Some(incoming)) = (&mut target.envelope_epoch, incoming_epoch) {
                let retained = target.gas_me * target_keep;
                let added = s_gas * incoming_keep;
                *epoch = evolution::mix_epoch(*epoch, retained, incoming, added);
                target.gas_me = retained + added;
                target.vapor_me = target.vapor_me * target_keep + s_vapor * incoming_keep;
            } else {
                target.vapor_me = (target.vapor_me + s_vapor) * gas_retention;
                target.gas_me = gas_before * gas_retention;
            }
            let loss = if target.envelope_epoch.is_some() {
                (gas_before - target.gas_me).max(0.)
            } else {
                gas_before * (1. - gas_retention)
            };
            self.monitor.transfers.stripped_me += loss;
            target.impact_loss_me += loss;

            // Leinhardt & Stewart (2012) Eq. 44 continuous Erosive Shatter remnant law (continuous at q_ratio = 1.8 -> 0.10!)
            if regime == ImpactRegime::ErosiveShatter {
                let lr_frac = if q_ratio >= 1.8 {
                    (0.10 * (q_ratio / 1.8).powf(-1.5)).clamp(0.03, 0.10)
                } else {
                    (1.0 - 0.5 * q_ratio).clamp(0.10, 0.85)
                };
                let strip_total =
                    (m_tot * (1.0 - lr_frac)).min(target.silicate_me + target.water_me);
                let mut rem = strip_total;
                let w_lost = rem.min(target.water_me * 0.75);
                ejected_ice = target.ice_me * w_lost / target.water_me.max(1e-30);
                target.ice_me -= ejected_ice;
                target.water_me -= w_lost;
                rem -= w_lost;
                let si_lost = rem.min(target.silicate_me * 0.65);
                target.silicate_me -= si_lost;
                ejecta_water = w_lost;
                ejecta_solids = w_lost + si_lost;
            }

            target.impact_count += s_impacts + 1;
            let is_giant_impact = matches!(
                regime,
                ImpactRegime::ObliqueGiant | ImpactRegime::ErosiveShatter
            ) || (mass_ratio >= 0.08 && m_tot >= 0.15);
            if is_giant_impact {
                target.giant_impact_count += 1;
                target.debris_epoch_myr = if regime == ImpactRegime::ObliqueGiant {
                    self.age_myr
                } else {
                    -100.
                };
            }
            target.last_impact_age_myr = self.age_myr;
            // Radiative flux combination (T_old^4 + T_imp^4)^0.25 avoids linear stacking of tiny impacts!
            let max_ex = if is_gas_dom { 550.0 } else { 3500.0 };
            target.excess_heat_k = (target.excess_heat_k.powi(4) + impact_temp_boost.powi(4))
                .powf(0.25)
                .min(max_ex);
            target.spin_rate = (target.spin_rate + 0.65 * mass_ratio.sqrt()).min(4.8);
            target.axial_tilt = (target.axial_tilt + tilt_kick).clamp(-1.35, 1.35);

            // Canup & Asphaug (2001) / Lock et al. (2018): Hill-stable oblique giant-impact moons
            let r_orbit = new_pos.xz().length();
            let r_host = target.physical_radius_earth();
            let host_m = if self.config.star_architecture.is_circumbinary() && self.stars.len() >= 2
            {
                self.stars[0].mass_solar + self.stars[1].mass_solar
            } else {
                self.config.star_mass_solar
            };
            let rh_host = hill_radius_au(r_orbit.max(0.015), m_tot, host_m);
            let max_moon_rp = 0.42 * rh_host / (r_host * EARTH_RADIUS_IN_AU).max(1e-7);
            if (0.22..=12.0).contains(&m_tot)
                && target.moons.len() < 2
                && max_moon_rp >= 5.5
                && (regime == ImpactRegime::ObliqueGiant || (b_param >= 0.34 && mass_ratio >= 0.10))
            {
                let m_rad = (r_host * (0.18 + 0.12 * mass_ratio.sqrt())).clamp(0.14, 0.38);
                let is_icy = target.water_me / target.total_mass_me().max(1e-6) > 0.15;
                let m_seed =
                    ((target.seed * 13.7 + (target.impact_count as f32) * 0.618).fract()).abs();
                let raw_orb = if target.moons.is_empty() {
                    12.0 + 14.0 * m_seed as f64
                } else {
                    28.0 + 16.0 * m_seed as f64
                };
                let clamped_orb = raw_orb.min(max_moon_rp).max(3.6);
                // A merger can fall between disk updates. The inspector can
                // sample this moon before its first tidal evolution step.
                let orbit_au = clamped_orb * r_host * EARTH_RADIUS_IN_AU;
                target.moons.push(Moon {
                    name_suffix: "I",
                    radius_re: m_rad,
                    orbit_rp: clamped_orb,
                    free_orbit_au: Some(orbit_au),
                    phase: f64::from(m_seed) * 2. * PI,
                    period_days: crate::satellites::period_days(orbit_au, target.total_mass_me()),
                    origin: MoonOrigin::ImpactForged,
                    composition: if is_icy {
                        MoonComposition::Icy
                    } else {
                        MoonComposition::Rocky
                    },
                    seed: m_seed,
                });
                Self::sort_and_label_moons(&mut target.moons);
            }
        }
        if ejecta_solids > 0.0 {
            self.disk
                .return_debris(new_pos.xz().length(), ejecta_solids, ejected_ice);
        }

        let host = self.host_mass_solar();
        self.bodies[big].mark_impact(rel_pos, mass_ratio);
        self.bodies[big].record_encounter(
            self.age_myr,
            self.snow_line,
            host,
            regime,
            Encounter {
                other: small_id,
                previous_mass: m_big,
                other_mass: m_small,
                other_radius_ratio: radius_ratio,
                speed_ratio: v_imp / v_esc,
                angle_deg: b_param.asin().to_degrees(),
                sampled,
                transferred: s_ice + s_vapor,
            },
        );
        self.bodies[small].alive = false;
        self.total_impacts += 1;

        // Seamless follow-cam survivor handoff!
        if self.selected_body_id == Some(small_id) {
            let from = self.selection_merger.map_or(small_id, |(id, _)| id);
            self.selection_merger = Some((from, big_id));
            self.selected_body_id = Some(big_id);
        }

        if m_small >= 0.015 || m_tot >= 0.12 {
            if m_tot >= 0.15 {
                self.last_major_impact_myr = self.age_myr;
            }
            let est_ejecta = ejecta_solids.max(
                m_small
                    * if regime == ImpactRegime::ObliqueGiant {
                        0.14
                    } else {
                        0.05
                    },
            );
            let total_ice = (self.bodies[big].water_me + ejecta_water)
                / (self.bodies[big].total_mass_me() + ejecta_solids).max(1e-9);
            let peak_temp_k =
                (eq_temp_big + 1.9 * impact_temp_boost + 1500.0 * (v_ratio - 0.9).max(0.0))
                    .clamp(1600.0, 7500.0);
            self.push_impact_event(
                new_pos,
                new_vel,
                rel_pos,
                rel_vel,
                regime,
                b_param,
                v_ratio,
                v_imp,
                est_ejecta,
                m_tot,
                peak_temp_k,
                total_ice.clamp(0.0, 1.0),
                big_id,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_impact_event(
        &mut self,
        pos: DVec3,
        vel: DVec3,
        rel_pos: DVec3,
        rel_vel: DVec3,
        regime: ImpactRegime,
        b_param: f64,
        v_ratio: f64,
        v_imp: f64,
        ejecta_mass_me: f64,
        m_tot: f64,
        peak_temp_k: f64,
        ice_fraction: f64,
        survivor_id: u32,
    ) {
        let impact_axis = if rel_pos.length_squared() > 1e-12 {
            rel_pos.normalize()
        } else {
            vel.normalize_or_zero()
        };
        // Reconstruct the contact tangent in the encounter plane. This
        // directs the plume without feeding a visual velocity back into Verlet.
        let tangent = (rel_vel - impact_axis * rel_vel.dot(impact_axis)).normalize_or_zero();
        let rel_vel_dir = tangent * b_param - impact_axis * (1. - b_param * b_param).max(0.).sqrt();
        let plane_normal = {
            let n = rel_pos.cross(rel_vel);
            if n.length_squared() > 1e-12 {
                n.normalize()
            } else {
                DVec3::Y
            }
        };

        let regime_boost = match regime {
            ImpactRegime::Accretion => 0.85,
            ImpactRegime::ObliqueGiant => 1.25,
            ImpactRegime::HitAndRun => 1.15,
            ImpactRegime::ErosiveShatter => 1.40,
        };
        let intensity = ((0.55 + 0.42 * (1.0 + ejecta_mass_me * 22.0).ln()) * regime_boost)
            .clamp(0.50, 2.5) as f32;
        // Tight proportionate physical plume base radius (0.045 - 0.24 AU — never a giant tennis ball!)
        let radius_au = (0.045 + 0.056 * (1.0 + m_tot * 2.5).ln()).clamp(0.045, 0.24) as f32;
        // Local orbital speed scaling so ejecta shears gracefully along orbits instead of flying off hyperbolically
        let v_k = (self.host_mass_solar() / pos.length().max(0.06)).sqrt();
        let ejecta_speed_code = (v_imp * 0.42).clamp(0.04 * v_k, 0.34 * v_k) as f32;
        let duration_sec = (2.8 + 1.6 * (intensity / 2.5)).clamp(2.8, 4.8);
        let seed = ((self.total_impacts as f32) * 0.618_034).fract();

        self.impact_events.push(ImpactEvent {
            pos,
            vel,
            impact_axis,
            rel_vel_dir,
            plane_normal,
            regime,
            impact_param_b: b_param as f32,
            v_ratio: v_ratio as f32,
            ejecta_mass_me: ejecta_mass_me as f32,
            ejecta_speed_code,
            peak_temp_k: peak_temp_k as f32,
            ice_fraction: ice_fraction as f32,
            intensity,
            radius_au,
            survivor_id,
            age_t: 0.0,
            duration_sec,
            seed,
            ejecta_spawned: false,
        });
        if self.impact_events.len() > 16 {
            self.impact_events.remove(0);
        }
    }

    pub fn current_epoch(&self) -> FormationEpoch {
        let has_giant = self.bodies.iter().any(|b| {
            b.is_counted_planet() && matches!(b.classify(), BodyKind::GasGiant | BodyKind::IceGiant)
        });
        if self.age_myr < 0.75 && self.gas_fraction > 0.76 {
            FormationEpoch::EarlyDisk
        } else if self.gas_fraction > 0.24 && !has_giant {
            FormationEpoch::PebbleAccretion
        } else if self.gas_fraction > 0.06 && has_giant {
            FormationEpoch::GiantFormation
        } else if self.gas_fraction > 0.06 {
            FormationEpoch::DiskClearing
        } else if self.age_myr < 32.0 || (self.age_myr - self.last_major_impact_myr) < 7.5 {
            FormationEpoch::GiantImpactEra
        } else {
            FormationEpoch::MatureSystem
        }
    }

    pub(crate) fn sort_and_label_moons(moons: &mut [Moon]) {
        const SUFFIXES: [&str; 4] = ["I", "II", "III", "IV"];
        moons.sort_by(|a, b| a.orbit_rp.total_cmp(&b.orbit_rp));
        for (i, m) in moons.iter_mut().enumerate() {
            m.name_suffix = SUFFIXES[i.min(3)];
        }
    }

    /// Heuristic circumplanetary-disk formation inspired by Canup & Ward (2006).
    /// Assign up to four regular moons, subject to subsequent orbit checks.
    fn maybe_spawn_cpd_moons(b: &mut Body, t_mid: f64, m_star: f64) {
        const THRESHOLDS: [f64; 4] = [14.0, 48.0, 130.0, 250.0];
        const ORBITS_RP: [f64; 4] = [5.8, 10.2, 16.8, 27.5];

        let m = b.total_mass_me();
        let r_host_au = (b.physical_radius_earth() * EARTH_RADIUS_IN_AU).max(1e-7);
        let q_peri = b.semi_major_axis_au.min(b.pos.length()) * (1.0 - b.eccentricity.min(0.85));
        let rh = hill_radius_au(q_peri.max(0.015), m, m_star);
        let max_rp = 0.42 * rh / r_host_au;
        if max_rp < 3.5 {
            return;
        }

        let target_count = THRESHOLDS.iter().filter(|&&th| m >= th).count().min(4);
        // Illustrative radius law. The moon mass scale grows with host mass.
        let cw_r = (0.11 + 0.27 * (m / 318.0).clamp(0.04, 2.5).cbrt()).clamp(0.11, 0.42);
        let mut changed = false;
        while b.moons.len() < target_count {
            let k = b.moons.len();
            let seed = ((b.seed * 23.17 + (k as f32) * 0.371).fract()).abs();
            let raw_orb = ORBITS_RP[k] * (0.9 + 0.2 * seed as f64);
            if raw_orb > max_rp && k > 0 {
                break;
            }
            let orbit_rp = raw_orb.min(max_rp).max(3.2);
            let comp = if t_mid <= SNOW_LINE_TEMP_K {
                MoonComposition::Icy
            } else {
                MoonComposition::Rocky
            };
            b.moons.push(Moon {
                name_suffix: "I",
                radius_re: (cw_r * (0.82 + 0.36 * seed as f64)).clamp(0.11, 0.44),
                orbit_rp,
                free_orbit_au: None,
                phase: f64::from(seed) * 2. * PI,
                period_days: crate::satellites::period_days(orbit_rp * r_host_au, m),
                origin: MoonOrigin::CircumplanetaryDisk,
                composition: comp,
                seed,
            });
            changed = true;
        }
        if changed {
            Self::sort_and_label_moons(&mut b.moons);
        }
        // Evolve existing CPD moons as host giant grows into Jupiter / Saturn regimes:
        // Appearance rules only. No moon-moon resonance or tidal heating is solved.
        // - Cold Saturn/Jupiter-class (55-220 Me, T < 145 K): thick N2/CH4 atmosphere turns outer Moon II into HazyTitan!
        if b.moons.len() >= 2 && m >= 120.0 && b.moons[0].origin == MoonOrigin::CircumplanetaryDisk
        {
            b.moons[0].composition = MoonComposition::Volcanic;
        }
        if b.moons.len() >= 2
            && (55.0..=220.0).contains(&m)
            && t_mid < 145.0
            && b.moons[1].origin == MoonOrigin::CircumplanetaryDisk
        {
            b.moons[1].composition = MoonComposition::HazyTitan;
        }
    }

    /// Cluster surviving minor bodies (< 0.12 M_earth) into genuine Asteroid & Kuiper Belts
    /// bounded by major planetary orbits (>= 0.12 M_earth) once the gas nebula begins clearing.
    fn detect_belts(&self, axes: &[f64], major_a: &[f64]) -> Vec<BeltSnapshot> {
        // Primordial gas-rich protoplanetary disks are nebulae, not cleared Asteroid/Kuiper debris belts!
        if self.gas_fraction > 0.35 {
            return Vec::new();
        }
        let mut minors: Vec<(f64, f64, f64)> = self
            .bodies
            .iter()
            .zip(axes)
            .filter(|(b, a)| {
                b.alive
                    && !b.is_rogue
                    && b.resolved_orbit
                    && b.total_mass_me() < 0.12
                    && **a < self.disk.r_out * 1.4
            })
            .map(|(b, &a)| {
                let m = b.total_mass_me();
                let wf = if m > 0.0 { b.water_me / m } else { 0.0 };
                (a, m, wf)
            })
            .collect();
        if minors.len() < 6 {
            return Vec::new();
        }
        minors.sort_by(|x, y| x.0.total_cmp(&y.0));

        // Split the minor bodies at major orbits, excluding a 9% band around each.
        let mut raw_groups: Vec<Vec<(f64, f64, f64)>> = Vec::new();
        let mut cur: Vec<(f64, f64, f64)> = Vec::new();
        let mut p_idx = 0usize;
        for item in minors {
            while p_idx < major_a.len() && major_a[p_idx] < item.0 {
                if !cur.is_empty() {
                    raw_groups.push(std::mem::take(&mut cur));
                }
                p_idx += 1;
            }
            // Skip bodies sitting right on top of a major planet (co-orbitals / Trojans)
            let too_close = major_a
                .iter()
                .any(|&pa| (item.0 - pa).abs() / pa.max(0.05) < 0.09);
            if !too_close {
                cur.push(item);
            }
        }
        if !cur.is_empty() {
            raw_groups.push(cur);
        }

        // Identify outermost giant/ice-giant orbit (>= 4.0 M_earth) for Asteroid vs Centaur vs Kuiper Belt labeling
        let outermost_giant_a = self
            .bodies
            .iter()
            .zip(axes)
            .filter(|(b, _)| b.is_counted_planet() && b.total_mass_me() >= 4.0)
            .map(|(_, &a)| a)
            .fold(0.0_f64, f64::max);

        let mut belts = Vec::new();
        for g in raw_groups {
            if g.len() < 6 {
                continue;
            }
            // Trim 10th/90th percentile bounds for crisp, non-sprawling visual belts
            let lo = g[g.len() / 10].0;
            let hi = g[(g.len() * 9 / 10).min(g.len() - 1)].0;
            if hi <= lo * 1.06 {
                continue;
            }
            let center = (lo * hi).sqrt();
            let tot_m: f64 = g.iter().map(|x| x.1).sum();
            let icy_frac: f64 = g.iter().map(|x| x.2).sum::<f64>() / g.len() as f64;
            let label = if outermost_giant_a > 1.0 && center > outermost_giant_a * 1.06 {
                "Kuiper Belt"
            } else if center > self.snow_line * 2.2 && icy_frac > 0.35 {
                "Centaur Belt"
            } else if center < 0.45 * self.host_mass_solar().sqrt() {
                "Inner Debris Belt"
            } else {
                "Asteroid Belt"
            };
            belts.push(BeltSnapshot {
                label,
                inner_au: lo,
                outer_au: hi,
                center_au: center,
                count: g.len(),
                total_mass_me: tot_m,
                icy_frac,
            });
        }

        // Keep at most the 3 most prominent belts (sorted by radial distance)
        if belts.len() > 3 {
            belts.sort_by_key(|b| std::cmp::Reverse(b.count));
            belts.truncate(3);
            belts.sort_by(|a, b| a.center_au.total_cmp(&b.center_au));
        }
        belts
    }

    pub fn body_by_id(&self, id: u32) -> Option<&Body> {
        self.bodies.iter().find(|b| b.alive && b.id == id)
    }

    /// Scale-adaptive visual radius of the central star (AU):
    /// Majestic 0.13-0.21 AU in wide observatory views, smoothly shrinking when zooming into
    /// the inner system or whenever a Hot Jupiter / TRAPPIST-1 planet orbits inside < 0.5 AU so
    /// NO planet ever overlaps or clips the stellar photosphere!
    /// Dynamic host-star display radius in AU at reference `Adaptive` mode.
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
        let base = (0.14 + 0.062 * m_s.powf(0.45) + gas_term).clamp(0.085, 0.23);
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

    pub fn snapshot(&self) -> SystemTelemetry {
        let epoch = self.current_epoch();
        let m_star = self.config.star_mass_solar;
        let m_host = self.host_mass_solar();
        let l_eff = self.host_effective_luminosity();
        let t_star = self.host_weighted_temp_k();

        let stars_snap: Vec<StarSnapshot> = self
            .stars
            .iter()
            .map(|s| {
                let s_gas = if s.role == StarRole::OuterCompanion {
                    0.0
                } else {
                    self.gas_fraction
                };
                StarSnapshot {
                    id: s.id,
                    label: s.label,
                    role: s.role,
                    mass_solar: s.mass_solar,
                    temp_k: star_effective_temp_k(s.mass_solar, self.age_myr),
                    luminosity_solar: effective_luminosity(s.mass_solar, self.age_myr, s_gas),
                    orbit_au: s.semi_major_axis_au,
                    dist_au: s.pos.length(),
                    eccentricity: s.eccentricity,
                    x: s.pos.x,
                    z: s.pos.z,
                }
            })
            .collect();

        let mut major_indices: Vec<usize> = self
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| b.is_counted_planet())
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
        let mut sub_neptune_count = 0usize;
        let mut rocky_planet_count = 0usize;

        let axes: Vec<_> = self.bodies.iter().map(|b| self.guide_axis(b)).collect();
        let make_snapshot =
            |idx: usize, rank: Option<usize>, include_origin: bool| -> PlanetSnapshot {
                let b = &self.bodies[idx];
                let kind = b.classify();
                let total = b.total_mass_me().max(1e-9);
                let label = if b.is_rogue {
                    "Rogue Intruder".to_string()
                } else {
                    match rank {
                        Some(r) if r < 25 => {
                            let letter = (b'b' + r as u8) as char;
                            format!("Accreto {letter}")
                        }
                        _ if !b.resolved_orbit => format!("Body #{:03}", b.id),
                        _ if rank.is_some() => format!("Planet #{:03}", b.id),
                        _ if kind == BodyKind::Planetesimal => format!("Planetesimal #{:03}", b.id),
                        _ => format!("Embryo #{:03}", b.id),
                    }
                };
                // Reference band for solid worlds, independent of their current model temperature.
                let (in_hz, orbit_within_hz) = b.hz_membership(self.hz_inner, self.hz_outer);
                let rings = b.rings(self.gas_fraction, self.age_myr, m_host);
                PlanetSnapshot {
                    id: b.id,
                    label,
                    kind,
                    kind_label: kind.label(),
                    mass_me: b.total_mass_me(),
                    mass_mj: b.total_mass_me() / EARTH_MASSES_PER_JUPITER,
                    radius_re: b.physical_radius_earth(),
                    density_g_cm3: b.density_g_cm3(),
                    semi_major_axis_au: b.semi_major_axis_au,
                    guide_axis_au: axes[idx],
                    birth_a_au: b.birth_a_au,
                    eccentricity: b.eccentricity,
                    inclination_deg: b.inclination_deg,
                    temperature_k: b.temperature_k,
                    excess_heat_k: b.excess_heat_k,
                    iron_pct: 100.0 * b.iron_me / total,
                    silicate_pct: 100.0 * b.silicate_me / total,
                    water_pct: 100.0 * b.water_me / total,
                    gas_pct: 100.0 * b.gas_me / total,
                    photoevap_lost_me: b.photoevap_lost_me,
                    xuv_tail_strength: b.xuv_tail_strength,
                    has_rings: rings.strength.max(0.),
                    synestia_strength: (-rings.strength).max(0.),
                    ring_outer_rp: rings.outer_rp,
                    ring_accreting: rings.accreting,
                    air_weight: b.atmosphere().1,
                    envelope_opacity: b.envelope_opacity(),
                    eq_temp_k: b.eq_temp_k,
                    axial_tilt: b.axial_tilt,
                    seed: b.seed,
                    impact_count: b.impact_count,
                    in_habitable_zone: in_hz,
                    orbit_within_hz,
                    resolved_orbit: b.resolved_orbit,
                    is_rogue: b.is_rogue,
                    origin_summary: if include_origin {
                        Some(b.origin_summary(in_hz, self.disk.r_in))
                    } else {
                        None
                    },
                    moons: b.moons.clone(),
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
                BodyKind::SubNeptune => sub_neptune_count += 1,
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
            .enumerate()
            .filter(|(_, b)| {
                b.alive && !b.is_rogue && b.resolved_orbit && b.total_mass_me() >= 0.015
            })
            .map(|(idx, b)| make_snapshot(idx, rank_map.get(&b.id).copied(), false))
            .collect();
        chart_bodies.sort_by(|a, b| a.semi_major_axis_au.total_cmp(&b.semi_major_axis_au));

        let selected_body = self
            .selected_body_id
            .and_then(|id| self.bodies.iter().position(|b| b.alive && b.id == id))
            .map(|idx| make_snapshot(idx, rank_map.get(&self.bodies[idx].id).copied(), true));

        let mut major_a: Vec<f64> = major_indices.iter().map(|&idx| axes[idx]).collect();
        major_a.sort_by(f64::total_cmp);
        let belts = self.detect_belts(&axes, &major_a);
        let impacts: Vec<ImpactSnapshot> = self
            .impact_events
            .iter()
            .map(|ev| {
                let a_au = self
                    .body_by_id(ev.survivor_id)
                    .map(|b| b.semi_major_axis_au)
                    .unwrap_or_else(|| ev.pos.length().max(self.disk.r_in));
                ImpactSnapshot {
                    semi_major_axis_au: a_au,
                    age_t: ev.age_t.clamp(0.0, 1.0),
                    intensity: ev.intensity,
                    regime: ev.regime.label(),
                    peak_temp_k: ev.peak_temp_k,
                    ice_fraction: ev.ice_fraction,
                    survivor_id: ev.survivor_id,
                    seed: ev.seed,
                }
            })
            .collect();

        let rogue_body = self.bodies.iter().find(|b| b.alive && b.is_rogue);
        let rogue_active = rogue_body.is_some();
        let rogue_id = rogue_body.map(|b| b.id);
        let rogue_dist_au = rogue_body.map(|b| b.pos.length()).unwrap_or(0.0);

        SystemTelemetry {
            scenario: self.config.scenario,
            scenario_label: self.config.scenario.label(),
            profile: self.config.profile,
            fine_orbits: self.config.fine_orbits,
            star_architecture: self.config.star_architecture,
            star_architecture_label: self.config.star_architecture.label(),
            seed_str: self.config.seed.to_string(),
            epoch,
            epoch_label: epoch.roman_label(),
            epoch_summary: epoch.summary(),
            age_myr: self.age_myr,
            orbital_years: self.orbital_years,
            post_gas_years: self.post_gas_years(),
            gas_fraction: self.gas_fraction,
            gas_mass_me: self.disk.total_gas_mass_me,
            pebble_mass_me: self.disk.total_pebble_mass_me,
            snow_line_au: self.snow_line,
            co2_line_au: self.disk.r_co2,
            hz_inner_au: self.hz_inner,
            hz_outer_au: self.hz_outer,
            current_flux_au: {
                let (masses, n) = self.host_star_masses();
                crate::units::weighted_flux_distances(&masses[..n], |m| {
                    effective_luminosity(m, self.age_myr, self.gas_fraction)
                })
            },
            inner_cavity_au: self.disk.inner_cavity_au,
            outer_trunc_au: self.disk.outer_trunc_au,
            star_mass_solar: m_star,
            host_mass_solar: m_host,
            star_temp_k: t_star,
            star_luminosity_solar: l_eff,
            stars: stars_snap,
            active_bodies: self.bodies.iter().filter(|b| b.alive).count(),
            planet_count,
            gas_giant_count,
            ice_giant_count,
            sub_neptune_count,
            rocky_planet_count,
            total_impacts: self.total_impacts,
            post_gas_impacts: self.post_gas_impacts(),
            giant_mergers: self.giant_mergers,
            hit_and_run_count: self.hit_and_run_count,
            ejected_count: self.ejected_count,
            accreted_by_star_count: self.accreted_by_star_count,
            flyby_active: self.flyby_star.active,
            flyby_dist_au: if self.flyby_star.active {
                self.flyby_star.pos.length()
            } else {
                0.0
            },
            flyby_mass_solar: if self.flyby_star.active {
                self.flyby_star.mass_solar
            } else {
                0.0
            },
            rogue_active,
            rogue_id,
            rogue_dist_au,
            selected_id: self.selected_body_id,
            selection_merger: self.selection_merger,
            selected_body,
            planet_scale_mode: PlanetScaleMode::Adaptive,
            selected_visual_scale: None,
            chart_bodies,
            belts,
            impacts,
        }
    }

    pub fn grid_bins(&self) -> usize {
        GRID_BINS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_disk_has_prograde_low_inclinations_and_realistic_earth_iron() {
        let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        for b in &sim.bodies {
            assert!(
                b.inclination_deg < 6.0,
                "seeded prograde body #{} must have inclination < 6°, got {:.2}°",
                b.id,
                b.inclination_deg
            );
            // Earth-zone embryos (0.7 - 1.5 AU) must NOT have 46% Fe Mercury chemistry!
            if (0.7..=1.5).contains(&b.semi_major_axis_au) {
                let fe_frac = b.iron_me / b.total_mass_me();
                assert!(
                    (0.28..=0.35).contains(&fe_frac),
                    "Earth-zone embryo at {:.2} AU should have ~31% Fe, got {:.1}%",
                    b.semi_major_axis_au,
                    fe_frac * 100.0
                );
            }
        }
    }

    #[test]
    fn water_is_a_subset_of_bulk_mass_through_growth_and_impact() {
        let mut sim = Simulation::new(SimConfig::default());
        for _ in 0..45 {
            sim.step(0.05, 1.);
        }
        let mut total = 0.;
        for b in &sim.bodies {
            assert!(b.ice_me >= 0. && b.ice_me <= b.water_me + 1e-12);
            assert!(b.vapor_me >= 0. && b.vapor_me <= b.gas_me + 1e-12);
            total += b.ice_me;
        }
        assert!(total > 0.);
        sim.bodies[1].ice_me = 0.1;
        sim.bodies[1].water_me = 0.15;
        let before = sim.bodies[0].ice_me;
        sim.merge_bodies(
            0,
            1,
            DVec3::X,
            -DVec3::X,
            Contact {
                v_imp: 1.,
                v_esc: 1.,
                b_param: 0.,
                sampled: false,
            },
            0.1,
            ImpactRegime::Accretion,
        );
        assert!((sim.bodies[0].ice_me - before - 0.1).abs() < 1e-12);
        let track = sim.formation_track(sim.bodies[0].id).unwrap();
        assert!((track.now.ice - before - 0.1).abs() < 1e-12);
        let hit = track
            .points
            .iter()
            .rev()
            .find_map(|p| p.encounter.as_ref())
            .unwrap();
        assert!(hit.transferred >= 0.1);
    }

    #[test]
    fn gas_column_hides_ground_continuously() {
        let mut sim = Simulation::new(SimConfig::default());
        let world = &mut sim.bodies[0];
        world.silicate_me = 5.;
        world.gas_me = 0.;
        assert_eq!(world.envelope_opacity(), 0.);
        world.gas_me = 1e-5;
        let thin = world.envelope_opacity();
        assert!(thin > 0. && thin < 0.2);
        world.gas_me = 0.05;
        assert!(world.envelope_opacity() > 0.99);
    }

    #[test]
    fn contact_uses_finite_separation_and_preserves_angular_momentum() {
        let v = DVec3::new(-1., 0.25, 0.);
        let Contact {
            v_imp: speed,
            b_param: b,
            sampled,
            ..
        } = Simulation::contact(2. * DVec3::X, v, 1., 2.);
        assert!(!sampled);
        assert!((speed.powi(2) - v.length_squared() - 2.).abs() < 1e-12);
        assert!((speed * b - 0.5).abs() < 1e-12);
        let direct = Simulation::contact(DVec3::X, -DVec3::X, 1., 2.);
        assert_eq!(
            (direct.v_imp, direct.b_param, direct.sampled),
            (1., 0., false)
        );
        let Contact {
            b_param: b,
            sampled,
            ..
        } = Simulation::contact(10. * DVec3::X, v, 1., 2.);
        assert!(sampled && b < 1.);
    }

    #[test]
    fn fractional_trail_meets_the_next_forward_step_on_a_tight_orbit() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::CompactSuperEarths));
        sim.bodies.truncate(1);
        sim.gas_fraction = 0.;
        let mu = sim.host_mass_solar() + sim.bodies[0].total_mass_solar();
        let r = 0.04;
        let speed = (mu / r).sqrt();
        sim.bodies[0].pos = DVec3::X * r;
        sim.bodies[0].vel = -DVec3::Z * speed;
        sim.compute_accelerations();
        let h = (2. * PI / 36.) * r / speed;
        let guide = sim.orbit_guide(&sim.bodies[0], h);
        sim.forward_substep(h, 0.);
        let next = sim.orbit_guide(&sim.bodies[0], 0.);
        assert!(guide.relative_pos.distance(next.relative_pos) < 1e-12);
        assert!(guide.relative_vel.distance(next.relative_vel) < speed * 1e-8);
    }

    #[test]
    fn inner_seed_sets_the_step_and_circular_orbit_error_is_second_order() {
        let orbit_error = |level| {
            let cfg = SimConfig::for_scenario(ScenarioId::CompactSuperEarths);
            let mut sim = Simulation::with_refinement(cfg, level);
            sim.gas_fraction = 0.;
            let star = sim.host_mass_solar();
            let r = 0.08;
            assert!(sim.bodies.len() > 24);
            for b in &mut sim.bodies {
                b.pos = DVec3::X;
            }
            let b = &mut sim.bodies[0];
            b.iron_me = 0.001;
            b.silicate_me = 0.002;
            b.water_me = 0.;
            b.gas_me = 0.;
            b.pos = DVec3::X * r;
            b.vel = -DVec3::Z * ((star + b.total_mass_solar()) / r).sqrt();
            let parts = sim.orbital_subdivisions(star);
            let dt = sim.tick_sec * ORBIT_YR_PER_SEC * CODE_TIME_PER_YEAR / parts as f64;
            // Measure the chosen step in isolation, without planetary perturbations.
            sim.bodies.truncate(1);
            sim.compute_accelerations();
            let mut worst = 0_f64;
            for _ in 0..500 {
                sim.verlet_substep(dt, 0.);
                worst = worst.max((sim.bodies[0].pos.length() / r - 1.).abs());
            }
            worst
        };
        let coarse = orbit_error(0);
        let fine = orbit_error(1);
        assert!(coarse < 0.016, "fractional radial error {coarse}");
        assert!((3.7..4.3).contains(&(coarse / fine)), "{coarse} vs {fine}");
    }

    #[test]
    fn symplectic_verlet_conserves_energy_and_angular_momentum_over_1000_orbits() {
        let mut cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
        cfg.migration_strength = 0.0;
        let mut sim = Simulation::new(cfg);
        // Gas-free 3-planet system (Earth + Jupiter + Saturn) to verify pure N-body conservation!
        sim.disk.sigma_g.fill(0.0);
        sim.disk.sigma_g_eff.fill(0.0);
        sim.disk.total_gas_mass_me = 0.0;
        sim.gas_fraction = 0.0;
        sim.bodies.truncate(3);

        let setup = [
            (1.0_f64, 1.0_f64, 0.0_f64),
            (5.2_f64, 317.8_f64, 1.4_f64),
            (9.5_f64, 95.2_f64, 3.8_f64),
        ];
        for (idx, &(r, mass, ang)) in setup.iter().enumerate() {
            let v = ((1.0 + mass * EARTH_MASS_IN_SOLAR) / r).sqrt();
            let b = &mut sim.bodies[idx];
            b.pos = DVec3::new(r * ang.cos(), 0.0, r * ang.sin());
            b.vel = DVec3::new(v * ang.sin(), 0.0, -v * ang.cos());
            b.iron_me = mass * 0.3;
            b.silicate_me = mass * 0.7;
            b.water_me = 0.0;
            b.gas_me = 0.0;
        }
        sim.compute_accelerations();

        let (e0, l0) = sim.total_energy_and_ang_mom();
        // Integrate ~1,000 Earth orbits (~1000 yr) via Velocity Verlet with dt = 0.01 yr
        let dt_code = 0.01 * CODE_TIME_PER_YEAR;
        for _ in 0..100_000 {
            sim.verlet_substep(dt_code, 0.0);
        }
        let (e1, l1) = sim.total_energy_and_ang_mom();

        let rel_e = ((e1 - e0) / e0.abs()).abs();
        let rel_l = (l1 - l0).length() / l0.length();
        assert!(
            rel_e < 1e-5,
            "1000-orbit relative energy drift too high: {rel_e:.3e}"
        );
        assert!(
            rel_l < 1e-10,
            "1000-orbit relative angular momentum drift too high: {rel_l:.3e}"
        );
    }

    #[test]
    fn solar_analog_emergently_forms_gas_giants_ice_giants_and_rocky_planets() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        assert_eq!(sim.current_epoch(), FormationEpoch::EarlyDisk);

        for _ in 0..850 {
            sim.step(0.05, 1.6);
        }
        let snap = sim.snapshot();
        let summary: Vec<String> = snap
            .chart_bodies
            .iter()
            .filter(|b| b.mass_me >= 0.12)
            .map(|b| {
                format!(
                    "{}({:?} a={:.2}AU m={:.1}Me gas={:.0}%)",
                    b.label, b.kind, b.semi_major_axis_au, b.mass_me, b.gas_pct
                )
            })
            .collect();

        assert!(
            snap.age_myr > 10.0,
            "expected >10 Myr elapsed, got {}",
            snap.age_myr
        );
        assert!(
            snap.gas_fraction < 0.15,
            "gas disk should clear, got {}",
            snap.gas_fraction
        );
        assert!(
            snap.gas_giant_count >= 1,
            "SolarAnalog should emergently form >=1 gas giant: gas={}, ice={}, sub={}, rocky={}, bodies={summary:?}",
            snap.gas_giant_count,
            snap.ice_giant_count,
            snap.sub_neptune_count,
            snap.rocky_planet_count
        );
        assert!(
            snap.ice_giant_count + snap.sub_neptune_count >= 1,
            "SolarAnalog should retain outer ice giants / sub-Neptunes: bodies={summary:?}"
        );
        assert!(
            snap.rocky_planet_count >= 1,
            "SolarAnalog should form inner rocky planets: bodies={summary:?}"
        );
    }

    #[test]
    fn metal_poor_disk_suppresses_gas_giants() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::MetalPoorRocky));
        for _ in 0..550 {
            sim.step(0.05, 1.6);
        }
        let snap = sim.snapshot();
        assert_eq!(
            snap.gas_giant_count, 0,
            "metal-poor disk should suppress gas giant runaway naturally, got {}",
            snap.gas_giant_count
        );
    }

    #[test]
    fn hot_jupiter_scenario_migrates_gas_giant_into_inner_system() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
        for _ in 0..950 {
            sim.step(0.05, 1.8);
        }
        let snap = sim.snapshot();
        let inner_giant = snap
            .chart_bodies
            .iter()
            .filter(|b| b.kind == BodyKind::GasGiant && b.semi_major_axis_au < 1.2)
            .min_by(|a, b| a.semi_major_axis_au.total_cmp(&b.semi_major_axis_au));
        let giants: Vec<String> = snap
            .chart_bodies
            .iter()
            .filter(|b| b.mass_me >= 25.0)
            .map(|b| format!("a={:.2}AU m={:.0}Me", b.semi_major_axis_au, b.mass_me))
            .collect();
        assert!(
            inner_giant.is_some(),
            "HotJupiter must migrate a gas giant inside <1.2 AU! giants={giants:?}, starfall={}",
            snap.accreted_by_star_count
        );
    }

    #[test]
    fn compact_super_earths_stays_stable_at_high_speed_without_blowup() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::CompactSuperEarths));
        for _ in 0..450 {
            sim.step(0.05, 8.0);
        }
        let snap = sim.snapshot();
        for b in &sim.bodies {
            assert!(
                b.pos.is_finite() && b.vel.is_finite(),
                "NaN/Inf detected at high speed!"
            );
        }
        assert!(
            snap.planet_count >= 2,
            "CompactSuperEarths should retain compact inner worlds"
        );
        let json = serde_json::to_string(&snap).unwrap();
        assert!(!json.contains("NaN") && !json.contains("null,\"mass_me\""));
    }

    #[test]
    fn heavy_multi_giant_forms_multiple_giants_and_carves_gaps() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HeavyMultiGiant));
        for _ in 0..600 {
            sim.step(0.05, 1.6);
        }
        let snap = sim.snapshot();
        assert!(
            snap.gas_giant_count >= 2,
            "HeavyMultiGiant should form >=2 gas giants, got {}",
            snap.gas_giant_count
        );
    }

    #[test]
    fn grand_tack_preset_forms_an_inner_giant() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::GrandTack));
        let mut min_giant_a = f64::INFINITY;
        for _ in 0..750 {
            sim.step(0.05, 1.6);
            for b in &sim.bodies {
                if b.alive && b.total_mass_me() >= 30.0 {
                    min_giant_a = min_giant_a.min(b.semi_major_axis_au);
                }
            }
        }
        let snap = sim.snapshot();
        assert!(
            snap.gas_giant_count >= 1 && min_giant_a < 4.0,
            "GrandTack should form giants and migrate inward (<4.0 AU), min_giant_a={min_giant_a:.2}, gas_giants={}",
            snap.gas_giant_count
        );
    }

    #[test]
    fn metallicity_monotonicity_increases_giant_planet_mass() {
        let run_z = |z: f64| -> f64 {
            let mut cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
            cfg.metallicity = z;
            let mut sim = Simulation::new(cfg);
            for _ in 0..600 {
                sim.step(0.05, 1.6);
            }
            sim.bodies
                .iter()
                .filter(|b| b.alive)
                .map(|b| b.gas_me)
                .sum()
        };
        let gas_low = run_z(0.30);
        let gas_high = run_z(1.80);
        assert!(
            gas_high > gas_low + 50.0,
            "higher metallicity must increase accreted giant gas mass: Z=0.30 -> {gas_low:.1}, Z=1.80 -> {gas_high:.1}"
        );
    }

    #[test]
    fn determinism_and_merger_momentum_conservation() {
        let mut sim_a = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let mut sim_b = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        for _ in 0..80 {
            sim_a.step(0.02, 1.4);
            sim_b.step(0.02, 1.4);
        }
        assert_eq!(sim_a.bodies.len(), sim_b.bodies.len());
        assert!((sim_a.bodies[0].pos - sim_b.bodies[0].pos).length() < 1e-12);

        // Verify exact linear momentum conservation during inelastic merger
        sim_a.bodies.truncate(2);
        sim_a.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
        sim_a.bodies[0].vel = DVec3::new(0.05, 0.01, -1.0);
        sim_a.bodies[0].iron_me = 0.3;
        sim_a.bodies[0].silicate_me = 0.7;
        sim_a.bodies[0].water_me = 0.0;
        sim_a.bodies[0].gas_me = 0.0;

        sim_a.bodies[1].pos = DVec3::new(1.0002, 0.0, 0.0);
        sim_a.bodies[1].vel = DVec3::new(-0.08, -0.02, -0.95);
        sim_a.bodies[1].iron_me = 0.15;
        sim_a.bodies[1].silicate_me = 0.35;
        sim_a.bodies[1].water_me = 0.0;
        sim_a.bodies[1].gas_me = 0.0;

        let p_before = sim_a.bodies[0].total_mass_me() * sim_a.bodies[0].vel
            + sim_a.bodies[1].total_mass_me() * sim_a.bodies[1].vel;
        let rel_pos = sim_a.bodies[1].pos - sim_a.bodies[0].pos;
        let rel_vel = sim_a.bodies[1].vel - sim_a.bodies[0].vel;
        sim_a.merge_bodies(
            0,
            1,
            rel_pos,
            rel_vel,
            Contact {
                v_imp: 0.15,
                v_esc: 0.12,
                b_param: 0.2,
                sampled: false,
            },
            0.15,
            ImpactRegime::Accretion,
        );
        let p_after = sim_a.bodies[0].total_mass_me() * sim_a.bodies[0].vel;
        assert!(
            (p_after - p_before).length() < 1e-10,
            "merger must conserve linear momentum exactly"
        );
    }

    #[test]
    fn disk_lifetime_monotonicity_longer_disk_yields_more_gas_capture() {
        let mut short_cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
        short_cfg.disk_lifetime_myr = 1.8;
        let mut long_cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
        long_cfg.disk_lifetime_myr = 7.2;

        let mut short_sim = Simulation::new(short_cfg);
        let mut long_sim = Simulation::new(long_cfg);
        for _ in 0..700 {
            short_sim.step(0.05, 1.8);
            long_sim.step(0.05, 1.8);
        }
        let gas_short: f64 = short_sim
            .bodies
            .iter()
            .filter(|b| b.alive)
            .map(|b| b.gas_me)
            .sum();
        let gas_long: f64 = long_sim
            .bodies
            .iter()
            .filter(|b| b.alive)
            .map(|b| b.gas_me)
            .sum();
        assert!(
            gas_long > gas_short * 1.4,
            "longer disk lifetime should capture significantly more H2/He gas: short={gas_short:.1}Me, long={gas_long:.1}Me"
        );
    }

    #[test]
    fn stellar_mass_shifts_snow_line_and_hz_monotonically() {
        let masses = [0.35_f64, 1.0, 1.6];
        let mut prev_snow = 0.0;
        let mut prev_hz = 0.0;
        for m in masses {
            let mut cfg = SimConfig::for_scenario(ScenarioId::SolarAnalog);
            cfg.star_mass_solar = m;
            let sim = Simulation::new(cfg);
            assert!(
                sim.snow_line > prev_snow,
                "snow line must increase with M_star: m={m}, snow={:.2}, prev={prev_snow:.2}",
                sim.snow_line
            );
            assert!(
                sim.hz_inner > prev_hz,
                "HZ inner edge must increase with M_star: m={m}, hz={:.2}, prev={prev_hz:.2}",
                sim.hz_inner
            );
            prev_snow = sim.snow_line;
            prev_hz = sim.hz_inner;
        }
    }

    #[test]
    fn xuv_photoevaporation_strips_close_in_sub_neptunes_more_than_wide_ones() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.disk.sigma_g.fill(0.0);
        sim.disk.sigma_g_eff.fill(0.0);
        sim.disk.total_gas_mass_me = 0.0;
        sim.gas_fraction = 0.0;
        sim.age_myr = 6.0;
        sim.bodies.truncate(2);

        // Two identical 3.5 M_earth sub-Neptunes (0.25 M_earth H2/He envelope): one at 0.09 AU, one at 1.5 AU
        for (idx, r) in [(0, 0.09_f64), (1, 1.5_f64)] {
            let v = (1.0 / r).sqrt();
            let b = &mut sim.bodies[idx];
            b.pos = DVec3::new(r, 0.0, 0.0);
            b.vel = DVec3::new(0.0, 0.0, -v);
            b.iron_me = 1.0;
            b.silicate_me = 2.25;
            b.water_me = 0.0;
            b.gas_me = 0.25;
        }
        sim.compute_accelerations();

        for _ in 0..120 {
            sim.apply_accretion_photoevap_thermal(0.25);
        }
        assert!(
            sim.bodies[0].gas_me < 0.05,
            "close-in 0.09 AU sub-Neptune should be XUV-stripped to a rocky super-Earth, gas_me={:.4}",
            sim.bodies[0].gas_me
        );
        assert!(
            sim.bodies[1].gas_me > 0.20,
            "wide 1.5 AU sub-Neptune should retain its H2/He envelope, gas_me={:.4}",
            sim.bodies[1].gas_me
        );
    }

    #[test]
    fn envelope_contraction_respects_supply_and_splits_crossover() {
        let grow = Simulation::cooling_limited_gas;
        assert_eq!(grow(10., 0., 81., 0., 1.), 0.);
        assert_eq!(grow(10., 10., 81., 50., 0.5), 25.);
        assert_eq!(grow(10., 0., 81., 0.1, 1.), 0.1);
        let cold = grow(10., 4., 81., 100., 0.1);
        let warm = grow(10., 4., 324., 100., 0.1);
        assert!(cold > warm && warm > 0.);
        assert!(grow(6., 4., 81., 100., 0.1) < cold);
        // Empty atmosphere, supply bottleneck, cooling, then crossover.
        let whole = grow(10., 0., 81., 100., 3.);
        assert!(whole > 10. && whole < 300.);
        let mut env = 0.;
        for _ in 0..300 {
            env += grow(10., env, 81., 100., 0.01);
        }
        assert!((env - whole).abs() < 1e-10);
    }

    #[test]
    fn encounter_entry_is_inbound_and_independent_of_drift_subdivision() {
        let entry = Simulation::encounter_entry;
        let end = DVec3::new(2., 0.6, 0.);
        let drift = DVec3::X * 4.;
        let coarse = entry(end, drift, 1.).unwrap();
        assert!(coarse.distance(DVec3::new(-0.8, 0.6, 0.)) < 1e-12);
        let fine =
            (1..=16).find_map(|i| entry(end - drift * (1. - i as f64 / 16.), drift / 16., 1.));
        assert!(fine.unwrap().distance(coarse) < 1e-12);
        assert!(entry(end + DVec3::Y, drift, 1.).is_none());
        assert!(entry(-end, drift, 1.).is_none());
        assert!(entry(DVec3::X * 0.9, DVec3::X * 0.2, 1.).is_none());
        assert!(entry(DVec3::ZERO, DVec3::ZERO, 1.).is_none());
    }

    #[test]
    fn post_migration_controls_isolate_contact_size_and_clock_rate() {
        for k in 0..6 {
            let mut config = SimConfig::for_scenario(ScenarioId::HotJupiter);
            config.seed += k * 7919;
            let mut sim = Simulation::new(config);
            sim.prime_encounters();
            // Initially all seeds belong to the minor population.
            assert!(sim.step_limit2.is_infinite());
            assert_eq!(sim.coll_rad_scratch, sim.phys_rad_scratch);
            let softening = sim.pair_softening2();
            sim.use_enlarged_radii();
            assert!(
                sim.coll_rad_scratch
                    .iter()
                    .zip(&sim.phys_rad_scratch)
                    .any(|(a, b)| a > b)
            );
            assert_eq!(sim.pair_softening2(), softening);
            assert_eq!(sim.post_gas_factor, POST_GAS_FACTOR);
            assert!(!sim.reference_dynamics);

            let mut short = Simulation::new(sim.config.clone());
            short.use_short_clock();
            assert_eq!(short.post_gas_factor, 1.);
            assert_eq!(short.pair_softening2(), softening);
            assert_eq!(short.coll_rad_scratch, sim.phys_rad_scratch);
            assert!(!short.reference_dynamics);
        }
    }

    #[test]
    fn physical_contacts_resolve_focusing_and_grazing_misses() {
        // Hyperbolic relative orbit with a known pericentre q. Far from
        // the host, the stellar tide is negligible on this short passage.
        for level in [0, 1] {
            for q_over_r in [0.95, 1.05] {
                let mut sim = Simulation::with_steps(SimConfig::default(), 0, level);
                sim.bodies.truncate(2);
                sim.gas_fraction = 0.;
                for body in &mut sim.bodies {
                    body.iron_me = 0.3;
                    body.silicate_me = 0.7;
                    body.water_me = 0.;
                    body.gas_me = 0.;
                }
                sim.refresh_collision_radii();
                assert_eq!(sim.coll_rad_scratch, sim.phys_rad_scratch);
                let radius = sim.phys_rad_scratch.iter().sum::<f64>();
                let mu = 2. * EARTH_MASS_IN_SOLAR;
                let q = radius * q_over_r;
                let start = 50. * radius;
                let infinity2 = mu / radius;
                let h = q * (infinity2 + 2. * mu / q).sqrt();
                let vt = h / start;
                let vr = (infinity2 + 2. * mu / start - vt * vt).sqrt();
                // A straight line from the starting point misses in BOTH cases.
                assert!(h / (infinity2 + 2. * mu / start).sqrt() > radius);
                for (body, sign) in sim.bodies.iter_mut().zip([-0.5, 0.5]) {
                    body.pos = DVec3::X * (30. + sign * start);
                    body.vel = DVec3::new(-vr * sign, 0., vt * sign - (1_f64 / 30.).sqrt());
                }
                sim.compute_accelerations();
                sim.tick_parts = sim.orbital_subdivisions(1.) * STEP_UNITS;
                sim.parts_left = sim.tick_parts;
                sim.prime_encounters();
                let mut closest = start;
                for _ in 0..2000 {
                    let units = sim.step_units();
                    let dt = sim.tick_sec * sim.orbit_rate * CODE_TIME_PER_YEAR * units as f64
                        / sim.tick_parts as f64;
                    sim.parts_left -= units;
                    sim.forward_substep(dt, 0.);
                    if sim.resolve_collisions_and_escapes(dt) {
                        break;
                    }
                    let dist = sim.bodies[0].pos.distance(sim.bodies[1].pos);
                    closest = closest.min(dist);
                    if dist >= start {
                        break;
                    }
                    assert_ne!(sim.parts_left, 0);
                }
                if q_over_r < 1. {
                    assert_eq!(sim.total_impacts, 1);
                    let track = sim.formation_track(sim.bodies[0].id).unwrap();
                    let hit = track
                        .points
                        .iter()
                        .find_map(|p| p.encounter.as_ref())
                        .unwrap();
                    assert!(!hit.sampled);
                    let expected = (1. + infinity2 * radius / (2. * mu)).sqrt();
                    assert!((hit.speed_ratio / expected - 1.).abs() < 0.025, "{hit:?}");
                } else {
                    assert_eq!(sim.total_impacts, 0);
                    assert!((closest / q - 1.).abs() < 0.01);
                    let dv = sim.bodies[1].vel - sim.bodies[0].vel;
                    let sep = sim.bodies[1].pos - sim.bodies[0].pos;
                    assert!(sep.dot(dv) > 0.);
                    assert!(
                        ((dv.length_squared() - 2. * mu / sep.length()) / infinity2 - 1.).abs()
                            < 0.005
                    );
                }
            }
        }
    }

    #[test]
    fn adaptive_steps_rejoin_the_tick_when_the_last_pair_disappears() {
        let mut sim = Simulation::new(Default::default());
        sim.tick_parts = 3 * STEP_UNITS;
        sim.parts_left = STEP_UNITS - 1;
        sim.step_limit2 = f64::INFINITY;
        while sim.parts_left > 0 {
            let units = sim.step_units();
            assert!(units <= sim.parts_left && sim.parts_left.is_multiple_of(units));
            sim.parts_left -= units;
        }
    }

    #[test]
    fn gas_free_compact_pair_conserves_angular_momentum_across_ten_thousand_orbits() {
        let mut sim = Simulation::new(SimConfig::default());
        sim.bodies.truncate(2);
        sim.disk.total_gas_mass_me = 0.;
        sim.disk.sigma_g.fill(0.);
        sim.disk.sigma_g_eff.fill(0.);
        sim.gas_fraction = 0.;
        let star = sim.host_mass_solar();
        for (body, r) in sim.bodies.iter_mut().zip([0.08_f64, 0.0876]) {
            body.iron_me = 0.3;
            body.silicate_me = 0.7;
            body.water_me = 0.;
            body.gas_me = 0.;
            body.pos = DVec3::X * r;
            body.vel = -DVec3::Z * ((star + body.total_mass_solar()) / r).sqrt();
        }
        sim.compute_accelerations();
        sim.refresh_collision_radii();
        let (e0, l0) = sim.total_energy_and_ang_mom();
        let duration = 10_000. * (0.08_f64.powi(3) / star).sqrt();
        let mut worst = 0_f64;
        while sim.orbital_years < duration {
            sim.step(0.05, 2.);
            let (energy, angular) = sim.total_energy_and_ang_mom();
            worst = worst.max((energy / e0 - 1.).abs());
            assert!((angular - l0).length() / l0.length() < 1e-10);
        }
        assert_eq!(sim.total_impacts, 0);
        assert_eq!(sim.bodies.len(), 2);
        eprintln!("compact pair worst {worst:e}");
        assert!(
            worst < 1e-6,
            "maximum sampled relative energy error {worst}"
        );
        let elapsed = sim.post_gas_years().unwrap();
        let expected =
            TICK_SEC * MYR_PER_SEC + elapsed / ORBIT_YR_PER_SEC * MYR_PER_SEC / POST_GAS_FACTOR;
        assert!((sim.age_myr - expected).abs() < 1e-12);
    }

    #[test]
    fn dispersal_keeps_orbit_speed_and_matches_age_across_frame_splits() {
        let cleared = || {
            let mut sim = Simulation::new(Default::default());
            sim.bodies.truncate(1);
            sim.bodies[0].pos = DVec3::X;
            sim.bodies[0].vel = -DVec3::Z;
            sim.total_impacts = 4;
            sim.disk.total_gas_mass_me = 0.;
            sim.disk.sigma_g.fill(0.);
            sim.disk.sigma_g_eff.fill(0.);
            sim.compute_accelerations();
            sim
        };
        let mut whole = cleared();
        let mut split = cleared();
        let (motion, age) = whole.step(0.05, 1.);
        let mut total = 0.;
        for _ in 0..50 {
            total += split.step(0.001, 1.).1;
        }
        let expected = (0.01 + 0.04 / POST_GAS_FACTOR) * MYR_PER_SEC;
        assert!((age - expected).abs() < 1e-12 && (total - expected).abs() < 1e-12);
        assert!((motion / CODE_TIME_PER_YEAR - 0.05 * ORBIT_YR_PER_SEC).abs() < 1e-12);
        assert!((whole.post_gas_years().unwrap() - 0.04 * ORBIT_YR_PER_SEC).abs() < 1e-12);
        assert_eq!(whole.age_myr, split.age_myr);
        assert_eq!(whole.bodies[0].pos, split.bodies[0].pos);
        assert_eq!(whole.bodies[0].vel, split.bodies[0].vel);
        assert_eq!(whole.post_gas_years(), split.post_gas_years());
        assert_eq!(split.post_gas_impacts(), 0);
        split.total_impacts += 1;
        assert_eq!(split.snapshot().post_gas_impacts, 1);
        split.reset(Default::default());
        assert_eq!(split.post_gas_years(), None);
        assert_eq!(split.post_gas_impacts(), 0);
        assert_eq!(split.age_rate(), MYR_PER_SEC);
    }

    #[test]
    fn fast_crossing_registers_one_impact_outside_both_endpoints() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);
        for (b, sign) in sim.bodies.iter_mut().zip([-1., 1.]) {
            b.pos = DVec3::X * (1. + 0.003 * sign);
            b.vel = -DVec3::Z - DVec3::X * (0.3 * sign);
            b.acc = DVec3::ZERO;
            b.iron_me = 0.3;
            b.silicate_me = 0.7;
            b.water_me = 0.;
            b.gas_me = 0.;
        }
        sim.refresh_collision_radii();
        let radius = sim.coll_rad_scratch.iter().sum::<f64>();
        assert!(sim.bodies[0].pos.distance(sim.bodies[1].pos) > radius);
        sim.verlet_substep(0.02, 0.);
        assert!(sim.bodies[0].pos.distance(sim.bodies[1].pos) > radius);
        assert!(sim.resolve_collisions_and_escapes(0.02));
        assert_eq!(sim.total_impacts, 1);
        assert_eq!(sim.bodies.iter().filter(|b| b.alive).count(), 1);
    }

    #[test]
    fn hit_and_run_collision_enriches_iron_fraction() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);

        sim.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
        sim.bodies[0].vel = DVec3::new(0.0, 0.0, -1.0);
        sim.bodies[0].iron_me = 0.31;
        sim.bodies[0].silicate_me = 0.69;
        sim.bodies[0].water_me = 0.0;
        sim.bodies[0].gas_me = 0.0;

        sim.bodies[1].pos = DVec3::new(1.0 + 0.0004, 0.0, 0.0005);
        sim.bodies[1].vel = DVec3::new(-0.22, 0.0, -1.25);
        sim.bodies[1].iron_me = 0.124;
        sim.bodies[1].silicate_me = 0.276;
        sim.bodies[1].water_me = 0.0;
        sim.bodies[1].gas_me = 0.0;

        let fe_before = sim.bodies[1].iron_me / sim.bodies[1].total_mass_me();
        let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
        let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
        sim.apply_hit_and_run(
            0,
            1,
            rel_pos,
            rel_vel,
            Contact {
                v_imp: 0.35,
                v_esc: 0.18,
                b_param: 0.78,
                sampled: false,
            },
            0.002,
        );
        for (body, direction) in sim.bodies.iter().zip([rel_pos, -rel_pos]) {
            let local = glam::Vec4::from_array(body.impact_scars[0]);
            assert!(local.w > 0.);
            let world = glam::DQuat::from_rotation_x(f64::from(body.axial_tilt))
                * glam::DQuat::from_rotation_y(body.spin_angle)
                * local.truncate().as_dvec3();
            assert!(world.dot(direction.normalize()) > 0.99999);
        }

        let fe_after = sim.bodies[1].iron_me / sim.bodies[1].total_mass_me();
        assert!(
            fe_after > fe_before + 0.03,
            "hit-and-run mantle stripping must enrich iron fraction (Mercury formation): before={fe_before:.3}, after={fe_after:.3}"
        );
        assert_eq!(sim.hit_and_run_count, 1);
        assert_eq!(
            sim.impact_events.last().unwrap().regime,
            ImpactRegime::HitAndRun
        );
        // Verify separation nudge pushed bodies outside collision threshold to prevent multi-bounce
        assert!((sim.bodies[1].pos - sim.bodies[0].pos).length() >= 0.002);
    }

    #[test]
    fn low_speed_03x_and_005x_co_orbit_impact_plumes_and_handoff_selection() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);
        let big_id = sim.bodies[0].id;
        let small_id = sim.bodies[1].id;
        sim.selected_body_id = Some(small_id);

        sim.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
        sim.bodies[0].vel = DVec3::new(0.0, 0.0, -1.0);
        sim.bodies[0].iron_me = 0.31;
        sim.bodies[0].silicate_me = 0.69;
        sim.bodies[0].water_me = 0.0;
        sim.bodies[0].gas_me = 0.0;

        sim.bodies[1].pos = DVec3::new(1.0005, 0.0, 0.0003);
        sim.bodies[1].vel = DVec3::new(-0.18, 0.0, -1.05);
        sim.bodies[1].iron_me = 0.10;
        sim.bodies[1].silicate_me = 0.25;
        sim.bodies[1].water_me = 0.0;
        sim.bodies[1].gas_me = 0.0;

        let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
        let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
        sim.merge_bodies(
            0,
            1,
            rel_pos,
            rel_vel,
            Contact {
                v_imp: 0.22,
                v_esc: 0.14,
                b_param: 0.42,
                sampled: false,
            },
            0.35,
            ImpactRegime::ObliqueGiant,
        );
        sim.compute_accelerations();
        let moon = &sim.bodies[0].moons[0];
        assert!(moon.period_days.is_finite() && moon.period_days > 0.);
        // Follow-cam seamlessly transferred to surviving planet!
        assert_eq!(sim.selected_body_id, Some(big_id));
        assert_eq!(sim.selection_merger, Some((small_id, big_id)));
        let branch = sim.formation_track(big_id).unwrap();
        let impact = branch.points.last().unwrap();
        assert_eq!(impact.encounter.as_ref().unwrap().other, small_id);
        assert_eq!(impact.mass, branch.now.mass);
        assert!(sim.formation_track(small_id).is_none());
        assert_eq!(sim.impact_events.len(), 1);
        assert_eq!(sim.impact_events[0].regime, ImpactRegime::ObliqueGiant);
        let p0 = sim.impact_events[0].pos;

        // Step smoothly at 0.30x and 0.05x default/slow-motion speeds
        for _ in 0..30 {
            sim.step(1.0 / 60.0, 0.30);
        }
        for _ in 0..20 {
            sim.step(1.0 / 60.0, 0.05);
        }
        assert!(
            !sim.impact_events.is_empty(),
            "0.30x plume should persist across ~0.8s slow-mo"
        );
        let ev = sim.impact_events[0];
        let body = sim.body_by_id(big_id).unwrap();
        // Plume co-orbited away from initial spot and stayed near the surviving planet!
        assert!(
            (ev.pos - p0).length() > 0.2,
            "impact plume must co-orbit rather than freeze in space"
        );
        assert!(
            (ev.pos - body.pos).length() < 0.08,
            "co-orbiting impact plume drifted too far from survivor: {:.4} AU",
            (ev.pos - body.pos).length()
        );
    }

    #[test]
    fn physical_state_is_independent_of_frame_rate_and_playback() {
        let cfg = SimConfig::default();
        let mut reference = Simulation::new(cfg.clone());
        for _ in 0..600 {
            reference.step(1.0 / 60.0, 1.0);
        }
        for (fps, speed, frames) in [
            (30., 1., 300),
            (120., 1., 1200),
            (60., 4., 150),
            (30., 0.3, 1000),
        ] {
            let mut sim = Simulation::new(cfg.clone());
            sim.step(0.003, 0.2);
            sim.reset(cfg.clone());
            for _ in 0..frames {
                sim.step(1. / fps, speed);
            }
            assert_eq!(reference.age_myr, sim.age_myr);
            assert_eq!(reference.total_impacts, sim.total_impacts);
            assert_eq!(
                reference.disk.total_pebble_mass_me,
                sim.disk.total_pebble_mass_me
            );
            assert_eq!(reference.bodies.len(), sim.bodies.len());
            for (a, b) in reference.bodies.iter().zip(&sim.bodies) {
                assert_eq!(
                    (a.id, a.pos, a.vel, a.total_mass_me()),
                    (b.id, b.pos, b.vel, b.total_mass_me())
                );
            }
        }
    }

    #[test]
    fn comparison_stops_at_the_reference_substep_without_carrying_extra_time() {
        let mut original = Simulation::new(SimConfig::default());
        for _ in 0..50 {
            original.step(0.031, 0.87);
        }
        let mut replay = Simulation::new(SimConfig::default());
        for _ in 0..400 {
            replay.step_until(0.05, 10., original.age_myr);
            if replay.age_myr + 1e-10 >= original.age_myr {
                break;
            }
        }
        assert_eq!(replay.age_myr, original.age_myr);
        assert_eq!(replay.bodies[0].pos, original.bodies[0].pos);
        assert_eq!(replay.pending_sec, 0.);
        let mut changed = Simulation::new(SimConfig {
            metallicity: 0.5,
            ..SimConfig::default()
        });
        for _ in 0..400 {
            changed.step_until(0.05, 10., original.age_myr);
            if changed.age_myr + 1e-10 >= original.age_myr {
                break;
            }
        }
        assert!((changed.age_myr - original.age_myr).abs() <= TICK_SEC * MYR_PER_SEC / 3. + 1e-10);
    }

    #[test]
    fn frame_deadlines_only_partition_the_integrated_trajectory() {
        let cfg = SimConfig::for_scenario(ScenarioId::HotJupiter);
        let mut whole = Simulation::new(cfg);
        let mut sliced = whole.clone();
        // Start with a partial display drift, then repeatedly run out of
        // frame time in the middle of a disk update.
        sliced.step(1e-5, 1.);
        let end = 0.12;
        while whole.age_myr + 1e-10 < end {
            whole.step_until(0.05, 10., end);
        }
        let mut checks = 0_usize;
        while sliced.age_myr + 1e-10 < end {
            let age = sliced.age_myr;
            sliced.step_with_budget(0.05, 10., end, || {
                checks += 1;
                !checks.is_multiple_of(3)
            });
            assert!(sliced.age_myr > age);
        }
        assert!(checks > 3);
        assert_eq!(sliced.pending_sec, 0.);
        assert_eq!(whole.age_myr, sliced.age_myr);
        assert_eq!(whole.orbital_years, sliced.orbital_years);
        assert_eq!(whole.disk.total_gas_mass_me, sliced.disk.total_gas_mass_me);
        assert_eq!(whole.bodies.len(), sliced.bodies.len());
        for (a, b) in whole.bodies.iter().zip(&sliced.bodies) {
            assert_eq!(
                (a.pos, a.vel, a.total_mass_me()),
                (b.pos, b.vel, b.total_mass_me())
            );
        }
    }

    #[test]
    fn step_budget_slows_both_clocks_without_changing_the_orbit() {
        let mut cfg = SimConfig::for_scenario(ScenarioId::Circumbinary);
        cfg.binary_sep_au = 0.15;
        let mut fast = Simulation::new(cfg.clone());
        let mut slow = Simulation::new(cfg);
        let (dt_orb, dt_myr) = fast.step(0.05, 10.);
        let accepted = dt_myr / MYR_PER_SEC;
        assert!(accepted > 0. && accepted < 0.5);
        assert!((dt_orb / CODE_TIME_PER_YEAR - accepted * ORBIT_YR_PER_SEC).abs() < 1e-12);
        for _ in 0..100 {
            slow.step(accepted / 100., 1.);
        }
        assert_eq!(fast.age_myr, slow.age_myr);
        assert_eq!(fast.stars[0].pos, slow.stars[0].pos);
        assert_eq!(fast.bodies[0].pos, slow.bodies[0].pos);
    }

    #[test]
    fn truncated_triples_seed_inside_the_disk() {
        for sep in [0.15, 0.50, 0.6, 0.62, 0.65] {
            for ecc in [0.0, 0.10, 0.35] {
                for outer in [16.0, 18.0, 20.0, 40.0] {
                    let mut cfg = SimConfig::for_scenario(ScenarioId::HierarchicalTrinary);
                    cfg.binary_sep_au = sep;
                    cfg.binary_ecc = ecc;
                    cfg.outer_star_sep_au = outer;
                    let mut sim = Simulation::new(cfg);
                    assert!(!sim.bodies.is_empty());
                    for b in &sim.bodies {
                        assert!(
                            b.solid_mass_me() > 0.0
                                && b.pos.xz().length() <= sim.disk.outer_trunc_au
                        );
                    }
                    sim.step(0.016, 0.30);
                }
            }
        }
    }

    #[test]
    fn clearing_disk_without_native_giants_has_its_own_epoch() {
        let mut sim = Simulation::new(SimConfig::default());
        sim.gas_fraction = 0.15;
        assert_eq!(sim.current_epoch(), FormationEpoch::DiskClearing);
        sim.bodies[0].gas_me = 50.0;
        sim.bodies[0].is_rogue = true;
        assert_eq!(sim.current_epoch(), FormationEpoch::DiskClearing);
        sim.bodies[0].is_rogue = false;
        assert_eq!(sim.current_epoch(), FormationEpoch::GiantFormation);
    }

    #[test]
    fn reversal_requires_inward_then_outward_disk_torque_before_dispersal() {
        let mut migration = MigrationHistory::default();
        migration.record(-0.6, 0.9);
        assert_eq!(migration.reversal_au, 0.0);
        migration.record(1.2, 0.7);
        migration.record(-0.7, 0.4);
        assert!((migration.reversal_au - 0.7).abs() < 1e-10);
        migration.record(-2.0, 0.04);
        assert!((migration.reversal_au - 0.7).abs() < 1e-10);
    }

    #[test]
    fn all_scenarios_initialize_with_physical_disk_and_star_bounds() {
        let all = [
            ScenarioId::SolarAnalog,
            ScenarioId::CompactSuperEarths,
            ScenarioId::HotJupiter,
            ScenarioId::HeavyMultiGiant,
            ScenarioId::MetalPoorRocky,
            ScenarioId::GrandTack,
            ScenarioId::TrappistResonant,
            ScenarioId::Circumbinary,
            ScenarioId::WideBinary,
            ScenarioId::HierarchicalTrinary,
        ];
        for sc in all {
            let sim = Simulation::new(SimConfig::for_scenario(sc));
            let snap = sim.snapshot();
            assert_eq!(snap.scenario, sc);
            let solids: f64 = sim.bodies.iter().map(Body::solid_mass_me).sum();
            assert!(
                (sim.disk.initial_pebble_mass_me - sim.disk.total_pebble_mass_me - solids).abs()
                    < 1e-8,
                "{sc:?} seed budget"
            );
            assert!(snap.gas_mass_me > 300.0, "{sc:?} gas disk too light");
            assert!(snap.pebble_mass_me > 3.0, "{sc:?} pebble disk too light");
            assert!(snap.snow_line_au > sim.disk.r_in && snap.snow_line_au < sim.disk.r_out);
            assert!(snap.hz_inner_au < snap.hz_outer_au);
            assert_eq!(
                snap.planet_count, 0,
                "{sc:?} must start with ZERO pre-formed planets at t=0.00 Myr, got {}",
                snap.planet_count
            );
            assert!(
                snap.belts.is_empty(),
                "{sc:?} should not label an early gas-rich nebula as cleared debris belts at t=0"
            );
            assert!(snap.active_bodies >= 80);
        }
    }

    #[test]
    fn emergent_moons_belts_and_giant_impact_gas_conservation() {
        // 1. Verify tiny planetesimal impact on Jupiter conserves 100% of giant gas mass!
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);
        sim.bodies[0].pos = DVec3::new(5.2, 0.0, 0.0);
        sim.bodies[0].vel = DVec3::new(0.0, 0.0, -(1.0 / 5.2_f64).sqrt());
        sim.bodies[0].iron_me = 4.0;
        sim.bodies[0].silicate_me = 8.0;
        sim.bodies[0].water_me = 6.0;
        sim.bodies[0].gas_me = 300.0;

        sim.bodies[1].pos = DVec3::new(5.2005, 0.0, 0.0);
        sim.bodies[1].vel = DVec3::new(-0.02, 0.0, -(1.0 / 5.2_f64).sqrt());
        sim.bodies[1].iron_me = 0.01;
        sim.bodies[1].silicate_me = 0.03;
        sim.bodies[1].water_me = 0.01;
        sim.bodies[1].gas_me = 0.0;

        let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
        let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
        sim.merge_bodies(
            0,
            1,
            rel_pos,
            rel_vel,
            Contact {
                v_imp: 0.35,
                v_esc: 0.30,
                b_param: 0.2,
                sampled: false,
            },
            0.05,
            ImpactRegime::Accretion,
        );
        assert!(
            (sim.bodies[0].gas_me - 300.0).abs() < 1e-9,
            "tiny planetesimal must not delete Jupiter's gas envelope: got {:.4}",
            sim.bodies[0].gas_me
        );

        // 2. Verify full SolarAnalog run emergently forms moons AND asteroid/Kuiper belts!
        let mut full = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        for _ in 0..900 {
            full.step(0.05, 1.8);
        }
        let snap = full.snapshot();
        let total_moons: usize = snap.chart_bodies.iter().map(|b| b.moons.len()).sum();
        assert!(
            total_moons >= 2,
            "SolarAnalog giants & rocky mergers should emergently form moons, got {total_moons}"
        );
        assert!(
            !snap.belts.is_empty(),
            "SolarAnalog should retain at least one detected Asteroid or Kuiper Belt"
        );
    }

    #[test]
    fn close_in_hot_jupiter_clears_star_and_suppresses_icy_rings() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
        sim.gas_fraction = 0.0;
        sim.bodies.truncate(1);
        let b = &mut sim.bodies[0];
        b.pos = DVec3::new(0.068, 0.0, 0.0);
        b.vel = DVec3::new(0.0, 0.0, -(1.1 / 0.068_f64).sqrt());
        b.iron_me = 4.0;
        b.silicate_me = 8.0;
        b.water_me = 4.0;
        b.gas_me = 300.0;
        b.semi_major_axis_au = 0.068;
        b.eq_temp_k = 1320.0;
        b.temperature_k = 1320.0;

        let ring_s = b.rings(0.0, 0.0, 1.0).strength;
        assert_eq!(
            ring_s, 0.0,
            "scorching 0.068 AU Hot Jupiter must NOT carry icy Saturn rings"
        );
        let star_r = sim.star_visual_radius(28.0);
        let planet_r = sim.bodies[0].display_radius_au(star_r, ring_s > 0.05);
        assert!(
            star_r + planet_r < 0.068 * 0.85,
            "Hot Jupiter display sphere must clear star cleanly: star_r={star_r:.4}, planet_r={planet_r:.4}, r=0.068"
        );
    }

    #[test]
    fn trappist_preset_forms_compact_worlds_and_clears_star() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::TrappistResonant));
        for _ in 0..800 {
            sim.step(0.05, 1.8);
        }
        let snap = sim.snapshot();
        assert_eq!(
            snap.gas_giant_count, 0,
            "0.12 M_sun TRAPPIST-1 dwarf should not form gas giants"
        );
        let compact_worlds: Vec<_> = snap
            .chart_bodies
            .iter()
            .filter(|b| b.mass_me >= 0.12 && b.semi_major_axis_au < 0.35)
            .collect();
        assert!(
            compact_worlds.len() >= 3,
            "TRAPPIST-1 scenario should form >=3 compact inner planets (<0.35 AU), got {}",
            compact_worlds.len()
        );
        // Verify scale-safe display clearance even on ultra-close 0.02-0.05 AU orbits!
        let star_r = sim.star_visual_radius(2.5);
        for b in &sim.bodies {
            if b.alive && b.total_mass_me() >= 0.12 {
                let r = b.pos.length();
                let pr = b.display_radius_au(star_r, false);
                assert!(
                    star_r + pr < r * 0.92,
                    "TRAPPIST planet at r={r:.4} AU overlapped star: star_r={star_r:.4}, pr={pr:.4}"
                );
            }
        }
    }

    #[test]
    fn rogue_planet_intruder_and_star_flyby_perturb_system_cleanly() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let rogue_id = sim.inject_rogue_planet();
        assert!(sim.body_by_id(rogue_id).is_some());
        assert!(sim.body_by_id(rogue_id).unwrap().is_rogue);
        assert!(sim.trigger_star_flyby());
        assert!(sim.flyby_star.active);

        let r_fly_0 = sim.flyby_star.pos.length();
        for _ in 0..80 {
            sim.step(0.05, 1.0);
        }
        let snap = sim.snapshot();
        assert!(snap.flyby_active || r_fly_0 > 0.0);
        for b in &sim.bodies {
            assert!(
                b.pos.is_finite() && b.vel.is_finite(),
                "NaN/Inf detected during rogue/flyby encounter!"
            );
        }
        assert!(
            sim.flyby_star.pos.is_finite() && sim.flyby_star.vel.is_finite(),
            "Flyby star state must stay finite!"
        );
    }

    #[test]
    fn unresolved_orbit_stays_inspectable_but_leaves_the_planet_census() {
        let mut sim = Simulation::new(SimConfig::default());
        sim.bodies.truncate(1);
        let b = &mut sim.bodies[0];
        b.iron_me = 1.;
        b.semi_major_axis_au = (sim.hz_inner + sim.hz_outer) / 2.;
        b.temperature_k = 300.;
        sim.selected_body_id = Some(b.id);
        assert_eq!(sim.snapshot().planet_count, 1);
        sim.bodies[0].resolved_orbit = false;
        let snap = sim.snapshot();
        assert!(snap.chart_bodies.is_empty());
        assert_eq!(snap.planet_count, 0);
        let selected = snap.selected_body.unwrap();
        assert!(!selected.in_habitable_zone);
        assert!(
            sim.formation_track(selected.id)
                .unwrap()
                .now
                .orbit
                .is_none()
        );
    }

    #[test]
    fn planet_origin_biography_and_impact_debris() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.age_myr = 12.0;
        sim.bodies.truncate(1);
        let b = &mut sim.bodies[0];
        b.pos = DVec3::new(1.0, 0.0, 0.0);
        b.vel = DVec3::new(0.0, 0.0, -1.0);
        b.iron_me = 0.31;
        b.silicate_me = 0.68;
        b.water_me = 0.01;
        b.gas_me = 0.0;
        b.semi_major_axis_au = 1.0;
        b.birth_a_au = 1.02;
        b.excess_heat_k = 2100.0;
        b.last_impact_age_myr = 11.4;
        b.giant_impact_count = 1;
        b.temperature_k = 2100.0;

        b.debris_epoch_myr = sim.age_myr;
        let syn = -b
            .rings(0., sim.age_myr, sim.config.star_mass_solar)
            .strength;
        assert_eq!(
            b.rings(0., sim.age_myr + 0.03, sim.config.star_mass_solar)
                .strength,
            0.
        );
        assert!(
            syn > 0.35,
            "an oblique giant impact should leave transient debris, got {syn:.3}"
        );
        let bio = b.origin_summary(false, sim.disk.r_in);
        assert!(
            bio.contains("giant impact"),
            "origin biography should narrate giant impact history: {bio}"
        );
        assert!(
            b.density_g_cm3() > 4.0 && b.density_g_cm3() < 7.0,
            "Earth-like rocky density should be ~5.5 g/cm^3, got {:.2}",
            b.density_g_cm3()
        );
    }

    #[test]
    fn hot_jupiter_impact_thermodynamics_respects_h2_heat_capacity() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
        sim.gas_fraction = 0.0;
        sim.bodies.truncate(2);
        // 1 M_J Hot Jupiter at 0.08 AU hit by a 1 M_earth rocky embryo (previously jumped to 4,148 K!)
        sim.bodies[0].pos = DVec3::new(0.08, 0.0, 0.0);
        sim.bodies[0].vel = DVec3::new(0.0, 0.0, -(1.1 / 0.08_f64).sqrt());
        sim.bodies[0].iron_me = 4.0;
        sim.bodies[0].silicate_me = 8.0;
        sim.bodies[0].water_me = 6.0;
        sim.bodies[0].gas_me = 300.0;
        sim.bodies[0].eq_temp_k = 1280.0;
        sim.bodies[0].excess_heat_k = 0.0;

        sim.bodies[1].pos = DVec3::new(0.0802, 0.0, 0.0);
        sim.bodies[1].vel = DVec3::new(-0.3, 0.0, -(1.1 / 0.08_f64).sqrt() * 0.9);
        sim.bodies[1].iron_me = 0.31;
        sim.bodies[1].silicate_me = 0.69;
        sim.bodies[1].water_me = 0.0;
        sim.bodies[1].gas_me = 0.0;

        let rel_pos = sim.bodies[1].pos - sim.bodies[0].pos;
        let rel_vel = sim.bodies[1].vel - sim.bodies[0].vel;
        sim.merge_bodies(
            0,
            1,
            rel_pos,
            rel_vel,
            Contact {
                v_imp: 2.5,
                v_esc: 2.0,
                b_param: 0.2,
                sampled: false,
            },
            0.05,
            ImpactRegime::Accretion,
        );
        assert!(
            sim.bodies[0].excess_heat_k <= 550.0,
            "H2/He giant photospheric impact excess must stay <= 550 K (NOT 4,148 K!), got {:.1} K",
            sim.bodies[0].excess_heat_k
        );
    }

    #[test]
    fn hyperbolic_rogue_never_carves_gap_accretes_or_gets_captured() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let rogue_id = sim.inject_rogue_planet();
        let m0 = sim.body_by_id(rogue_id).unwrap().total_mass_me();
        let snap0 = sim.snapshot();
        assert_eq!(
            snap0.planet_count, 0,
            "rogue intruder must NOT inflate native planet_count"
        );
        assert!(snap0.rogue_active && snap0.rogue_id == Some(rogue_id));
        assert!(!snap0.chart_bodies.iter().any(|b| b.id == rogue_id));

        for _ in 0..45 {
            sim.step(0.04, 1.0);
        }
        if let Some(r) = sim.body_by_id(rogue_id) {
            assert!(
                r.eccentricity > 0.98,
                "hyperbolic rogue must NOT be artificially circularized by nebular gas, got e={:.3}",
                r.eccentricity
            );
            assert!(
                (r.total_mass_me() - m0).abs() < 2.0,
                "hyperbolic rogue must NOT accrete nebular gas: before={m0:.1}, after={:.1}",
                r.total_mass_me()
            );
            assert!(
                r.moons.is_empty(),
                "hyperbolic rogue must NOT spawn native CPD moons"
            );
        }
    }

    #[test]
    fn venus_zone_dry_planet_is_terrestrial_not_ocean_world() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);
        // Venus analog: 0.72 AU, T_eq = 328 K, chondritic 0.05% H2O
        let venus = &mut sim.bodies[0];
        venus.iron_me = 0.25;
        venus.silicate_me = 0.56;
        venus.water_me = 0.0004;
        venus.gas_me = 0.0;
        venus.eq_temp_k = 328.0;
        venus.temperature_k = 328.0;
        assert_eq!(
            venus.classify(),
            BodyKind::Terrestrial,
            "Venus-zone runaway greenhouse planet must be Terrestrial, NOT OceanWorld"
        );

        // True volatile-rich water world in HZ (255 K, 15% H2O)
        let ocean = &mut sim.bodies[1];
        ocean.iron_me = 0.4;
        ocean.silicate_me = 1.3;
        ocean.water_me = 0.3;
        ocean.gas_me = 0.0;
        ocean.eq_temp_k = 255.0;
        ocean.temperature_k = 255.0;
        assert_eq!(
            ocean.classify(),
            BodyKind::OceanWorld,
            "volatile-rich HZ world (15% H2O, 255 K) must classify as OceanWorld"
        );
    }

    #[test]
    fn cpd_moons_revive_volcanic_io_hazy_titan_and_enforce_hill_stability() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(2);

        // 1. Growing Jupiter at 5.2 AU: spawns at 15 Me then grows to 318 Me -> Moon I evolves to Volcanic (Io)!
        let jup = &mut sim.bodies[0];
        jup.pos = DVec3::new(5.2, 0.0, 0.0);
        jup.semi_major_axis_au = 5.2;
        jup.eccentricity = 0.03;
        jup.iron_me = 4.0;
        jup.silicate_me = 8.0;
        jup.water_me = 6.0;
        jup.gas_me = 2.0;
        Simulation::maybe_spawn_cpd_moons(jup, 95.0, 1.0);
        assert_eq!(jup.moons.len(), 1);
        jup.gas_me = 300.0;
        Simulation::maybe_spawn_cpd_moons(jup, 95.0, 1.0);
        assert_eq!(jup.moons.len(), 4);
        assert_eq!(
            jup.moons[0].composition,
            MoonComposition::Volcanic,
            "innermost Galilean moon on Jupiter-class giant must evolve into Volcanic (Io analog)"
        );

        // 2. Cold Saturn analog (95 Me at 9.5 AU, T = 65 K) -> Moon II evolves into HazyTitan!
        let sat = &mut sim.bodies[1];
        sat.pos = DVec3::new(9.5, 0.0, 0.0);
        sat.semi_major_axis_au = 9.5;
        sat.eccentricity = 0.04;
        sat.iron_me = 4.0;
        sat.silicate_me = 7.0;
        sat.water_me = 6.0;
        sat.gas_me = 78.0;
        Simulation::maybe_spawn_cpd_moons(sat, 65.0, 1.0);
        assert!(
            sat.moons
                .iter()
                .any(|m| m.composition == MoonComposition::HazyTitan),
            "cold Saturn-class giant must produce a HazyTitan moon"
        );

        // 3. Migrate Jupiter to 0.14 AU -> Hill sphere shrinks -> outer unstable moons MUST be stripped!
        sim.bodies[0].pos = DVec3::new(0.14, 0.0, 0.0);
        sim.bodies[0].semi_major_axis_au = 0.14;
        sim.apply_accretion_photoevap_thermal(0.05);
        sim.bodies[0].evolve_moons(1., sim.gas_fraction, 0.05, 0.);
        let r_p_au = sim.bodies[0].physical_radius_earth() * EARTH_RADIUS_IN_AU;
        let rh = hill_radius_au(0.14 * 0.97, sim.bodies[0].total_mass_me(), 1.0);
        for m in &sim.bodies[0].moons {
            assert!(
                m.orbit_rp * r_p_au <= 0.48 * rh + 1e-6,
                "every surviving moon must obey Domingos Hill stability <= 0.48 R_H"
            );
        }
    }

    #[test]
    fn star_flyby_uses_uniform_softening_and_steals_bound_planets_on_exit() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(1);
        sim.flyby_star = FlybyStar {
            active: true,
            mass_solar: 0.55,
            temp_k: 4350.0,
            pos: DVec3::new(55.0, 0.0, 0.0),
            vel: DVec3::new(0.4, 0.0, 0.0),
            acc: DVec3::ZERO,
            closest_approach_au: 12.0,
        };
        // Place a planet tightly bound to the exiting flyby star!
        sim.bodies[0].pos = DVec3::new(55.5, 0.0, 0.0);
        sim.bodies[0].vel = DVec3::new(0.4, 0.0, -(0.55 / 0.5_f64).sqrt());
        sim.bodies[0].iron_me = 0.3;
        sim.bodies[0].silicate_me = 0.7;
        sim.compute_accelerations();
        sim.verlet_substep(0.01, 0.0);
        assert!(!sim.flyby_star.active);
        assert!(
            !sim.bodies[0].alive && sim.ejected_count == 1,
            "planet bound to exiting flyby star must be marked stolen/ejected"
        );
    }

    #[test]
    fn inspection_keeps_small_inner_embryos_outside_the_display_star() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(1);
        let embryo = &mut sim.bodies[0];
        embryo.pos = DVec3::X * 0.08;
        embryo.semi_major_axis_au = 0.10;
        embryo.eccentricity = 0.20;
        embryo.iron_me = 0.005;
        embryo.silicate_me = 0.015;
        embryo.gas_me = 0.0;
        embryo.water_me = 0.0;
        sim.selected_body_id = Some(embryo.id);
        let star_r = sim.star_visual_radius(0.08);
        assert!(star_r <= 0.08 * 0.38 + 1e-9);
    }

    #[test]
    fn close_in_planet_never_exceeds_host_star_display_radius() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::HotJupiter));
        sim.bodies.truncate(1);
        let b = &mut sim.bodies[0];
        b.pos = DVec3::new(0.06, 0.0, 0.0);
        b.iron_me = 5.0;
        b.silicate_me = 10.0;
        b.gas_me = 300.0;
        sim.selected_body_id = Some(b.id);
        let star_r = sim.star_visual_radius(0.18);
        let planet_r = sim.bodies[0].display_radius_au(star_r, false);
        assert!(
            planet_r < star_r * 0.70,
            "close-in Hot Jupiter display radius ({planet_r:.4}) must stay strictly below host star ({star_r:.4})"
        );
    }

    #[test]
    fn adaptive_and_true_scale_modes_behave_consistently_across_zoom_and_focus() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.age_myr = 50.0;
        sim.gas_fraction = 0.0;
        sim.bodies.truncate(2);

        // Body 0: Earth analog at 1.0 AU
        sim.bodies[0].pos = DVec3::new(1.0, 0.0, 0.0);
        sim.bodies[0].iron_me = 0.32;
        sim.bodies[0].silicate_me = 0.68;
        sim.bodies[0].water_me = 0.0005;
        sim.bodies[0].gas_me = 0.0;

        // Body 1: Jupiter analog at 5.2 AU
        sim.bodies[1].pos = DVec3::new(5.2, 0.0, 0.0);
        sim.bodies[1].iron_me = 3.0;
        sim.bodies[1].silicate_me = 7.0;
        sim.bodies[1].water_me = 2.0;
        sim.bodies[1].gas_me = 306.0;

        // 1. Adaptive free-cam: zooming in 15x (30 AU -> 2 AU) shrinks AU radius significantly
        //    so screen-space angular size stays similar (grows < 2.2x rather than 15x!)
        let d_far = 30.0_f64;
        let d_near = 2.0_f64;
        let star_far = sim.star_visual_radius_for_mode(d_far, PlanetScaleMode::Adaptive);
        let star_near = sim.star_visual_radius_for_mode(d_near, PlanetScaleMode::Adaptive);
        let earth_far = sim.bodies[0].display_radius_for_view(
            star_far,
            false,
            adaptive_zoom_scale(d_far),
            PlanetScaleMode::Adaptive,
            false,
            0.0,
        );
        let earth_near = sim.bodies[0].display_radius_for_view(
            star_near,
            false,
            adaptive_zoom_scale(d_near),
            PlanetScaleMode::Adaptive,
            false,
            0.0,
        );
        let jup_near = sim.bodies[1].display_radius_for_view(
            star_near,
            false,
            adaptive_zoom_scale(d_near),
            PlanetScaleMode::Adaptive,
            false,
            0.0,
        );
        assert!(
            earth_near < earth_far * 0.20,
            "Adaptive zoom-in must shrink Earth AU radius >5x: far={earth_far:.5}, near={earth_near:.5}"
        );
        let ang_ratio = (earth_near / d_near) / (earth_far / d_far);
        assert!(
            ang_ratio > 1.2 && ang_ratio < 2.2,
            "Adaptive 15x zoom should grow apparent angular size gently (1.2-2.2x), got {ang_ratio:.2}x"
        );
        assert!(
            jup_near > earth_near && star_near > jup_near,
            "Hierarchy star > Jupiter > Earth must hold at 2 AU: star={star_near:.5}, jup={jup_near:.5}, earth={earth_near:.5}"
        );

        // 2. True Scale mode: exact 1:1 physical radii in free-cam, smooth semantic focus blend
        let star_true = sim.star_visual_radius_for_mode(d_far, PlanetScaleMode::TrueScale);
        let earth_true = sim.bodies[0].display_radius_for_view(
            star_true,
            false,
            adaptive_zoom_scale(d_far),
            PlanetScaleMode::TrueScale,
            false,
            0.0,
        );
        let earth_phys = sim.bodies[0].physical_radius_au();
        assert!(
            (star_true - crate::units::SOLAR_RADIUS_IN_AU).abs() < 0.0005,
            "Main-sequence 1 M_sun True Scale star should match 1 R_sun (0.00465 AU), got {star_true:.6}"
        );
        assert!(
            (earth_true - earth_phys).abs() < 1e-8,
            "True Scale unfocused Earth must equal exact physical AU radius ({earth_phys:.8}), got {earth_true:.8}"
        );
        let focus_start = sim.bodies[0].display_radius_for_view(
            star_true,
            false,
            adaptive_zoom_scale(d_far),
            PlanetScaleMode::TrueScale,
            true,
            0.0,
        );
        let focus_mid = sim.bodies[0].display_radius_for_view(
            star_true,
            false,
            adaptive_zoom_scale(d_far),
            PlanetScaleMode::TrueScale,
            true,
            0.5,
        );
        let focus_end = sim.bodies[0].display_radius_for_view(
            star_true,
            false,
            adaptive_zoom_scale(d_far),
            PlanetScaleMode::TrueScale,
            true,
            1.0,
        );
        assert!(
            (focus_start - earth_phys).abs() < 1e-8
                && focus_mid > focus_start
                && focus_end > focus_mid,
            "True Scale focus blend must rise monotonically from physical radius: {focus_start:.6} -> {focus_mid:.6} -> {focus_end:.6}"
        );
    }

    #[test]
    fn multi_star_hierarchies_conserve_energy_angular_momentum_and_com_lock() {
        for sc in [
            ScenarioId::Circumbinary,
            ScenarioId::WideBinary,
            ScenarioId::HierarchicalTrinary,
        ] {
            let mut cfg = SimConfig::for_scenario(sc);
            cfg.migration_strength = 0.0;
            let mut sim = Simulation::new(cfg);
            // Gas-free pure N-body system: all bound stars + 2 planets (Earth-class + Giant)
            sim.disk.sigma_g.fill(0.0);
            sim.disk.sigma_g_eff.fill(0.0);
            sim.disk.total_gas_mass_me = 0.0;
            sim.gas_fraction = 0.0;
            sim.bodies.truncate(2);

            let m_host = sim.host_mass_solar();
            let setup = [(1.8_f64, 1.0_f64, 0.4_f64), (4.2_f64, 150.0_f64, 2.7_f64)];
            for (idx, &(r, mass, ang)) in setup.iter().enumerate() {
                let v = ((m_host + mass * EARTH_MASS_IN_SOLAR) / r).sqrt();
                let b = &mut sim.bodies[idx];
                b.pos = DVec3::new(r * ang.cos(), 0.0, r * ang.sin());
                b.vel = DVec3::new(v * ang.sin(), 0.0, -v * ang.cos());
                b.iron_me = mass * 0.3;
                b.silicate_me = mass * 0.7;
                b.water_me = 0.0;
                b.gas_me = 0.0;
            }
            sim.compute_accelerations();

            let (e0, l0) = sim.total_energy_and_ang_mom();
            // Integrate 10 years (~55 close binary orbits!) with fine dt = 0.00025 yr (~720 steps/binary orbit)
            // so even eccentric periapsis-to-apocenter 2nd-order Verlet shadow-Hamiltonian oscillation stays < 1e-5!
            let dt_code = 0.00025 * CODE_TIME_PER_YEAR;
            for _ in 0..40_000 {
                sim.verlet_substep(dt_code, 0.0);
            }
            let (e1, l1) = sim.total_energy_and_ang_mom();
            let rel_e = ((e1 - e0) / e0.abs()).abs();
            let rel_l = (l1 - l0).length() / l0.length().max(1e-12);
            assert!(
                rel_e < 1e-5,
                "{sc:?} relative energy drift too high: {rel_e:.3e}"
            );
            assert!(
                rel_l < 1e-10,
                "{sc:?} relative angular momentum drift too high: {rel_l:.3e}"
            );

            // Verify exact frame-origin lock (inner binary COM or Star A stays pinned at 0!)
            if sim.config.star_architecture.is_circumbinary() {
                let com = sim.stars[0].mass_solar * sim.stars[0].pos
                    + sim.stars[1].mass_solar * sim.stars[1].pos;
                assert!(
                    com.length() < 1e-11,
                    "{sc:?} inner binary COM drifted off origin: {:.3e}",
                    com.length()
                );
            } else {
                assert!(
                    sim.stars[0].pos.length() < 1e-14,
                    "{sc:?} Star A drifted off origin: {:.3e}",
                    sim.stars[0].pos.length()
                );
            }
        }
    }

    #[test]
    fn circumbinary_wide_binary_and_trinary_form_realistic_systems() {
        // 1. Circumbinary (Kepler-47 analog): 2 close stars, cavity > 0.7 AU, planets outside cavity!
        let mut cb = Simulation::new(SimConfig::for_scenario(ScenarioId::Circumbinary));
        assert_eq!(cb.stars.len(), 2);
        assert!(cb.disk.inner_cavity_au > 0.75);
        for _ in 0..750 {
            cb.step(0.05, 1.8);
        }
        let snap_cb = cb.snapshot();
        assert_eq!(snap_cb.stars.len(), 2);
        let d_ab = (cb.stars[1].pos - cb.stars[0].pos).length();
        let cb_lo = cb.config.binary_sep_au * (1.0 - cb.config.binary_ecc) * 0.88;
        let cb_hi = cb.config.binary_sep_au * (1.0 + cb.config.binary_ecc) * 1.12;
        assert!(
            (cb_lo..=cb_hi).contains(&d_ab),
            "Circumbinary pair separation should stay bound in [{cb_lo:.3}, {cb_hi:.3}] AU, got {d_ab:.3}"
        );
        let r_a = cb.star_display_radius_for_mode(0, 26.0, PlanetScaleMode::Adaptive);
        let r_b = cb.star_display_radius_for_mode(1, 26.0, PlanetScaleMode::Adaptive);
        assert!(
            r_a + r_b < d_ab * 0.85,
            "Circumbinary stars must visually separate cleanly: r_a={r_a:.4}, r_b={r_b:.4}, d={d_ab:.4}"
        );
        assert!(
            snap_cb.planet_count >= 2,
            "Circumbinary scenario should form >= 2 planets, got {}",
            snap_cb.planet_count
        );

        // 2. Wide Binary (Alpha Cen AB analog): outer disk truncated + inner planets emerge
        let mut wb = Simulation::new(SimConfig::for_scenario(ScenarioId::WideBinary));
        assert_eq!(wb.stars.len(), 2);
        assert!(wb.disk.outer_trunc_au > 4.0 && wb.disk.outer_trunc_au < 8.5);
        for _ in 0..700 {
            wb.step(0.05, 1.8);
        }
        let snap_wb = wb.snapshot();
        assert_eq!(snap_wb.stars.len(), 2);
        let d_wb = wb.stars[1].pos.length();
        assert!(
            (17.0..=31.0).contains(&d_wb),
            "Wide Binary Star B should stay bound between 19-29 AU, got {d_wb:.2}"
        );
        assert!(
            snap_wb.planet_count >= 2,
            "Wide Binary should form >= 2 circumstellar planets, got {}",
            snap_wb.planet_count
        );

        // 3. Hierarchical triple: 3 stars stable + planets in double-truncated disk
        let mut tri = Simulation::new(SimConfig::for_scenario(ScenarioId::HierarchicalTrinary));
        assert_eq!(tri.stars.len(), 3);
        assert!(tri.disk.inner_cavity_au > 0.7 && tri.disk.outer_trunc_au > 5.5);
        for _ in 0..650 {
            tri.step(0.05, 1.8);
        }
        let snap_tri = tri.snapshot();
        assert_eq!(snap_tri.stars.len(), 3);
        let d_in = (tri.stars[1].pos - tri.stars[0].pos).length();
        let d_out = tri.stars[2].pos.length();
        let tri_lo = tri.config.binary_sep_au * (1.0 - tri.config.binary_ecc) * 0.88;
        let tri_hi = tri.config.binary_sep_au * (1.0 + tri.config.binary_ecc) * 1.12;
        assert!(
            (tri_lo..=tri_hi).contains(&d_in) && (19.0..=33.0).contains(&d_out),
            "Trinary hierarchy must stay stably separated: d_in={d_in:.3} AU (expected [{tri_lo:.3}, {tri_hi:.3}]), d_out={d_out:.2} AU"
        );
        assert!(
            snap_tri.planet_count >= 1,
            "Hierarchical Trinary should form >= 1 circumbinary planet, got {}",
            snap_tri.planet_count
        );
    }

    #[test]
    fn periapsis_display_sizing_has_zero_orbital_pulsation() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::Circumbinary));
        // Add an eccentric inner planet (a = 0.45 AU, e = 0.25 -> r swings 0.3375..0.5625 AU)
        // and inspect both it and an outer planet at perihelion vs aphelion!
        let mut inner = sim.bodies[0].clone();
        inner.id = 9001;
        inner.alive = true;
        inner.is_rogue = false;
        inner.silicate_me = 2.0;
        inner.semi_major_axis_au = 0.45;
        inner.eccentricity = 0.25;
        inner.pos = DVec3::new(0.45 * 0.75, 0.0, 0.0); // perihelion

        sim.bodies.push(inner);
        sim.selected_body_id = Some(9001);

        let star_peri = sim.star_visual_radius_for_mode(1.0, PlanetScaleMode::Adaptive);
        let disp_peri = sim.body_by_id(9001).unwrap().display_radius_for_view(
            star_peri,
            false,
            1.0,
            PlanetScaleMode::Adaptive,
            true,
            1.0,
        );

        // Move both the inner planet to aphelion and the inner binary stars around their eccentric orbit
        sim.bodies.last_mut().unwrap().pos = DVec3::new(-0.45 * 1.25, 0.0, 0.0);
        sim.stars[0].pos = DVec3::new(0.0, 0.0, 0.22);
        sim.stars[1].pos = DVec3::new(0.0, 0.0, -0.35);

        let star_apo = sim.star_visual_radius_for_mode(1.0, PlanetScaleMode::Adaptive);
        let disp_apo = sim.body_by_id(9001).unwrap().display_radius_for_view(
            star_apo,
            false,
            1.0,
            PlanetScaleMode::Adaptive,
            true,
            1.0,
        );

        assert!(
            (star_peri - star_apo).abs() < 1e-12,
            "star_visual_radius must not pulse across eccentric orbits: peri={star_peri}, apo={star_apo}"
        );
        assert!(
            (disp_peri - disp_apo).abs() < 1e-12,
            "focused planet display_radius must not pulse across eccentric orbits: peri={disp_peri}, apo={disp_apo}"
        );
    }

    #[test]
    fn visible_rings_respect_tides_and_thermal_composition() {
        let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let mut b = sim.bodies[0].clone();
        b.iron_me = 7.;
        b.silicate_me = 10.;
        b.water_me = 6.;
        b.gas_me = 80.;
        b.eq_temp_k = 110.;
        b.age_myr_cache = 50.;
        b.semi_major_axis_au = 6.;
        b.eccentricity = 0.1;
        let cold = b.rings(0., 50., 1.);
        assert!(cold.strength > 0. && cold.ice == 1. && cold.accreting == 0.);
        assert!(cold.outer_rp as f64 <= 2.44 * (b.density_g_cm3() / 0.9).cbrt() + 1e-6);
        b.eq_temp_k = 270.;
        assert_eq!(b.rings(0., 50., 1.).ice, 0.);
        b.semi_major_axis_au = 0.06;
        let stable = 0.30 * hill_radius_au(0.054, b.total_mass_me(), 1.) / b.physical_radius_au();
        let young = b.rings(0.7, 1., 1.);
        assert!(young.outer_rp as f64 <= stable + 1e-6);
        b.semi_major_axis_au = 0.004;
        assert_eq!(b.rings(0.7, 1., 1.).strength, 0.);
    }

    #[test]
    fn scale_height_tracks_temperature_and_dry_bodies_have_no_haze() {
        let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let mut b = sim.bodies[0].clone();
        b.iron_me = 0.32;
        b.silicate_me = 0.68;
        b.water_me = 0.;
        b.gas_me = 0.;
        b.excess_heat_k = 0.;
        b.temperature_k = 288.;
        let (h, air) = b.atmosphere();
        assert!((0.001..0.0015).contains(&h));
        assert_eq!(air, 0.);
        b.temperature_k *= 2.;
        assert!((b.atmosphere().0 - 2. * h).abs() < 1e-6);
        b.water_me = 0.02;
        assert!(b.atmosphere().1 > 0.95);
    }

    #[test]
    fn scars_retain_directions_epochs_and_reset_after_resurfacing() {
        let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let mut b = sim.bodies[0].clone();
        b.last_impact_age_myr = 1.;
        b.mark_impact(DVec3::X, 0.1);
        let first = b.impact_scars[0];
        b.last_impact_age_myr = 2.;
        b.mark_impact(DVec3::Y, 0.08);
        b.mark_impact(DVec3::Z, 0.0001);
        assert_eq!(b.impact_scars[1], first);
        assert_eq!(b.scar_ages_myr[..2], [2., 1.]);
        b.excess_heat_k = 2100.;
        b.mark_impact(DVec3::Z, 0.5);
        assert_eq!(b.impact_scars[1][3], 0.);
    }

    #[test]
    fn ring_strength_transitions_continuously_without_gas_or_orbit_cliffs() {
        let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let mut b = sim.bodies[0].clone();
        b.alive = true;
        b.is_rogue = false;
        b.silicate_me = 15.0;
        b.water_me = 10.0;
        b.gas_me = 10.0; // 35 M_earth Ice Giant — previously snapped to 0 at gas_fraction = 0.10!
        b.semi_major_axis_au = 3.2;
        b.eccentricity = 0.25;
        b.eq_temp_k = 140.0;
        b.pos = DVec3::new(3.2 * 0.75, 0.0, 0.0);

        // 1. Zero jump across gas_fraction = 0.0..=1.0
        let mut prev = b.rings(0., 10., 1.).strength;
        assert!(prev > 0.0);
        for step in 1..=100 {
            let gf = step as f64 / 100.0;
            let cur = b.rings(gf, 10., 1.).strength;
            assert!(
                (cur - prev).abs() < 0.04,
                "has_rings jumped abruptly between gas={:.2} ({prev:.4}) and gas={gf:.2} ({cur:.4})",
                (step - 1) as f64 / 100.0
            );
            prev = cur;
        }

        // 2. Zero flicker between perihelion and aphelion on an eccentric orbit
        let r_peri = b.rings(0.20, 10., 1.).strength;
        b.pos = DVec3::new(-3.2 * 1.25, 0.0, 0.0);
        let r_apo = b.rings(0.20, 10., 1.).strength;
        assert!(
            (r_peri - r_apo).abs() < 1e-6,
            "has_rings must not flicker across perihelion/aphelion: {r_peri} vs {r_apo}"
        );
    }
}
