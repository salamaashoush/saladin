use crate::companies::CompanyKind;
use crate::scale::ground;
use crate::enums::u8_enum;
use crate::goods::{Good, Goods};
use crate::map::NodeKind;
use crate::math::Fx;

u8_enum!(BuildingKind {
    Keep = 0,
    House = 1,
    Store = 2,
    Market = 3,
    Shrine = 4,
    Farm = 5,
    Mill = 6,
    Bakery = 7,
    Fishery = 8,
    Smithy = 9,
    PitchWorks = 10,
    Barracks = 11,
    Stable = 12,
    Workshop = 13,
    Harbour = 14,
    Camp = 15,
    Road = 16,
    Palisade = 17,
    Wall = 18,
    Stair = 19,
    Tower = 20,
    GreatTower = 21,
    Gatehouse = 22,
    Ditch = 23,
    PitchTrench = 24,
    Stakes = 25,
    Well = 26,
    /// The one great building of a realm: a cathedral or a madrasa.
    GreatWork = 27,
    Orchard = 28,
    /// A wheel in the stream that lifts water to the fields.
    Noria = 29,
    /// The hidden mouth of a passage that runs under the ground to the Keep.
    Postern = 30,
} default Keep);

u8_enum!(BuildState {
    /// Drawn and queued. Costs nothing, blocks nobody, seen only by its team.
    Blueprint = 0,
    /// Paid for and being raised.
    Rising = 1,
    Standing = 2,
    /// A fallen piece of wall: slow ground with cover.
    Rubble = 3,
} default Blueprint);

u8_enum!(GateStance { Auto = 0, Open = 1, Shut = 2 } default Auto);

/// How a piece is put down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pen {
    Single,
    /// Dragged as a line of tiles.
    Line,
}

/// Ground a piece insists on, beyond being buildable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Nothing,
    Fertile,
    /// Soil trees will take to, which wheat may not.
    Rooted,
    /// A tile of any water beside it.
    Shore,
    /// A tile of river or lake beside it.
    Stream,
    /// A tile of the sea every coast shares beside it.
    SeaBerth,
    /// A deposit of this kind within reach.
    Near(NodeKind),
}

/// What a standing piece does to those who walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Footing {
    /// Ground stays walkable.
    Open,
    Solid,
    /// Solid, with a walkway at this height.
    Walkway(u8),
    /// Solid, with a walkway and a way up from beside it.
    Climb(u8),
    /// A passage for its owner's side, with a walkway above and a way up.
    Gate(u8),
    /// Foot crawl through, engines cannot.
    Trench,
}

/// One turn of a workshop.
#[derive(Clone, Copy, Debug)]
pub struct Recipe {
    pub takes: Goods,
    pub gives: (Good, i32),
    pub secs: Fx,
}

#[derive(Clone, Copy, Debug)]
pub struct StructureDef {
    pub label: &'static str,
    pub pen: Pen,
    /// Tiles along the front and in depth, before turning.
    pub size: (i32, i32),
    pub price: Goods,
    pub hp: i32,
    /// Seconds for one builder.
    pub labour: Fx,
    pub needs: Need,
    pub requires: Option<BuildingKind>,
    pub footing: Footing,
    pub houses: i32,
    /// A place goods are banked and supply is drawn from.
    pub store: bool,
    pub recipe: Option<Recipe>,
    pub raises: &'static [CompanyKind],
    /// Companies that fit inside or on top.
    pub garrison: u8,
    pub sight: Fx,
    /// Range added to missile troops standing on it.
    pub height_range: Fx,
    /// Highest level it can be raised to.
    pub levels: u8,
}

const PLAIN: StructureDef = StructureDef {
    label: "",
    pen: Pen::Single,
    size: ground("house"),
    price: Goods::NONE,
    hp: 500,
    labour: crate::fx!("30"),
    needs: Need::Nothing,
    requires: None,
    footing: Footing::Solid,
    houses: 0,
    store: false,
    recipe: None,
    raises: &[],
    garrison: 0,
    sight: crate::fx!("8"),
    height_range: Fx::ZERO,
    levels: 1,
};

