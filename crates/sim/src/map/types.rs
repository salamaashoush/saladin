use crate::biomes::Biome;
use crate::enums::u8_enum;
use crate::math::{Fx, V2};
use serde::{Deserialize, Serialize};

/// Side of the Keep's square footprint, which every seat is validated for.
pub const KEEP_FOOTPRINT: i32 = crate::scale::ground("keep").0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Tile {
    pub tx: i32,
    pub ty: i32,
}

impl Tile {
    pub const fn new(tx: i32, ty: i32) -> Tile {
        Tile { tx, ty }
    }

    pub fn under(p: V2) -> Tile {
        Tile::new(p.x.floor().to_num(), p.y.floor().to_num())
    }

    pub fn centre(self) -> V2 {
        let half = crate::fx!("0.5");
        V2::new(Fx::from_num(self.tx) + half, Fx::from_num(self.ty) + half)
    }

    pub fn step(self, dx: i32, dy: i32) -> Tile {
        Tile::new(self.tx + dx, self.ty + dy)
    }
}

/// What a mover travels on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Domain {
    Land,
    Sea,
}

u8_enum!(Theatre { Outremer = 0, Orontes = 1, Taurus = 2, Isles = 3 } default Outremer);

/// Everything needed to lay the same ground on every machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MapSpec {
    pub seed: u64,
    pub theatre: Theatre,
    pub players: u8,
}

u8_enum!(Facet { Flat = 0, Slope = 1, Scarp = 2, Crest = 3, Shore = 4, Bed = 5 } default Flat);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileInfo {
    pub cover: Biome,
    pub facet: Facet,
    pub province: u16,
    pub slope: Fx,
    pub soil: Fx,
    pub ore: Fx,
    pub rain: Fx,
    pub road: bool,
}

/// A connected body of ground or water within one movement domain.
pub type RegionId = u16;
pub const NO_REGION: RegionId = u16::MAX;

/// A starting place whose Keep is known to fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub keep: Tile,
    pub region: RegionId,
}

u8_enum!(NodeKind {
    Timber = 0, Stone = 1, Iron = 2, Gold = 3, Herd = 4, Fish = 5, Pitch = 6,
} default Timber);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeSeed {
    pub kind: NodeKind,
    pub pos: V2,
    pub amount: i32,
    /// Regained per economy tick; zero is finite.
    pub regen: i32,
}

u8_enum!(SiteKind { City = 0, Village = 1, Well = 2, Khan = 3 } default Village);

impl SiteKind {
    /// Whether houses and walls stand on the tile this far from the middle.
    /// The City is an octagon with a gate on each side that faces an axis.
    pub fn covers(self, dx: i32, dy: i32) -> bool {
        let (x, y) = (dx.abs(), dy.abs());
        match self {
            SiteKind::City => x.max(y) <= 6 && x + y <= 9,
            SiteKind::Village | SiteKind::Khan => x.max(y) <= 1,
            SiteKind::Well => false,
        }
    }

    /// Tiles from the middle to the outermost one that is built on.
    pub fn reach(self) -> i32 {
        match self {
            SiteKind::City => 6,
            SiteKind::Village | SiteKind::Khan => 1,
            SiteKind::Well => 0,
        }
    }
}

/// On a generated map nobody walks where the site `covers` the ground; a drawn
/// map is open wherever it is drawn open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteSeed {
    pub kind: SiteKind,
    pub at: Tile,
}

u8_enum!(GateKind {
    Gap = 0, Pass = 1, HighPass = 2, WaterGap = 3, Ford = 4, Bridge = 5, Ramp = 6, Strait = 7,
} default Gap);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Province {
    pub anchor: Tile,
}

/// A planned crossing between two provinces and the line that would close it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crossing {
    pub kind: GateKind,
    pub from: u16,
    pub to: u16,
    pub a: Tile,
    pub b: Tile,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapPlan {
    pub provinces: Vec<Province>,
    pub crossings: Vec<Crossing>,
    /// Province pairs joined by open ground.
    pub borders: Vec<(u16, u16)>,
    pub sites: Vec<SiteSeed>,
    pub roads: Vec<Vec<Tile>>,
    pub rivers: Vec<Vec<Tile>>,
}
