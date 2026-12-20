//! Scientifically grounded planetary-system formation scenarios.
//!
//! Every scenario runs the EXACT SAME emergent astrophysics equations — differing ONLY in
//! physical initial disk/stellar conditions (stellar mass, disk mass, metallicity, disk lifetime,
//! migration efficiency, turbulent viscosity, and deterministic seed).

use serde::{Deserialize, Serialize};

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    Serialize,
    Deserialize,
    bitcode::Encode,
    bitcode::Decode,
)]
#[serde(rename_all = "kebab-case")]
pub enum StarArchitecture {
    /// Single central host star.
    #[default]
    Single,
    /// Tight inner binary pair orbiting their shared COM inside a circumbinary (P-type) disk (Kepler-16 / Kepler-47).
    CloseBinary,
    /// Primary star hosting a circumstellar (S-type) disk with a wide bound companion truncating the outer disk (Alpha Cen AB).
    WideBinary,
    /// Hierarchical triple: tight inner binary pair + circumbinary disk + wide outer third star truncating the outer disk.
    Trinary,
}

impl StarArchitecture {
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "single" => Some(Self::Single),
            "close-binary" | "circumbinary" | "p-type" => Some(Self::CloseBinary),
            "wide-binary" | "s-type" => Some(Self::WideBinary),
            "trinary" | "triple" | "hierarchical-trinary" => Some(Self::Trinary),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::CloseBinary => "close-binary",
            Self::WideBinary => "wide-binary",
            Self::Trinary => "trinary",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Single => "Single Star",
            Self::CloseBinary => "Close Binary (P-type)",
            Self::WideBinary => "Wide Binary (S-type)",
            Self::Trinary => "Hierarchical Trinary",
        }
    }

    pub fn is_circumbinary(&self) -> bool {
        matches!(self, Self::CloseBinary | Self::Trinary)
    }

    pub fn has_outer_companion(&self) -> bool {
        matches!(self, Self::WideBinary | Self::Trinary)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, bitcode::Encode, bitcode::Decode,
)]
#[serde(rename_all = "kebab-case")]
pub enum ScenarioId {
    /// A reproducible single-star draw from the population experiment.
    Discovery,
    /// 1.0 M_sun Solar System analog: snow-line gas giants, timescale-limited outer ice giants, rocky inner worlds.
    SolarAnalog,
    /// 0.35 M_sun M-dwarf compact super-Earth / sub-Neptune chain with XUV photoevaporation.
    CompactSuperEarths,
    /// 1.10 M_sun heavy metal-rich nebula: rapid giant formation + Type II inward migration to ~0.06 AU.
    HotJupiter,
    /// 1.35 M_sun massive metal-rich nebula: multiple giants carving multi-ring ALMA gaps + scattering chaos.
    HeavyMultiGiant,
    /// 0.92 M_sun metal-poor short-lived disk: low pebble flux suppresses runaway gas capture naturally.
    MetalPoorRocky,
    /// 1.00 M_sun disk for exploring migration and potential torque reversals.
    GrandTack,
    /// 0.12 M_sun dwarf with compact orbits inspired by TRAPPIST-1.
    TrappistResonant,
    /// Tight G+M binary pair (0.96 + 0.46 M_sun at 0.36 AU) with an Artymowicz-Lubow circumbinary (P-type) disk.
    Circumbinary,
    /// Alpha Centauri AB-like wide binary (1.05 + 0.78 M_sun at 24 AU) tidally truncating an S-type circumstellar disk.
    WideBinary,
    /// Hierarchical triple: tight inner pair (0.95 + 0.42 M_sun) + circumbinary disk + wide 0.62 M_sun Star C at 26 AU.
    HierarchicalTrinary,
}