const PIECE: StructureDef = StructureDef {
    pen: Pen::Line,
    size: ground("piece"),
    labour: crate::fx!("6"),
    sight: Fx::ZERO,
    ..PLAIN
};

const DEFS: [StructureDef; BuildingKind::ALL.len()] = [
    StructureDef {
        label: "Keep",
        size: ground("keep"),
        hp: 4000,
        labour: crate::fx!("240"),
        houses: 10,
        store: true,
        garrison: 3,
        sight: crate::fx!("16"),
        height_range: crate::fx!("3"),
        levels: 3,
        ..PLAIN
    },
    StructureDef {
        label: "House",
        price: Goods::of(&[(Good::Wood, 30)]),
        labour: crate::fx!("18"),
        houses: 6,
        levels: 2,
        ..PLAIN
    },
    StructureDef {
        label: "Store",
        price: Goods::of(&[(Good::Wood, 60)]),
        labour: crate::fx!("24"),
        store: true,
        levels: 2,
        ..PLAIN
    },
    StructureDef {
        label: "Market",
        size: ground("hall"),
        price: Goods::of(&[(Good::Wood, 80), (Good::Stone, 20)]),
        requires: Some(BuildingKind::Store),
        ..PLAIN
    },
    StructureDef {
        label: "Shrine",
        size: ground("shrine"),
        price: Goods::of(&[(Good::Wood, 40), (Good::Stone, 80)]),
        labour: crate::fx!("60"),
        requires: Some(BuildingKind::House),
        ..PLAIN
    },
    StructureDef {
        label: "Farm",
        size: ground("field"),
        price: Goods::of(&[(Good::Wood, 40)]),
        hp: 200,
        needs: Need::Fertile,
        footing: Footing::Open,
        ..PLAIN
    },
    StructureDef {
        label: "Mill",
        price: Goods::of(&[(Good::Wood, 60), (Good::Stone, 20)]),
        requires: Some(BuildingKind::Farm),
        recipe: Some(Recipe {
            takes: Goods::of(&[(Good::Grain, 10)]),
            gives: (Good::Flour, 10),
            secs: crate::fx!("8"),
        }),
        ..PLAIN
    },
    StructureDef {
        label: "Bakery",
        price: Goods::of(&[(Good::Wood, 40), (Good::Stone, 20)]),
        requires: Some(BuildingKind::Mill),
        recipe: Some(Recipe {
            takes: Goods::of(&[(Good::Flour, 10)]),
            gives: (Good::Food, 20),
            secs: crate::fx!("8"),
        }),
        ..PLAIN
    },
    StructureDef {
        label: "Fishery",
        price: Goods::of(&[(Good::Wood, 50)]),
        needs: Need::Shore,
        ..PLAIN
    },
    StructureDef {
        label: "Smithy",
        price: Goods::of(&[(Good::Wood, 60), (Good::Stone, 60)]),
        labour: crate::fx!("45"),
        requires: Some(BuildingKind::Barracks),
        recipe: Some(Recipe {
            takes: Goods::of(&[(Good::Iron, 2), (Good::Wood, 2)]),
            gives: (Good::Arms, 2),
            secs: crate::fx!("12"),
        }),
        levels: 2,
        ..PLAIN
    },
    StructureDef {
        label: "Pitch works",
        price: Goods::of(&[(Good::Wood, 50), (Good::Stone, 20)]),
        needs: Need::Near(NodeKind::Pitch),
        ..PLAIN
    },
    StructureDef {
        label: "Barracks",
        size: ground("barracks"),
        price: Goods::of(&[(Good::Wood, 100)]),
        hp: 900,
        levels: 2,
        labour: crate::fx!("40"),
        raises: &[
            CompanyKind::Sergeants,
            CompanyKind::Crossbows,
            CompanyKind::SpearGuard,
            CompanyKind::Archers,
            CompanyKind::Naffatun,
        ],
        ..PLAIN
    },
    StructureDef {
        label: "Stable",
        size: ground("hall"),
        price: Goods::of(&[(Good::Wood, 120), (Good::Stone, 40)]),
        hp: 800,
        labour: crate::fx!("50"),
        requires: Some(BuildingKind::Barracks),
        raises: &[
            CompanyKind::Knights,
            CompanyKind::Turcopoles,
            CompanyKind::Turkmens,
            CompanyKind::Mamluks,
        ],
        ..PLAIN
    },
    StructureDef {
        label: "Workshop",
        size: ground("hall"),
        price: Goods::of(&[(Good::Wood, 140), (Good::Stone, 60)]),
        hp: 800,
        labour: crate::fx!("60"),
        requires: Some(BuildingKind::Smithy),
        raises: &[CompanyKind::Ram, CompanyKind::Mangonel],
        ..PLAIN
    },
    StructureDef {
        label: "Harbour",
        size: ground("hall"),
        price: Goods::of(&[(Good::Wood, 120), (Good::Stone, 40)]),
        hp: 900,
        labour: crate::fx!("50"),
        needs: Need::SeaBerth,
        store: true,
        raises: &[CompanyKind::Barge, CompanyKind::Galley, CompanyKind::RoundShip, CompanyKind::FireGalley],
        ..PLAIN
    },
    StructureDef {
        label: "Camp",
        size: ground("hall"),
        price: Goods::of(&[(Good::Wood, 120), (Good::Stone, 40)]),
        hp: 700,
        labour: crate::fx!("40"),
        store: true,
        garrison: 2,
        sight: crate::fx!("12"),
        ..PLAIN
    },
    StructureDef {
        label: "Road",
        price: Goods::of(&[(Good::Stone, 1)]),
        hp: 1,
        labour: crate::fx!("2"),
        footing: Footing::Open,
        ..PIECE
    },
    StructureDef {
        label: "Palisade",
        price: Goods::of(&[(Good::Wood, 4)]),
        hp: 150,
        ..PIECE
    },
    StructureDef {
        label: "Wall",
        price: Goods::of(&[(Good::Stone, 4)]),
        hp: 400,
        labour: crate::fx!("10"),
        footing: Footing::Walkway(1),
        height_range: Fx::ONE,
        levels: 2,
        ..PIECE
    },
    StructureDef {
        label: "Stair",
        pen: Pen::Single,
        price: Goods::of(&[(Good::Stone, 6)]),
        hp: 300,
        footing: Footing::Climb(1),
        ..PIECE
    },
    StructureDef {
        label: "Tower",
        size: ground("tower"),
        price: Goods::of(&[(Good::Stone, 60)]),
        hp: 1200,
        labour: crate::fx!("60"),
        footing: Footing::Climb(2),
        garrison: 1,
        sight: crate::fx!("16"),
        height_range: crate::fx!("3"),
        ..PLAIN
    },
    StructureDef {
        label: "Great tower",
        size: ground("great_tower"),
        price: Goods::of(&[(Good::Stone, 140), (Good::Iron, 40)]),
        hp: 2600,
        labour: crate::fx!("150"),
        requires: Some(BuildingKind::Tower),
        footing: Footing::Climb(3),
        garrison: 2,
        sight: crate::fx!("18"),
        height_range: crate::fx!("4"),
        ..PLAIN
    },
    StructureDef {
        label: "Gatehouse",
        size: ground("gatehouse"),
        price: Goods::of(&[(Good::Stone, 50), (Good::Wood, 40)]),
        hp: 1100,
        labour: crate::fx!("45"),
        footing: Footing::Gate(1),
        garrison: 1,
        height_range: crate::fx!("2"),
        ..PLAIN
    },
    StructureDef {
        label: "Ditch",
        hp: 1,
        labour: crate::fx!("12"),
        footing: Footing::Trench,
        ..PIECE
    },
    StructureDef {
        label: "Pitch trench",
        price: Goods::of(&[(Good::Pitch, 3)]),
        hp: 1,
        footing: Footing::Open,
        requires: Some(BuildingKind::PitchWorks),
        ..PIECE
    },
    StructureDef {
        label: "Stakes",
        price: Goods::of(&[(Good::Wood, 3)]),
        hp: 60,
        footing: Footing::Open,
        ..PIECE
    },
    StructureDef {
        label: "Well",
        size: ground("piece"),
        price: Goods::of(&[(Good::Stone, 20)]),
        labour: crate::fx!("20"),
        sight: Fx::ZERO,
        ..PLAIN
    },
    StructureDef {
        label: "Great work",
        size: ground("great_work"),
        price: Goods::of(&[(Good::Wood, 200), (Good::Stone, 250), (Good::Gold, 100)]),
        hp: 3000,
        labour: crate::fx!("600"),
        requires: Some(BuildingKind::Shrine),
        sight: crate::fx!("12"),
        levels: 3,
        ..PLAIN
    },
    StructureDef {
        label: "Orchard",
        size: ground("field"),
        price: Goods::of(&[(Good::Wood, 70)]),
        hp: 250,
        needs: Need::Rooted,
        footing: Footing::Open,
        ..PLAIN
    },
    StructureDef {
        label: "Water wheel",
        price: Goods::of(&[(Good::Wood, 80), (Good::Stone, 30)]),
        labour: crate::fx!("45"),
        needs: Need::Stream,
        requires: Some(BuildingKind::Farm),
        ..PLAIN
    },
    StructureDef {
        label: "Sally port",
        size: ground("piece"),
        price: Goods::of(&[(Good::Stone, 40), (Good::Wood, 30)]),
        hp: 260,
        labour: crate::fx!("60"),
        footing: Footing::Open,
        garrison: 1,
        sight: Fx::ZERO,
        ..PLAIN
    },
];

