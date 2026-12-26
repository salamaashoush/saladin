//! Men in their places: ranks behind a moving standard, a line where it halts,
//! and bodies that give way to friends and not to enemies.

use super::*;
use saladin_sim::battle_line::{self, pitch, slot_at, slot_offset, spare_at};
use saladin_sim::steer::{Trail, press, turn, unit};
use saladin_sim::companies::COMPANY_MAX;
use saladin_sim::{combat, ships, step_toward};

/// Men may outpace the standard to come up with it, more the further behind.
const HURRY: Fx = fx!("1.25");
const RUN: Fx = fx!("1.5");
/// How far ahead the standard looks for a narrow place.
const FORESIGHT: Fx = fx!("3");
/// Places tried behind a halted line for a man who has no room in it.
const SPARE: i32 = 12;
/// How far from the standard a man may stay who finds no place in the ranks.
const CLOSE_BY: Fx = fx!("6");
/// Men look this far back along the way before they ask for one of their own.
const LOST: Fx = fx!("30");
/// Further than this from his place a man makes sure he can walk to it.
const ASTRAY: Fx = fx!("3");
/// Tiles looked at for one straggler, and for all of them in a tick.
const ALONE_BUDGET: usize = 3_000;
const ALONE_TICK: usize = 5_000;
/// Friends press each other aside by no more than this a tick, horses harder.
const SHOVE: Fx = places(1, 12);
const HORSE_SHOVE: Fx = places(1, 6);
/// Two companies this near each other may be told to stand in the same place.
const NEIGHBOURS: Fx = fx!("8");
/// Tiles within which two ships may touch.
const HULLS: i32 = 4;

/// How a company moves at present.
#[derive(Clone, Copy, Debug)]
pub(super) struct Gait {
    pub speed: Fx,
    /// Keeps its own pace, whatever the group's.
    pub runs: bool,
    pub charges: bool,
    pub flees: bool,
    /// Runs in no order at all.
    pub routs: bool,
    /// Braced, or only just rising from it: the standard does not stir.
    pub rooted: bool,
    /// Enough men are fighting; the rest close up on them.
    pub halted: bool,
    /// Whether men may leave their places for the enemy they have picked.
    pub looses: bool,
}

impl Gait {
    pub fn of(kind: CompanyKind, now: &Affairs, layer: Layer, tick: u64) -> Gait {
        let flees = now.nerve.broken;
        let runs_off = now.orders.task == Task::Withdraw || now.drill.drill == Drill::Feign;
        let charges = !flees && (now.drill.drill == Drill::Charge || now.closes);
        let mut speed = company_def(kind).speed;
        if flees {
            speed *= fx!("1.15");
        } else if runs_off || charges {
            speed *= fx!("1.3");
        }
        match now.orders.shape {
            Shape::Column => speed *= fx!("1.15"),
            Shape::Square => speed /= 2,
            _ => {}
        }
        speed *= saladin_sim::water::pace(now.supply.thirst);
        Gait {
            speed,
            runs: flees || runs_off || charges,
            charges,
            flees: flees || runs_off,
            routs: flees,
            rooted: !flees
                && (now.drill.drill == Drill::Brace || (now.drill.drill == Drill::None && tick < now.drill.until)),
            halted: now.meets() && !now.closes && now.contact.locked && layer == Layer::Ground,
            looses: !flees && !runs_off && now.contact.foe != 0,
        }
    }
}

/// Where a man is to be, and how.
#[derive(Clone, Copy, Debug)]
pub(super) struct Goal {
    pub place: Spot,
    pub speed: Fx,
    pub face: u8,
    /// Looks the way of `face` even as he moves.
    pub squared: bool,
    pub charges: bool,
    pub flees: bool,
    /// Waits his turn at the foot of a way up or down.
    pub queues: bool,
}

impl Default for Goal {
    fn default() -> Goal {
        Goal { place: Spot::default(), speed: Fx::ZERO, face: 0, squared: false, charges: false, flees: false, queues: false }
    }
}

