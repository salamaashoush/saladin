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
    /// What the tile has to give.
    fn deposit(&self, t: Tile) -> Option<NodeKind>;
    fn has(&self, kind: BuildingKind) -> bool;
    /// Centres of his standing buildings.
    fn anchors(&self) -> &[V2];
}

/// Whether a new piece takes the place of an older one of the same owner.
pub fn replaces(new: BuildingKind, old: BuildingKind) -> bool {
    use BuildingKind as B;
    (joins_walls(new) || new == B::Wall && old == B::Palisade) && matches!(old, B::Wall | B::Palisade)
        || new == B::GreatTower && old == B::Tower
        || old == B::Road && new != B::Road
}

/// Tiles covered from corner `at`, turned by quarter turns.
/// A footprint as it lies on the map once the piece has been turned.
pub fn turned((w, d): (i32, i32), facing: u8) -> (i32, i32) {
    if facing % 2 == 1 { (d, w) } else { (w, d) }
}

pub fn covered(kind: BuildingKind, at: Tile, facing: u8) -> impl Iterator<Item = Tile> {
    let (w, d) = turned(structure_def(kind).size, facing);
    (0..d).flat_map(move |y| (0..w).map(move |x| at.step(x, y)))
}

pub fn centre(kind: BuildingKind, at: Tile, facing: u8) -> V2 {
    let (w, d) = turned(structure_def(kind).size, facing);
    V2::new(Fx::from_num(at.tx) + Fx::from_num(w) / 2, Fx::from_num(at.ty) + Fx::from_num(d) / 2)
}

/// From the middle of a piece to the furthest of its sides.
pub fn half(kind: BuildingKind) -> Fx {
    let (w, d) = structure_def(kind).size;
    Fx::from_num(w.max(d)) / 2
}

/// The corner tile of a piece whose middle stands on `on`.
pub fn astride(kind: BuildingKind, on: Tile, facing: u8) -> Tile {
    let (w, d) = turned(structure_def(kind).size, facing);
    on.step(-(w / 2), -(d / 2))
}

