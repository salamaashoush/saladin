//! How to get into a castle. One search over the ground round it, where every
//! piece in the way costs the seconds it takes to bring down with the means at
//! hand, gives the way in, what to break and by which tool, and how long it takes.

use super::odds::Band;
use crate::combat::blow;
use crate::companies::{CompanyKind, Role, company_def};
use crate::enums::ArmorClass;
use crate::fortress::{CREW, LADDER_SECS, STAIR_FOOT, STORMERS, Tool, bite, burn_secs, door_secs, height, ladders_reach, sap_secs};
use crate::map::{GameMap, Tile};
use crate::math::{Fx, V2, dist2};
use crate::mind::Method;
use crate::placement::{centre, covered};
use crate::sight::Memory;
use crate::structures::{BuildState, BuildingKind, Footing, structure_def};
use crate::map::Domain;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};

/// Tiles from the middle of a castle that count as before it.
const REACH: i32 = 36;
const SIDE: i32 = REACH * 2 + 1;
/// Tenths of a second to cross plain ground, and a ditch.
const PACE: i64 = 5;
const DITCH: u32 = 60;
/// Bows on a tower make work under it this much slower, in hundredths each.
const SWEPT: i64 = 25;

/// What a host brings along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Means {
    /// Men on foot who can carry ladders, axes and picks.
    pub foot: i32,
    pub rams: i32,
    pub engines: i32,
    pub fire: bool,
}

/// Time a way in one tile wide costs over a gate, against the breaking of it.
const FILE: Fx = crate::fx!("1.35");

/// One piece that has to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blow {
    pub piece: u64,
    pub kind: BuildingKind,
    pub at: V2,
    pub how: Method,
    pub secs: Fx,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WayIn {
    pub blows: Vec<Blow>,
    pub secs: Fx,
    /// Towers that sweep the place of the first blow.
    pub towers: u8,
    /// A gate on some other side, good for a show of force.
    pub decoy: Option<V2>,
}

/// Damage a second to a piece from this many men or engines.
fn rate(kind: CompanyKind, tool: Tool, n: Fx, piece: BuildingKind) -> Fx {
    let def = company_def(kind);
    let share = bite(tool, piece);
    if share <= Fx::ZERO || def.strike_ticks == 0 {
        return Fx::ZERO;
    }
    n * blow(def.attack, def.damage, ArmorClass::Stone, share) as i64 * 5 / i64::from(def.strike_ticks)
}

/// Seconds a host that has got in needs to carry the Keep itself, or
/// nothing when it has nobody who can.
pub fn keep_secs(keep: &Memory, host: &[Band]) -> Option<Fx> {
    let hands: Fx = host
        .iter()
        .map(|b| match company_def(b.kind).role {
            Role::Foot => b.men,
            Role::Horse => b.men * 3 / 4,
            _ => Fx::ZERO,
        })
        .sum();
    let hands = hands.min(Fx::from_num(STORMERS));
    let stormed = (hands >= 4).then(|| door_secs(keep.level) * STORMERS / hands);
    let blows: Fx = host
        .iter()
        .map(|b| match b.kind {
            CompanyKind::Ram => rate(b.kind, Tool::Ram, b.men, keep.kind),
            CompanyKind::Mangonel => rate(b.kind, Tool::Stone, b.men, keep.kind),
            _ => Fx::ZERO,
        })
        .sum();
    let battered = (blows > Fx::ZERO).then(|| Fx::from_num(keep.hp.max(1)) / blows);
    [stormed, battered].into_iter().flatten().min()
}

/// Fastest way past this piece with these means. A host files through a hole of
/// one tile, and loses more there than the stones took.
pub fn fastest(m: &Memory, means: &Means) -> Option<(Method, Fx)> {
    let hp = Fx::from_num(m.hp.max(1));
    let blows = |kind: CompanyKind, tool: Tool, n: i32| {
        let rate = rate(kind, tool, Fx::from_num(n), m.kind);
        (rate > Fx::ZERO).then(|| hp / rate)
    };
    let hands = i64::from(means.foot).min(CREW);
    let mut ways = vec![
        blows(CompanyKind::Ram, Tool::Ram, means.rams).map(|s| (Method::Direct, s)),
        blows(CompanyKind::Mangonel, Tool::Stone, means.engines).map(|s| (Method::Direct, s)),
        blows(CompanyKind::Levy, Tool::Axe, hands as i32).map(|s| (Method::Direct, s)),
        burn_secs(m.kind).filter(|_| means.fire).map(|s| (Method::Direct, Fx::from_num(s * 2))),
    ];
    if hands >= CREW / 2 {
        ways.push(sap_secs(m.kind, m.level).map(|s| (Method::Sap, s * CREW / hands)));
        ways.push(ladders_reach(m.kind, m.level).then_some((Method::Escalade, LADDER_SECS)));
    }
    let narrow = structure_def(m.kind).size == (1, 1);
    let through = |(how, secs): (Method, Fx)| (how, if narrow && how != Method::Escalade { secs * FILE } else { secs });
    ways.into_iter().flatten().map(through).min_by_key(|&(how, secs)| (secs, how))
}