#[derive(Default)]
pub(super) struct Dressing {
    at: Vec<V2>,
    order: Vec<(Fx, Fx, u16)>,
    slots: Vec<u8>,
    wall: Vec<V2>,
    /// Places near by that companies before this one have taken.
    held: Vec<V2>,
    moves: Vec<(usize, Body, Fx, bool)>,
}

fn trail(route: &Route) -> Trail<'_> {
    Trail {
        points: &route.points,
        next: usize::from(route.next),
        anchor: Spot { at: route.anchor, layer: route.layer },
        heading: route.heading,
    }
}

fn files_wanted(order: &Order, men: i32, marching: bool) -> u8 {
    let own = if order.files == 0 { default_files(men) } else { order.files };
    let files = match order.shape {
        Shape::Column => 2,
        Shape::Square if !marching => default_files(men / 3 + 1),
        _ => own,
    };
    files.min(men.clamp(1, 255) as u8)
}

/// Men take the places nearest to them for a new direction, and the standard
/// goes to the front of them, so everybody's first step is forward.
pub(super) fn fall_in(band: &Band, route: &mut Route, order: &Order, from_amid: bool, s: &mut Scratch) {
    let men = band.to - band.from;
    if route.files == 0 {
        route.files = files_wanted(order, men as i32, true);
    }
    if !from_amid {
        return;
    }
    dress(band, heading_dir(route.heading), order.shape, route.files, s);
    let ranks = battle_line::ranks(men as i32, route.files);
    let mut left = pitch(band.kind) * Fx::from_num(ranks - 1) / 2;
    while let Some(&goal) = route.points.get(usize::from(route.next)) {
        // Up or down a wall the standard goes only on the march, step by step.
        if goal.layer != route.layer {
            return;
        }
        let gap = dist(route.anchor, goal.at);
        if gap > left {
            route.anchor = step_toward(route.anchor, goal.at, left, Fx::ZERO).pos;
            return;
        }
        left -= gap;
        route.anchor = goal.at;
        route.next += 1;
    }
}

fn dress(band: &Band, facing: V2, shape: Shape, files: u8, s: &mut Scratch) {
    let men = &mut s.roster.men[band.men()];
    let d = &mut s.ranks;
    d.at.clear();
    d.at.extend(men.iter().map(|m| m.body.pos));
    battle_line::dress(&d.at, facing, shape, files, &mut d.order, &mut d.slots);
    for (m, slot) in men.iter_mut().zip(&d.slots) {
        m.soldier.slot = *slot;
    }
}

/// How willing the standard is to go on: it slows for men who lag, but not for
/// the few when most are up with it. One man shut in somewhere holds up nobody.
pub(super) fn patience(band: &Band, route: &Route, men: &[Man]) -> Fx {
    let ranks = battle_line::ranks(men.len() as i32, route.files);
    let amid = trail(route).along(-pitch(band.kind) * Fx::from_num(ranks - 1) / 2);
    let willing = |lag: Fx| ((fx!("4") - lag) / 2).clamp(fx!("0.1"), Fx::ONE);
    let all = willing(dist(amid.at, band.middle));
    if all == Fx::ONE {
        return all;
    }
    let mut gaps = [Fx::ZERO; COMPANY_MAX];
    let gaps = &mut gaps[..men.len().min(COMPANY_MAX)];
    for (gap, m) in gaps.iter_mut().zip(men) {
        *gap = dist2(m.body.pos, amid.at);
    }
    gaps.sort_unstable();
    all.max(willing(saladin_sim::fx_sqrt(gaps[gaps.len() / 2])))
}