/// Whether a tile of a gate is its passage; the rest is the masonry beside it.
pub fn is_passage(kind: BuildingKind, at: Tile, facing: u8, t: Tile) -> bool {
    Tile::under(centre(kind, at, facing)) == t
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

/// The way round a footprint, tile by tile and through its corners.
#[derive(Clone, Copy, Debug)]
pub struct Round {
    first: Tile,
    /// Steps along each of two sides.
    sides: (i32, i32),
}

impl Round {
    pub fn of(kind: BuildingKind, at: Tile, facing: u8) -> Round {
        let (w, d) = turned(structure_def(kind).size, facing);
        Round { first: at.step(-1, -1), sides: (w + 1, d + 1) }
    }

    pub fn steps(&self) -> i32 {
        2 * (self.sides.0 + self.sides.1)
    }

    pub fn tile(&self, n: i32) -> Tile {
        let (w, d) = self.sides;
        let n = n.rem_euclid(self.steps());
        let (x, y) = match n {
            _ if n < w => (n, 0),
            _ if n < w + d => (w, n - w),
            _ if n < 2 * w + d => (2 * w + d - n, d),
            _ => (0, self.steps() - n),
        };
        self.first.step(x, y)
    }

    pub fn is_corner(&self, n: i32) -> bool {
        let (w, d) = self.sides;
        [0, w, w + d, 2 * w + d].contains(&n.rem_euclid(self.steps()))
    }

    /// Which of its tiles this is.
    pub fn find(&self, t: Tile) -> Option<i32> {
        let (w, d) = self.sides;
        let (x, y) = (t.tx - self.first.tx, t.ty - self.first.ty);
        match (x, y) {
            _ if !(0..=w).contains(&x) || !(0..=d).contains(&y) => None,
            (x, 0) => Some(x),
            (x, y) if x == w => Some(w + y),
            (x, y) if y == d => Some(2 * w + d - x),
            (0, y) => Some(self.steps() - y),
            _ => None,
        }
    }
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

/// Whether what nature left there lets this kind of piece stand. Nobody digs hard
/// by a boulder, or it would come down on him.
fn cleared(site: &impl Site, kind: BuildingKind, t: Tile) -> bool {
    let rock = |t: Tile| matches!(site.deposit(t), Some(NodeKind::Stone | NodeKind::Iron | NodeKind::Gold));
    let digs = matches!(kind, BuildingKind::Ditch | BuildingKind::PitchTrench);
    site.deposit(t).is_none() && !(digs && (-1..=1).any(|y| (-1..=1).any(|x| rock(t.step(x, y)))))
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
        if !cleared(site, kind, t) || site.piece(t).is_some_and(|(old, own)| !(own && replaces(kind, old))) {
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

/// The same line where the ground may fail it. Of a step aslant either tile will
/// do, so where the one it would take holds nothing it takes the other, and a
/// wall along a river bank is one wall and not a row of single stones.
pub fn line_on(corners: &[Tile], thick: u8, holds: impl Fn(Tile) -> bool) -> Vec<Tile> {
    let mut out = line_tiles(corners, thick);
    if thick > 1 {
        return out;
    }
    for i in 1..out.len().saturating_sub(1) {
        let (a, t, b) = (out[i - 1], out[i], out[i + 1]);
        let other = Tile::new(a.tx + b.tx - t.tx, a.ty + b.ty - t.ty);
        let steps = (a.tx - b.tx).abs() == 1 && (a.ty - b.ty).abs() == 1;
        if steps && !holds(t) && holds(other) && !out.contains(&other) {
            out[i] = other;
        }
    }
    out
}

/// Where a line drawn through `corners` comes to stand.
pub fn laid(map: &GameMap, site: &impl Site, kind: BuildingKind, corners: &[Tile], thick: u8) -> Vec<Tile> {
    line_on(corners, thick, |t| map.contains(t) && bears(map, kind, t) && cleared(site, kind, t))
}

/// Tiles from tower to tower along a drawn curtain: a bowshot covers the wall
/// between two of them from both sides.
pub const TOWER_EVERY: usize = crate::scale::tiles("tower_every") as usize;
/// Nearer than this to another tower or a gate, corner to corner, no second one is
/// put: there would be less wall between them than half a tower.
pub(crate) const TOWER_APART: i32 = TOWER + TOWER / 2 + 1;
pub(crate) const TOWER: i32 = crate::scale::ground("tower").0;

/// Corners of a line pulled by hand from one tile to another: straight where it
/// was meant to be, else with one square bend. `firm` keeps the very end, which
/// has met another wall. `turned` takes the short way first.
pub fn squared(from: Tile, to: Tile, turned: bool, firm: bool) -> Vec<Tile> {
    let long_x = (to.tx - from.tx).abs() >= (to.ty - from.ty).abs();
    bent(from, to, long_x != turned, firm)
}

/// The same, saying outright whether it sets off along x.
pub fn bent(from: Tile, to: Tile, x_first: bool, firm: bool) -> Vec<Tile> {
    let (dx, dy) = ((to.tx - from.tx).abs(), (to.ty - from.ty).abs());
    let long_x = dx >= dy;
    let (long, short) = if long_x { (dx, dy) } else { (dy, dx) };
    if short == 0 || !firm && short * 6 <= long {
        return vec![from, if long_x { Tile::new(to.tx, from.ty) } else { Tile::new(from.tx, to.ty) }];
    }
    let bend = if x_first { Tile::new(to.tx, from.ty) } else { Tile::new(from.tx, to.ty) };
    vec![from, bend, to]
}

/// Corners of a line that takes the slant: one leg even in both ways and one
/// straight one, in place of a wavering line at any angle between. Near enough to
/// either alone it is that alone, unless it is `firm`.
pub fn slanted(from: Tile, to: Tile, slant_first: bool, firm: bool) -> Vec<Tile> {
    let (x, y) = (to.tx - from.tx, to.ty - from.ty);
    let (long, short) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
    if short == 0 || !firm && short * 6 <= long {
        return bent(from, to, true, firm);
    }
    let even = (x.signum() * short, y.signum() * short);
    if long == short || !firm && (long - short) * 6 <= long {
        return vec![from, from.step(even.0, even.1)];
    }
    let bend = if slant_first { from.step(even.0, even.1) } else { to.step(-even.0, -even.1) };
    vec![from, bend, to]
}

/// Whether a piece carries a curtain on.
pub fn is_curtain(kind: BuildingKind) -> bool {
    use BuildingKind as B;
    matches!(kind, B::Wall | B::Palisade | B::Tower | B::GreatTower | B::Gatehouse)
}

fn own_curtain(site: &impl Site, t: Tile) -> bool {
    site.piece(t).is_some_and(|(k, own)| own && is_curtain(k))
}

/// Quarter turns that look away from `home` along one axis.
fn outward(at: V2, home: V2, along_y: bool) -> u8 {
    match (along_y, at.x >= home.x, at.y >= home.y) {
        (false, _, true) => 0,
        (false, _, false) => 2,
        (true, true, _) => 1,
        (true, false, _) => 3,
    }
}

/// Where the towers of a drawn curtain stand: at its ends, at every bend and at
/// even distances between, astride it.
pub fn towers_along(map: &GameMap, site: &impl Site, corners: &[Tile]) -> Vec<Tile> {
    let tiles = line_tiles(corners, 1);
    let mut marks: Vec<usize> = corners.iter().filter_map(|c| tiles.iter().position(|t| t == c)).collect();
    if corners.len() > 2 && corners.first() == corners.last() {
        // Drawn all the way round: the last side ends where the first began.
        marks.push(tiles.len());
    }
    marks.sort_unstable();
    marks.dedup();
    let between: Vec<usize> = marks
        .windows(2)
        .flat_map(|w| {
            let parts = (w[1] - w[0]).div_ceil(TOWER_EVERY).max(1);
            (1..parts).map(move |k| w[0] + (w[1] - w[0]) * k / parts)
        })
        .collect();
    marks.extend(between);
    let mut out: Vec<Tile> = Vec::new();
    for t in marks.into_iter().map(|m| tiles[m % tiles.len()]) {
        let at = astride(BuildingKind::Tower, t, 0);
        let near = |o: Tile| (o.tx - at.tx).abs().max((o.ty - at.ty).abs()) < TOWER_APART;
        let taken = (-TOWER_APART..=TOWER_APART).flat_map(|y| (-TOWER_APART..=TOWER_APART).map(move |x| at.step(x, y))).any(|t| {
            let strong = |k| matches!(k, BuildingKind::Tower | BuildingKind::GreatTower | BuildingKind::Gatehouse);
            site.piece(t).is_some_and(|(k, own)| own && strong(k))
        });
        if !taken && !out.iter().any(|&o| near(o)) && check(map, site, BuildingKind::Tower, at, 0).is_ok() {
            out.push(at);
        }
    }
    out
}

const HALF: Fx = crate::fx!("0.5");
/// How far from the hand a piece is drawn to the place it belongs: a tile past
/// its own edge.
fn pull(kind: BuildingKind) -> Fx {
    half(kind) + Fx::ONE
}

/// The place meant by a hand that holds this piece by its middle at `at`: a gate,
/// a tower or a stair goes to the wall and turns with it, and anything else gives
/// way a little to what stands there. `None` when there is nothing better near.
pub fn fit(map: &GameMap, site: &impl Site, kind: BuildingKind, at: V2, facing: u8, home: V2) -> Option<(Tile, u8)> {
    let pull = pull(kind);
    let reach = pull.to_num::<i32>() + 1;
    let under = |facing: u8| {
        let middle = centre(kind, Tile::new(0, 0), facing);
        Tile::under(V2::new(at.x - middle.x + HALF, at.y - middle.y + HALF))
    };
    let around = |t: Tile| (-reach..=reach).flat_map(move |y| (-reach..=reach).map(move |x| t.step(x, y)));
    let mut best: Option<(Fx, Tile, u8)> = None;
    let offer = |best: &mut Option<(Fx, Tile, u8)>, worse: Fx, t: Tile, facing: u8| {
        let far = dist2(centre(kind, t, facing), at) + worse;
        if far <= pull * pull + worse
            && best.is_none_or(|b| (far, t, facing) < b)
            && check(map, site, kind, t, facing).is_ok()
        {
            *best = Some((far, t, facing));
        }
    };
    let wall = |t: Tile| own_curtain(site, t);
    match kind {
        BuildingKind::Gatehouse => {
            for along_y in [false, true] {
                for t in around(under(u8::from(along_y))) {
                    let (x, y) = if along_y { (0, 1) } else { (1, 0) };
                    let wide = structure_def(kind).size.0;
                    let ends = [t.step(-x, -y), t.step(wide * x, wide * y)];
                    let joined = ends.iter().filter(|&&e| wall(e)).count();
                    let covers = covered(kind, t, u8::from(along_y)).filter(|&c| wall(c)).count();
                    if joined + covers >= 2 && joined > 0 {
                        let facing = outward(centre(kind, t, u8::from(along_y)), home, along_y);
                        offer(&mut best, Fx::from_num(2 - joined) * pull, t, facing);
                    }
                }
            }
        }
        BuildingKind::Tower | BuildingKind::GreatTower => {
            for t in around(under(0)) {
                let astride = wall(Tile::under(centre(kind, t, 0)));
                if astride || covered(kind, t, 0).any(wall) {
                    // Astride the wall it stands out both ways, to sweep its foot.
                    offer(&mut best, if astride { Fx::ZERO } else { Fx::ONE }, t, facing);
                }
            }
        }
        BuildingKind::Stair => {
            for t in around(under(0)) {
                for f in 0..4u8 {
                    let (x, y) = crate::fortress::STAIR_FOOT[usize::from(f)];
                    let top = t.step(-x, -y);
                    let up = site.piece(top).is_some_and(|(k, own)| own && matches!(k, BuildingKind::Wall));
                    if up && !wall(t) && site.piece(t.step(x, y)).is_none() {
                        let within = dist2(t.centre(), home) < dist2(top.centre(), home);
                        offer(&mut best, if within { Fx::ZERO } else { Fx::from_num(3) }, t, f);
                    }
                }
            }
        }
        _ => {}
    }
    if best.is_none() {
        let t = under(facing);
        let hopeless = |f| matches!(f, Fault::Requires(_) | Fault::NotBuildable | Fault::OnlyOne | Fault::OffMap);
        match check(map, site, kind, t, facing) {
            Err(f) if !hopeless(f) => around(t).for_each(|t| offer(&mut best, Fx::ZERO, t, facing)),
            _ => return None,
        }
    }
    best.map(|(_, t, facing)| (t, facing))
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
        nature: Vec<(Tile, NodeKind)>,
    }

    impl Site for Town {
        fn piece(&self, t: Tile) -> Option<(BuildingKind, bool)> {
            self.pieces.iter().find(|p| p.0 == t).map(|p| (p.1, p.2))
        }
        fn deposit(&self, t: Tile) -> Option<NodeKind> {
            self.nature.iter().find(|n| n.0 == t).map(|n| n.1)
        }
        fn has(&self, kind: BuildingKind) -> bool {
            kind != BuildingKind::PitchWorks
        }
        fn anchors(&self) -> &[V2] {
            &self.anchors
        }
    }

    fn town() -> Town {
        Town { pieces: Vec::new(), anchors: vec![Tile::new(4, 4).centre()], nature: Vec::new() }
    }

    fn curtain(tiles: impl IntoIterator<Item = Tile>) -> Town {
        Town { pieces: tiles.into_iter().map(|t| (t, BuildingKind::Wall, true)).collect(), ..town() }
    }

    #[test]
    fn a_line_pulled_by_hand_has_one_square_bend_at_most() {
        let t = Tile::new;
        assert_eq!(squared(t(2, 2), t(20, 4), false, false), [t(2, 2), t(20, 2)], "a slip of the hand");
        assert_eq!(squared(t(2, 2), t(20, 4), false, true), [t(2, 2), t(20, 2), t(20, 4)], "it has met a wall there");
        assert_eq!(squared(t(2, 2), t(12, 9), false, false), [t(2, 2), t(12, 2), t(12, 9)]);
        assert_eq!(squared(t(2, 2), t(12, 9), true, false), [t(2, 2), t(2, 9), t(12, 9)]);
        assert_eq!(squared(t(5, 5), t(5, 5), false, false), [t(5, 5), t(5, 5)]);
    }

    #[test]
    fn a_gate_turns_with_the_wall_and_looks_out() {
        let map = GameMap::from_ascii(&(".".repeat(20) + "\n").repeat(20));
        let home = Tile::new(8, 8).centre();
        let near = V2::new(Fx::from_num(8), crate::fx!("3.9"));
        let north = curtain((2..16).map(|x| Tile::new(x, 3)));
        let (at, facing) = fit(&map, &north, BuildingKind::Gatehouse, near, 1, home).unwrap();
        assert_eq!((at.ty, facing), (3, 2));
        let east = curtain((2..16).map(|y| Tile::new(13, y)));
        let near = V2::new(crate::fx!("12.4"), Fx::from_num(8));
        let (at, facing) = fit(&map, &east, BuildingKind::Gatehouse, near, 0, home).unwrap();
        assert_eq!((at.tx, facing), (13, 1));
        // An opening left in a wall is where its gate belongs.
        let gap = 7..7 + structure_def(BuildingKind::Gatehouse).size.0;
        let open = curtain((2..16).filter(|x| !gap.contains(x)).map(|x| Tile::new(x, 3)));
        let near = V2::new(Fx::from_num(7), Fx::from_num(4));
        assert_eq!(fit(&map, &open, BuildingKind::Gatehouse, near, 0, home), Some((Tile::new(7, 3), 2)));
    }

    #[test]
    fn a_tower_stands_astride_the_wall_and_a_stair_behind_it() {
        let map = GameMap::from_ascii(&(".".repeat(20) + "\n").repeat(20));
        let home = Tile::new(8, 12).centre();
        let wall = curtain((2..16).map(|x| Tile::new(x, 5)));
        let near = V2::new(Fx::from_num(9), crate::fx!("5.5"));
        let (at, _) = fit(&map, &wall, BuildingKind::Tower, near, 0, home).unwrap();
        assert_eq!(at.ty, 4);
        let (at, facing) = fit(&map, &wall, BuildingKind::Stair, near, 3, home).unwrap();
        assert_eq!((at.ty, facing), (6, 0));
    }

    #[test]
    fn a_house_gives_way_to_what_stands_there() {
        let map = GameMap::from_ascii(&(".".repeat(20) + "\n").repeat(20));
        let t = curtain([Tile::new(6, 6)]);
        let (at, _) = fit(&map, &t, BuildingKind::House, Tile::new(6, 6).centre(), 0, V2::ZERO).unwrap();
        assert!(covered(BuildingKind::House, at, 0).all(|c| c != Tile::new(6, 6)));
        assert_eq!(fit(&map, &t, BuildingKind::House, Tile::new(12, 6).centre(), 0, V2::ZERO), None);
    }

    #[test]
    fn towers_of_a_curtain_stand_at_its_bends_and_a_bowshot_apart() {
        let map = GameMap::from_ascii(&(".".repeat(40) + "\n").repeat(40));
        let t = Tile::new;
        let far = Town { anchors: vec![t(4, 4).centre(), t(25, 4).centre(), t(25, 25).centre()], ..town() };
        let corners = [t(4, 4), t(30, 4), t(30, 20)];
        let towers = towers_along(&map, &far, &corners);
        assert_eq!(towers.len(), 6, "{towers:?}");
        let line = line_tiles(&corners, 1);
        for at in towers {
            assert!(line.contains(&Tile::under(centre(BuildingKind::Tower, at, 0))), "{at:?} is not astride the wall");
        }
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
    fn nobody_digs_hard_by_a_boulder() {
        let map = GameMap::from_ascii(&(".".repeat(20) + "\n").repeat(20));
        let t = Tile::new;
        let site = Town { nature: vec![(t(8, 8), NodeKind::Stone), (t(16, 8), NodeKind::Timber)], ..town() };
        let may = |kind, at| check(&map, &site, kind, at, 0);
        assert_eq!(may(BuildingKind::Ditch, t(9, 9)), Err(Fault::Occupied));
        assert_eq!(may(BuildingKind::Ditch, t(10, 8)), Ok(()));
        assert_eq!(may(BuildingKind::Wall, t(9, 9)), Ok(()), "a wall may lean on it");
        assert_eq!(may(BuildingKind::Ditch, t(17, 8)), Ok(()), "a tree is no boulder");
        // A slanting line takes the other tile of the step.
        let line = laid(&map, &site, BuildingKind::Wall, &[t(6, 7), t(9, 10)], 1);
        assert!(!line.contains(&t(8, 8)), "{line:?}");
        assert!(line.windows(2).all(|w| (w[0].tx - w[1].tx).abs() + (w[0].ty - w[1].ty).abs() == 1), "{line:?}");
    }

    #[test]
    fn a_wall_along_a_bank_steps_where_the_ground_holds() {
        let holds = |t: Tile| t.ty <= t.tx;
        let line = line_on(&[Tile::new(0, 0), Tile::new(8, 8)], 1, holds);
        assert!(line.iter().all(|&t| holds(t)), "{line:?}");
        let above = line_on(&[Tile::new(0, 0), Tile::new(8, 8)], 1, |t| t.ty >= t.tx);
        assert!(above.iter().all(|t| t.ty >= t.tx), "{above:?}");
        for w in line.windows(2).chain(above.windows(2)) {
            assert_eq!((w[0].tx - w[1].tx).abs() + (w[0].ty - w[1].ty).abs(), 1, "{line:?} {above:?}");
        }
        // Straight into the water it runs on, for the gap to be seen.
        let straight = line_on(&[Tile::new(0, 0), Tile::new(0, 4)], 1, holds);
        assert_eq!(straight, line_tiles(&[Tile::new(0, 0), Tile::new(0, 4)], 1));
    }

    #[test]
    fn a_slanting_line_is_one_even_leg_and_one_straight() {
        let t = Tile::new;
        for (x, y) in [(6, 11), (-6, 11), (11, -6), (-11, -6), (9, 9), (12, 1), (0, 7), (10, 9)] {
            for first in [true, false] {
                let line = slanted(t(3, 3), t(3 + x, 3 + y), first, true);
                assert_eq!((line[0], line[line.len() - 1]), (t(3, 3), t(3 + x, 3 + y)));
                for w in line.windows(2) {
                    let (a, b) = ((w[1].tx - w[0].tx).abs(), (w[1].ty - w[0].ty).abs());
                    assert!(a == b || a == 0 || b == 0, "{line:?}");
                }
            }
        }
        assert_eq!(slanted(t(0, 0), t(6, 11), true, false), [t(0, 0), t(6, 6), t(6, 11)]);
        assert_eq!(slanted(t(0, 0), t(6, 11), false, false), [t(0, 0), t(0, 5), t(6, 11)]);
        assert_eq!(slanted(t(0, 0), t(12, 11), true, false), [t(0, 0), t(11, 11)]);
        assert_eq!(slanted(t(0, 0), t(12, 1), true, false), [t(0, 0), t(12, 0)]);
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

    #[test]
    fn the_way_round_a_house_goes_from_neighbour_to_neighbour() {
        for kind in [BuildingKind::House, BuildingKind::Gatehouse, BuildingKind::Keep] {
            for facing in 0..2 {
                let (at, sides) = (Tile::new(20, 30), border(kind, Tile::new(20, 30), facing));
                let round = Round::of(kind, at, facing);
                for n in 0..round.steps() {
                    let (t, next) = (round.tile(n), round.tile(n + 1));
                    assert_eq!((t.tx - next.tx).abs() + (t.ty - next.ty).abs(), 1);
                    assert_eq!(round.find(t), Some(n));
                    assert_eq!(sides.contains(&t), !round.is_corner(n));
                }
                assert_eq!(round.find(at), None);
            }
        }
    }
}
