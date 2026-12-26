//! Lays the wall out on the ground once, and raises it piece by piece: the gate
//! first, so that nobody is ever shut in, then the stretch beside it.

use super::Desk;
use super::eyes::{HOME, foes_near};
use super::hand::Hand;
use super::steward::{SULK, at_war, promised};
use crate::*;
use saladin_sim::placement::{self, centre, covered, line_tiles};
use saladin_sim::planner::Ground;
use saladin_sim::planner::castle::{self, Plot, RAYS, Works as Plan};
use saladin_sim::planner::odds::points;
use saladin_sim::planner::town;
use saladin_sim::structures::{Footing, Pen};
use saladin_sim::{BuildState, BuildingKind, Domain, Fx, Good, Tile, V2, dist2, structure_def};

/// Tiles from the Keep within which the line must hold.
const OUTSIDE: i32 = 34;
/// How often a line that cuts the town off from what it lives on is drawn anew.
const RELAID: usize = 3;

/// The ground to a mason. With `works` given, houses count as part of the wall
/// they stand in; without, only the land does.
pub fn plot(map: &Map, ground: &Ground, works: Option<&Works>, t: Tile) -> Plot {
    if !map.contains(t) || !map.passable(Domain::Land, t) {
        return Plot::Shut;
    }
    if let Some(c) = works.and_then(|w| w.cell(t)) {
        return match structure_def(c.kind).footing {
            _ if structure_def(c.kind).pen == Pen::Line || matches!(c.kind, BuildingKind::Gatehouse | BuildingKind::Tower | BuildingKind::GreatTower) => {
                if map.buildable(t) { Plot::Free } else { Plot::Rough }
            }
            Footing::Solid => Plot::Shut,
            _ => Plot::Bad,
        };
    }
    match () {
        _ if ground.deposit(t).is_some() => Plot::Bad,
        _ if map.buildable(t) => Plot::Free,
        _ => Plot::Rough,
    }
}

fn lay(world: &World, desk: &Desk, h: &Hand, mind: &mut Mind) {
    let ground = desk.study.ground();
    let keep = Tile::under(h.seat);
    let look = |t: Tile| plot(desk.map, &ground, Some(world.resource::<Works>()), t);
    let first = h.keep.map_or(0, |k| k.1.facing);
    let (near, want, far) = town::girth(h.ch);
    let t = &mut mind.wits.town;
    (t.laid, t.keep, t.front) = (true, Some(keep), first);
    let near_by = |n: &&saladin_sim::map::NodeSeed| dist2(n.pos, h.seat) < 60 * 60 && ground.deposit(Tile::under(n.pos)).is_some();
    let deposits: Vec<Tile> = desk.map.nodes().iter().filter(near_by).map(|n| Tile::under(n.pos)).collect();
    let mut best: Option<(usize, u8, castle::Line)> = None;
    // Passes better left outside, since no gate can stand in them.
    let mut left_out: Vec<Tile> = Vec::new();
    'found: for near in [near, near - 2] {
        for _ in 0..RELAID {
            let priced = |t: Tile| if left_out.contains(&t) { Plot::Bad } else { look(t) };
            let Some(ring) = castle::ring(keep, (near, want, far), &[0; RAYS], priced) else { break };
            let mut across = Vec::new();
            // The best side for the street is not always one a gate can stand on.
            for turn in [0, 1, 3, 2] {
                let front = (first + turn) % 4;
                let line = castle::gated(keep, front, ring.clone(), look);
                let works = castle::works(keep, &line, look);
                if castle::holds(keep, &works, look, OUTSIDE) != (true, true) {
                    continue;
                }
                let lost = castle::lost(keep, &works, look, &deposits);
                if best.as_ref().is_none_or(|b| lost.gone < b.0) {
                    best = Some((lost.gone, front, line));
                }
                if !lost.sorely() {
                    break 'found;
                }
                across.extend(lost.across);
            }
            if across.is_empty() {
                break;
            }
            left_out.extend(across);
        }
    }
    if let Some((_, front, line)) = best {
        (t.front, t.line) = (front, line);
    }
}

