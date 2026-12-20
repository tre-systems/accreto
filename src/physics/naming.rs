//! Deterministic, cohesive per-system planet naming collections.
//!
//! Each simulation seed selects one thematic naming collection (mythological pantheons,
//! astronomy pioneers, classical starlore, minerals, winds, or mythic voyages) so every
//! planet in a system feels like part of a unified family. Within a collection, names are
//! split into an inner/terrestrial register and an outer/giant register matched to each
//! body's immutable `birth_beyond_snow` origin, and resolved in immutable `body.id` order
//! so planets keep their names even when orbits cross during migration.

use super::Body;
use std::collections::HashMap;

pub(crate) struct Collection {
    pub name: &'static str,
    pub inner: [&'static str; 12],
    pub outer: [&'static str; 12],
}

/// Sixteen cohesive 24-name collections (384 curated names total).
/// Deliberately excludes our eight Solar System planet names so the Solar System
/// reference overlay (`V`) never creates ambiguity.
pub(crate) const COLLECTIONS: &[Collection] = &[
    Collection {
        name: "Hellenic",
        inner: [
            "Helios", "Phaethon", "Theia", "Thalassa", "Hestia", "Eos", "Iris", "Calypso",
            "Astraea", "Electra", "Cybele", "Halcyon",
        ],
        outer: [
            "Hyperion", "Atlas", "Rhea", "Tethys", "Phoebe", "Boreas", "Zephyr", "Nyx", "Iapetus",
            "Oceanus", "Chronos", "Aether",
        ],
    },
    Collection {
        name: "Norse",
        inner: [
            "Muspel", "Baldr", "Freya", "Sif", "Idunn", "Sol", "Bragi", "Midgard", "Alfheim",
            "Vanaheim", "Eir", "Forseti",
        ],
        outer: [
            "Asgard", "Jotun", "Skadi", "Bifrost", "Valhalla", "Heimdall", "Fenrir", "Surtr",
            "Njord", "Mimir", "Niflheim", "Ymir",
        ],
    },
    Collection {
        name: "Mesopotamian",
        inner: [
            "Shamash", "Ishtar", "Inanna", "Utu", "Nabu", "Dumuzi", "Damkina", "Nusku", "Adad",
            "Gula", "Nisaba", "Urash",
        ],
        outer: [
            "Marduk", "Tiamat", "Enki", "Enlil", "Apsu", "Nergal", "Ninurta", "Anshar", "Kishar",
            "Lahmu", "Eresh", "Anu",
        ],
    },
    Collection {
        name: "Celtic",
        inner: [
            "Brigid", "Lugh", "Avalon", "Danu", "Rhiannon", "Epona", "Niamh", "Oisin", "Taliesin",
            "Belenus", "Tintagel", "Nimue",
        ],
        outer: [
            "Taranis",
            "Arawn",
            "Gwydion",
            "Morrigan",
            "Manannan",
            "Nuada",
            "Lyonesse",
            "Camlann",
            "Corbenic",
            "Merlin",
            "Cailleach",
            "Annwn",
        ],
    },
    Collection {
        name: "Egyptian",
        inner: [
            "Aten", "Khepri", "Hathor", "Isis", "Bastet", "Sekhmet", "Shu", "Tefnut", "Geb",
            "Maat", "Seshat", "Neith",
        ],
        outer: [
            "Osiris", "Horus", "Anubis", "Thoth", "Khonsu", "Amun", "Ptah", "Sobek", "Nut",
            "Nephthys", "Mut", "Serqet",
        ],
    },
    Collection {
        name: "Astronomers",
        inner: [
            "Galileo", "Kepler", "Hypatia", "Halley", "Leavitt", "Payne", "Rubin", "Sagan",
            "Tycho", "Encke", "Bode", "Olbers",
        ],
        outer: [
            "Brahe",
            "Herschel",
            "Cassini",
            "Huygens",
            "Messier",
            "Hubble",
            "Laplace",
            "Lagrange",
            "Ulugh",
            "Titius",
            "Copernicus",
            "Keeler",
        ],
    },
    Collection {
        name: "Polynesian",
        inner: [
            "Pele", "Maui", "Hina", "Lono", "Tane", "Laka", "Wakea", "Kane", "Rongo", "Marama",
            "Hiaka", "Papa",
        ],
        outer: [
            "Tangaroa", "Kanaloa", "Rangi", "Tawhiri", "Haumea", "Makemake", "Namaka", "Whiro",
            "Milu", "Atea", "Poliahu", "Atua",
        ],
    },
    Collection {
        name: "Japanese",
        inner: [
            "Amaterasu",
            "Inari",
            "Kaguya",
            "Uzume",
            "Konohana",
            "Kagu",
            "Sakahoko",
            "Ame",
            "Saruta",
            "Ebisu",
            "Hoori",
            "Toyotama",
        ],
        outer: [
            "Tsukuyomi",
            "Susanoo",
            "Raijin",
            "Fujin",
            "Izanagi",
            "Izanami",
            "Ryujin",
            "Benten",
            "Hachiman",
            "Watatsumi",
            "Suijin",
            "Bishamon",
        ],
    },
    Collection {
        name: "Vedic",
        inner: [
            "Surya", "Agni", "Ushas", "Savitr", "Mitra", "Prithvi", "Aditi", "Tara", "Rohini",
            "Chitra", "Swati", "Pushan",
        ],
        outer: [
            "Indra",
            "Varuna",
            "Chandra",
            "Vayu",
            "Soma",
            "Rudra",
            "Dyaus",
            "Yama",
            "Kubera",
            "Saraswati",
            "Revati",
            "Ashvin",
        ],
    },
    Collection {
        name: "Tempest",
        inner: [
            "Ariel", "Miranda", "Portia", "Rosalind", "Bianca", "Juliet", "Viola", "Imogen",
            "Cressida", "Perdita", "Cordelia", "Ophelia",
        ],
        outer: [
            "Prospero",
            "Oberon",
            "Titania",
            "Caliban",
            "Puck",
            "Sycorax",
            "Setebos",
            "Stephano",
            "Trinculo",
            "Desdemona",
            "Mab",
            "Ferdinand",
        ],
    },
    Collection {
        name: "Starlore",
        inner: [
            "Vega", "Altair", "Suhail", "Saiph", "Nunki", "Alcor", "Mizar", "Mintaka", "Sadal",
            "Tarazed", "Gienah", "Rastaban",
        ],
        outer: [
            "Aldebaran",
            "Rigel",
            "Deneb",
            "Fomalhaut",
            "Mirfak",
            "Alnilam",
            "Bellatrix",
            "Algol",
            "Kochab",
            "Eltanin",
            "Achernar",
            "Zuben",
        ],
    },
    Collection {
        name: "Andean",
        inner: [
            "Inti", "Quilla", "Chasca", "Citlali", "Metztli", "Quetzal", "Tonatiuh", "Ixchel",
            "Kinich", "Ehecatl", "Tunupa", "Xolotl",
        ],
        outer: [
            "Viracocha",
            "Illapa",
            "Tlaloc",
            "Chaac",
            "Itzamna",
            "Huracan",
            "Kukulkan",
            "Supay",
            "Votan",
            "Bacab",
            "Pariacaca",
            "Copacati",
        ],
    },
    Collection {
        name: "Slavic",
        inner: [
            "Lada", "Jarilo", "Zorya", "Vesna", "Kupala", "Dazhbog", "Hors", "Devana", "Mokosh",
            "Alkonost", "Sirin", "Gamayun",
        ],
        outer: [
            "Perun", "Veles", "Svarog", "Stribog", "Morana", "Triglav", "Svetovid", "Simargl",
            "Radegast", "Belobog", "Rod", "Beregin",
        ],
    },
    Collection {
        name: "Minerals",
        inner: [
            "Pyrite", "Garnet", "Citrine", "Amber", "Topaz", "Ruby", "Spinel", "Jasper", "Quartz",
            "Agate", "Peridot", "Olivine",
        ],
        outer: [
            "Obsidian",
            "Beryl",
            "Onyx",
            "Opal",
            "Zircon",
            "Corundum",
            "Jadeite",
            "Malachite",
            "Azurite",
            "Cobalt",
            "Iridium",
            "Osmium",
        ],
    },
    Collection {
        name: "Winds",
        inner: [
            "Sirocco", "Khamsin", "Shamal", "Zonda", "Solano", "Levante", "Alize", "Foehn",
            "Cierzo", "Ostro", "Euros", "Chinook",
        ],
        outer: [
            "Mistral",
            "Bora",
            "Meltemi",
            "Ponente",
            "Gregale",
            "Libeccio",
            "Pampero",
            "Marin",
            "Etesian",
            "Notos",
            "Harmattan",
            "Tramontana",
        ],
    },
    Collection {
        name: "Mythic Isles",
        inner: [
            "Delos", "Arcadia", "Elysium", "Ogygia", "Scheria", "Aeaea", "Ophir", "Cibola",
            "Quivira", "Punt", "Hesperia", "Utopia",
        ],
        outer: [
            "Thule",
            "Hyperborea",
            "Atlantis",
            "Lemuria",
            "Laputa",
            "Lilliput",
            "Taprobane",
            "Antillia",
            "Hybrasil",
            "Vinland",
            "Avalonia",
            "Bimini",
        ],
    },
];

#[inline]
const fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Pick one cohesive naming collection deterministically from the system seed.
/// Anchored so the default Solar Analog seed (`20260101`) lands on `Hellenic`.
pub(crate) fn collection_for_seed(seed: u64) -> &'static Collection {
    const DEFAULT_ANCHOR: u64 = splitmix64(2026_0101);
    let idx = (splitmix64(seed).wrapping_sub(DEFAULT_ANCHOR) as usize) % COLLECTIONS.len();
    &COLLECTIONS[idx]
}

fn shuffled_12(seed: u64) -> [usize; 12] {
    let mut order = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    let mut state = seed;
    for i in (1..12).rev() {
        state = splitmix64(state);
        let j = (state as usize) % (i + 1);
        order.swap(i, j);
    }
    order
}

/// Assign deterministic, unique, collection-coherent planet names for all counted planets.
///
/// Planets are assigned in immutable `body.id` order so crossing orbits during migration
/// never causes planets to swap names. Inner worlds (`!birth_beyond_snow`) draw preferentially
/// from the collection's inner register and outer worlds (`birth_beyond_snow`) from the outer
/// register, spilling across registers only if more than 12 planets exist in one zone.
pub(crate) fn assign_planet_names(
    seed: u64,
    bodies: &[Body],
    major_indices: &[usize],
) -> (&'static str, HashMap<u32, String>) {
    let col = collection_for_seed(seed);
    let inner_order = shuffled_12(seed ^ 0xA5A5_5A5A_1234_5678);
    let outer_order = shuffled_12(seed ^ 0x5A5A_A5A5_8765_4321);

    let mut by_id: Vec<usize> = major_indices.to_vec();
    by_id.sort_unstable_by_key(|&idx| bodies[idx].id);

    let mut used = [false; 24];
    let mut names = HashMap::with_capacity(by_id.len());
    let mut overflow = 0usize;

    for idx in by_id {
        let b = &bodies[idx];
        let base_slot =
            (splitmix64(seed ^ u64::from(b.id).wrapping_mul(0x9E37_79B9_7F4A_7C15)) as usize) % 12;
        let preferred_outer = b.birth_beyond_snow;
        let mut chosen: Option<&'static str> = None;

        for pass in 0..2 {
            let use_outer = if pass == 0 {
                preferred_outer
            } else {
                !preferred_outer
            };
            let offset = if use_outer { 12 } else { 0 };
            let order = if use_outer {
                &outer_order
            } else {
                &inner_order
            };
            let pool = if use_outer { &col.outer } else { &col.inner };
            for probe in 0..12 {
                let slot = (base_slot + probe) % 12;
                let global = offset + slot;
                if !used[global] {
                    used[global] = true;
                    chosen = Some(pool[order[slot]]);
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }

        let name = match chosen {
            Some(n) => n.to_string(),
            None => {
                let base = if preferred_outer {
                    col.outer[outer_order[overflow % 12]]
                } else {
                    col.inner[inner_order[overflow % 12]]
                };
                overflow += 1;
                let numeral = match (overflow - 1) / 12 {
                    0 => "II",
                    1 => "III",
                    2 => "IV",
                    _ => "V",
                };
                format!("{base} {numeral}")
            }
        };
        names.insert(b.id, name);
    }

    (col.name, names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::Simulation;
    use crate::scenarios::{ScenarioId, SimConfig};
    use std::collections::HashSet;

    #[test]
    fn all_collections_are_clean_unique_and_exclude_solar_system_planets() {
        let solar: HashSet<&str> = [
            "Mercury", "Venus", "Earth", "Mars", "Jupiter", "Saturn", "Uranus", "Neptune",
        ]
        .into_iter()
        .collect();
        let mut collection_titles = HashSet::new();

        for col in COLLECTIONS {
            assert!(
                collection_titles.insert(col.name),
                "duplicate collection title: {}",
                col.name
            );
            let mut seen = HashSet::new();
            for &name in col.inner.iter().chain(col.outer.iter()) {
                assert!(
                    !solar.contains(name),
                    "{}: must not collide with Solar System planet `{name}`",
                    col.name
                );
                assert!(
                    seen.insert(name),
                    "{}: duplicate planet name `{name}`",
                    col.name
                );
                assert!(
                    (3..=10).contains(&name.len()),
                    "{}: `{name}` length {} out of concise 3..=10 range",
                    col.name,
                    name.len()
                );
                assert!(
                    name.chars().all(|c| c.is_ascii_alphabetic()),
                    "{}: `{name}` should be a single clean alphabetic word",
                    col.name
                );
            }
        }
    }

    #[test]
    fn default_solar_seed_selects_hellenic_and_consecutive_seeds_vary() {
        assert_eq!(collection_for_seed(2026_0101).name, "Hellenic");
        let distinct: HashSet<&str> = (2026_0101_u64..2026_0117)
            .map(|s| collection_for_seed(s).name)
            .collect();
        assert!(
            distinct.len() >= 8,
            "consecutive batch seeds should spread across many collections, got only {}",
            distinct.len()
        );
    }

    #[test]
    fn planet_names_are_unique_and_stable_across_orbit_swaps() {
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        for b in sim.bodies.iter_mut().take(16) {
            b.silicate_me = 2.0;
            b.resolved_orbit = true;
        }
        let major: Vec<usize> = (0..16).collect();
        let (col_a, names_a) = assign_planet_names(sim.config.seed, &sim.bodies, &major);
        let unique: HashSet<&String> = names_a.values().collect();
        assert_eq!(unique.len(), 16, "all 16 planets must get distinct names");

        // Swap orbital semi-major axes of two planets; names must stay bound to body identity!
        let a0 = sim.bodies[0].semi_major_axis_au;
        let a1 = sim.bodies[15].semi_major_axis_au;
        sim.bodies[0].semi_major_axis_au = a1;
        sim.bodies[15].semi_major_axis_au = a0;

        let (col_b, names_b) = assign_planet_names(sim.config.seed, &sim.bodies, &major);
        assert_eq!(col_a, col_b);
        assert_eq!(names_a, names_b);
    }
}
