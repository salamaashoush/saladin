//! His warships. They keep together, stay with whoever is being carried over, go
//! after what they can beat, and otherwise lie off a rival's harbour and shut it.

use super::Desk;
use super::eyes::FRESH;
use super::ferry::go;
use super::hand::{Hand, Own};
use crate::systems::known;
use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::map::{Domain, RegionId};
use saladin_sim::mind::Seen;
use saladin_sim::ships::{BLOCKADE, is_warship};
use saladin_sim::{BuildingKind, CompanyKind, Fx, Task, V2, company_def, dist, fx};

/// Tiles within which ships fight as one.
const TOGETHER: Fx = fx!("14");
/// Tiles from home, or from a ship of his own, that no enemy sail is suffered in.
const WATCH: Fx = fx!("45");
/// Tiles a hunt may lead away from where the fleet is.
const HUNT: Fx = fx!("80");
/// Tiles off a harbour from which it is shut, out of reach of its towers.
const OFF: Fx = fx!("14");
/// Share of her timbers below which a ship goes home to be mended, and the share
/// she stays there for.
const HOLED: Fx = fx!("0.4");
const SOUND: Fx = fx!("0.85");

/// Ticks for which a warship once seen is reckoned to be still about.
const PROWLING: u64 = 200 * TICKS_PER_SECOND;

struct Sail {
    id: u64,
    kind: CompanyKind,
    at: V2,
    seen: u64,
}

/// What a ship is worth in a sea fight: her timbers, and how soon she goes
/// through another's.
fn worth(kind: CompanyKind, sound: Fx) -> Fx {
    let d = company_def(kind);
    let bite = Fx::from_num(d.attack + saladin_sim::ships::ram(kind) / 6);
    Fx::from_num(d.hp) / 100 * bite / 40 * sound
}

/// Whether his transports may put out: nobody has been seen of late who would sink
/// them, or his own ships are a match for whoever was.
pub fn open_sea(h: &Hand, mind: &Mind) -> bool {
    let theirs: Fx = mind
        .sightings
        .iter()
        .filter(|s| h.tick - s.tick < PROWLING)
        .filter_map(|s| match s.what {
            Seen::Company { kind, .. } if is_warship(kind) => Some(worth(kind, Fx::ONE)),
            _ => None,
        })
        .sum();
    let ours: Fx = h.fleet.iter().map(|s| worth(s.kind, s.sound)).sum();
    h.skill.arts == 0 || ours >= theirs * fx!("0.8")
}

/// A transport on her way to where men wait for her, as easy to sink as a full one.
pub fn bound(h: &Hand, home: V2) -> Option<&Own> {
    let away = |s: &&Own| s.order.task == Task::March && dist(s.order.at, home) > WATCH;
    // Of two that lie side by side they stay with the one they came with.
    let other = |s: &Own| !h.fleet.iter().any(|g| g.order.task == Task::Guard && g.order.subject == s.id);
    h.hulls.iter().filter(away).min_by_key(|s| (other(s), dist(s.at, home), s.id))
}

/// Warships he has reason to build: a pair to cover the crossing, and never fewer
/// than what he has seen of the others.
pub fn wanted(h: &Hand, mind: &Mind) -> usize {
    if h.skill.arts == 0 || h.bands.len() < 4 {
        return 0;
    }
    let seen = mind.sightings.iter().filter(|s| matches!(s.what, Seen::Company { kind, .. } if is_warship(kind))).count();
    let own = if h.secs() > 900 { 2 } else { 1 };
    (own + seen).min(if h.skill.arts > 1 { 5 } else { 3 })
}

/// The next ship to lay down: galleys to hold the sea, and to every two of them
/// one of what only his side builds.
pub fn next(h: &Hand) -> CompanyKind {
    let special = match h.side {
        saladin_sim::Faction::Crusader => CompanyKind::RoundShip,
        saladin_sim::Faction::Ayyubid => CompanyKind::FireGalley,
    };
    let count = |k: CompanyKind| h.fleet.iter().filter(|s| s.kind == k).count();
    if count(CompanyKind::Galley) >= 2 * (count(special) + 1) { special } else { CompanyKind::Galley }
}

