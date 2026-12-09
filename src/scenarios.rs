//! Scientifically grounded planetary-system formation scenarios.
//!
//! Every scenario runs the EXACT SAME emergent astrophysics equations — differing ONLY in
//! physical initial disk/stellar conditions (stellar mass, disk mass, metallicity, disk lifetime,
//! migration efficiency, turbulent viscosity, and deterministic seed).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScenarioId {
    /// 1.0 M_sun Solar System analog: snow-line gas giants, timescale-limited outer ice giants, rocky inner worlds.
    SolarAnalog,
    /// 0.35 M_sun M-dwarf compact super-Earth / sub-Neptune chain with XUV photoevaporation radius valley.
    CompactSuperEarths,
    /// 1.10 M_sun heavy metal-rich nebula: rapid giant formation + Type II inward migration to ~0.06 AU.
    HotJupiter,
    /// 1.35 M_sun massive metal-rich nebula: multiple giants carving multi-ring ALMA gaps + scattering chaos.
    HeavyMultiGiant,
    /// 0.92 M_sun metal-poor short-lived disk: low pebble flux suppresses runaway gas capture naturally.
    MetalPoorRocky,
    /// 1.00 M_sun resonant Jupiter-Saturn disk: inward migration followed by emergent shared-gap outward tack.
    GrandTack,
    /// 0.12 M_sun ultra-cool M8V dwarf (TRAPPIST-1 analog): tight resonant chain of temperate Earth-sized worlds.
    TrappistResonant,
}

impl ScenarioId {
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "solar-analog" => Some(Self::SolarAnalog),
            "compact-super-earths" => Some(Self::CompactSuperEarths),
            "hot-jupiter" => Some(Self::HotJupiter),
            "heavy-multi-giant" => Some(Self::HeavyMultiGiant),
            "metal-poor-rocky" => Some(Self::MetalPoorRocky),
            "grand-tack" => Some(Self::GrandTack),
            "trappist-resonant" => Some(Self::TrappistResonant),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SolarAnalog => "solar-analog",
            Self::CompactSuperEarths => "compact-super-earths",
            Self::HotJupiter => "hot-jupiter",
            Self::HeavyMultiGiant => "heavy-multi-giant",
            Self::MetalPoorRocky => "metal-poor-rocky",
            Self::GrandTack => "grand-tack",
            Self::TrappistResonant => "trappist-resonant",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::SolarAnalog => "Solar System Analog",
            Self::CompactSuperEarths => "Compact Super-Earths (M-Dwarf)",
            Self::HotJupiter => "Hot Jupiter Migration",
            Self::HeavyMultiGiant => "Heavy Metal-Rich Disk",
            Self::MetalPoorRocky => "Metal-Poor Terrestrial Disk",
            Self::GrandTack => "Grand Tack Resonance",
            Self::TrappistResonant => "TRAPPIST-1 Resonant Chain",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimConfig {
    pub scenario: ScenarioId,
    /// Central protostar mass in Solar masses (0.10 - 2.00 M_sun).
    pub star_mass_solar: f64,
    /// Protoplanetary disk mass relative to MMSN (scaled by M_star^1.2; 0.3 - 3.0x).
    pub disk_mass_mmsn: f64,
    /// Linear heavy-element abundance Z / Z_sun (0.25 - 3.0x).
    pub metallicity: f64,
    /// Gas-disk viscous & photoevaporation lifetime in Myr (1.5 - 10.0 Myr).
    pub disk_lifetime_myr: f64,
    /// Multiplier on Paardekooper / Kanagawa disk migration torques (0.0 - 2.5x).
    pub migration_strength: f64,
    /// Shakura-Sunyaev viscous turbulence alpha (~2e-4 to 1.2e-3).
    pub alpha_visc: f64,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl SimConfig {
    pub fn for_scenario(scenario: ScenarioId) -> Self {
        match scenario {
            ScenarioId::SolarAnalog => Self {
                scenario,
                star_mass_solar: 1.0,
                disk_mass_mmsn: 1.25,
                metallicity: 1.15,
                disk_lifetime_myr: 4.8,
                migration_strength: 0.55,
                alpha_visc: 4.0e-4,
                seed: 2026_0101,
            },
            ScenarioId::CompactSuperEarths => Self {
                scenario,
                star_mass_solar: 0.35,
                disk_mass_mmsn: 1.10,
                metallicity: 1.40,
                disk_lifetime_myr: 5.5,
                migration_strength: 1.15,
                alpha_visc: 3.5e-4,
                seed: 2026_0202,
            },
            ScenarioId::HotJupiter => Self {
                scenario,
                star_mass_solar: 1.10,
                disk_mass_mmsn: 1.85,
                metallicity: 1.75,
                disk_lifetime_myr: 6.8,
                migration_strength: 2.20,
                alpha_visc: 1.25e-3,
                seed: 2026_0303,
            },
            ScenarioId::HeavyMultiGiant => Self {
                scenario,
                star_mass_solar: 1.35,
                disk_mass_mmsn: 2.25,
                metallicity: 1.95,
                disk_lifetime_myr: 5.8,
                migration_strength: 0.65,
                alpha_visc: 4.5e-4,
                seed: 2026_0404,
            },
            ScenarioId::MetalPoorRocky => Self {
                scenario,
                star_mass_solar: 0.92,
                disk_mass_mmsn: 0.60,
                metallicity: 0.32,
                disk_lifetime_myr: 2.6,
                migration_strength: 0.50,
                alpha_visc: 3.5e-4,
                seed: 2026_0505,
            },
            ScenarioId::GrandTack => Self {
                scenario,
                star_mass_solar: 1.0,
                disk_mass_mmsn: 1.60,
                metallicity: 1.45,
                disk_lifetime_myr: 4.8,
                migration_strength: 0.72,
                alpha_visc: 3.2e-4,
                seed: 2026_0606,
            },
            ScenarioId::TrappistResonant => Self {
                scenario,
                star_mass_solar: 0.12,
                disk_mass_mmsn: 1.05,
                metallicity: 1.05,
                disk_lifetime_myr: 4.6,
                migration_strength: 0.72,
                alpha_visc: 2.6e-4,
                seed: 2026_0707,
            },
        }
    }
}

impl Default for SimConfig {
    fn default() -> Self {
        Self::for_scenario(ScenarioId::SolarAnalog)
    }
}
