use bevy::prelude::*;

/// What a tile of country is, as the picture knows it. The generator says
/// where each kind lies; `look` says what it is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GroundKind {
    Seabed,
    Riverbed,
    Ford,
    Stream,
    Wadi,
    Beach,
    Marsh,
    Reeds,
    Wheat,
    Stubble,
    Fallow,
    Garden,
    Orchard,
    Vineyard,
    Meadow,
    Pasture,
    Steppe,
    DryGrass,
    OakWood,
    PineWood,
    CedarWood,
    PalmGrove,
    Maquis,
    Garigue,
    Gravel,
    Hammada,
    Clay,
    Chalk,
    Sand,
    Dune,
    Basalt,
    BasaltTurf,
    Rock,
    Cliff,
    Scree,
    Alpine,
    Snow,
    SaltFlat,
}

/// How much of each ground cover a tile wears. Shares sum to one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cover {
    pub lush: f32,
    pub dry: f32,
    pub soil: f32,
    pub sand: f32,
    pub gravel: f32,
    pub mud: f32,
    pub salt: f32,
    pub snow: f32,
}

impl Cover {
    pub fn to_array(self) -> [f32; 8] {
        [self.lush, self.dry, self.soil, self.sand, self.gravel, self.mud, self.salt, self.snow]
    }
}

pub struct Look {
    pub cover: Cover,
    /// The colour the kind has from far above, sRGB hex.
    pub tone: u32,
    /// Share of the soil lying under fallen leaves.
    pub litter: f32,
    /// Share of the soil drawn in furrows.
    pub furrows: f32,
}

/// Tallest a blade can be, for packing and culling.
pub const SWARD_TALL: f32 = 0.8;

/// What stands on the ground, blade by blade.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sward {
    /// 0..1 of the densest growth.
    pub thick: f32,
    /// Height of a tall blade in world units.
    pub tall: f32,
    /// 0 grass, 1 grain in ear and in rows.
    pub grain: f32,
    /// Share of the blades that carry a flower.
    pub flowers: f32,
}

impl GroundKind {
    pub const ALL: [Self; 38] = {
        use GroundKind::*;
        [
            Seabed, Riverbed, Ford, Stream, Wadi, Beach, Marsh, Reeds, Wheat, Stubble, Fallow, Garden, Orchard, Vineyard,
            Meadow, Pasture, Steppe, DryGrass, OakWood, PineWood, CedarWood, PalmGrove, Maquis, Garigue, Gravel, Hammada,
            Clay, Chalk, Sand, Dune, Basalt, BasaltTurf, Rock, Cliff, Scree, Alpine, Snow, SaltFlat,
        ]
    };

    pub fn look(self) -> Look {
        use GroundKind::*;
        let mix = |lush: f32, dry: f32, soil: f32, sand: f32, gravel: f32| Cover { lush, dry, soil, sand, gravel, ..default() };
        let plain = |cover: Cover, tone: u32| Look { cover, tone, litter: 0.0, furrows: 0.0 };
        match self {
            Seabed => plain(mix(0.0, 0.0, 0.0, 0.9, 0.1), 0xCBB98C),
            Riverbed => plain(Cover { gravel: 0.6, mud: 0.4, ..default() }, 0x9A8A68),
            Ford => plain(Cover { gravel: 0.85, sand: 0.15, ..default() }, 0xBDAE8C),
            Stream => plain(Cover { gravel: 0.55, lush: 0.3, mud: 0.15, ..default() }, 0x8C9466),
            Wadi => plain(mix(0.0, 0.0, 0.0, 0.45, 0.55), 0xD9C49A),
            Beach => plain(mix(0.0, 0.0, 0.0, 1.0, 0.0), 0xE4D5A3),
            Marsh => plain(Cover { lush: 0.6, mud: 0.4, ..default() }, 0x5F8054),
            Reeds => plain(Cover { lush: 0.55, dry: 0.15, mud: 0.3, ..default() }, 0x7C8E4C),
            Wheat => Look { furrows: 0.5, ..plain(mix(0.0, 0.75, 0.25, 0.0, 0.0), 0xD2B660) },
            Stubble => Look { furrows: 0.8, ..plain(mix(0.0, 0.5, 0.5, 0.0, 0.0), 0xC6A662) },
            Fallow => Look { furrows: 1.0, ..plain(mix(0.1, 0.2, 0.7, 0.0, 0.0), 0xAC9160) },
            Garden => Look { furrows: 0.7, ..plain(mix(0.75, 0.0, 0.25, 0.0, 0.0), 0x6F964A) },
            Orchard => plain(mix(0.45, 0.3, 0.25, 0.0, 0.0), 0x8B9A4C),
            Vineyard => Look { furrows: 0.9, ..plain(mix(0.3, 0.2, 0.5, 0.0, 0.0), 0x9C954C) },
            Meadow => plain(mix(1.0, 0.0, 0.0, 0.0, 0.0), 0x7E9E50),
            Pasture => plain(mix(0.75, 0.25, 0.0, 0.0, 0.0), 0x93A955),
            Steppe => plain(mix(0.12, 0.78, 0.1, 0.0, 0.0), 0xB8AE6C),
            DryGrass => plain(mix(0.0, 0.85, 0.15, 0.0, 0.0), 0xC8B474),
            OakWood => Look { litter: 0.9, ..plain(mix(0.4, 0.0, 0.6, 0.0, 0.0), 0x4F7038) },
            PineWood => Look { litter: 1.0, ..plain(mix(0.25, 0.1, 0.65, 0.0, 0.0), 0x566B45) },
            CedarWood => Look { litter: 1.0, ..plain(mix(0.35, 0.0, 0.6, 0.0, 0.05), 0x4A6646) },
            PalmGrove => plain(mix(0.55, 0.25, 0.1, 0.1, 0.0), 0x758F52),
            Maquis => Look { litter: 0.4, ..plain(mix(0.4, 0.25, 0.3, 0.0, 0.05), 0x76884B) },
            Garigue => plain(mix(0.08, 0.5, 0.22, 0.0, 0.2), 0xA79E66),
            Gravel => plain(mix(0.0, 0.1, 0.15, 0.1, 0.65), 0xB8A67C),
            Hammada => plain(mix(0.0, 0.0, 0.1, 0.15, 0.75), 0xAD9872),
            Clay => plain(mix(0.0, 0.05, 0.95, 0.0, 0.0), 0xBE9C6C),
            Chalk => plain(Cover { dry: 0.35, salt: 0.1, gravel: 0.3, soil: 0.25, ..default() }, 0xC4B88C),
            Sand => plain(mix(0.0, 0.05, 0.0, 0.95, 0.0), 0xDEC583),
            Dune => plain(mix(0.0, 0.0, 0.0, 1.0, 0.0), 0xD8B268),
            Basalt => plain(mix(0.0, 0.0, 0.15, 0.0, 0.85), 0x706A64),
            BasaltTurf => plain(mix(0.2, 0.35, 0.1, 0.0, 0.35), 0x888664),
            Rock => plain(mix(0.0, 0.1, 0.1, 0.0, 0.8), 0x9A8F80),
            Cliff => plain(mix(0.0, 0.0, 0.1, 0.0, 0.9), 0x857A6E),
            Scree => plain(mix(0.0, 0.05, 0.05, 0.0, 0.9), 0xA79A85),
            Alpine => plain(mix(0.45, 0.3, 0.0, 0.0, 0.25), 0x98A47C),
            Snow => plain(Cover { snow: 1.0, ..default() }, 0xE9EEF2),
            SaltFlat => plain(Cover { salt: 0.8, soil: 0.2, ..default() }, 0xD2C6A6),
        }
    }