pub fn cruise(world: &World, desk: &mut Desk, h: &Hand, mind: &Mind) {
    if h.fleet.is_empty() {
        return;
    }
    let map = desk.map;
    let sea = |at: V2| map.region(Domain::Sea, at).or_else(|| map.region(Domain::Sea, map.nearest_open(Domain::Sea, at, 6)?));
    let home = h.berth(map).unwrap_or(h.fleet[0].at);
    let sails: Vec<Sail> = mind
        .sightings
        .iter()
        .filter(|s| h.tick - s.tick <= FRESH * 2 && !s.lost)
        .filter_map(|s| match s.what {
            Seen::Company { kind, .. } if company_def(kind).role == Role::Hull => Some(Sail { id: s.id, kind, at: s.at, seen: s.tick }),
            _ => None,
        })
        .collect();
    let (holed, fit): (Vec<&Own>, Vec<&Own>) = h.fleet.iter().partition(|s| {
        let in_dock = dist(s.at, home) < 8 && s.order.task == Task::March;
        s.sound < if in_dock { SOUND } else { HOLED }
    });
    for ship in holed {
        go(desk, ship, Task::March, home, 0);
    }
    let Some(flag) = fit.iter().max_by_key(|s| (worth(s.kind, s.sound), std::cmp::Reverse(s.id))).copied() else { return };
    let water = sea(flag.at);
    let ours = |at: V2| fit.iter().filter(|s| dist(s.at, at) <= TOGETHER * 2).map(|s| worth(s.kind, s.sound)).sum::<Fx>();
    let theirs = |at: V2| sails.iter().filter(|s| dist(s.at, at) <= TOGETHER).map(|s| worth(s.kind, Fx::ONE)).sum::<Fx>();
    let laden = h.hulls.iter().find(|s| h.bands.iter().any(|b| b.host == s.id)).or_else(|| bound(h, home));

    let prey = sails.iter().filter(|s| sea(s.at) == water).filter_map(|s| {
        let far = dist(s.at, flag.at);
        let near_ours = h.hulls.iter().chain(&h.fleet).any(|o| dist(o.at, s.at) <= TOGETHER * 2) || dist(s.at, home) <= WATCH;
        let odds = ours(s.at).max(worth(flag.kind, flag.sound)) / theirs(s.at).max(fx!("0.05"));
        let dared = if near_ours { fx!("0.6") } else { fx!("1.1") };
        let reach = if near_ours { HUNT * 2 } else { HUNT };
        if odds < dared || far > reach || (laden.is_some() && !near_ours) {
            return None;
        }
        // A barge carries an army, and cannot hit back.
        let prize = if is_warship(s.kind) { Fx::ZERO } else { fx!("20") };
        let held = if flag.order.subject == s.id { fx!("12") } else { Fx::ZERO };
        Some((far - prize - held, std::cmp::Reverse(s.seen), s.id, s.at, s.kind))
    });
    if let Some((_, _, id, at, _)) = prey.min_by_key(|p| (p.0, p.1, p.2)) {
        for ship in &fit {
            go(desk, ship, Task::Attack, at, id);
        }
        return;
    }
    // Outmatched, they keep to their own harbour, where they are mended.
    if theirs(flag.at) > ours(flag.at) * fx!("1.4") {
        for ship in &fit {
            go(desk, ship, Task::March, home, 0);
        }
        return;
    }
    if let Some(barge) = laden {
        for ship in &fit {
            go(desk, ship, Task::Guard, barge.at, barge.id);
        }
        return;
    }
    let strength: Fx = fit.iter().map(|s| worth(s.kind, s.sound)).sum();
    let known = known(world, h.team);
    let port = known
        .buildings
        .iter()
        .filter(|m| h.hostile(m.owner) && m.kind == BuildingKind::Harbour)
        .map(|m| (m.id, saladin_sim::placement::centre(m.kind, m.at, m.facing)))
        .filter_map(|(id, at)| Some((dist(at, home), id, at, station(map, at, water?)?)))
        .filter(|&(.., off)| theirs(off) * fx!("1.1") < strength)
        .min_by_key(|p| (p.0, p.1));
    let Some((_, id, at, off)) = port.filter(|_| fit.len() > 1) else {
        for (n, ship) in fit.iter().enumerate() {
            if dist(ship.at, home) > 10 {
                go(desk, ship, Task::March, home.add(V2::new(Fx::from_num(n as i32 % 3 * 2), Fx::ZERO)), 0);
            }
        }
        return;
    };
    let gathered = fit.iter().all(|s| dist(s.at, flag.at) <= TOGETHER * 2);
    for ship in &fit {
        if !gathered && ship.id == flag.id && dist(flag.at, home) < TOGETHER * 2 {
            go(desk, ship, Task::March, home, 0);
        } else if ship.kind == CompanyKind::FireGalley && dist(ship.at, at) <= BLOCKADE + fx!("4") {
            go(desk, ship, Task::Attack, at, id);
        } else {
            go(desk, ship, Task::Advance, off, 0);
        }
    }
}

/// Open water from which a harbour is shut.
fn station(map: &Map, port: V2, water: RegionId) -> Option<V2> {
    let mut best: Option<(Fx, V2)> = None;
    for dir in 0..16u8 {
        let at = port.add(saladin_sim::formation::heading_dir(dir).scale(OFF));
        if map.region(Domain::Sea, at) != Some(water) {
            continue;
        }
        let room = (0..8u8).filter(|d| map.region(Domain::Sea, at.add(saladin_sim::formation::heading_dir(d * 2).scale(fx!("5")))) == Some(water)).count();
        let score = Fx::from_num(room as i32);
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, at));
        }
    }
    best.map(|b| b.1)
}
