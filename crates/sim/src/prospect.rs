//! What a place is worth to a building. The town works by these numbers and the
//! ghost shows them, so what a player is promised is what he gets.

use crate::farming::{WATERED, husbandry, watered};
use crate::fishing;
use crate::flow::TILE;
use crate::fortress::{FIRE_REACH, catches};
use crate::goods::Good;
use crate::map::{GameMap, NodeKind, Tile};
use crate::math::{Fx, V2, dist2};
use crate::mood::{SERVICE_REACH, SERVICES};
use crate::placement;
use crate::structures::{BuildingKind, structure_def};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Tiles between a workshop and a store that make them one yard, and what that
/// adds to its pace in hundredths.
pub const YARD: i32 = 2;
pub const YARD_PCT: i32 = 25;
/// Smoke and stench carry this many tiles, from middle to middle.
pub const FOUL_REACH: Fx = crate::fx!("7");
/// Deposits this near a depot are its own.
pub const DEPOT_REACH: Fx = crate::fx!("12");

/// Trades nobody wants under his window.
pub fn fouls(kind: BuildingKind) -> bool {
    matches!(kind, BuildingKind::Smithy | BuildingKind::PitchWorks | BuildingKind::Stable | BuildingKind::Fishery)
}

/// Hundredths a mill gains or loses by standing higher or lower than the land
/// around it.
pub fn wind_pct(map: &GameMap, at: V2) -> i32 {
    const RING: [(i32, i32); 8] = [(8, 0), (-8, 0), (0, 8), (0, -8), (6, 6), (-6, 6), (6, -6), (-6, -6)];
    let ring: Fx = RING.iter().map(|&(x, y)| map.ground(at.add(V2::new(Fx::from_num(x), Fx::from_num(y))))).sum();
    ((map.ground(at) - ring / 8) * 60).round().to_num::<i32>().clamp(-20, 60)
}

/// Hundredths more in every load dug where the rock is rich.
pub fn vein_pct(map: &GameMap, kind: NodeKind, at: Tile) -> i32 {
    if !matches!(kind, NodeKind::Stone | NodeKind::Iron | NodeKind::Gold) {
        return 0;
    }
    (map.tile(at).ore * 250).round().to_num::<i32>().clamp(0, 100)
}

/// Whether two footprints leave no more than a yard between them.
pub fn one_yard(a: (BuildingKind, Tile, u8), b: (BuildingKind, Tile, u8)) -> bool {
    apart(a, b) <= YARD
}

/// Tiles left free between two footprints.
fn apart(a: (BuildingKind, Tile, u8), b: (BuildingKind, Tile, u8)) -> i32 {
    let span = |(kind, at, facing): (BuildingKind, Tile, u8)| {
        let (w, d) = structure_def(kind).size;
        let (w, d) = if facing % 2 == 1 { (d, w) } else { (w, d) };
        (at.tx, at.ty, at.tx + w, at.ty + d)
    };
    let (a, b) = (span(a), span(b));
    let gap = |lo: i32, hi: i32| (lo - hi).max(0);
    gap(a.0, b.2).max(gap(b.0, a.2)).max(gap(a.1, b.3)).max(gap(b.1, a.3))
}

/// Every tile within `limit` of the nearest of `from`, with its cost.
pub fn around(from: &[Tile], limit: u32, cost: impl Fn(Tile) -> Option<u32>) -> Vec<(Tile, u32)> {
    let Some(&first) = from.first() else { return Vec::new() };
    // No step is cheaper than half a plain tile, so this window holds them all.
    let reach = (2 * limit / TILE) as i32 + 8;
    let side = 2 * reach + 1;
    let slot = |t: Tile| {
        let (x, y) = (t.tx - first.tx + reach, t.ty - first.ty + reach);
        (x >= 0 && y >= 0 && x < side && y < side).then_some((y * side + x) as usize)
    };
    let mut best = vec![u32::MAX; (side * side) as usize];
    let mut open: BinaryHeap<Reverse<(u32, Tile)>> = BinaryHeap::new();
    for &t in from {
        if let Some(i) = slot(t).filter(|_| cost(t).is_some()) {
            best[i] = 0;
            open.push(Reverse((0, t)));
        }
    }
    let mut out = Vec::new();
    while let Some(Reverse((d, t))) = open.pop() {
        if slot(t).is_none_or(|i| best[i] != d) {
            continue;
        }
        out.push((t, d));
        let Some(here) = cost(t) else { continue };
        for (x, y) in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)] {
            let to = t.step(x, y);
            let (Some(i), Some(there)) = (slot(to), cost(to)) else { continue };
            let slant = x != 0 && y != 0;
            if slant && (cost(t.step(x, 0)).is_none() || cost(t.step(0, y)).is_none()) {
                continue;
            }
            let d = d + if slant { (here + there) * 181 / 256 } else { (here + there) / 2 };
            if d <= limit && d < best[i] {
                best[i] = d;
                open.push(Reverse((d, to)));
            }
        }
    }
    out
}