pub fn structure_def(kind: BuildingKind) -> &'static StructureDef {
    &DEFS[kind as usize]
}

/// A higher wall costs and stands three quarters more per level.
pub fn price_at(kind: BuildingKind, level: u8) -> Goods {
    structure_def(kind).price.share(1 + 3 * i32::from(level.max(1)), 4)
}

/// Cause, in tenths, that each stage of a great work wins its realm, and that is
/// lost again with it.
pub const GREAT_CAUSE: [i32; 3] = [300, 300, 400];

pub fn great_name(faction: crate::Faction) -> &'static str {
    match faction {
        crate::Faction::Crusader => "Cathedral",
        crate::Faction::Ayyubid => "Madrasa",
    }
}

pub fn hp_at(kind: BuildingKind, level: u8) -> i32 {
    structure_def(kind).hp * (1 + 3 * i32::from(level.max(1))) / 4
}

/// Pieces that may replace a stretch of the owner's wall.
pub fn joins_walls(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Stair | BuildingKind::Tower | BuildingKind::GreatTower | BuildingKind::Gatehouse
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_can_be_reached_from_a_bare_keep() {
        for &kind in BuildingKind::ALL {
            let mut seen = vec![kind];
            while let Some(next) = structure_def(*seen.last().unwrap()).requires {
                assert!(!seen.contains(&next), "{kind:?} requires itself");
                seen.push(next);
            }
        }
    }

    #[test]
    fn both_chains_run_from_the_ground_to_a_company() {
        let made = |g: Good| {
            BuildingKind::ALL
                .iter()
                .any(|&k| structure_def(k).recipe.is_some_and(|r| r.gives.0 == g))
        };
        assert!(made(Good::Flour) && made(Good::Food) && made(Good::Arms));
        let bread: i32 = [BuildingKind::Mill, BuildingKind::Bakery].iter().fold(10, |n, &k| {
            let r = structure_def(k).recipe.unwrap();
            n * r.gives.1 / r.takes.0.iter().sum::<i32>()
        });
        assert_eq!(bread, 20, "the chain doubles what a field gives");
    }

    #[test]
    fn every_company_but_the_levy_has_a_hall() {
        for &c in CompanyKind::ALL.iter().filter(|&&c| c != CompanyKind::Levy) {
            assert!(BuildingKind::ALL.iter().any(|&k| structure_def(k).raises.contains(&c)), "{c:?}");
        }
    }

    #[test]
    fn a_higher_wall_is_dearer_and_stronger() {
        assert_eq!(price_at(BuildingKind::Wall, 1).get(Good::Stone), 4);
        assert_eq!(price_at(BuildingKind::Wall, 2).get(Good::Stone), 7);
        assert_eq!((hp_at(BuildingKind::Wall, 1), hp_at(BuildingKind::Wall, 2)), (400, 700));
    }
}