fn solid(m: &Memory) -> bool {
    m.state == BuildState::Standing && !matches!(structure_def(m.kind).footing, Footing::Open | Footing::Trench)
}

/// The best way from `from` to the piece at `goal`, or nothing when there is no
/// ground or no means to get there.
pub fn way_in(map: &GameMap, pieces: &[Memory], goal: Tile, from: V2, means: &Means) -> Option<WayIn> {
    let corner = goal.step(-REACH, -REACH);
    let index = |t: Tile| {
        let (x, y) = (t.tx - corner.tx, t.ty - corner.ty);
        ((0..SIDE).contains(&x) && (0..SIDE).contains(&y)).then_some((y * SIDE + x) as usize)
    };
    let cells = (SIDE * SIDE) as usize;
    let mut over = vec![0u16; cells];
    for (i, m) in pieces.iter().enumerate() {
        if solid(m) || m.kind == BuildingKind::Ditch {
            covered(m.kind, m.at, m.facing).filter_map(index).for_each(|c| over[c] = i as u16 + 1);
        }
    }
    let towers: Vec<V2> = pieces
        .iter()
        .filter(|m| m.state == BuildState::Standing && matches!(m.kind, BuildingKind::Tower | BuildingKind::GreatTower))
        .map(|m| centre(m.kind, m.at, m.facing))
        .collect();
    let swept = |p: V2| towers.iter().filter(|&&t| dist2(t, p) <= 64).count() as i64;
    let tolls: Vec<Option<(Method, Fx)>> = pieces
        .iter()
        .map(|m| {
            let (how, secs) = fastest(m, means)?;
            Some((how, secs * (100 + SWEPT * swept(centre(m.kind, m.at, m.facing)).min(4)) / 100))
        })
        .collect();
    let mut cost = vec![u32::MAX; cells];
    let mut came = vec![u32::MAX; cells];
    let mut line = BinaryHeap::new();
    // Start on the edge of the ground before the castle that looks to the host.
    let start = {
        let way = from.sub(goal.centre());
        let len = way.len().max(Fx::ONE);
        let out = if len > Fx::from_num(REACH - 4) { way.scale(Fx::from_num(REACH - 4) / len) } else { way };
        map.nearest_open(Domain::Land, goal.centre().add(out), 8).map(Tile::under)?
    };
    let s = index(start)?;
    cost[s] = 0;
    line.push(Reverse((0u32, s as u32)));
    let end = index(goal)?;
    while let Some(Reverse((d, c))) = line.pop() {
        let c = c as usize;
        if d > cost[c] {
            continue;
        }
        if c == end {
            break;
        }
        let t = corner.step(c as i32 % SIDE, c as i32 / SIDE);
        for (dx, dy) in STAIR_FOOT {
            let n = t.step(dx, dy);
            let Some(i) = index(n) else { continue };
            let mut step = if map.passable(Domain::Land, n) {
                (map.move_cost(Domain::Land, n) * PACE).to_num::<u32>()
            } else if over[i] == 0 {
                continue;
            } else {
                PACE as u32
            };
            if over[i] != 0 && over[i] != over[c] {
                let k = usize::from(over[i]) - 1;
                if pieces[k].kind == BuildingKind::Ditch {
                    step += DITCH;
                } else if i != end && !own_house(&pieces[k], goal) {
                    let Some((_, secs)) = tolls[k] else { continue };
                    step += (secs * 10).to_num::<u32>();
                }
            }
            if d + step < cost[i] {
                cost[i] = d + step;
                came[i] = c as u32;
                line.push(Reverse((d + step, i as u32)));
            }
        }
    }
    if cost[end] == u32::MAX {
        return None;
    }
    let mut blows: Vec<Blow> = Vec::new();
    let mut c = end;
    while came[c] != u32::MAX {
        if over[c] != 0 {
            let m = &pieces[usize::from(over[c]) - 1];
            let known = blows.last().is_some_and(|b| b.piece == m.id);
            if !known && m.kind != BuildingKind::Ditch && !own_house(m, goal)
                && let Some((how, secs)) = tolls[usize::from(over[c]) - 1]
            {
                blows.push(Blow { piece: m.id, kind: m.kind, at: centre(m.kind, m.at, m.facing), how, secs });
            }
        }
        c = came[c] as usize;
    }
    blows.reverse();
    let first = blows.first().map(|b| b.at);
    let decoy = pieces
        .iter()
        .filter(|m| m.kind == BuildingKind::Gatehouse && m.state == BuildState::Standing)
        .map(|m| centre(m.kind, m.at, m.facing))
        .filter(|&g| first.is_some_and(|f| dist2(f, g) > 200))
        .max_by_key(|&g| (first.map(|f| dist2(f, g)), g.x, g.y));
    Some(WayIn {
        secs: Fx::from_num(cost[end]) / 10,
        towers: first.map_or(0, |f| swept(f) as u8),
        blows,
        decoy,
    })
}