/// One of the player's buildings, standing or drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Neighbour {
    pub kind: BuildingKind,
    pub at: Tile,
    pub facing: u8,
}

impl Neighbour {
    fn centre(&self) -> V2 {
        placement::centre(self.kind, self.at, self.facing)
    }
}

/// One reason a place is better or worse than another, with its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// What one harvest gives, and hundredths of what common ground bears.
    Harvest { good: Good, crop: i32, pct: i32 },
    /// A wheel's water reaches it, or this many plots nothing waters yet.
    Watered,
    Waters(i32),
    Wind(i32),
    /// Beside a store, or how far the nearest is, in tiles walked.
    Yard(i32),
    Carry { tiles: i32, seconds: i32 },
    /// Deposits a depot would serve, and how much richer than common.
    Deposits { good: Good, count: i32, pct: i32 },
    /// Schools the boats can row to, and food a minute from a full crew.
    Schools { count: i32, food: i32 },
    /// Homes this would serve that nothing of its kind serves yet, and those
    /// under its smoke.
    Serves(i32),
    Fouls(i32),
    /// Which services a home would have.
    Served(BuildingKind),
    Unserved(BuildingKind),
    Fouled(BuildingKind),
    /// Timber so near, in dry country, that one fire would take them all.
    Tinder(i32),
}

impl Effect {
    /// Good news, bad news or neither, for its colour.
    pub fn tone(&self) -> i32 {
        match *self {
            Effect::Harvest { pct, .. } => (pct - 100).signum(),
            Effect::Wind(pct) => pct.signum(),
            Effect::Yard(_) | Effect::Served(_) | Effect::Watered => 1,
            Effect::Waters(n) => if n > 0 { 1 } else { -1 },
            Effect::Carry { tiles, .. } => if tiles > 12 { -1 } else { 0 },
            Effect::Deposits { pct, .. } => i32::from(pct >= 25),
            Effect::Schools { count, .. } => if count > 0 { 1 } else { -1 },
            Effect::Serves(n) => n.signum(),
            Effect::Fouls(_) | Effect::Fouled(_) | Effect::Unserved(_) | Effect::Tinder(_) => -1,
        }
    }
}

impl std::fmt::Display for Effect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = |k: BuildingKind| structure_def(k).label;
        match *self {
            Effect::Harvest { good, crop, pct } => write!(f, "{crop} {} a harvest: {pct}% of common soil", format!("{good:?}").to_lowercase()),
            Effect::Watered => write!(f, "+{WATERED}% growth: a water wheel reaches it"),
            Effect::Waters(0) => write!(f, "No field or orchard near enough to water"),
            Effect::Waters(n) => write!(f, "+{WATERED}% growth on {n} plots nothing waters yet"),
            Effect::Wind(pct) if pct > 0 => write!(f, "{pct:+}% pace: open to the wind"),
            Effect::Wind(pct) => write!(f, "{pct:+}% pace: sheltered from the wind"),
            Effect::Yard(pct) => write!(f, "{pct:+}% pace: a store in the same yard"),
            Effect::Carry { tiles, seconds } => write!(f, "{seconds} s a load: the nearest store is {tiles} tiles off"),
            Effect::Deposits { good, count, pct } if pct > 0 => write!(f, "{count} {good:?} deposits near, {pct:+}% a load"),
            Effect::Deposits { good, count, .. } => write!(f, "{count} {good:?} deposits near"),
            Effect::Schools { count: 0, .. } => write!(f, "No school of fish in reach of its boats"),
            Effect::Schools { count, food } => write!(f, "{count} schools in reach: {food} food a minute"),
            Effect::Serves(n) => write!(f, "Mood: {n} more homes served"),
            Effect::Fouls(n) => write!(f, "Mood: smoke over {n} homes"),
            Effect::Served(k) => write!(f, "Mood: {} in reach", label(k)),
            Effect::Unserved(k) => write!(f, "No {} in reach", label(k)),
            Effect::Tinder(n) => write!(f, "Dry country: fire leaps between this and {n} more"),
            Effect::Fouled(k) => write!(f, "Mood: in the smoke of the {}", label(k)),
        }
    }
}

const COMMON_SOIL: Fx = crate::fx!("0.2");
/// How far off a store is still looked for.
const LOOK: u32 = 40 * TILE;