/// Give every man of a company his goal. `halt` marks the tick it arrives.
pub(super) fn form(world: &World, lie: &Lie, band: &Band, route: &mut Route, (order, gait): (&Order, Gait), halt: bool, s: &mut Scratch) {
    let men = (band.to - band.from) as i32;
    let spread = pitch(band.kind);
    let marching = !route.arrived;
    // A wedge that has struck home spreads out to bring every man in.
    let shape = if gait.halted && order.shape == Shape::Wedge { Shape::Line } else { order.shape };
    let order = &Order { shape, ..*order };
    let want = files_wanted(order, men, marching);
    if marching {
        route.files = files_through(lie, route, want, men, spread, order.shape);
    } else if halt || route.files != want {
        route.files = want;
        dress(band, heading_dir(route.heading), shape, want, s);
    }
    if !marching && route.layer == Layer::Walkway {
        lie.works.posts(band.team, Tile::under(route.anchor), men as usize, lie.engine, &mut s.ranks.wall);
    } else {
        s.ranks.wall.clear();
    }
    s.ranks.held.clear();
    if route.arrived && !gait.flees && !gait.halted {
        let near = |b: &&Band| b.team == band.team && dist2(b.middle, band.middle) < NEIGHBOURS * NEIGHBOURS;
        for b in s.roster.bands.iter().take_while(|b| b.id != band.id).filter(near) {
            if world.get::<Route>(b.entity).is_some_and(|r| r.arrived) {
                s.ranks.held.extend(s.goals[b.men()].iter().filter(|g| g.place.layer == route.layer).map(|g| g.place.at));
            }
        }
    }
    let climbs = marching && {
        let ahead = route.points.get(usize::from(route.next)..).unwrap_or_default();
        ahead.iter().find(|p| p.layer != route.layer).is_some_and(|p| dist2(p.at, route.anchor) < fx!("9"))
    };
    let line = trail(route);
    let files = i32::from(route.files);
    let (def, range) = (company_def(band.kind), company_def(band.kind).range);
    let mut spare = 0;
    // Whoever shoots at a wall makes way for others only as far as he still reaches it.
    let wall = get::<Building>(world, order.subject).filter(|_| order.task == Task::Attack && range >= super::super::fight::THROW);
    let reaches = |at: V2| wall.is_none_or(|b| b.tiles().any(|t| dist2(t.centre(), at) <= (range - fx!("0.5")) * (range - fx!("0.5"))));
    let mut rank_now = (-1, Spot::default(), V2::ZERO, Fx::ZERO, Fx::ZERO);
    for i in band.men() {
        let m = &s.roster.men[i];
        let mut goal = Goal {
            place: Spot::default(),
            speed: gait.speed,
            face: route.heading,
            squared: route.arrived,
            charges: gait.charges,
            flees: gait.flees,
            queues: climbs || m.body.layer != route.layer,
        };
        if gait.looses
            && let Some(foe) = get::<Body>(world, m.soldier.target)
        {
            let alongside = def.role == Role::Hull && gait.charges && get::<Member>(world, m.soldier.target).is_some_and(|t| t.0 == order.subject);
            let closes = alongside || get::<Soldier>(world, m.soldier.target).is_some_and(|f| def.rides_down(f.kind));
            let range = if closes && !alongside { saladin_sim::scale::span("sabre") } else if alongside { Fx::ZERO } else { range };
            let reach = range + places(1, 3);
            let gap = dist(foe.pos, m.body.pos);
            let near = gap <= reach;
            // Bows that have come up make their line before they stand and shoot.
            let forms = def.role == Role::Missile && route.arrived && gap > places(2, 1);
            if near && !forms || def.role != Role::Missile && range < super::super::fight::THROW {
                // Stop a hand short of him, and stand there while he is in reach.
                let hold = gap - range * fx!("0.8");
                // A horse at speed goes on through him.
                let through = gait.charges && def.role == Role::Horse && m.soldier.run > Fx::ZERO;
                let at = if through {
                    foe.pos.add(unit(foe.pos.sub(m.body.pos)).scale(fx!("2")))
                } else if near && hold <= places(1, 9) { m.body.pos } else { step_toward(m.body.pos, foe.pos, hold, Fx::ZERO).pos };
                goal.place = Spot { at, layer: m.body.layer };
                goal.face = heading_of(foe.pos.sub(m.body.pos));
                goal.squared = true;
                s.goals[i] = goal;
                continue;
            }
        }
        let slot = i32::from(m.soldier.slot);
        goal.place = if let Some(&at) = s.ranks.wall.get(slot as usize) {
            Spot { at, layer: Layer::Walkway }
        } else if route.arrived {
            let at = slot_at(route.anchor, route.heading, order.shape, slot, men, route.files, spread);
            let anchor = Spot { at: route.anchor, layer: route.layer };
            let held = &s.ranks.held;
            let room = m.radius * fx!("1.8");
            let fits = |lie: &Lie, anchor: Spot, at: V2| {
                fits(lie, anchor, at) && (held.is_empty() || held.iter().all(|&h| dist2(h, at) >= room * room) && reaches(at))
            };
            if fits(lie, anchor, at) {
                Spot { at, ..anchor }
            } else {
                let sides = 6 * ((men + files - 1) / files);
                // Among others they close up beside them. With room to choose they
                // stand deeper first, and wider where a house is at their backs.
                let (first, most) = if held.is_empty() { (SPARE, SPARE + sides) } else { (0, sides + 4 * SPARE) };
                let free = (spare..most).find_map(|n| {
                    spare = n + 1;
                    let at = if (first..first + sides).contains(&n) {
                        beside_at(route.anchor, route.heading, n - first, men, files, spread)
                    } else {
                        let deep = if n < first { n } else { n - sides };
                        spare_at(route.anchor, route.heading, deep, men, route.files, spread)
                    };
                    fits(lie, anchor, at).then_some(at)
                });
                // Where all is taken he stays put, and the press spreads them.
                let near = dist2(m.body.pos, anchor.at) < CLOSE_BY * CLOSE_BY;
                let here = Spot { at: m.body.pos, layer: m.body.layer };
                let stays = near && here.layer == anchor.layer && lie.holds(here) && lie.clear(anchor.at, here.at, here.layer);
                Spot { at: free.unwrap_or(if stays { m.body.pos } else { anchor.at }), ..anchor }
            }
        } else {
            let (file, back) = if order.shape == Shape::Wedge {
                let o = slot_offset(Shape::Wedge, slot, men, route.files, spread);
                (o.x, -o.y)
            } else {
                let rank = slot / files;
                let abreast = (men - rank * files).min(files);
                ((Fx::from_num(slot % files) - Fx::from_num(abreast - 1) / 2) * spread, Fx::from_num(rank) * spread)
            };
            let rank = (back / spread).to_num::<i32>();
            if rank_now.0 != rank {
                let (base, course) = (line.along(-back), line.course(-back));
                let right = V2::new(course.y, -course.x);
                let most = Fx::from_num(files) * spread;
                rank_now = (rank, base, right, lie.room(base, right.scale(-Fx::ONE), most), lie.room(base, right, most));
            }
            let (_, base, right, to_left, to_right) = rank_now;
            // A rank leans away from a bank or a wall before it closes up.
            let half = Fx::from_num(files - 1) / 2 * spread;
            let lean = (half - to_left).max(Fx::ZERO) - (half - to_right).max(Fx::ZERO);
            Spot { at: base.at.add(right.scale((file + lean).clamp(-to_left, to_right))), layer: base.layer }
        };
        goal.squared &= gait.halted || dist2(goal.place.at, m.body.pos) < places(1, 1) * places(1, 1);
        if gait.routs && goal.place.layer == Layer::Ground {
            let astray = goal.place.at.add(heading_dir((m.id % HEADINGS as u64) as u8).scale(places(1, 1)));
            if lie.holds(Spot::ground(astray)) {
                goal.place.at = astray;
            }
        }
        s.goals[i] = goal;
    }
}

