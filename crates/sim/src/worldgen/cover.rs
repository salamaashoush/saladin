//! What lies on the ground, and which mixtures make a province.

use crate::biomes::Biome;
use crate::fx;
use crate::math::Fx;

macro_rules! covers {
    ($($name:ident $family:ident $biome:ident $colour:literal;)+) => {
        /// Finer than a `Biome`: what a stand of ground looks like.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum Cover {
            #[default]
            $($name),+
        }

        impl Cover {
            pub const ALL: &'static [Cover] = &[$(Cover::$name),+];

            pub fn family(self) -> Family {
                match self { $(Cover::$name => Family::$family),+ }
            }

            /// The rules this ground plays by.
            pub fn biome(self) -> Biome {
                match self { $(Cover::$name => Biome::$biome),+ }
            }

            /// A map colour, `0xRRGGBB`.
            pub fn colour(self) -> u32 {
                match self { $(Cover::$name => $colour),+ }
            }
        }
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Family {
    Water,
    Grass,
    Field,
    Wood,
    Scrub,
    Sand,
    Gravel,
    Clay,
    Rock,
    Lava,
    Marsh,
    Alpine,
    Snow,
    Salt,
}

covers! {
    Deep       Water  DeepWater    0x2f6f8c;
    Shoal      Water  ShallowWater 0x58a6ba;
    Reef       Water  ShallowWater 0x7cbcb8;
    River      Water  River        0x3f88ab;
    Lake       Water  Lake         0x3b82ab;
    Brine      Water  Lake         0x6fa9a6;
    Ford       Water  Ford         0xb7cdb0;
    Stream     Water  Ford         0x6fa7b2;
    Wadi       Gravel Wadi         0xd9c49a;
    Beach      Sand   Sand         0xe4d5a3;
    Marsh      Marsh  Marsh        0x5f8054;
    Reeds      Marsh  Marsh        0x86994f;
    Wheat      Field  Grassland    0xd3b95e;
    Stubble    Field  Grassland    0xc0a767;
    Fallow     Field  Grassland    0xa3965e;
    Garden     Field  Grassland    0x6fa648;
    Orchard    Field  OliveGrove   0x83994b;
    Vine       Field  OliveGrove   0x9c9a4c;
    Meadow     Grass  Grassland    0x7ca64f;
    Pasture    Grass  Grassland    0x97ab5c;
    Steppe     Grass  Steppe       0xb8b074;
    DryGrass   Grass  Savanna      0xc6b67d;
    Oak        Wood   Forest       0x44733a;
    Pine       Wood   Pine         0x3f6c4c;
    Cedar      Wood   Pine         0x2f5b48;
    Palm       Wood   Oasis        0x4f9458;
    Maquis     Scrub  Scrub        0x6d864a;
    Garigue    Scrub  Scrub        0x9b9860;
    Gravel     Gravel Desert       0xb99f78;
    Hamada     Gravel Hammada      0xa58d6b;
    Clay       Clay   Desert       0xcaa274;
    Chalk      Clay   Desert       0xd6cdb0;
    Sand       Sand   Desert       0xdec583;
    Dune       Sand   Dunes        0xd3ae64;
    Basalt     Lava   Hammada      0x777069;
    BasaltTurf Lava   Steppe       0x8c8a69;
    Rock       Rock   Hills        0x91867a;
    Cliff      Rock   Cliff        0x73685f;
    Scree      Rock   Hills        0xa79a85;
    Alpine     Alpine Alpine       0x9da789;
    Snow       Snow   Snow         0xe9eef2;
    SaltFlat   Salt   SaltFlat     0xebe5d6;
}

/// Small scenes that give a stretch of country something to be known by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scene {
    Tell,
    Mill,
    Orchard,
    Fold,
    Copse,
    Cove,
    SaltPan,
    Chapel,
    Press,
    Quarry,
    Terrace,
    Clearing,
    Spring,
    Cistern,
    Caravanserai,
    WheatRing,
    Mesa,
    Pan,
    RuinedFort,
    Causeway,
    Crater,
    Oasis,
}

pub const FACETS: usize = 6;

/// How a patch of ground lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Lie {
    Flat,
    Gentle,
    Shady,
    Sunny,
    Wet,
    Steep,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    Anything,
    River,
    Coast,
    /// Only where the plan drew it.
    Drawn,
}