pub fn raise_walls(world: &mut World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    if h.keep.is_none() {
        return;
    }
    if mind.wits.town.keep.is_some_and(|k| k != Tile::under(h.seat)) {
        mind.wits.town = Default::default();
    }
    if !mind.wits.town.laid {
        lay(world, desk, h, mind);
        return;
    }
    if mind.wits.town.line.is_empty() {
        return;
    }
    let danger = points(&foes_near(h, mind, h.seat, HOME, 60 * TICKS_PER_SECOND));
    let begin = 150 + (100 - u64::from(h.ch.stone)) * 7;
    if h.secs() < begin && danger < 1 || danger > 0 && at_war(mind) && h.secs() < begin {
        return;
    }
    let open = h.buildings.iter().filter(|p| p.rising && is_wall(p.b.kind)).count();
    if open > 10 {
        return;
    }
    let ground = desk.study.ground();
    let keep = Tile::under(h.seat);
    let works = world.resource::<Works>();
    let look = |t: Tile| plot(desk.map, &ground, Some(works), t);
    let t = &mind.wits.town;
    let plan = castle::works(keep, &t.line, look);
    let barred = |p: &castle::Piece| covered(p.kind, p.at, p.facing).any(|t| works.cell(t).is_some_and(|c| c.owner != h.player || !is_wall(c.kind)));
    let sound = castle::holds(keep, &plan, look, OUTSIDE) == (true, true);
    // A town that has grown over the line before its gate stood gets a new line.
    if t.drawn == 0 && h.standing(BuildingKind::Gatehouse).next().is_none() && (!sound || plan.gates.iter().any(barred)) {
        let kind = BuildingKind::Gatehouse as u8;
        if !t.refused.iter().any(|&(k, at)| k == kind && h.tick < at + SULK) {
            let refused = &mut mind.wits.town.refused;
            refused.retain(|r| r.0 != kind);
            refused.push((kind, h.tick));
            lay(world, desk, h, mind);
        }
        return;
    }
    if !sound {
        return;
    }
    let promised = promised(world, h);
    let free = |g: Good| h.has(g) - promised.get(g);
    let works = world.resource::<Works>();
    let stone = free(Good::Stone) - spare_stone(h);
    let standing = |p: &castle::Piece| {
        covered(p.kind, p.at, p.facing).any(|t| {
            let same = |k| k == p.kind || (k, p.kind) == (BuildingKind::GreatTower, BuildingKind::Tower);
            works.cell(t).is_some_and(|c| same(c.kind) && c.owner == h.player) || works.plan(h.player, t).is_some()
        })
    };
    let clear = |t: Tile| works.cell(t).is_none_or(|c| c.owner == h.player && is_wall(c.kind)) && works.plan(h.player, t).is_none();
    let build = |p: &castle::Piece| PlayerCommand::Build { kind: p.kind, at: p.at, facing: p.facing };
    if let Some(g) = plan.gates.iter().find(|g| !standing(g)) {
        let price = structure_def(g.kind).price;
        if stone >= price.get(Good::Stone) && free(Good::Wood) >= price.get(Good::Wood)
            && covered(g.kind, g.at, g.facing).all(clear)
        {
            desk.orders.push(build(g));
        }
        return;
    }
    let gate_done = h.standing(BuildingKind::Gatehouse).next().is_some();
    if !gate_done {
        return;
    }
    let size = desk.map.size();
    let snags = &mind.wits.town.snags;
    let gap = next_stretch(&plan, works, h.player, |s| !snags.contains(&s[0]))
        .map(|(s, bricks)| (s[0], inside(&s, size), bricks));
    // Two towers over the main gate, then the wall, then the rest of the towers.
    let raised = plan.towers.iter().filter(|t| standing(t)).count();
    let tower = plan.towers.iter().find(|t| !standing(t) && covered(t.kind, t.at, t.facing).all(clear));
    let price = structure_def(BuildingKind::Tower).price.get(Good::Stone);
    if let Some(tower) = tower.filter(|_| gap.is_none() || raised < 2 && h.ch.stone >= 60) {
        if stone >= price {
            desk.orders.push(build(tower));
        }
        return;
    }
    if let Some((first, corners, bricks)) = gap {
        let each = structure_def(BuildingKind::Wall).price.get(Good::Stone);
        if stone >= (bricks as i32 * each).min(120) {
            desk.orders.push(PlayerCommand::Draw { kind: BuildingKind::Wall, corners, thick: 1, level: 1, towers: false });
            let t = &mut mind.wits.town;
            t.drawn += 1;
            let times = t.asked.filter(|a| a.0 == first).map_or(1, |a| a.1 + 1);
            t.asked = Some((first, times));
            if times >= 4 {
                t.snags.push(first);
            }
        }
        return;
    }
    if danger > 0 {
        second_line(world, desk, h, mind, stone);
        return;
    }
    if new_way_out(world, desk, h, mind) {
        return;
    }
    if !before_the_gate(desk, h, mind, free(Good::Wood))
        && !sally_port(world, desk, h, mind, &promised)
        && !second_line(world, desk, h, mind, stone)
        && !great_tower(world, desk, h, mind, &plan, stone, free(Good::Iron))
    {
        higher(world, desk, h, &plan, stone);
    }
}