impl ScenarioId {
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "discovery" => Some(Self::Discovery),
            "solar-analog" => Some(Self::SolarAnalog),
            "compact-super-earths" => Some(Self::CompactSuperEarths),
            "hot-jupiter" => Some(Self::HotJupiter),
            "heavy-multi-giant" => Some(Self::HeavyMultiGiant),
            "metal-poor-rocky" => Some(Self::MetalPoorRocky),
            "grand-tack" => Some(Self::GrandTack),
            "trappist-resonant" => Some(Self::TrappistResonant),
            "circumbinary" => Some(Self::Circumbinary),
            "wide-binary" => Some(Self::WideBinary),
            "hierarchical-trinary" => Some(Self::HierarchicalTrinary),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Discovery => "discovery",
            Self::SolarAnalog => "solar-analog",
            Self::CompactSuperEarths => "compact-super-earths",
            Self::HotJupiter => "hot-jupiter",
            Self::HeavyMultiGiant => "heavy-multi-giant",
            Self::MetalPoorRocky => "metal-poor-rocky",
            Self::GrandTack => "grand-tack",
            Self::TrappistResonant => "trappist-resonant",
            Self::Circumbinary => "circumbinary",
            Self::WideBinary => "wide-binary",
            Self::HierarchicalTrinary => "hierarchical-trinary",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Discovery => "Discovery",
            Self::SolarAnalog => "Solar System Analog",
            Self::CompactSuperEarths => "Compact Super-Earths (M-Dwarf)",
            Self::HotJupiter => "Hot Jupiter Migration",
            Self::HeavyMultiGiant => "Heavy Metal-Rich Disk",
            Self::MetalPoorRocky => "Metal-Poor Terrestrial Disk",
            Self::GrandTack => "Grand Tack Experiment",
            Self::TrappistResonant => "TRAPPIST-1 Inspired",
            Self::Circumbinary => "Circumbinary Pair (Kepler-47)",
            Self::WideBinary => "Wide Binary (Alpha Cen AB)",
            Self::HierarchicalTrinary => "Hierarchical Triple",
        }
    }
}

/// Controlled formation experiments. Standard preserves the reference census.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    bitcode::Encode,
    bitcode::Decode,
)]
#[serde(rename_all = "kebab-case")]
pub enum FormationModel {
    #[default]
    Standard,
    Annulus,
    Rocky,
    Icy,
    Ring,
    IcyRing,
    Concentrated,
    Linear,
    Free,
    Reduced,
    Coupled,
    Structured,
    Gradient,
    Trapped,
    Balanced,
    Evolution,
    Receding,
    Inertia,
    FaintRings,
    Partial,
    Moderate,
    ModerateDrift,
    Kanagawa,
}

impl FormationModel {
    pub(crate) fn ring_contrast(self) -> Option<f64> {
        match self {
            Self::Structured | Self::Balanced => Some(2.),
            Self::FaintRings | Self::Partial => Some(0.5),
            Self::Moderate | Self::ModerateDrift | Self::Kanagawa => Some(1.),
            _ => None,
        }
    }

    pub(crate) fn planet_inertia(self) -> bool {
        matches!(
            self,
            Self::Inertia | Self::Partial | Self::Moderate | Self::ModerateDrift | Self::Kanagawa
        )
    }

    pub(crate) fn kanagawa_migration(self) -> bool {
        matches!(self, Self::Kanagawa)
    }
}

fn default_sigma_slope() -> f64 {
    1.0
}

/// Numerical rules for a seeded run, independent of the formation experiment.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, bitcode::Encode, bitcode::Decode,
)]
pub enum PhysicsVersion {
    #[serde(rename = "1")]
    V1,
    #[serde(rename = "2")]
    V2,
}

impl PhysicsVersion {
    pub const CURRENT: Self = Self::V2;