pub struct Kind {
    /// Mixture per `Lie`, as cover and weight.
    pub mix: [&'static [(Cover, u32)]; FACETS],
    pub rain: (Fx, Fx),
    pub height: (Fx, Fx),
    pub beside: Beside,
    pub scenes: &'static [Scene],
}

use Cover::*;

const ANY: Fx = fx!("99");

pub const HIGH_PASTURE: usize = 6;
pub const DRY_HILLS: usize = 7;
pub const PLAIN_STEPPE: usize = 8;
pub const FEN: usize = 12;
pub const LAVA: usize = 13;
pub const DUNES: usize = 14;

pub const KINDS: [Kind; 16] = [
    // Wheat plain.
    Kind {
        mix: [
            &[(Wheat, 4), (Stubble, 2), (Fallow, 2), (Meadow, 2), (Orchard, 1)],
            &[(Wheat, 2), (Orchard, 3), (Vine, 1), (Pasture, 2), (Oak, 1)],
            &[(Oak, 3), (Maquis, 2), (Orchard, 1)],
            &[(Garigue, 2), (Orchard, 2), (Maquis, 1)],
            &[(Garden, 4), (Meadow, 2), (Reeds, 1)],
            &[(Maquis, 2), (Garigue, 2), (Rock, 1)],
        ],
        rain: (fx!("0.36"), fx!("1")),
        height: (fx!("0"), fx!("1.6")),
        beside: Beside::Anything,
        scenes: &[Scene::Tell, Scene::Mill, Scene::Orchard, Scene::Fold, Scene::Copse],
    },
    // Coast gardens.
    Kind {
        mix: [
            &[(Garden, 3), (Orchard, 3), (Meadow, 2), (Wheat, 1)],
            &[(Orchard, 3), (Vine, 2), (Maquis, 2), (Meadow, 1)],
            &[(Oak, 3), (Maquis, 2)],
            &[(Vine, 2), (Garigue, 2), (Maquis, 2)],
            &[(Garden, 3), (Reeds, 2), (Marsh, 1)],
            &[(Maquis, 3), (Rock, 1)],
        ],
        rain: (fx!("0.42"), fx!("1")),
        height: (fx!("0"), fx!("1.2")),
        beside: Beside::Coast,
        scenes: &[Scene::Cove, Scene::Orchard, Scene::Mill, Scene::SaltPan, Scene::Chapel],
    },
    // Olive hills.
    Kind {
        mix: [
            &[(Orchard, 4), (Wheat, 2), (Fallow, 1)],
            &[(Orchard, 4), (Vine, 2), (Garigue, 1), (Maquis, 1)],
            &[(Oak, 2), (Maquis, 3), (Orchard, 1)],
            &[(Vine, 2), (Garigue, 3), (Orchard, 1)],
            &[(Garden, 3), (Orchard, 2)],
            &[(Garigue, 3), (Rock, 2)],
        ],
        rain: (fx!("0.33"), fx!("0.75")),
        height: (fx!("0.4"), fx!("3")),
        beside: Beside::Anything,
        scenes: &[Scene::Press, Scene::Quarry, Scene::Chapel, Scene::Terrace, Scene::Fold],
    },
    // Oak hills.
    Kind {
        mix: [
            &[(Meadow, 3), (Oak, 3), (Pasture, 2)],
            &[(Oak, 4), (Meadow, 2), (Maquis, 1)],
            &[(Oak, 5), (Pine, 1)],
            &[(Maquis, 3), (Oak, 1), (Garigue, 1)],
            &[(Meadow, 3), (Garden, 1), (Oak, 1)],
            &[(Maquis, 2), (Oak, 2), (Rock, 1)],
        ],
        rain: (fx!("0.45"), fx!("1")),
        height: (fx!("0.5"), fx!("3.6")),
        beside: Beside::Anything,
        scenes: &[Scene::Clearing, Scene::Quarry, Scene::Chapel, Scene::Spring, Scene::Fold],
    },
    // Maquis coast.
    Kind {
        mix: [
            &[(Garigue, 2), (Maquis, 3), (Pasture, 2), (Orchard, 1)],
            &[(Maquis, 4), (Garigue, 2), (Pine, 1)],
            &[(Pine, 3), (Maquis, 2)],
            &[(Garigue, 3), (Maquis, 1)],
            &[(Meadow, 2), (Garden, 1)],
            &[(Maquis, 2), (Rock, 2), (Garigue, 1)],
        ],
        rain: (fx!("0.34"), fx!("0.8")),
        height: (fx!("0"), fx!("2.4")),
        beside: Beside::Anything,
        scenes: &[Scene::Cove, Scene::Fold, Scene::Quarry, Scene::Chapel, Scene::Terrace],
    },
    // Cedar high.
    Kind {
        mix: [
            &[(Alpine, 2), (Cedar, 3), (Meadow, 2)],
            &[(Cedar, 4), (Alpine, 2), (Pine, 1)],
            &[(Cedar, 5), (Pine, 2)],
            &[(Alpine, 2), (Cedar, 2), (Scree, 1)],
            &[(Meadow, 3), (Cedar, 1)],
            &[(Rock, 3), (Cedar, 2), (Scree, 2)],
        ],
        rain: (fx!("0.40"), fx!("1")),
        height: (fx!("2.4"), ANY),
        beside: Beside::Anything,
        scenes: &[Scene::Chapel, Scene::Clearing, Scene::Quarry, Scene::Spring],
    },
    // High pasture.
    Kind {
        mix: [
            &[(Alpine, 3), (Pasture, 3), (Meadow, 1)],
            &[(Alpine, 3), (Pasture, 2), (Scree, 1)],
            &[(Pine, 2), (Alpine, 2), (Meadow, 1)],
            &[(Scree, 2), (Alpine, 2), (Garigue, 1)],
            &[(Meadow, 3), (Alpine, 1)],
            &[(Rock, 3), (Scree, 2)],
        ],
        rain: (fx!("0.2"), fx!("1")),
        height: (fx!("1.9"), ANY),
        beside: Beside::Anything,
        scenes: &[Scene::Fold, Scene::Clearing, Scene::Quarry, Scene::Cistern],
    },
    // Dry hills.
    Kind {
        mix: [
            &[(DryGrass, 3), (Garigue, 2), (Fallow, 2)],
            &[(Garigue, 3), (DryGrass, 2), (Orchard, 1)],
            &[(Maquis, 2), (Garigue, 3)],
            &[(Gravel, 2), (Garigue, 2), (DryGrass, 1)],
            &[(Garden, 2), (Palm, 1), (DryGrass, 1)],
            &[(Rock, 2), (Scree, 2), (Garigue, 1)],
        ],
        rain: (fx!("0.18"), fx!("0.46")),
        height: (fx!("0.4"), ANY),
        beside: Beside::Anything,
        scenes: &[Scene::Fold, Scene::Quarry, Scene::Cistern, Scene::Terrace],
    },
    // Steppe.
    Kind {
        mix: [
            &[(Steppe, 4), (DryGrass, 3), (Fallow, 1), (Garigue, 1)],
            &[(DryGrass, 3), (Garigue, 2), (Steppe, 2)],
            &[(Garigue, 3), (Steppe, 1)],
            &[(DryGrass, 2), (Gravel, 2), (Garigue, 1)],
            &[(Meadow, 2), (Garden, 1), (Steppe, 1)],
            &[(Rock, 2), (Gravel, 2)],
        ],
        rain: (fx!("0.14"), fx!("0.40")),
        height: (fx!("0"), ANY),
        beside: Beside::Anything,
        scenes: &[Scene::Tell, Scene::Cistern, Scene::Fold, Scene::Caravanserai, Scene::WheatRing, Scene::Copse],
    },
    // Barley steppe.
    Kind {
        mix: [
            &[(Wheat, 2), (Stubble, 3), (Fallow, 2), (Steppe, 3)],
            &[(Steppe, 3), (Fallow, 1), (Garigue, 2)],
            &[(Garigue, 2), (Steppe, 2)],
            &[(Garigue, 2), (DryGrass, 2)],
            &[(Garden, 3), (Wheat, 1)],
            &[(Rock, 2), (Garigue, 2)],
        ],
        rain: (fx!("0.20"), fx!("0.44")),
        height: (fx!("0"), ANY),
        beside: Beside::Anything,
        scenes: &[Scene::Tell, Scene::Cistern, Scene::Mill, Scene::Caravanserai, Scene::WheatRing],
    },
    // Stone desert.
    Kind {
        mix: [
            &[(Hamada, 3), (Gravel, 3), (Clay, 1), (DryGrass, 1)],
            &[(Gravel, 3), (Hamada, 2), (Garigue, 1)],
            &[(Gravel, 2), (Garigue, 2)],
            &[(Hamada, 2), (Clay, 2)],
            &[(Palm, 2), (DryGrass, 2), (Garden, 1)],
            &[(Rock, 3), (Hamada, 2)],
        ],
        rain: (fx!("0"), fx!("0.24")),
        height: (fx!("0"), ANY),
        beside: Beside::Anything,
        scenes: &[Scene::Cistern, Scene::Mesa, Scene::Caravanserai, Scene::Pan, Scene::RuinedFort, Scene::Fold, Scene::Tell],
    },
    // Clay badlands.
    Kind {
        mix: [
            &[(Clay, 3), (Chalk, 2), (DryGrass, 2), (Gravel, 1)],
            &[(Clay, 3), (Chalk, 2), (Garigue, 1)],
            &[(Garigue, 2), (Clay, 2)],
            &[(Chalk, 3), (Clay, 2)],
            &[(Palm, 1), (DryGrass, 2), (Garden, 1)],
            &[(Clay, 2), (Chalk, 2), (Rock, 1)],
        ],
        rain: (fx!("0"), fx!("0.27")),
        height: (fx!("0"), ANY),
        beside: Beside::Anything,
        scenes: &[Scene::Pan, Scene::Cistern, Scene::Mesa, Scene::RuinedFort, Scene::Caravanserai, Scene::Fold],
    },
    // Marsh.
    Kind {
        mix: [
            &[(Marsh, 3), (Reeds, 3), (Meadow, 3), (Garden, 1)],
            &[(Meadow, 3), (Garden, 1), (Maquis, 1)],
            &[(Maquis, 1), (Meadow, 1)],
            &[(Meadow, 1), (Garigue, 1)],
            &[(Marsh, 3), (Reeds, 2)],
            &[(Maquis, 1), (Rock, 1)],
        ],
        rain: (fx!("0"), fx!("1")),
        height: (fx!("0"), ANY),
        beside: Beside::Drawn,
        scenes: &[Scene::Causeway, Scene::Fold, Scene::Mill],
    },
    // Lava field.
    Kind {
        mix: [
            &[(Basalt, 3), (BasaltTurf, 3), (DryGrass, 1)],
            &[(Basalt, 3), (BasaltTurf, 2)],
            &[(BasaltTurf, 3), (Garigue, 1)],
            &[(Basalt, 3), (BasaltTurf, 1)],
            &[(Garden, 2), (BasaltTurf, 2)],
            &[(Basalt, 3), (Rock, 1)],
        ],
        rain: (fx!("0"), fx!("1")),
        height: (fx!("0"), ANY),
        beside: Beside::Drawn,
        scenes: &[Scene::Crater, Scene::Cistern, Scene::RuinedFort, Scene::WheatRing],
    },
    // Sand sea.
    Kind {
        mix: [
            &[(Dune, 4), (Sand, 3), (Gravel, 1)],
            &[(Dune, 3), (Sand, 3)],
            &[(Dune, 2), (Sand, 1)],
            &[(Sand, 3), (Dune, 2)],
            &[(Palm, 2), (DryGrass, 1)],
            &[(Sand, 2), (Rock, 1)],
        ],
        rain: (fx!("0"), fx!("1")),
        height: (fx!("0"), ANY),
        beside: Beside::Drawn,
        scenes: &[Scene::Oasis, Scene::Pan],
    },
    // River oasis.
    Kind {
        mix: [
            &[(Garden, 4), (Palm, 2), (Wheat, 3), (Fallow, 1)],
            &[(Orchard, 2), (Garden, 1), (DryGrass, 2), (Garigue, 1)],
            &[(Maquis, 2), (Garigue, 1)],
            &[(DryGrass, 2), (Garigue, 2), (Clay, 1)],
            &[(Reeds, 2), (Garden, 2), (Palm, 1), (Marsh, 1)],
            &[(Garigue, 2), (Clay, 1), (Rock, 1)],
        ],
        rain: (fx!("0"), fx!("0.6")),
        height: (fx!("0"), ANY),
        beside: Beside::River,
        scenes: &[Scene::Mill, Scene::Tell, Scene::Orchard, Scene::Caravanserai],
    },
];

/// The cover at share `t` (zero to one) of a mixture.
pub fn draw(mix: &[(Cover, u32)], t: Fx) -> Cover {
    let whole: u32 = mix.iter().map(|m| m.1).sum();
    let mut left = (t * i64::from(whole)).to_num::<u32>();
    for &(cover, weight) in mix {
        if left < weight {
            return cover;
        }
        left -= weight;
    }
    mix[mix.len() - 1].0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mixture_is_drawn_by_weight() {
        let mix = [(Oak, 1), (Meadow, 3)];
        assert_eq!(draw(&mix, Fx::ZERO), Oak);
        assert_eq!(draw(&mix, fx!("0.3")), Meadow);
        assert_eq!(draw(&mix, fx!("0.9999")), Meadow);
    }
}