/// Another gate where the wall has come between the town and what it lives on.
fn new_way_out(world: &mut World, desk: &Desk, h: &Hand, mind: &mut Mind) -> bool {
    let kind = BuildingKind::Gatehouse as u8;
    if mind.wits.town.refused.iter().any(|&(k, at)| k == kind && h.tick < at + SULK) {
        return false;
    }
    let deposits: Vec<Tile> = super::steward::deposits(world, h).into_iter().map(|d| Tile::under(d.1)).collect();
    let ground = desk.study.ground();
    let works = world.resource::<Works>();
    let look = |t: Tile| plot(desk.map, &ground, Some(works), t);
    let t = &mut mind.wits.town;
    let Some(gate) = castle::side_gate(Tile::under(h.seat), &t.line, look, &deposits, OUTSIDE) else {
        t.refused.retain(|r| r.0 != kind);
        t.refused.push((kind, h.tick));
        return false;
    };
    t.line.gates.push(gate);
    true
}

/// A ditch before the main gate for those who trust in stone, and stakes for
/// those who trust in men. Each line is asked for once. Whether one was.
fn before_the_gate(desk: &mut Desk, h: &Hand, mind: &mut Mind, wood: i32) -> bool {
    let t = &mut mind.wits.town;
    let kind = if h.ch.stone >= 60 { BuildingKind::Ditch } else { BuildingKind::Stakes };
    let size = desk.map.size();
    let lines = castle::outworks(Tile::under(h.seat), &t.line);
    let Some(line) = lines.iter().map(|l| inside(l, size)).find(|l| l.first().is_some_and(|c| !t.snags.contains(c))) else {
        return false;
    };
    let price = structure_def(kind).price.get(Good::Wood) * line_tiles(&line, 1).len() as i32;
    if price > 0 && wood < price + 100 {
        return false;
    }
    t.snags.push(line[0]);
    desk.orders.push(PlayerCommand::Draw { kind, corners: line, thick: 1, level: 1, towers: false });
    true
}

/// Tiles beyond the wall at which a sally port comes up: behind the engines of
/// whoever lays siege.
const BEHIND: i32 = 10;
/// Tiles round the best place in which another will do.
const NEAR: i32 = 5;

