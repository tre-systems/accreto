//! Scientifically grounded planetary-system formation scenarios and tunable parameters.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScenarioId {
    /// 1.0 M_sun Solar System analog: dry inner rocky planets, snow-line Jupiter & Saturn, outer ice giants.
    SolarAnalog,
    /// 0.35 M_sun M-dwarf compact super-Earth resonant chain (TRAPPIST-1 / Kepler style).
    CompactSuperEarths,
    /// 1.1 M_sun heavy disk where an early giant core undergoes rapid Type II inward migration.
    HotJupiter,
    /// 1.35 M_sun metal-rich massive nebula forming multiple giants and carving dramatic ALMA rings.
    HeavyMultiGiant,
    /// 0.92 M_sun metal-poor disk where gas disperses before runaway gas capture can occur.
    MetalPoorRocky,
    /// 1.0 M_sun resonant Jupiter-Saturn Grand Tack architecture sculpting the asteroid belt.
    GrandTack,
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
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimConfig {
    pub scenario: ScenarioId,
    /// Central protostar mass in Solar masses (0.20 - 2.00 M_sun).
    pub star_mass_solar: f64,
    /// Protoplanetary disk mass relative to Minimum Mass Solar Nebula (0.3 - 3.0x MMSN).
    pub disk_mass_mmsn: f64,
    /// Heavy-element metallicity Z / Z_sun (0.25 - 3.0x), directly scaling dust/pebble density.
    pub metallicity: f64,
    /// Photoevaporation & viscous gas-disk dispersal timescale in Myr (1.5 - 10.0 Myr).
    pub disk_lifetime_myr: f64,
    /// Multiplier on Type I & Type II disk migration torques (0.0 - 2.5x).
    pub migration_strength: f64,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl SimConfig {
    pub fn for_scenario(scenario: ScenarioId) -> Self {
        match scenario {
            ScenarioId::SolarAnalog => Self {
                scenario,
                star_mass_solar: 1.0,
                disk_mass_mmsn: 1.15,
                metallicity: 1.05,
                disk_lifetime_myr: 4.5,
                migration_strength: 0.75,
                seed: 2026_0101,
            },
            ScenarioId::CompactSuperEarths => Self {
                scenario,
                star_mass_solar: 0.35,
                disk_mass_mmsn: 0.95,
                metallicity: 1.25,
                disk_lifetime_myr: 5.5,
                migration_strength: 1.15,
                seed: 2026_0202,
            },
            ScenarioId::HotJupiter => Self {
                scenario,
                star_mass_solar: 1.10,
                disk_mass_mmsn: 1.85,
                metallicity: 1.65,
                disk_lifetime_myr: 6.2,
                migration_strength: 2.10,
                seed: 2026_0303,
            },
            ScenarioId::HeavyMultiGiant => Self {
                scenario,
                star_mass_solar: 1.35,
                disk_mass_mmsn: 2.30,
                metallicity: 1.95,
                disk_lifetime_myr: 5.8,
                migration_strength: 0.95,
                seed: 2026_0404,
            },
            ScenarioId::MetalPoorRocky => Self {
                scenario,
                star_mass_solar: 0.92,
                disk_mass_mmsn: 0.65,
                metallicity: 0.35,
                disk_lifetime_myr: 2.8,
                migration_strength: 0.60,
                seed: 2026_0505,
            },
            ScenarioId::GrandTack => Self {
                scenario,
                star_mass_solar: 1.0,
                disk_mass_mmsn: 1.35,
                metallicity: 1.25,
                disk_lifetime_myr: 4.8,
                migration_strength: 1.25,
                seed: 2026_0606,
            },
        }
    }
}

impl Default for SimConfig {
    fn default() -> Self {
        Self::for_scenario(ScenarioId::SolarAnalog)
    }
}
