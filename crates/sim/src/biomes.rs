use crate::math::Fx;
use serde::{Deserialize, Serialize};

/// One row per biome: render colors, gameplay flags and movement cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Biome {
    DeepWater = 0,
    ShallowWater = 1,
    Sand = 2,
    Desert = 3,
    Dunes = 4,
    Steppe = 5,
    Grassland = 6,
    Forest = 7,
    Hills = 8,
    Mountain = 9,
    Snow = 10,
    Oasis = 11,
    River = 12,
    Ford = 13,
    Cliff = 14,
    /// Fresh standing water in a closed basin — fishable, never crossable.
    Lake = 15,
    /// Reed swamp on a floodplain or delta: wadeable but slow, unbuildable.
    Marsh = 16,
    /// A dry channel an arid climate leaves behind — a fast lane between banks.
    Wadi = 17,
    /// Evaporite pan at the bottom of an endorheic basin. Flat, dead, fast.
    SaltFlat = 18,
    /// Stone desert: scoured rock pavement, no sand, plenty of quarry.
    Hammada = 19,
    /// Hot dry grassland with acacia stands — the great herds live here.
    Savanna = 20,
    /// Mediterranean maquis: thorn scrub, berries and firewood.
    Scrub = 21,
    /// Highland conifer and cedar — the best timber on the map.
    Pine = 22,
    /// Terraced olive groves: food and wood off the same slope.
    OliveGrove = 23,
    /// Above the tree line: meadow, moss and bare stone.
    Alpine = 24,
}

#[derive(Clone, Copy, Debug)]
pub struct BiomeDef {
    pub label: &'static str,
    pub color: u32,
    pub shade: u32,
    pub passable: bool,
    pub buildable: bool,
    /// Movement/pathing multiplier; `Fx::MAX` stands in for the impassable ∞.
    pub move_cost_mul: Fx,
}