/// A hidden door for those with a mind for it, off to one side of the way the
/// nearest enemy comes. Whether there is work on it left.
fn sally_port(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind, promised: &saladin_sim::Goods) -> bool {
    let kind = BuildingKind::Postern;
    let price = structure_def(kind).price;
    if !h.sly(35) || h.buildings.iter().any(|p| p.b.kind == kind) {
        return false;
    }
    let rival = mind.wits.rivals.iter().min_by_key(|r| (dist2(r.seat.centre(), h.seat), r.player));
    let Some(foe) = rival.map(|r| r.came_by.unwrap_or(r.seat).centre()) else { return false };
    let t = &mut mind.wits.town;
    let Some(wall) = t.line.ring.iter().copied().max() else { return false };
    let way = foe.sub(h.seat);
    let far = way.len();
    if far < 1 {
        return false;
    }
    let out = Fx::from_num(i32::from(wall) + BEHIND);
    let (x, y) = (way.x / far * out, way.y / far * out);
    let flank = |s: i64| Tile::under(h.seat.add(V2::new((x * 4 - y * 3 * s) / 5, (y * 4 + x * 3 * s) / 5)));
    // Beyond a cliff may lie a ledge that nobody ever gets to.
    let field = desk.field(h.seat);
    let ground = desk.study.ground();
    let near = |at: V2| !h.overseas(at, h.seat) && ground.walk(&field, at).is_some_and(|d| d < out * 3);
    for want in [flank(1), flank(-1)] {
        if t.snags.contains(&want) {
            continue;
        }
        if [Good::Wood, Good::Stone, Good::Iron, Good::Gold].into_iter().any(|g| h.has(g) - promised.get(g) < price.get(g)) {
            return true;
        }
        let round: Vec<Tile> = (-NEAR..=NEAR).flat_map(|x| (-NEAR..=NEAR).map(move |y| want.step(x, y))).collect();
        let may = crate::commands::check_line(world, h.player, kind, &round);
        let best = round.into_iter().zip(may).filter(|(t, may)| may.is_ok() && h.walled(t.centre(), h.seat) && near(t.centre())).map(|(t, _)| t);
        if let Some(at) = best.min_by_key(|t| (dist2(t.centre(), want.centre()), *t)) {
            desk.orders.push(PlayerCommand::Build { kind, at, facing: 0 });
            return true;
        }
        t.snags.push(want);
    }
    false
}

/// The towers beside the main gate give way to great ones, which carry engines,
/// one at a time and only while nobody is near.
fn great_tower(world: &World, desk: &mut Desk, h: &Hand, mind: &Mind, plan: &Plan, stone: i32, iron: i32) -> bool {
    let kind = BuildingKind::GreatTower;
    let price = structure_def(kind).price;
    let rising = h.buildings.iter().any(|p| p.rising && p.b.kind == kind);
    if h.ch.stone < 60 || rising || stone < price.get(Good::Stone) + 60 || iron < price.get(Good::Iron) + 20 {
        return false;
    }
    let Some(&(_, gate)) = mind.wits.town.line.gates.first() else { return false };
    let works = world.resource::<Works>();
    let old = |t: &&castle::Piece| {
        dist2(centre(t.kind, t.at, 0), gate.centre()) < 36
            && works.cell(t.at).is_some_and(|c| c.kind == BuildingKind::Tower && c.owner == h.player && c.state == BuildState::Standing)
    };
    let spot = plan.towers.iter().filter(old).find_map(|t| {
        let at = placement::astride(kind, Tile::under(centre(t.kind, t.at, 0)), 0);
        crate::commands::check_build(world, h.player, kind, at, 0).is_ok().then_some(at)
    });
    let Some(at) = spot else { return false };
    desk.orders.push(PlayerCommand::Build { kind, at, facing: 0 });
    true
}

/// Stone kept back for a taller Keep by those who care more for banners than
/// for walls.
fn spare_stone(h: &Hand) -> i32 {
    let level = h.keep.map_or(1, |k| k.1.level);
    // A town without a market cannot buy stone once its own runs out.
    let town = if h.standing(BuildingKind::Market).next().is_none() { 90 } else { 30 };
    if h.ch.stone < 60 && level < 2 { 200 } else { town }
}

pub fn is_wall(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Wall
            | BuildingKind::Palisade
            | BuildingKind::Gatehouse
            | BuildingKind::Tower
            | BuildingKind::GreatTower
            | BuildingKind::Stair
    )
}

