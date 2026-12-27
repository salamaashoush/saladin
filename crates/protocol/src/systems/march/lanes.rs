//! Companies on one road go abreast, each in a lane of its own, wherever the
//! ground is wide enough, and one behind the other where it is not.

use super::super::roster::{Band, Roster};
use super::Affairs;
use super::ranks::Gait;
use super::way::Lie;
use crate::*;
use saladin_sim::battle_line::{self, pitch};
use saladin_sim::formation::{heading_dir, places};
use saladin_sim::steer::unit;
use saladin_sim::{Fx, Ground, Spot, Tile, V2, dist2, fx};

/// The first is the road itself.
const LANES: [i32; 5] = [0, 1, -1, 2, -2];
/// Clear ground between two companies side by side.
const BETWEEN: Fx = places(1, 1);
/// Within this of where it goes a company waits for nobody.
const NEARLY: Fx = fx!("10");

/// Square of the way from a point to a leg of a road.
fn off_leg(p: V2, a: V2, b: V2) -> Fx {
    let (along, rel) = (b.sub(a), p.sub(a));
    let len2 = along.len2();
    if len2 < fx!("0.01") {
        return rel.len2();
    }
    let share = ((rel.x * along.x + rel.y * along.y) / len2).clamp(Fx::ZERO, Fx::ONE);
    rel.sub(along.scale(share)).len2()
}

/// The same road with a bend soon after the start and soon before the end of
/// every long leg, where a lane may leave it and come back.
fn bends(way: &[Spot], room: Fx) -> Vec<Spot> {
    let mut out = vec![way[0]];
    for leg in way.windows(2) {
        let (a, b) = (leg[0], leg[1]);
        if a.layer == b.layer && dist2(a.at, b.at) > room * room * 36 {
            let along = unit(b.at.sub(a.at)).scale(room * 2);
            out.extend([Spot { at: a.at.add(along), ..a }, Spot { at: b.at.sub(along), ..b }]);
        }
        out.push(b);
    }
    out
}

/// The road moved aside by so much, except where the ground does not let it.
fn beside(lie: &Lie, way: &[Spot], by: Fx) -> Vec<Spot> {
    let mut out = way.to_vec();
    for i in 1..way.len() - 1 {
        let (last, here, next) = (way[i - 1], way[i], way[i + 1]);
        let along = unit(next.at.sub(last.at));
        let at = here.at.add(V2::new(-along.y, along.x).scale(by));
        if last.layer == here.layer && here.layer == next.layer && lie.open(Tile::under(at), here.layer) {
            out[i].at = at;
        }
    }
    // It is no use to step out of the road only to step back into it.
    let (moved, slope) = (|out: &[Spot], i: usize| out[i] != way[i], by * by * 4);
    loop {
        let bad = (1..way.len() - 1).find(|&i| {
            moved(&out, i)
                && [i - 1, i + 1].into_iter().any(|j| {
                    !lie.clear(out[i].at, out[j].at, way[i].layer) || !moved(&out, j) && dist2(way[i].at, way[j].at) < slope
                })
        });
        let Some(i) = bad else { return out };
        out[i] = way[i];
    }
}

/// How many bends of a road lie in the way of a comrade who marches the same way.
fn shared(way: &[Spot], others: &[&[Spot]], room: Fx) -> usize {
    let bends = &way[1..way.len() - 1];
    let taken = |p: &&Spot| {
        others.iter().any(|road| road.windows(2).any(|leg| leg[0].layer == p.layer && off_leg(p.at, leg[0].at, leg[1].at) < room * room))
    };
    bends.iter().filter(taken).count()
}

/// Of the lanes along a road, the one with the fewest comrades in it.
pub(super) fn keep_apart(world: &World, lie: &Lie, band: &Band, roster: &Roster, files: u8, way: Vec<Spot>) -> Vec<Spot> {
    if way.len() < 2 {
        return way;
    }
    let (from, goal) = (way[0], way[way.len() - 1]);
    let near = |a: V2, b: V2| dist2(a, b) < super::SHARED * super::SHARED;
    let others: Vec<&[Spot]> = roster
        .bands
        .iter()
        .filter(|b| b.owner == band.owner && b.id != band.id)
        .filter_map(|b| world.get::<Route>(b.entity))
        .filter(|r| !r.arrived && r.points.last().is_some_and(|p| near(p.at, goal.at)) && near(r.anchor, from.at))
        .map(|r| &r.points[usize::from(r.next).saturating_sub(1).min(r.points.len() - 1)..])
        .collect();
    if others.is_empty() {
        return way;
    }
    let room = pitch(band.kind) * Fx::from_num(files.max(1)) + BETWEEN;
    let bent = bends(&way, room);
    let lanes = LANES.into_iter().map(|lane| beside(lie, &bent, room * Fx::from_num(lane)));
    let mut best: Option<(usize, Vec<Spot>)> = None;
    for lane in lanes {
        let met = shared(&lane, &others, room * fx!("0.9"));
        if best.as_ref().is_none_or(|b| met < b.0) {
            best = Some((met, lane));
        }
        if met == 0 {
            break;
        }
    }
    best.map_or(way, |b| b.1)
}

/// Whether a comrade on the same stretch goes first: his standard is ahead, and
/// the ranks behind it are where this one's would be. Nobody waits for a slower
/// one, but goes by him.
pub(super) fn gives_way(world: &World, band: &Band, route: &Route, speed: Fx, roster: &Roster) -> bool {
    let (along, tick) = (heading_dir(route.heading), world.resource::<Tick>().0);
    // The places they are sent to lie apart, so the last steps never cross.
    if route.points.last().is_none_or(|p| dist2(p.at, route.anchor) < NEARLY * NEARLY) {
        return false;
    }
    roster.bands.iter().filter(|b| b.owner == band.owner && b.id != band.id).any(|mate| {
        if dist2(mate.middle, band.middle) > super::SHARED * super::SHARED {
            return false;
        }
        let Some(his) = world.get::<Route>(mate.entity) else { return false };
        let way = heading_dir(his.heading);
        if his.arrived || his.layer != route.layer || way.x * along.x + way.y * along.y < fx!("0.7") {
            return false;
        }
        let off = his.anchor.sub(route.anchor);
        let ahead = off.x * along.x + off.y * along.y;
        let aside = (off.x * along.y - off.y * along.x).abs();
        let wide = |b: &Band, files: u8| pitch(b.kind) * Fx::from_num(files.max(1)) / 2;
        let deep = pitch(mate.kind) * Fx::from_num(battle_line::ranks((mate.to - mate.from) as i32, his.files.max(1)));
        // Of two level with each other the older goes first.
        let first = ahead > places(1, 8) || ahead > -places(1, 8) && mate.id < band.id;
        first
            && ahead < deep
            && aside < (wide(band, route.files) + wide(mate, his.files)) * fx!("0.7")
            && Affairs::of(world, mate.entity).is_some_and(|now| Gait::of(mate.kind, &now, his.layer, tick).speed >= speed)
    })
}