const BIOME_DEFS: [BiomeDef; 25] = [
    // DeepWater
    BiomeDef {
        label: "Sea",
        color: 0x4093ad,
        shade: 0x357f9a,
        passable: false,
        buildable: false,
        move_cost_mul: Fx::MAX,
    },
    // ShallowWater
    BiomeDef {
        label: "Shallows",
        color: 0x5fb0c6,
        shade: 0x4a9cb4,
        passable: false,
        buildable: false,
        move_cost_mul: Fx::MAX,
    },
    // Sand
    BiomeDef {
        label: "Coast",
        color: 0xe2cf96,
        shade: 0xc9b377,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.1"),
    },
    // Desert
    BiomeDef {
        label: "Desert",
        color: 0xdcb866,
        shade: 0xc09a48,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.2"),
    },
    // Dunes
    BiomeDef {
        label: "Dunes",
        color: 0xcaa257,
        shade: 0xa9853f,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.5"),
    },
    // Steppe
    BiomeDef {
        label: "Steppe",
        color: 0xb3ad6b,
        shade: 0x938c4f,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.0"),
    },
    // Grassland
    BiomeDef {
        label: "Grassland",
        color: 0x77a64a,
        shade: 0x577f33,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.0"),
    },
    // Forest
    BiomeDef {
        label: "Forest",
        color: 0x3f7d38,
        shade: 0x285626,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.3"),
    },
    // Hills
    BiomeDef {
        label: "Hills",
        color: 0x8f7d54,
        shade: 0x6b5d3c,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.4"),
    },
    // Mountain
    BiomeDef {
        label: "Mountain",
        color: 0x7c7167,
        shade: 0x564e47,
        passable: false,
        buildable: false,
        move_cost_mul: Fx::MAX,
    },
    // Snow
    BiomeDef {
        label: "Snow",
        // Not paper-white: near the top of the tone curve lambert shading has
        // no room left and a domed massif flattens into a mesa.
        color: 0xd7e2ec,
        shade: 0x9fb2c4,
        passable: true,
        buildable: false,
        move_cost_mul: crate::fx!("1.9"),
    },
    // Oasis
    BiomeDef {
        label: "Oasis",
        color: 0x4f9d6a,
        shade: 0x357a4c,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.0"),
    },
    // River — carved freshwater channel; impassable except at fords
    BiomeDef {
        label: "River",
        color: 0x55a8c4,
        shade: 0x4093ad,
        passable: false,
        buildable: false,
        move_cost_mul: Fx::MAX,
    },
    // Ford — shallow river crossing: walkable, slow, never buildable (keeps the
    // chokepoint a chokepoint instead of a tower platform)
    BiomeDef {
        label: "Ford",
        color: 0x9ec1a8,
        shade: 0x7ba287,
        passable: true,
        buildable: false,
        move_cost_mul: crate::fx!("1.6"),
    },
    // Cliff — an elevation step too steep to walk; ramps interrupt it
    BiomeDef {
        label: "Cliff",
        color: 0x6e6258,
        shade: 0x4a423b,
        passable: false,
        buildable: false,
        move_cost_mul: Fx::MAX,
    },
    // Lake — fresh water in a closed basin: the inland fishery
    BiomeDef {
        label: "Lake",
        color: 0x3f86b8,
        shade: 0x336f9c,
        passable: false,
        buildable: false,
        move_cost_mul: Fx::MAX,
    },
    // Marsh — wadeable but ruinous ground: no foundations hold here
    BiomeDef {
        label: "Marsh",
        color: 0x5d7a4a,
        shade: 0x475e39,
        passable: true,
        buildable: false,
        move_cost_mul: crate::fx!("2.0"),
    },
    // Wadi — a dry channel: the desert's road, and where placer gold settles
    BiomeDef {
        label: "Wadi",
        color: 0xc4a877,
        shade: 0xa88a5c,
        passable: true,
        buildable: false,
        move_cost_mul: crate::fx!("0.9"),
    },
    // SaltFlat — evaporite pan: dead flat, dead empty, quick to cross
    BiomeDef {
        label: "Salt Flat",
        color: 0xe8e4d6,
        shade: 0xcdc7b4,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("0.85"),
    },
    // Hammada — stone desert: the quarry belt of an arid map
    BiomeDef {
        label: "Hammada",
        color: 0xa8906c,
        shade: 0x8a7454,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.35"),
    },
    // Savanna — hot grass and acacia: herds graze here in numbers
    BiomeDef {
        label: "Savanna",
        color: 0xbfae5f,
        shade: 0x9c8d45,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.0"),
    },
    // Scrub — maquis: thorn, berries and firewood on a dry hillside
    BiomeDef {
        label: "Scrub",
        color: 0x8f9b55,
        shade: 0x6f7a3e,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.15"),
    },
    // Pine — cedar and fir on the high slopes: the timber prize
    BiomeDef {
        label: "Cedar Forest",
        color: 0x2f6146,
        shade: 0x1e4530,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.35"),
    },
    // OliveGrove — terraced groves: wood and food off one slope
    BiomeDef {
        label: "Olive Grove",
        color: 0x87a35e,
        shade: 0x687f45,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.05"),
    },
    // Alpine — above the tree line: thin meadow over exposed ore-bearing rock
    BiomeDef {
        label: "Alpine",
        color: 0x9aa38c,
        shade: 0x7b8470,
        passable: true,
        buildable: true,
        move_cost_mul: crate::fx!("1.5"),
    },
];

pub fn biome_def(b: Biome) -> &'static BiomeDef {
    &BIOME_DEFS[b as usize]
}

pub fn biome_passable(b: Biome) -> bool {
    biome_def(b).passable
}
pub fn biome_buildable(b: Biome) -> bool {
    biome_def(b).buildable
}
pub fn move_cost_mul(b: Biome) -> Fx {
    biome_def(b).move_cost_mul
}

