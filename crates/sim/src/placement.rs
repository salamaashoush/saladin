//! Whether a piece may stand somewhere, and why not. The ghost, the command and
//! the bot ask the same function.

use crate::farming::{TREES, WHEAT};
use crate::map::{GameMap, NodeKind, Tile};
use crate::math::{Fx, V2, dist2};
use crate::structures::{BuildingKind, Need, Pen, joins_walls, structure_def};
use crate::map::Domain;
use serde::{Deserialize, Serialize};

/// A town grows outward from what already stands.
pub const TOWN_REACH: Fx = crate::fx!("28");
/// How far a works may stand from the deposit it needs.
pub const DEPOSIT_REACH: Fx = crate::fx!("8");
/// Corners in one dragged line, tiles it may run for, and how thick it may be.
pub const LINE_CORNERS: usize = 16;
pub const LINE_TILES: usize = 256;
pub const LINE_THICK: u8 = 3;
/// Steepest bank that piles are driven into.
pub const BANK_SLOPE: Fx = crate::fx!("0.62");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fault {
    OffMap,
    BadGround,
    Occupied,
    PoorSoil,
    NeedsShore,
    NeedsStream,
    NeedsSeaBerth,
    NeedsDeposit(NodeKind),
    OutsideTown,
    NoWayIn,
    NotBuildable,
    OnlyOne,
    Requires(BuildingKind),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::OffMap => write!(f, "Beyond the edge of the map"),
            Fault::BadGround => write!(f, "The ground will not carry it"),
            Fault::Occupied => write!(f, "Something is in the way"),
            Fault::PoorSoil => write!(f, "Nothing grows here"),
            Fault::NeedsShore => write!(f, "Needs water beside it"),
            Fault::NeedsStream => write!(f, "Needs a river or a lake beside it"),
            Fault::NeedsSeaBerth => write!(f, "Needs the open sea beside it"),
            Fault::NeedsDeposit(kind) => write!(f, "Needs {kind:?} close by"),
            Fault::OutsideTown => write!(f, "Too far from your buildings"),
            Fault::NoWayIn => write!(f, "No way in"),
            Fault::NotBuildable => write!(f, "Cannot be built"),
            Fault::OnlyOne => write!(f, "A realm has only one"),
            Fault::Requires(kind) => write!(f, "Requires a {}", structure_def(*kind).label),
        }
    }
}

/// What already stands, as the asking player sees it.
pub trait Site {
    /// The piece covering a tile and whether it is his own.
    fn piece(&self, t: Tile) -> Option<(BuildingKind, bool)>;
    /// A resource deposit lies on the tile.
    fn deposit(&self, t: Tile) -> bool;
    fn has(&self, kind: BuildingKind) -> bool;
    /// Centres of his standing buildings.
    fn anchors(&self) -> &[V2];
}

/// Whether a new piece takes the place of an older one of the same owner.
pub fn replaces(new: BuildingKind, old: BuildingKind) -> bool {
    (joins_walls(new) && old == BuildingKind::Wall) || (old == BuildingKind::Road && new != BuildingKind::Road)
}

/// Tiles covered from corner `at`, turned by quarter turns.
pub fn covered(kind: BuildingKind, at: Tile, facing: u8) -> impl Iterator<Item = Tile> {
    let (w, d) = structure_def(kind).size;
    let (w, d) = if facing % 2 == 1 { (d, w) } else { (w, d) };
    (0..d).flat_map(move |y| (0..w).map(move |x| at.step(x, y)))
}

pub fn centre(kind: BuildingKind, at: Tile, facing: u8) -> V2 {
    let (w, d) = structure_def(kind).size;
    let (w, d) = if facing % 2 == 1 { (d, w) } else { (w, d) };
    V2::new(Fx::from_num(at.tx) + Fx::from_num(w) / 2, Fx::from_num(at.ty) + Fx::from_num(d) / 2)
}