/// Whether a place in a halted line can be stood on and seen from the standard.
fn fits(lie: &Lie, anchor: Spot, at: V2) -> bool {
    lie.holds(Spot { at, ..anchor }) && lie.clear(anchor.at, at, anchor.layer)
}

/// Men abreast the way allows between the tail and a little ahead.
fn files_through(lie: &Lie, route: &Route, want: u8, men: i32, spread: Fx, shape: Shape) -> u8 {
    let now = route.files.max(1);
    let depth = if shape == Shape::Wedge { (men - 1).isqrt() } else { battle_line::ranks(men, now) - 1 };
    let (line, tail) = (trail(route), -spread * Fx::from_num(depth));
    let most = spread * Fx::from_num(i32::from(want) - 1);
    let mut fit = i32::from(want);
    let mut at = FORESIGHT;
    while at >= tail && fit > 1 {
        let (base, course) = (line.along(at), line.course(at));
        let right = V2::new(course.y, -course.x);
        let left_room = lie.room(base, right.scale(-Fx::ONE), most);
        let right_room = lie.room(base, right, most);
        // Beyond the first corner nobody has been, so the tail may lie in a wall.
        if lie.holds(base) {
            fit = fit.min(((left_room + right_room + fx!("0.1")) / spread).to_num::<i32>() + 1);
        }
        at -= fx!("0.8");
    }
    let fit = fit.clamp(1, 255) as u8;
    // Wait for room for two more before widening, or the ranks would flicker.
    if fit < now || fit == want || fit >= now + 2 { fit } else { now }
}