    fn legacy() -> Self {
        Self::V1
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, bitcode::Encode, bitcode::Decode)]
pub struct SimConfig {
    /// Unversioned saved configurations use the original browser rules.
    #[serde(default = "PhysicsVersion::legacy")]
    pub physics_version: PhysicsVersion,
    #[serde(default)]
    pub profile: FormationModel,
    /// Resolve shorter periapse passages after gas dispersal.
    #[serde(default)]
    pub fine_orbits: bool,
    pub scenario: ScenarioId,
    /// Stellar hierarchy topology (Single, CloseBinary P-type, WideBinary S-type, or Hierarchical Trinary).
    #[serde(default)]
    pub star_architecture: StarArchitecture,
    /// Primary protostar (Star A) mass in Solar masses (0.10 - 2.00 M_sun).
    pub star_mass_solar: f64,
    /// Secondary protostar (Star B) mass in Solar masses (0.0 for Single; 0.10 - 1.50 M_sun for Binary/Trinary).
    #[serde(default)]
    pub companion_mass_solar: f64,
    /// Binary semi-major axis in AU (0.15 - 0.65 AU for CloseBinary/Trinary inner pair; 10 - 36 AU for WideBinary).
    #[serde(default)]
    pub binary_sep_au: f64,
    /// Binary orbital eccentricity (0.0 - 0.40).
    #[serde(default)]
    pub binary_ecc: f64,
    /// Outer third star (Star C) mass in Solar masses for Trinary (0.10 - 1.20 M_sun).
    #[serde(default)]
    pub outer_star_mass_solar: f64,
    /// Outer third star (Star C) semi-major axis in AU for Trinary (16 - 40 AU).
    #[serde(default)]
    pub outer_star_sep_au: f64,
    /// Protoplanetary disk mass relative to MMSN (scaled by M_host^1.2; 0.3 - 3.0x).
    pub disk_mass_mmsn: f64,
    /// Linear heavy-element abundance Z / Z_sun (0.25 - 3.0x).
    pub metallicity: f64,
    /// Gas-disk viscous & photoevaporation lifetime in Myr (1.5 - 10.0 Myr).
    pub disk_lifetime_myr: f64,
    /// Multiplier on Paardekooper / Kanagawa disk migration torques (0.0 - 2.5x).
    pub migration_strength: f64,
    /// Shakura-Sunyaev viscous turbulence alpha (~2e-4 to 1.2e-3).
    pub alpha_visc: f64,
    /// Power-law surface-density slope p in Sigma_g ~ (r / r_c)^(-p) exp(-r / r_c) (0.5 - 1.5; default 1.0).
    #[serde(default = "default_sigma_slope")]
    pub sigma_slope: f64,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl SimConfig {
    pub fn for_scenario(scenario: ScenarioId) -> Self {
        match scenario {
            ScenarioId::Discovery => crate::population::discovery_draw(60_000_000),
            ScenarioId::SolarAnalog => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Single,
                star_mass_solar: 1.0,
                companion_mass_solar: 0.0,
                binary_sep_au: 0.0,
                binary_ecc: 0.0,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 1.25,
                metallicity: 1.15,
                disk_lifetime_myr: 4.8,
                migration_strength: 0.55,
                alpha_visc: 4.0e-4,
                sigma_slope: 1.0,
                seed: 2026_0101,
            },
            ScenarioId::CompactSuperEarths => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Single,
                star_mass_solar: 0.35,
                companion_mass_solar: 0.0,
                binary_sep_au: 0.0,
                binary_ecc: 0.0,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 1.10,
                metallicity: 1.40,
                disk_lifetime_myr: 5.5,
                migration_strength: 1.15,
                alpha_visc: 3.5e-4,
                sigma_slope: 1.0,
                seed: 2026_0202,
            },
            ScenarioId::HotJupiter => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Single,
                star_mass_solar: 1.10,
                companion_mass_solar: 0.0,
                binary_sep_au: 0.0,
                binary_ecc: 0.0,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 1.85,
                metallicity: 1.75,
                disk_lifetime_myr: 6.8,
                migration_strength: 2.20,
                alpha_visc: 1.25e-3,
                sigma_slope: 1.0,
                seed: 2026_0303,
            },
            ScenarioId::HeavyMultiGiant => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Single,
                star_mass_solar: 1.35,
                companion_mass_solar: 0.0,
                binary_sep_au: 0.0,
                binary_ecc: 0.0,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 2.25,
                metallicity: 1.95,
                disk_lifetime_myr: 5.8,
                migration_strength: 0.65,
                alpha_visc: 4.5e-4,
                sigma_slope: 1.0,
                seed: 2026_0404,
            },
            ScenarioId::MetalPoorRocky => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Single,
                star_mass_solar: 0.92,
                companion_mass_solar: 0.0,
                binary_sep_au: 0.0,
                binary_ecc: 0.0,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 0.60,
                metallicity: 0.32,
                disk_lifetime_myr: 2.6,
                migration_strength: 0.50,
                alpha_visc: 3.5e-4,
                sigma_slope: 1.0,
                seed: 2026_0505,
            },
            ScenarioId::GrandTack => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Single,
                star_mass_solar: 1.0,
                companion_mass_solar: 0.0,
                binary_sep_au: 0.0,
                binary_ecc: 0.0,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 1.60,
                metallicity: 1.45,
                disk_lifetime_myr: 4.8,
                migration_strength: 0.72,
                alpha_visc: 3.2e-4,
                sigma_slope: 1.0,
                seed: 2026_0606,
            },
            ScenarioId::TrappistResonant => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Single,
                star_mass_solar: 0.12,
                companion_mass_solar: 0.0,
                binary_sep_au: 0.0,
                binary_ecc: 0.0,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 1.05,
                metallicity: 1.05,
                disk_lifetime_myr: 4.6,
                migration_strength: 0.72,
                alpha_visc: 2.6e-4,
                sigma_slope: 1.0,
                seed: 2026_0708,
            },
            ScenarioId::Circumbinary => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::CloseBinary,
                star_mass_solar: 0.96,
                companion_mass_solar: 0.46,
                binary_sep_au: 0.46,
                binary_ecc: 0.10,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 1.18,
                metallicity: 1.20,
                disk_lifetime_myr: 5.0,
                migration_strength: 0.72,
                alpha_visc: 4.0e-4,
                sigma_slope: 1.0,
                seed: 2026_0808,
            },
            ScenarioId::WideBinary => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::WideBinary,
                star_mass_solar: 1.05,
                companion_mass_solar: 0.78,
                binary_sep_au: 24.0,
                binary_ecc: 0.20,
                outer_star_mass_solar: 0.0,
                outer_star_sep_au: 0.0,
                disk_mass_mmsn: 1.35,
                metallicity: 1.25,
                disk_lifetime_myr: 4.6,
                migration_strength: 0.55,
                alpha_visc: 4.0e-4,
                sigma_slope: 1.0,
                seed: 2026_0909,
            },
            ScenarioId::HierarchicalTrinary => Self {
                scenario,
                physics_version: PhysicsVersion::CURRENT,
                profile: FormationModel::Standard,
                fine_orbits: false,
                star_architecture: StarArchitecture::Trinary,
                star_mass_solar: 0.95,
                companion_mass_solar: 0.42,
                binary_sep_au: 0.42,
                binary_ecc: 0.10,
                outer_star_mass_solar: 0.62,
                outer_star_sep_au: 26.0,
                disk_mass_mmsn: 1.58,
                metallicity: 1.32,
                disk_lifetime_myr: 4.8,
                migration_strength: 0.65,
                alpha_visc: 4.0e-4,
                sigma_slope: 1.0,
                seed: 2026_1010,
            },
        }
    }

    /// Combined gravitational mass of the disk-hosting central star(s) (M_A for Single/WideBinary, M_A + M_B for P-type).
    pub fn host_mass_solar(&self) -> f64 {
        match self.star_architecture {
            StarArchitecture::Single | StarArchitecture::WideBinary => {
                self.star_mass_solar.clamp(0.10, 2.0)
            }
            StarArchitecture::CloseBinary | StarArchitecture::Trinary => {
                self.star_mass_solar.clamp(0.10, 2.0) + self.companion_mass_solar.clamp(0.10, 1.5)
            }
        }
    }

    /// Total bound stellar mass across all stars in the hierarchy.
    pub fn total_star_mass_solar(&self) -> f64 {
        let m_a = self.star_mass_solar.clamp(0.10, 2.0);
        match self.star_architecture {
            StarArchitecture::Single => m_a,
            StarArchitecture::CloseBinary | StarArchitecture::WideBinary => {
                m_a + self.companion_mass_solar.clamp(0.10, 1.5)
            }
            StarArchitecture::Trinary => {
                m_a + self.companion_mass_solar.clamp(0.10, 1.5)
                    + self.outer_star_mass_solar.clamp(0.10, 1.2)
            }
        }
    }

    /// Ensure multi-star parameters stay in a physically stable hierarchical regime when switching architectures.
    pub fn sanitize_multi_star(&mut self) {
        if !self.star_mass_solar.is_finite() {
            self.star_mass_solar = 1.0;
        }
        self.star_mass_solar = self.star_mass_solar.clamp(0.10, 2.0);
        if !self.companion_mass_solar.is_finite() {
            self.companion_mass_solar = 0.0;
        }
        if !self.binary_sep_au.is_finite() {
            self.binary_sep_au = 0.0;
        }
        if !self.binary_ecc.is_finite() {
            self.binary_ecc = 0.0;
        }
        if !self.outer_star_mass_solar.is_finite() {
            self.outer_star_mass_solar = 0.0;
        }
        if !self.outer_star_sep_au.is_finite() {
            self.outer_star_sep_au = 0.0;
        }
        match self.star_architecture {
            StarArchitecture::Single => {
                self.companion_mass_solar = 0.0;
                self.binary_sep_au = 0.0;
                self.binary_ecc = 0.0;
                self.outer_star_mass_solar = 0.0;
                self.outer_star_sep_au = 0.0;
            }
            StarArchitecture::CloseBinary => {
                if self.companion_mass_solar < 0.10 {
                    self.companion_mass_solar = (self.star_mass_solar * 0.48).clamp(0.16, 1.20);
                }
                self.companion_mass_solar = self.companion_mass_solar.clamp(0.10, 1.50);
                if !(0.15..=0.65).contains(&self.binary_sep_au) {
                    self.binary_sep_au = 0.46;
                }
                self.binary_ecc = self.binary_ecc.clamp(0.0, 0.38);
                self.outer_star_mass_solar = 0.0;
                self.outer_star_sep_au = 0.0;
            }
            StarArchitecture::WideBinary => {
                if self.companion_mass_solar < 0.10 {
                    self.companion_mass_solar = (self.star_mass_solar * 0.72).clamp(0.20, 1.30);
                }
                self.companion_mass_solar = self.companion_mass_solar.clamp(0.10, 1.50);
                if !(10.0..=36.0).contains(&self.binary_sep_au) {
                    self.binary_sep_au = 24.0;
                }
                self.binary_ecc = self.binary_ecc.clamp(0.0, 0.40);
                self.outer_star_mass_solar = 0.0;
                self.outer_star_sep_au = 0.0;
            }
            StarArchitecture::Trinary => {
                if self.companion_mass_solar < 0.10 {
                    self.companion_mass_solar = (self.star_mass_solar * 0.44).clamp(0.16, 1.20);
                }
                self.companion_mass_solar = self.companion_mass_solar.clamp(0.10, 1.50);
                if !(0.15..=0.65).contains(&self.binary_sep_au) {
                    self.binary_sep_au = 0.42;
                }
                self.binary_ecc = self.binary_ecc.clamp(0.0, 0.35);
                if self.outer_star_mass_solar < 0.10 {
                    self.outer_star_mass_solar = 0.62;
                }
                self.outer_star_mass_solar = self.outer_star_mass_solar.clamp(0.10, 1.20);
                // Conservative separation heuristic, not a stability test.
                let min_outer = (self.binary_sep_au * 28.0).max(16.0);
                if self.outer_star_sep_au < min_outer || self.outer_star_sep_au > 40.0 {
                    self.outer_star_sep_au = 26.0_f64.max(min_outer);
                }
                self.outer_star_sep_au = self.outer_star_sep_au.clamp(min_outer, 40.0);
            }
        }
    }
}

impl Default for SimConfig {
    fn default() -> Self {
        Self::for_scenario(ScenarioId::SolarAnalog)
    }
}