/// Tiles sharing an edge with the footprint.
pub fn border(kind: BuildingKind, at: Tile, facing: u8) -> Vec<Tile> {
    let inside: Vec<Tile> = covered(kind, at, facing).collect();
    let mut out: Vec<Tile> = inside
        .iter()
        .flat_map(|t| [t.step(1, 0), t.step(-1, 0), t.step(0, 1), t.step(0, -1)])
        .filter(|t| !inside.contains(t))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Dry ground that falls to the water: too steep for a house, and the only
/// place for a jetty or a wheel, which stand on piles.
pub fn is_bank(map: &GameMap, t: Tile) -> bool {
    let info = map.tile(t);
    let wet = |(dx, dy): (i32, i32)| map.is_water(t.step(dx, dy));
    map.passable(Domain::Land, t)
        && crate::biomes::biome_def(info.cover).buildable
        && info.slope <= BANK_SLOPE
        && (-1..=1).flat_map(|y| (-1..=1).map(move |x| (x, y))).any(wet)
}

/// Whether the ground bears this kind of piece. Masons carry a curtain through a
/// ford or up a scarp, anywhere a man could walk, or no wall could ever close
/// round a town with a brook in it.
pub fn bears(map: &GameMap, kind: BuildingKind, t: Tile) -> bool {
    let def = structure_def(kind);
    map.buildable(t)
        || matches!(def.needs, Need::Shore | Need::Stream | Need::SeaBerth) && is_bank(map, t)
        || def.pen == Pen::Line && map.passable(Domain::Land, t)
}

/// Every reason a piece cannot stand here, in the order a player should hear.
pub fn check(map: &GameMap, site: &impl Site, kind: BuildingKind, at: Tile, facing: u8) -> Result<(), Fault> {
    let def = structure_def(kind);
    if kind == BuildingKind::Keep {
        return Err(Fault::NotBuildable);
    }
    if let Some(need) = def.requires.filter(|&k| !site.has(k)) {
        return Err(Fault::Requires(need));
    }
    let mut soil = Fx::ZERO;
    let mut tiles = 0;
    for t in covered(kind, at, facing) {
        if !map.contains(t) {
            return Err(Fault::OffMap);
        }
        if !bears(map, kind, t) {
            return Err(Fault::BadGround);
        }
        if site.deposit(t) || site.piece(t).is_some_and(|(old, own)| !(own && replaces(kind, old))) {
            return Err(Fault::Occupied);
        }
        soil += map.tile(t).soil;
        tiles += 1;
    }
    let middle = centre(kind, at, facing);
    let ring = border(kind, at, facing);
    match def.needs {
        Need::Nothing => {}
        Need::Fertile if soil / tiles < WHEAT.poorest => return Err(Fault::PoorSoil),
        Need::Rooted if soil / tiles < TREES.poorest => return Err(Fault::PoorSoil),
        Need::Fertile | Need::Rooted => {}
        Need::Stream if !ring.iter().any(|&t| map.is_fresh_water(t)) => return Err(Fault::NeedsStream),
        Need::Stream => {}
        Need::Shore if !ring.iter().any(|&t| map.is_water(t)) => return Err(Fault::NeedsShore),
        Need::Shore => {}
        Need::SeaBerth => {
            if berth(map, kind, at, facing).is_none() {
                return Err(Fault::NeedsSeaBerth);
            }
        }
        Need::Near(want) => {
            let reach = DEPOSIT_REACH * DEPOSIT_REACH;
            if !map.nodes().iter().any(|n| n.kind == want && dist2(n.pos, middle) <= reach) {
                return Err(Fault::NeedsDeposit(want));
            }
        }
    }
    let far = |a: &V2| dist2(*a, middle) > TOWN_REACH * TOWN_REACH;
    if kind != BuildingKind::Camp && site.anchors().iter().all(far) {
        return Err(Fault::OutsideTown);
    }
    let blocks = |t: Tile| {
        site.piece(t).is_some_and(|(k, _)| {
            !matches!(
                structure_def(k).footing,
                crate::structures::Footing::Open | crate::structures::Footing::Gate(_)
            )
        })
    };
    if !ring.iter().any(|&t| map.passable(Domain::Land, t) && !blocks(t)) {
        return Err(Fault::NoWayIn);
    }
    Ok(())
}

/// The way a waterside piece looks out: over the most water, and the way asked
/// for where that makes no difference. Every other piece looks where it is told.
pub fn fronting(map: &GameMap, kind: BuildingKind, at: Tile, facing: u8) -> u8 {
    let def = structure_def(kind);
    let wet = |t: Tile| match def.needs {
        Need::Shore => map.is_water(t),
        Need::Stream => map.is_fresh_water(t),
        Need::SeaBerth => map.is_water(t) && !map.is_fresh_water(t),
        _ => false,
    };
    let out = |f: u8| {
        let (x, y) = crate::fortress::STAIR_FOOT[usize::from(f % 4)];
        covered(kind, at, f).filter(|t| (1..=2).any(|k| wet(t.step(x * k, y * k)))).count()
    };
    (0..4u8).map(|n| (facing + n) % 4).max_by_key(|&f| (out(f), f == facing % 4)).unwrap_or(facing)
}

/// The sea tile a hull of this building launches on: lowest tile on the main sea.
pub fn berth(map: &GameMap, kind: BuildingKind, at: Tile, facing: u8) -> Option<Tile> {
    let sea = map.main_sea()?;
    border(kind, at, facing)
        .into_iter()
        .find(|t| map.region(Domain::Sea, t.centre()) == Some(sea) && map.point_clear(Domain::Sea, t.centre()))
}

/// Tiles of a dragged line through `corners`, `thick` wide, each once and in
/// drawing order. Steps are edge to edge, so a wall has no diagonal gaps.
pub fn line_tiles(corners: &[Tile], thick: u8) -> Vec<Tile> {
    let mut out: Vec<Tile> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let thick = i32::from(thick.clamp(1, LINE_THICK));
    let most = LINE_TILES * thick as usize;
    let mut put = |t: Tile, out: &mut Vec<Tile>| {
        if out.len() < most && seen.insert(t) {
            out.push(t);
        }
    };
    let mut stamp = |t: Tile, out: &mut Vec<Tile>| {
        for y in 0..thick {
            for x in 0..thick {
                put(t.step(x - thick / 2, y - thick / 2), out);
            }
        }
    };
    if let [only] = corners {
        stamp(*only, &mut out);
    }
    for pair in corners.windows(2) {
        let (mut at, to) = (pair[0], pair[1]);
        let (dx, dy) = (i64::from((to.tx - at.tx).abs()), i64::from((to.ty - at.ty).abs()));
        let (sx, sy) = ((to.tx - at.tx).signum(), (to.ty - at.ty).signum());
        stamp(at, &mut out);
        let (mut walked_x, mut walked_y) = (0i64, 0i64);
        while at != to && out.len() < most {
            // Step along whichever axis lags the ideal line.
            if (2 * walked_x + 1) * dy <= (2 * walked_y + 1) * dx && walked_x < dx || walked_y == dy {
                at.tx += sx;
                walked_x += 1;
            } else {
                at.ty += sy;
                walked_y += 1;
            }
            stamp(at, &mut out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jetty_runs_out_over_the_water() {
        let shores: [fn(i32, i32) -> bool; 4] = [|_, y| y > 6, |x, _| x > 6, |_, y| y < 5, |x, _| x < 5];
        for (way, shore) in shores.into_iter().enumerate() {
            let row = |y| (0..12).map(|x| if shore(x, y) { '~' } else { '.' }).collect::<String>() + "\n";
            let map = GameMap::from_ascii(&(0..12).map(row).collect::<String>());
            for asked in 0..4 {
                assert_eq!(fronting(&map, BuildingKind::Fishery, Tile::new(5, 5), asked), way as u8);
                assert_eq!(fronting(&map, BuildingKind::House, Tile::new(5, 5), asked), asked);
            }
        }
    }

    struct Town {
        pieces: Vec<(Tile, BuildingKind, bool)>,
        anchors: Vec<V2>,
    }

    impl Site for Town {
        fn piece(&self, t: Tile) -> Option<(BuildingKind, bool)> {
            self.pieces.iter().find(|p| p.0 == t).map(|p| (p.1, p.2))
        }
        fn deposit(&self, _: Tile) -> bool {
            false
        }
        fn has(&self, kind: BuildingKind) -> bool {
            kind != BuildingKind::PitchWorks
        }
        fn anchors(&self) -> &[V2] {
            &self.anchors
        }
    }

    fn town() -> Town {
        Town { pieces: Vec::new(), anchors: vec![Tile::new(4, 4).centre()] }
    }

    #[test]
    fn a_curtain_goes_where_a_man_can_and_nothing_else_does() {
        let map = GameMap::from_ascii("....^....#..\n....^....#..\n....^....#..\n....^....#..\n....^....#..");
        let ask = |k, x| check(&map, &town(), k, Tile::new(x, 2), 0);
        assert!(map.passable(Domain::Land, Tile::new(4, 2)) && !map.buildable(Tile::new(4, 2)));
        assert_eq!(ask(BuildingKind::Wall, 4), Ok(()));
        assert_eq!(ask(BuildingKind::Palisade, 4), Ok(()));
        assert_eq!(ask(BuildingKind::Tower, 4), Err(Fault::BadGround));
        assert_eq!(ask(BuildingKind::House, 3), Err(Fault::BadGround));
        assert_eq!(ask(BuildingKind::Wall, 9), Err(Fault::BadGround), "a cliff is wall enough");
    }

    #[test]
    fn each_refusal_names_its_own_reason() {
        let map = GameMap::from_ascii(
            "............\n............\n............\n............\n............\n............\n\
             dddddd......\ndddddd.....~\ndddddd..==.~\ndddddd..==.~\n##.........~\n#.#........~",
        );
        let mut t = town();
        let ask = |t: &Town, k, x, y| check(&map, t, k, Tile::new(x, y), 0);
        assert_eq!(ask(&t, BuildingKind::House, 5, 1), Ok(()));
        assert_eq!(ask(&t, BuildingKind::Keep, 5, 1), Err(Fault::NotBuildable));
        assert_eq!(ask(&t, BuildingKind::House, 11, 1), Err(Fault::OffMap));
        assert_eq!(ask(&t, BuildingKind::House, 0, 10), Err(Fault::BadGround));
        assert_eq!(ask(&t, BuildingKind::Farm, 0, 6), Err(Fault::PoorSoil));
        assert_eq!(ask(&t, BuildingKind::Fishery, 5, 1), Err(Fault::NeedsShore));
        assert_eq!(ask(&t, BuildingKind::Fishery, 6, 8), Ok(()));
        assert_eq!(ask(&t, BuildingKind::PitchWorks, 5, 1), Err(Fault::NeedsDeposit(NodeKind::Pitch)));
        assert_eq!(ask(&t, BuildingKind::PitchTrench, 5, 1), Err(Fault::Requires(BuildingKind::PitchWorks)));
        t.pieces.push((Tile::new(5, 1), BuildingKind::House, true));
        assert_eq!(ask(&t, BuildingKind::House, 5, 1), Err(Fault::Occupied));
        t.anchors.clear();
        assert_eq!(ask(&t, BuildingKind::House, 7, 1), Err(Fault::OutsideTown));
        assert_eq!(ask(&t, BuildingKind::Camp, 7, 1), Ok(()), "a camp is planted in the field");
    }

    #[test]
    fn a_harbour_wants_the_sea_and_not_a_pond() {
        let map = GameMap::from_ascii(
            "......~~\n......~~\n......~~\n......~~\n==....~~\n==....~~\n......~~\n......~~",
        );
        let t = town();
        assert_eq!(check(&map, &t, BuildingKind::Harbour, Tile::new(3, 1), 0), Ok(()));
        assert_eq!(check(&map, &t, BuildingKind::Harbour, Tile::new(2, 4), 0), Err(Fault::NeedsSeaBerth));
    }

    #[test]
    fn towers_slot_into_the_owners_wall_and_nobody_elses() {
        let map = GameMap::from_ascii(&"........\n".repeat(8));
        let mut t = town();
        let wall = Tile::new(3, 3);
        t.pieces.push((wall, BuildingKind::Wall, true));
        assert_eq!(check(&map, &t, BuildingKind::Tower, wall, 0), Ok(()));
        assert_eq!(check(&map, &t, BuildingKind::House, wall, 0), Err(Fault::Occupied));
        t.pieces[0].2 = false;
        assert_eq!(check(&map, &t, BuildingKind::Tower, wall, 0), Err(Fault::Occupied));
    }

    #[test]
    fn a_dragged_wall_has_no_diagonal_gaps_and_no_doubles() {
        for (tx, ty) in [(9, 0), (0, 9), (9, 4), (-7, 9), (5, -5), (0, 0)] {
            let line = line_tiles(&[Tile::new(0, 0), Tile::new(tx, ty)], 1);
            assert_eq!(line.first(), Some(&Tile::new(0, 0)));
            assert_eq!(line.last(), Some(&Tile::new(tx, ty)));
            for w in line.windows(2) {
                assert_eq!((w[0].tx - w[1].tx).abs() + (w[0].ty - w[1].ty).abs(), 1, "{line:?}");
            }
        }
        let bent = line_tiles(&[Tile::new(0, 0), Tile::new(5, 0), Tile::new(5, 5)], 3);
        let unique: std::collections::BTreeSet<_> = bent.iter().collect();
        assert_eq!(unique.len(), bent.len());
        assert!(line_tiles(&[Tile::new(0, 0), Tile::new(9999, 0)], 3).len() <= LINE_TILES * 3);
        let ring = [(0, 0), (30, 0), (30, 30), (0, 30), (0, 0)].map(|(x, y)| Tile::new(x, y));
        for thick in 1..=LINE_THICK {
            let round = line_tiles(&ring, thick);
            assert!((1..30).all(|y| round.contains(&Tile::new(0, y))), "a ring {thick} thick does not close");
        }
    }
}