/// What KIND of water a biome is, and the single authority on the question.
/// Every "is this wet" predicate in the crate reads this one table: they used to
/// be three separate `matches!` lists that disagreed (one omitted Lake, another
/// accepted neither Lake nor River), which is how the fishing hut's aura came to
/// target water nodes that the placement rule could never put on water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterClass {
    /// Dry ground — including Mountain and Cliff, which are impassable but not wet.
    None,
    /// The shelf: shallow salt water over a shore.
    Shoal,
    /// Open salt water.
    Sea,
    /// Fresh standing water in a closed basin.
    Fresh,
    /// Fresh running water in a channel.
    Flowing,
}

pub fn water_class(b: Biome) -> WaterClass {
    match b {
        Biome::DeepWater => WaterClass::Sea,
        Biome::ShallowWater => WaterClass::Shoal,
        Biome::Lake => WaterClass::Fresh,
        Biome::River => WaterClass::Flowing,
        _ => WaterClass::None,
    }
}

/// The open sea: the one body a hull can cross the map on. Deliberately NOT
/// `!biome_passable` — that conflates water (a hull crosses it) with Mountain
/// and Cliff (nothing does), and that exact conflation is what made the fishing
/// hut's aura dead code.
pub fn biome_sailable(b: Biome) -> bool {
    matches!(water_class(b), WaterClass::Sea | WaterClass::Shoal)
}

/// Any water surface — sea, lake or river. Fords are crossings, not water.
pub fn biome_is_water(b: Biome) -> bool {
    water_class(b) != WaterClass::None
}

/// Fresh water: what a fishing hut can work inland and a farm can irrigate from.
pub fn biome_is_fresh_water(b: Biome) -> bool {
    matches!(water_class(b), WaterClass::Fresh | WaterClass::Flowing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_is_impassable() {
        assert!(!biome_passable(Biome::DeepWater));
        assert!(!biome_passable(Biome::Mountain));
        assert!(biome_passable(Biome::Grassland));
    }

    const ALL: [Biome; 25] = [
        Biome::DeepWater,
        Biome::ShallowWater,
        Biome::Sand,
        Biome::Desert,
        Biome::Dunes,
        Biome::Steppe,
        Biome::Grassland,
        Biome::Forest,
        Biome::Hills,
        Biome::Mountain,
        Biome::Snow,
        Biome::Oasis,
        Biome::River,
        Biome::Ford,
        Biome::Cliff,
        Biome::Lake,
        Biome::Marsh,
        Biome::Wadi,
        Biome::SaltFlat,
        Biome::Hammada,
        Biome::Savanna,
        Biome::Scrub,
        Biome::Pine,
        Biome::OliveGrove,
        Biome::Alpine,
    ];

    #[test]
    fn water_class_is_the_only_definition_of_wet() {
        for b in ALL {
            let wet = matches!(b, Biome::DeepWater | Biome::ShallowWater | Biome::River | Biome::Lake);
            assert_eq!(biome_is_water(b), wet, "{b:?}");
            assert_eq!(water_class(b) != WaterClass::None, wet, "{b:?}");
            assert_eq!(
                biome_is_fresh_water(b),
                matches!(b, Biome::River | Biome::Lake),
                "{b:?}"
            );
            // no tile is both wet and walkable: a ford is a crossing, not water
            assert!(!(wet && biome_passable(b)), "{b:?} is water AND walkable");
        }
    }

    #[test]
    fn sailable_is_the_open_sea_not_the_negation_of_passable() {
        for b in ALL {
            assert_eq!(
                biome_sailable(b),
                matches!(b, Biome::DeepWater | Biome::ShallowWater),
                "{b:?}"
            );
        }
        // the conflation that made the hut's aura dead code
        for dry in [Biome::Mountain, Biome::Cliff] {
            assert!(!biome_passable(dry) && !biome_sailable(dry) && !biome_is_water(dry));
        }
        for fresh in [Biome::Lake, Biome::River] {
            assert!(!biome_sailable(fresh), "{fresh:?} is water but not the open sea");
            assert!(biome_is_water(fresh));
        }
        assert!(!biome_sailable(Biome::Ford) && !biome_is_water(Biome::Ford));
    }
}