/// The gatehouse men who have come up at `from` can walk to along the tops of the
/// walls. Whoever stands on it has the windlass, and lets the others in.
pub fn windlass(pieces: &[Memory], from: V2) -> Option<u64> {
    let tops: BTreeMap<Tile, &Memory> = pieces
        .iter()
        .filter(|m| m.state == BuildState::Standing && height(m.kind, m.level) > 0)
        .flat_map(|m| covered(m.kind, m.at, m.facing).map(move |t| (t, m)))
        .collect();
    let near = |t: &Tile| (dist2(t.centre(), from), *t);
    let first = tops.keys().copied().min_by_key(near).filter(|t| near(t).0 <= 4)?;
    let mut seen = BTreeSet::from([first]);
    let mut line = VecDeque::from([first]);
    while let Some(t) = line.pop_front() {
        let m = tops[&t];
        if m.kind == BuildingKind::Gatehouse {
            return Some(m.id);
        }
        line.extend(STAIR_FOOT.iter().map(|&(x, y)| t.step(x, y)).filter(|n| tops.contains_key(n) && seen.insert(*n)));
    }
    None
}

/// The goal itself is what we came for, not something in the way.
fn own_house(m: &Memory, goal: Tile) -> bool {
    covered(m.kind, m.at, m.facing).any(|t| t == goal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> GameMap {
        GameMap::from_ascii(&format!("{}\n", ".".repeat(96)).repeat(96))
    }

    fn piece(id: u64, kind: BuildingKind, x: i32, y: i32, level: u8) -> Memory {
        Memory {
            id,
            owner: 2,
            kind,
            at: Tile::new(x, y),
            facing: 0,
            level,
            state: BuildState::Standing,
            hp: crate::structures::hp_at(kind, level),
            open: false,
        }
    }

    /// A square of wall round a Keep, with a gate in the south side.
    fn castle(level: u8) -> Vec<Memory> {
        let mut out = vec![piece(1, BuildingKind::Keep, 47, 47, 1), piece(2, BuildingKind::Gatehouse, 48, 58, 1)];
        for k in 38..=58 {
            for (x, y) in [(k, 38), (k, 58), (38, k), (58, k)] {
                let taken = y == 58 && (48..=49).contains(&x);
                if !taken && !out.iter().any(|m| m.at == Tile::new(x, y)) {
                    out.push(piece(100 + (y * 96 + x) as u64, BuildingKind::Wall, x, y, level));
                }
            }
        }
        out
    }

    const KEEP: Tile = Tile::new(48, 48);

    fn south() -> V2 {
        Tile::new(48, 90).centre()
    }

    #[test]
    fn rams_go_for_the_gate_and_men_without_them_dig_or_climb() {
        let map = plain();
        let high = castle(2);
        let rams = way_in(&map, &high, KEEP, south(), &Means { rams: 2, foot: 0, ..Means::default() }).unwrap();
        assert_eq!(rams.blows[0].piece, 2);
        let foot = way_in(&map, &castle(1), KEEP, south(), &Means { foot: 24, ..Means::default() }).unwrap();
        assert!(matches!(foot.blows[0].how, Method::Escalade | Method::Direct), "{foot:?}");
        assert_eq!(way_in(&map, &high, KEEP, south(), &Means::default()), None, "horse cannot climb");
    }

    #[test]
    fn the_windlass_is_reached_only_along_an_unbroken_wall() {
        let mut walls = castle(1);
        let up = Tile::new(38, 45).centre();
        assert_eq!(windlass(&walls, up), Some(2));
        assert_eq!(windlass(&walls, Tile::new(30, 45).centre()), None, "nobody is up there");
        walls.retain(|m| m.at != Tile::new(38, 50));
        assert_eq!(windlass(&walls, up), Some(2), "the other way round is whole");
        walls.retain(|m| m.at != Tile::new(38, 42));
        assert_eq!(windlass(&walls, up), None);
    }

    #[test]
    fn a_gap_is_found_and_nothing_is_broken() {
        let mut open = castle(2);
        open.retain(|m| m.at != Tile::new(38, 50));
        let way = way_in(&plain(), &open, KEEP, south(), &Means { foot: 24, rams: 1, ..Means::default() }).unwrap();
        assert!(way.blows.is_empty(), "{way:?}");
    }

    #[test]
    fn towers_over_the_gate_send_the_host_elsewhere() {
        let mut strong = castle(2);
        let means = Means { foot: 24, ..Means::default() };
        let before = way_in(&plain(), &strong, KEEP, south(), &means).unwrap();
        for (i, x) in [44, 46, 51, 53].into_iter().enumerate() {
            strong.push(piece(900 + i as u64, BuildingKind::Tower, x, 60, 1));
        }
        let after = way_in(&plain(), &strong, KEEP, south(), &means).unwrap();
        assert!(after.secs > before.secs);
        assert!(after.towers < 4, "it walked up to the strongest corner");
    }
}