/// Everything about this place that will count, best first where it matters.
/// `walk` and `serve` are the cost of a tile to a carrier and to a service.
pub fn effects(
    map: &GameMap,
    this: Neighbour,
    town: &[Neighbour],
    deposits: &[(NodeKind, Tile, i32)],
    walk: impl Fn(Tile) -> Option<u32>,
    serve: impl Fn(Tile) -> Option<u32>,
) -> Vec<Effect> {
    let mut out = Vec::new();
    let def = structure_def(this.kind);
    let at = this.centre();
    let sides = |n: &Neighbour| placement::border(n.kind, n.at, n.facing);
    let own: Vec<Tile> = placement::covered(this.kind, this.at, this.facing).collect();
    // What is about to be built stands in the way already.
    let walk = |t: Tile| if own.contains(&t) { None } else { walk(t) };
    let serve = |t: Tile| if own.contains(&t) { None } else { serve(t) };
    let wheels = || town.iter().filter(|n| n.kind == BuildingKind::Noria).map(Neighbour::centre);
    if let Some(crop) = husbandry(this.kind) {
        let soil: Fx = own.iter().map(|&t| map.tile(t).soil).sum();
        let full = crop.cap(soil / own.len() as i64);
        out.push(Effect::Harvest { good: crop.gives, crop: full, pct: full * 100 / crop.cap(COMMON_SOIL) });
        if watered(at, wheels()) {
            out.push(Effect::Watered);
        }
    }
    if this.kind == BuildingKind::Noria {
        let plots = town.iter().filter(|n| husbandry(n.kind).is_some()).map(Neighbour::centre);
        let new = plots.filter(|&p| watered(p, std::iter::once(at)) && !watered(p, wheels())).count();
        out.push(Effect::Waters(new as i32));
    }
    if this.kind == BuildingKind::Mill {
        out.push(Effect::Wind(wind_pct(map, at)));
    }
    let stores = || town.iter().filter(|n| structure_def(n.kind).store);
    let works = def.recipe.is_some() || matches!(this.kind, BuildingKind::Farm | BuildingKind::Orchard | BuildingKind::Fishery | BuildingKind::PitchWorks | BuildingKind::Market);
    if works {
        let key = (this.kind, this.at, this.facing);
        if !matches!(this.kind, BuildingKind::Farm | BuildingKind::Orchard | BuildingKind::Market | BuildingKind::Fishery) && stores().any(|s| one_yard(key, (s.kind, s.at, s.facing))) {
            out.push(Effect::Yard(YARD_PCT));
        } else {
            let doors: Vec<Tile> = stores().flat_map(sides).collect();
            let found = around(&sides(&this), LOOK, walk).into_iter().find(|(t, _)| doors.contains(t));
            if let Some((_, cost)) = found {
                let tiles = (cost / TILE) as i32;
                let seconds = (Fx::from_num(2 * tiles) / crate::labour::SETTLER_SPEED).round().to_num();
                out.push(Effect::Carry { tiles, seconds });
            }
        }
    }
    if def.store {
        for kind in [NodeKind::Stone, NodeKind::Iron, NodeKind::Gold, NodeKind::Timber] {
            let near = deposits.iter().filter(|d| d.0 == kind && dist2(d.1.centre(), at) <= DEPOT_REACH * DEPOT_REACH);
            let (count, sum) = near.fold((0, 0), |(n, s), d| (n + 1, s + vein_pct(map, kind, d.1)));
            if count > 0 {
                out.push(Effect::Deposits { good: crate::labour::haul(kind).0, count, pct: sum / count });
            }
        }
    }
    if this.kind == BuildingKind::Fishery {
        let chart = fishing::berth(map, sides(&this)).map(|b| fishing::Chart::to(map, b)).unwrap_or_default();
        let near = deposits.iter().filter(|d| d.0 == NodeKind::Fish && fishing::in_reach(at, d.1.centre()));
        let schools: Vec<(i32, u32)> = near.filter_map(|d| Some((d.2, chart.from(d.1)?))).collect();
        out.push(Effect::Schools { count: schools.len() as i32, food: fishing::worth(&schools) });
    }
    let limit = SERVICE_REACH as u32 * TILE;
    let homes = || town.iter().filter(|n| n.kind == BuildingKind::House);
    if SERVICES.contains(&this.kind) {
        let served = |by: &Neighbour, homes: &[Neighbour]| -> Vec<Tile> {
            let near = around(&sides(by), limit, serve);
            homes.iter().filter(|h| sides(h).iter().any(|s| near.iter().any(|n| n.0 == *s))).map(|h| h.at).collect()
        };
        let all: Vec<Neighbour> = homes().copied().collect();
        let already: Vec<Tile> = town.iter().filter(|n| n.kind == this.kind).flat_map(|n| served(n, &all)).collect();
        let new = served(&this, &all).into_iter().filter(|h| !already.contains(h)).count();
        out.push(Effect::Serves(new as i32));
    }
    let smoke = |a: V2, b: V2| dist2(a, b) <= FOUL_REACH * FOUL_REACH;
    if fouls(this.kind) {
        let n = homes().filter(|h| smoke(h.centre(), at)).count() as i32;
        if n > 0 {
            out.push(Effect::Fouls(n));
        }
    }
    if this.kind == BuildingKind::House {
        let near = around(&sides(&this), limit, serve);
        for kind in SERVICES {
            let reached = town.iter().filter(|n| n.kind == kind).any(|n| sides(n).iter().any(|s| near.iter().any(|t| t.0 == *s)));
            out.push(if reached { Effect::Served(kind) } else { Effect::Unserved(kind) });
        }
        if let Some(n) = town.iter().find(|n| fouls(n.kind) && smoke(n.centre(), at)) {
            out.push(Effect::Fouled(n.kind));
        }
    }
    let near_fire = |n: &&Neighbour| {
        let key = |n: &Neighbour| (n.kind, n.at, n.facing);
        // Free tiles between them, one less than the steps it takes to cross.
        catches(n.kind, map.tile(n.at).rain) && apart(key(&this), key(n)) < FIRE_REACH
    };
    if catches(this.kind, map.tile(this.at).rain) {
        let n = town.iter().filter(near_fire).count() as i32;
        if n > 0 {
            out.push(Effect::Tinder(n));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(kind: BuildingKind, x: i32, y: i32) -> Neighbour {
        Neighbour { kind, at: Tile::new(x, y), facing: 0 }
    }

    fn ask(this: Neighbour, town: &[Neighbour], paved: impl Fn(Tile) -> bool) -> Vec<Effect> {
        let map = GameMap::from_ascii(&format!("{}\n", ".".repeat(50)).repeat(50));
        effects(&map, this, town, &[], |_| Some(TILE), |t| Some(if paved(t) { TILE * 3 / 5 } else { TILE }))
    }

    #[test]
    fn a_street_carries_a_service_further_than_a_field_does() {
        let house = [n(BuildingKind::House, 20, 10)];
        let served = |paved: bool| ask(n(BuildingKind::Well, 6, 10), &house, |t| paved && t.ty == 12);
        assert_eq!(served(false), [Effect::Serves(0)]);
        assert_eq!(served(true), [Effect::Serves(1)]);
    }

    #[test]
    fn a_second_well_beside_the_first_serves_nobody_new() {
        let town = [n(BuildingKind::House, 10, 10), n(BuildingKind::Well, 13, 10)];
        assert_eq!(ask(n(BuildingKind::Well, 7, 10), &town, |_| false), [Effect::Serves(0)]);
        assert_eq!(ask(n(BuildingKind::Well, 7, 10), &town[..1], |_| false), [Effect::Serves(1)]);
    }

    #[test]
    fn a_smith_wants_the_store_and_not_the_houses() {
        let town = [n(BuildingKind::House, 10, 10), n(BuildingKind::Store, 14, 10)];
        let beside = ask(n(BuildingKind::Smithy, 17, 10), &town, |_| false);
        assert_eq!(beside, [Effect::Yard(YARD_PCT), Effect::Fouls(1)]);
        let away = ask(n(BuildingKind::Smithy, 30, 10), &town, |_| false);
        assert!(matches!(away[..], [Effect::Carry { tiles: 13..=15, .. }]), "{away:?}");
    }

    #[test]
    fn houses_close_together_are_warned_of_fire_in_dry_country() {
        let warned = |ground: &str, x: i32| {
            let map = GameMap::from_ascii(&format!("{}\n", ground.repeat(50)).repeat(50));
            let town = [n(BuildingKind::House, 10, 10), n(BuildingKind::Well, 10, 7)];
            let said = effects(&map, n(BuildingKind::House, x, 10), &town, &[], |_| Some(TILE), |_| Some(TILE));
            said.contains(&Effect::Tinder(1))
        };
        let wide = structure_def(BuildingKind::House).size.0;
        assert!(warned("d", 10 + wide) && warned("d", 11 + wide), "within its leap");
        assert!(!warned("d", 12 + wide), "too far to leap");
        assert!(!warned(".", 10 + wide), "rain");
    }

    #[test]
    fn a_house_is_told_what_it_will_lack() {
        let town = [n(BuildingKind::Bakery, 13, 10), n(BuildingKind::Smithy, 10, 14)];
        let said = ask(n(BuildingKind::House, 10, 10), &town, |_| false);
        assert!(said.contains(&Effect::Served(BuildingKind::Bakery)) && said.contains(&Effect::Unserved(BuildingKind::Well)));
        assert!(said.contains(&Effect::Fouled(BuildingKind::Smithy)));
    }
}