/// Where a man goes who cannot get to his place: onto the way his standard
/// came, at the point nearest to it in sight, and up or down where it climbs.
fn follow(line: &Trail, lie: &Lie, from: Spot, exact: bool) -> Option<Spot> {
    // A glance may miss the corner of a wall that a man then catches on.
    let sees = |to: V2| lie.in_sight(from.at, to, from.layer) && (!exact || lie.clear(from.at, to, from.layer));
    if line.anchor.layer != from.layer {
        // The last place where the standard changed over from his layer.
        let gone = &line.points[..line.next.min(line.points.len())];
        let over = gone.windows(2).rev().find(|w| w[0].layer == from.layer && w[1].layer != from.layer);
        if let Some(&[foot, top]) = over {
            if Tile::under(foot.at) == Tile::under(from.at) {
                return Some(top);
            }
            if sees(foot.at) {
                return Some(foot);
            }
        }
    }
    let mut ahead = line.anchor;
    // Beyond its first point nobody has been: a wall may stand across it.
    let most = line.gone().min(LOST);
    let mut back = Fx::ZERO;
    loop {
        let at = line.along(-back);
        if at.layer == from.layer && lie.holds(at) {
            if dist2(at.at, from.at) < fx!("0.4") {
                return Some(ahead);
            }
            if sees(at.at) {
                return Some(at);
            }
        }
        if back >= most {
            return None;
        }
        ahead = at;
        back = (back + Fx::ONE).min(most);
    }
}

/// Where to go first on a way of one's own. It begins with the middle of the tile
/// he is on, which in a crowd at the foot of a stair nobody ever quite reaches.
fn first_step(points: &[Spot], here: Spot) -> Option<Spot> {
    let home = Tile::under(here.at);
    let on = points.iter().skip(1).position(|p| p.layer != here.layer || Tile::under(p.at) != home)? + 1;
    let (before, next) = (points[on - 1], points[on]);
    let climbs = next.layer != here.layer;
    let there = dist2(before.at, here.at) < fx!("0.04");
    Some(if on == 1 || climbs || there { next } else { before })
}