/// The corners of the part of a line that lies on the map.
fn inside(line: &[Tile], size: i32) -> Vec<Tile> {
    let on = |t: &Tile| (0..size).contains(&t.tx) && (0..size).contains(&t.ty);
    if line.iter().all(on) {
        return line.to_vec();
    }
    let tiles: Vec<Tile> = line_tiles(line, 1).into_iter().filter(on).collect();
    let turn = |a: Tile, b: Tile, c: Tile| (b.tx - a.tx, b.ty - a.ty) != (c.tx - b.tx, c.ty - b.ty);
    let last = tiles.len().saturating_sub(1);
    let corner = |i: usize| i == 0 || i == last || turn(tiles[i - 1], tiles[i], tiles[i + 1]);
    (0..tiles.len()).filter(|&i| corner(i)).map(|i| tiles[i]).collect()
}

/// The first stretch, going out from the gate, that has tiles without a wall.
fn next_stretch(plan: &Plan, works: &Works, player: u64, wanted: impl Fn(&[Tile]) -> bool) -> Option<(Vec<Tile>, usize)> {
    plan.walls.iter().filter(|s| wanted(s)).find_map(|s| {
        let brick = |t: Tile| plan.bricks.binary_search(&t).is_ok();
        let bare = |t: &Tile| {
            brick(*t) && works.cell(*t).is_none() && works.plan(player, *t).is_none()
        };
        let n = placement::line_on(s, 1, brick).iter().filter(|t| bare(t)).count();
        (n > 0).then(|| (s.clone(), n))
    })
}

/// Walls no ladder reaches, beginning at the gate, with stone that nothing else
/// wants.
fn higher(world: &World, desk: &mut Desk, h: &Hand, plan: &Plan, stone: i32) {
    let works = world.resource::<Works>();
    let low = |t: &Tile| {
        works.cell(*t).filter(|c| c.kind == BuildingKind::Wall && c.owner == h.player && c.level == 1 && c.state == BuildState::Standing)
    };
    let next = plan.walls.iter().find_map(|s| line_tiles(s, 1).into_iter().find_map(|t| low(&t).map(|c| (t, c.id))));
    // Those under way are finished before the next are begun.
    let Some((at, building)) = next.filter(|n| !h.buildings.iter().any(|p| p.id == n.1 && p.rising)) else { return };
    let each = saladin_sim::labour::work_to_raise(BuildingKind::Wall, 2).0.get(Good::Stone);
    if stone >= 120 + each * works.stretch(at).len() as i32 {
        desk.orders.push(PlayerCommand::Upgrade { building });
    }
}

/// Least, best and greatest radius of the line about the Keep itself.
const INNER: (i32, i32, i32) = (5, 7, 10);

/// A second line close round the Keep for lords who trust in stone. Whether there
/// is any work on it left.
fn second_line(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind, stone: i32) -> bool {
    let Some((_, keep)) = h.keep else { return false };
    if h.ch.stone < 75 || keep.level < 2 {
        return false;
    }
    if stone < 150 {
        return true;
    }
    let ground = desk.study.ground();
    let works = world.resource::<Works>();
    let middle = Tile::under(h.seat);
    let look = |t: Tile| plot(desk.map, &ground, Some(works), t);
    let t = &mut mind.wits.town;
    if t.inner.is_empty() {
        let Some(ring) = castle::ring(middle, INNER, &castle::round_the_keep(), look) else { return false };
        t.inner = castle::gated(middle, t.front, ring, look);
    }
    let plan = castle::works(middle, &t.inner, look);
    // Houses may have closed the ground meanwhile; then there is no second line.
    if castle::holds(middle, &plan, look, INNER.2 + 4) != (true, true) {
        return false;
    }
    let gate = plan.gates.first().copied();
    let up = |p: &castle::Piece| {
        covered(p.kind, p.at, p.facing).any(|t| works.cell(t).is_some_and(|c| c.kind == p.kind) || works.plan(h.player, t).is_some())
    };
    match gate {
        Some(g) if !up(&g) => {
            if h.has(Good::Wood) >= 40 {
                desk.orders.push(PlayerCommand::Build { kind: g.kind, at: g.at, facing: g.facing });
            }
            true
        }
        _ => {
            let Some((corners, _)) = next_stretch(&plan, works, h.player, |_| true) else { return false };
            desk.orders.push(PlayerCommand::Draw { kind: BuildingKind::Wall, corners, thick: 1, level: 1, towers: false });
            true
        }
    }
}