    pub fn sward(self) -> Sward {
        use GroundKind::*;
        let grass = |thick: f32, tall: f32, flowers: f32| Sward { thick, tall, grain: 0.0, flowers };
        match self {
            Meadow => grass(1.0, 0.30, 0.05),
            Pasture => grass(0.85, 0.19, 0.02),
            Garden => grass(0.55, 0.22, 0.03),
            Orchard => grass(0.6, 0.20, 0.03),
            Vineyard => grass(0.25, 0.14, 0.0),
            Wheat => Sward { thick: 1.0, tall: 0.44, grain: 1.0, flowers: 0.0 },
            Stubble => Sward { thick: 0.7, tall: 0.10, grain: 0.6, flowers: 0.0 },
            Fallow => grass(0.18, 0.16, 0.02),
            Steppe => grass(0.62, 0.24, 0.01),
            DryGrass => grass(0.7, 0.30, 0.0),
            OakWood => grass(0.35, 0.20, 0.02),
            PineWood | CedarWood => grass(0.22, 0.17, 0.0),
            PalmGrove => grass(0.6, 0.24, 0.02),
            Maquis => grass(0.4, 0.22, 0.03),
            Garigue => grass(0.38, 0.17, 0.05),
            Marsh => grass(0.9, 0.42, 0.0),
            Reeds => grass(1.0, 0.62, 0.0),
            Stream => grass(0.55, 0.27, 0.02),
            Alpine => grass(0.6, 0.13, 0.08),
            BasaltTurf => grass(0.35, 0.16, 0.01),
            Dune | Sand => grass(0.03, 0.22, 0.0),
            Chalk | Clay | Gravel | Wadi => grass(0.05, 0.14, 0.0),
            _ => Sward::default(),
        }
    }

    pub fn from_index(index: u8) -> Option<Self> {
        Self::ALL.get(index as usize).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_fully_covered_and_keeps_its_index() {
        for (i, kind) in GroundKind::ALL.into_iter().enumerate() {
            let sum: f32 = kind.look().cover.to_array().iter().sum();
            assert!((sum - 1.0).abs() < 1e-5, "{kind:?} sums to {sum}");
            assert_eq!(kind as usize, i);
            assert_eq!(GroundKind::from_index(i as u8), Some(kind));
        }
    }

    #[test]
    fn nothing_grows_on_stone_snow_or_open_water() {
        use GroundKind::*;
        for kind in [Seabed, Riverbed, Rock, Cliff, Scree, Snow, SaltFlat, Basalt] {
            assert_eq!(kind.sward(), Sward::default(), "{kind:?}");
        }
        assert!(GroundKind::ALL.iter().all(|kind| kind.sward().tall <= SWARD_TALL));
        assert!(Wheat.sward().tall > Meadow.sward().tall);
    }

    #[test]
    fn neighbouring_kinds_of_country_read_as_different_colours() {
        use GroundKind::*;
        let far = |a: GroundKind, b: GroundKind| {
            let [a, b] = [a, b].map(|k| super::super::palette::linear(k.look().tone).truncate());
            (a - b).length()
        };
        for (a, b) in [(Wheat, Meadow), (OakWood, Meadow), (Fallow, Wheat), (Garigue, OakWood), (Snow, Scree), (Beach, Meadow)] {
            assert!(far(a, b) > 0.08, "{a:?} and {b:?} differ by {}", far(a, b));
        }
    }
}