/// Everybody takes one step.
pub(super) fn step(world: &mut World, map: &Map, s: &mut Scratch) {
    let Scratch { roster, goals, ranks, .. } = s;
    roster.scatter(map.size());
    ranks.moves.clear();
    let mut paths = std::mem::take(&mut *world.resource_mut::<Paths>());
    let mut looked = 0;
    for band in &roster.bands {
        let lie = Lie::new(world, map, world.resource::<Joints>(), band.team, band.kind);
        let route = world.get::<Route>(band.entity);
        let halted = route.is_some_and(|r| r.arrived);
        // Where the ranks stand, a man a step away may have a wall between.
        let astray = if halted { Fx::ONE } else { ASTRAY };
        let lines_up = company_def(band.kind).role == Role::Missile && halted;
        for i in band.men() {
            let (m, goal) = (&roster.men[i], &goals[i]);
            let here = Spot { at: m.body.pos, layer: m.body.layer };
            if m.soldier.down > 0 {
                ranks.moves.push((i, m.body, Fx::ZERO, false));
                continue;
            }
            let footing = lie.pace(Tile::under(here.at), here.layer);
            let (shove, block) = crowd(roster, i, goal);
            let go = |to: Spot| -> Spot {
                // He climbs for the next point of his way: his place may lie beyond
                // the wall, on the level he is on already.
                let wish = to.layer;
                let way = to.at.sub(here.at);
                let gap = way.len();
                let hurry = if goal.squared || gap < places(1, 3) {
                    Fx::ONE
                } else if gap < places(2, 1) {
                    HURRY
                } else {
                    RUN
                };
                let pace = goal.speed * TICK * footing * hurry;
                let mut stride = if gap <= pace { way } else { way.scale(pace / gap) };
                if goal.queues && in_queue(roster, goals, i, to.at) {
                    stride = V2::ZERO;
                }
                if let Some(off) = block {
                    let into = stride.x * off.x + stride.y * off.y;
                    if into < Fx::ZERO {
                        stride = stride.sub(off.scale(into));
                    }
                }
                let to = here.at.add(stride).add(shove);
                if dist2(to, here.at) < fx!("0.000001") { here } else { lie.stride(here, to, wish) }
            };
            let far = dist2(goal.place.at, here.at);
            let mut there = here;
            if goal.place.layer == here.layer {
                there = go(goal.place);
            }
            let got = dist2(there.at, here.at);
            let stuck = far > fx!("0.1") && got * 9 < (goal.speed * TICK * footing) * (goal.speed * TICK * footing);
            let barred = |to: Spot| {
                block.is_none()
                    && (!lie.in_sight(here.at, to.at, here.layer) || stuck && !lie.clear(here.at, to.at, here.layer))
            };
            // A man shut in by the land itself has nothing to look for.
            // Nor has one caught under a house: every way out is as good.
            let caught = !lie.may_stand(Tile::under(here.at), here.layer);
            let cut_off = far > ASTRAY * ASTRAY && !map.connected(lie.domain, here.at, goal.place.at);
            if !cut_off
                && !caught
                && (goal.place.layer != here.layer || (stuck || far > astray * astray) && barred(goal.place))
                && let Some(route) = route
            {
                let known = follow(&trail(route), &lie, here, stuck || halted);
                // The rest wait a tick or two to be shown a way of their own.
                let round = known.or_else(|| {
                    if looked >= ALONE_TICK {
                        return None;
                    }
                    let own = paths.search(&lie, here, goal.place, ALONE_BUDGET);
                    looked += own.looked;
                    first_step(&own.points, here)
                });
                let Some(round) = round else {
                    ranks.moves.push((i, m.body, Fx::ZERO, false));
                    continue;
                };
                there = go(round);
                if there.at == here.at && round.layer != here.layer {
                    there = lie.stride(here, step_toward(here.at, round.at, goal.speed * TICK, Fx::ZERO).pos, round.layer);
                }
            }

            let moved = there.at.sub(here.at);
            let far_off = far > fx!("0.36");
            let look = if goal.squared || !far_off && moved.len2() < fx!("0.0004") {
                goal.face
            } else if moved.len2() > fx!("0.0004") {
                heading_of(moved)
            } else {
                m.body.heading
            };
            let heading = turn(m.body.heading % HEADINGS as u8, look % HEADINGS as u8, 2);
            let stride = goal.speed * TICK * footing;
            let run = if !goal.charges {
                Fx::ZERO
            } else if moved.len2() * 2 > stride * stride {
                m.soldier.run + moved.len()
            } else if goal.squared || block.is_some() {
                // Brought up by the enemy, with the blow still to come.
                m.soldier.run
            } else {
                Fx::ZERO
            };
            let forming = lines_up && far > Fx::ONE && moved.len2() * 4 > stride * stride;
            ranks.moves.push((i, Body { pos: there.at, heading, layer: there.layer }, run, forming));
        }
    }
    world.insert_resource(paths);
    for &(i, body, run, forming) in &ranks.moves {
        let m = &roster.men[i];
        if body != m.body && let Some(mut b) = world.get_mut::<Body>(m.entity) {
            *b = body;
        }
        let mut kept = Soldier { run, down: m.soldier.down.saturating_sub(1), ..m.soldier };
        if forming {
            // Nobody draws a bow while he makes his way to his place.
            kept.cooldown = kept.cooldown.max(2);
        }
        if let Some(mut soldier) = world.get_mut::<Soldier>(m.entity)
            && *soldier != kept
        {
            *soldier = kept;
        }
    }
}

/// The nth place beside a company in line: a file on the right, one on the left,
/// and so outwards.
fn beside_at(anchor: V2, heading: u8, n: i32, men: i32, files: i32, spread: Fx) -> V2 {
    let ranks = (men + files - 1) / files;
    let (file, rank) = (n / ranks, n % ranks);
    let out = Fx::from_num(files + 1 + file / 2 * 2) / 2 * spread;
    let (ahead, back) = (heading_dir(heading), Fx::from_num(rank) * spread);
    let side = if file % 2 == 0 { out } else { -out };
    anchor.add(V2::new(ahead.y, -ahead.x).scale(side)).sub(ahead.scale(back))
}

/// Whether somebody who is bound the same way up or down stands before a man on
/// the way to `to`. The nearest always goes on, so a queue never locks.
fn in_queue(roster: &Roster, goals: &[Goal], i: usize, to: V2) -> bool {
    let m = &roster.men[i];
    let (way, left) = (unit(to.sub(m.body.pos)), dist2(to, m.body.pos));
    roster.near.near(m.body.pos, 1).any(|j| {
        let o = &roster.men[j];
        let room = m.radius + o.radius;
        let off = o.body.pos.sub(m.body.pos);
        j != i
            && o.team == m.team
            && o.body.layer == m.body.layer
            && goals[j].queues
            && off.len2() < room * room
            && (dist2(to, o.body.pos), o.id) < (left, m.id)
            && off.x * way.x + off.y * way.y >= Fx::ZERO
    })
}

/// How the bodies round a man press on him, and the way out from an enemy who
/// bars his step.
fn crowd(roster: &Roster, i: usize, goal: &Goal) -> (V2, Option<V2>) {
    let m = &roster.men[i];
    let way = unit(goal.place.at.sub(m.body.pos));
    let aside = V2::new(way.y, -way.x).scale(SHOVE / 2);
    let mut shove = V2::ZERO;
    let mut block: Option<(Fx, V2)> = None;
    let mounted = m.company != 0 && company_def(m.soldier.kind).role == Role::Horse;
    let rides_through = goal.charges && m.soldier.run >= combat::RUN_UP;
    let hull = |m: &Man| m.company != 0 && company_def(m.soldier.kind).role == Role::Hull;
    let ship = hull(m);
    for j in roster.near.near(m.body.pos, if ship { HULLS } else { 1 }) {
        let o = &roster.men[j];
        if j == i || o.body.layer != m.body.layer || o.soldier.down > 0 {
            continue;
        }
        let room = if ship && hull(o) {
            let way = o.body.pos.sub(m.body.pos);
            ships::touching((m.soldier.kind, m.body.heading), (o.soldier.kind, o.body.heading), way)
        } else {
            m.radius + o.radius
        };
        let gap = dist2(m.body.pos, o.body.pos);
        if o.team == m.team {
            let to_him = o.body.pos.sub(m.body.pos);
            let ahead = to_him.x * way.x + to_him.y * way.y > Fx::ZERO;
            if gap < room * room {
                let meet = o.company != m.company && ahead;
                let push = press(m.body.pos, o.body.pos, room, m.id);
                // Companies that meet pass on the right, brushing shoulders.
                shove = shove.add(if meet { push.scale(fx!("0.4")).add(aside) } else { push });
                // A horse does not climb onto the one in front.
                let tight = room * fx!("0.9");
                if mounted && ahead && !meet && gap < tight * tight && block.is_none_or(|b| gap < b.0) {
                    block = Some((gap, unit(m.body.pos.sub(o.body.pos))));
                }
            }
        } else if !goal.flees && !rides_through {
            let bar = room + places(1, 6);
            if gap < bar * bar && block.is_none_or(|b| gap < b.0) {
                block = Some((gap, unit(m.body.pos.sub(o.body.pos))));
            }
            if gap < room * room {
                shove = shove.add(press(m.body.pos, o.body.pos, room, m.id));
            }
        }
    }
    let most = if mounted { HORSE_SHOVE } else { SHOVE };
    if shove.len2() > most * most {
        shove = unit(shove).scale(most);
    }
    (shove, block.map(|b| b.1))
}
