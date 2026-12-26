//! Carries the plan out: who does what, which step comes next, and when a step
//! has failed. Orders are given once and left alone while they still say what
//! is meant.

use super::eyes::{self, FRESH, HOME, foes_near};
use super::hand::{Hand, Own};
use super::strategist::{self, SAVED, chance_now, force, pct, step, take_up};
use super::{Desk, captain, ferry, note};
use crate::*;
use saladin_sim::companies::{COMPANY_MIN, Role};
use saladin_sim::mind::{
    Doubt, Duty, Goal, Lesson, Method, PLAN_STEPS, Plan, Post, Reason, Seen, Spot, Step, Test, Turn,
};
use saladin_sim::planner::breach::windlass;
use saladin_sim::planner::odds::points;
use saladin_sim::structures::Footing;
use saladin_sim::{
    BuildState, BuildingKind, Domain, Fx, Intent, SiteKind, Task, Tile, V2, company_def, dist, dist2, fx,
};

const SECOND: u64 = TICKS_PER_SECOND;
/// Tiles from where it was sent at which a company has arrived.
const THERE: Fx = fx!("9");
/// How far off its own walls the host waits at home.
const RALLY: i32 = 11;
/// Corners a march is given at once.
const CORNERS: usize = 4;
/// Companies that keep the City while the host is before a castle.
pub const KEEPERS: Fx = fx!("1");
/// Men in a patrol split off to look round.
const PATROL: u8 = 2;

pub fn free_for_plan(mind: &Mind, id: u64) -> bool {
    mind.wits.duties.iter().find(|d| d.company == id).is_none_or(|d| !strategist::bound(d.post))
}

pub fn duty(mind: &Mind, id: u64) -> Option<&Duty> {
    mind.wits.duties.iter().find(|d| d.company == id)
}

pub fn assign(mind: &mut Mind, id: u64, post: Post, at: V2, subject: u64, tick: u64) {
    let d = Duty { company: id, post, at, subject, since: tick, led: 0, stood: (V2::ZERO, 0) };
    match mind.wits.duties.iter_mut().find(|d| d.company == id) {
        Some(old) => *old = d,
        None => mind.wits.duties.push(d),
    }
}

/// The captain leads this company in a fight, its own or one near by.
pub fn led(mind: &mut Mind, id: u64, tick: u64) {
    if let Some(d) = mind.wits.duties.iter_mut().find(|d| d.company == id) {
        d.led = tick;
    }
}

/// The captain has taken this company elsewhere; its standing order must be
/// given anew when he is done.
pub fn unsettle(mind: &mut Mind, id: u64) {
    if let Some(d) = mind.wits.duties.iter_mut().find(|d| d.company == id) {
        d.since = 0;
    }
}

/// Whether an enemy company is close enough that the captain leads this one.
pub fn engaged(h: &Hand, mind: &Mind, at: V2, mounted: bool) -> bool {
    mind.sightings.iter().any(|s| {
        let Seen::Company { men, .. } = s.what else { return false };
        h.tick - s.tick <= FRESH && !s.lost && eyes::faces(s.at, i32::from(men), s.going, at, mounted) && !h.overseas(s.at, at) && !h.walled(s.at, at)
    })
}

fn fights(h: &Hand, mind: &Mind, b: &Own) -> bool {
    engaged(h, mind, b.at, company_def(b.kind).role == Role::Horse)
}

pub fn march(world: &mut World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    mind.wits.duties.retain(|d| h.band(d.company).is_some());
    dislodge(desk, h, mind);
    refit(desk, h, mind);
    scout(world, desk, h, mind);
    errands(desk, h, mind);
    raid(world, desk, h, mind);
    guard(desk, h, mind);
    garrison(desk, h, mind);
    dig_to_meet(world, desk, h, mind);
    sally(desk, h, mind);
    man_walls(world, desk, h, mind);
    rejoin(desk, h, mind);
    if mind.plan.is_none() {
        take_up(h, mind, strategist::settle(h, Reason::Growing));
    }
    if doubted(desk, h, mind) {
        return;
    }
    carry_out(world, desk, h, mind);
}

/// Looks at a company that does not get on before it is pulled away.
const MIRED: u8 = 20;

/// A company held fast by something it can neither reach nor leave alone, such as
/// a wagon behind a wall, is told to break off and go where it was sent.
fn dislodge(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    for d in &mut mind.wits.duties {
        let Some(b) = h.band(d.company) else { continue };
        let fights = h.tick.saturating_sub(b.last_blow) < 10 * SECOND;
        let waits = ferry::before_water(h, b, d.at);
        if dist2(b.at, d.stood.0) > 1 || fights || waits || b.broken || d.since == 0 || dist(b.at, d.at) < THERE + fx!("8") {
            d.stood = (b.at, 0);
            continue;
        }
        d.stood.1 += 1;
        if d.stood.1 >= MIRED {
            d.stood.1 = 0;
            let intent = Intent::to(Task::Withdraw, d.at);
            desk.orders.push(PlayerCommand::Order { companies: vec![b.id], intent, queued: false });
        }
    }
}

/// Order companies about, leaving out those that are already on it and those in
/// a fight.
#[derive(Clone, Copy)]
struct Bid {
    post: Post,
    task: Task,
    at: V2,
    subject: u64,
}

fn send(desk: &mut Desk, h: &Hand, mind: &mut Mind, ids: &[u64], bid: Bid, corners: &[V2]) {
    let stale = unsent(h, mind, ids, bid);
    order(desk, h, mind, stale, bid, corners);
}

/// The same, by a road round whatever lies between that is best kept clear of.
fn send_round(desk: &mut Desk, h: &Hand, mind: &mut Mind, ids: &[u64], bid: Bid, from: V2) {
    let stale = unsent(h, mind, ids, bid);
    if !stale.is_empty() {
        let way = corners(desk, h, mind, from, bid.at);
        order(desk, h, mind, stale, bid, &way);
    }
}

/// Those of `ids` that are free to go and have not been told already.
fn unsent(h: &Hand, mind: &Mind, ids: &[u64], bid: Bid) -> Vec<u64> {
    let mut stale: Vec<u64> = Vec::new();
    for &id in ids {
        let Some(b) = h.band(id) else { continue };
        let slips_by = matches!(bid.task, Task::Withdraw | Task::Occupy) || bid.post == Post::Scout;
        let known = duty(mind, id).copied();
        // Two masters would have it march to and fro.
        let led = known.is_some_and(|d| d.led > 0 && h.tick - d.led <= FRESH);
        if b.broken || ((led || fights(h, mind, b)) && !slips_by) {
            continue;
        }
        let same = known.is_some_and(|d| {
            d.since > 0 && d.post == bid.post && d.subject == bid.subject && dist2(d.at, bid.at) <= 9
        });
        // It stands idle short of where it was sent: something stopped it.
        let stuck = known.is_some_and(|d| h.tick - d.since > 8 * SECOND)
            && dist(b.at, bid.at) > THERE + fx!("5")
            && b.order.task == Task::Hold
            && bid.task != Task::Hold;
        if !same || stuck {
            stale.push(id);
        }
    }
    stale
}

fn order(desk: &mut Desk, h: &Hand, mind: &mut Mind, stale: Vec<u64>, bid: Bid, corners: &[V2]) {
    if stale.is_empty() {
        return;
    }
    for &id in &stale {
        assign(mind, id, bid.post, bid.at, bid.subject, h.tick);
    }
    // Ships see to those who have water before them.
    let stale: Vec<u64> = stale.into_iter().filter(|&id| h.band(id).is_some_and(|b| !ferry::before_water(h, b, bid.at))).collect();
    if stale.is_empty() {
        return;
    }
    let mut queued = false;
    for &c in corners {
        let intent = Intent::to(if bid.task == Task::Hold { Task::Advance } else { bid.task }, c);
        desk.orders.push(PlayerCommand::Order { companies: stale.clone(), intent, queued });
        queued = true;
    }
    let intent = Intent { subject: bid.subject, ..Intent::to(bid.task, bid.at) };
    desk.orders.push(PlayerCommand::Order { companies: stale, intent, queued });
}

/// Corners of a road that keeps away from castles that are not its goal.
fn corners(desk: &mut Desk, h: &Hand, mind: &Mind, from: V2, to: V2) -> Vec<V2> {
    if dist2(from, to) < 400 {
        return Vec::new();
    }
    let ground = desk.study.ground();
    let mut shun: Vec<(V2, Fx)> = mind
        .wits
        .rivals
        .iter()
        .map(|r| (r.seat.centre(), fx!("26")))
        .filter(|(p, r)| dist2(*p, to) > *r * *r && dist2(*p, from) > *r * *r)
        .collect();
    let foes = mind.sightings.iter().filter(|s| matches!(s.what, Seen::Company { .. }) && h.tick - s.tick < 600).map(|s| s.at);
    // The City is garrisoned by somebody whoever it belongs to.
    let city = mind.wits.holdings.iter().filter(|s| s.kind == SiteKind::City && s.owner != h.player).map(|s| s.at.centre());
    // Whoever is close to them already goes away from them first.
    let clear = |p: V2| (p, fx!("20").min(dist(p, from) * fx!("0.9")));
    shun.extend(city.chain(foes).map(clear).filter(|(p, r)| *r > 3 && dist2(*p, to) > *r * *r).take(8));
    let field = desk.study.measure(from, Some(to), false, |c| {
        let p = ground.at(c);
        if shun.iter().any(|(s, r)| dist2(*s, p) <= *r * *r) { 250 } else { 0 }
    });
    let mut points = ground.waypoints(&ground.way(&field, to), CORNERS);
    points.pop();
    points
}

/// How far from its middle a host of this many companies reaches when it is drawn
/// up in one line.
fn spread(companies: usize) -> Fx {
    THERE + Fx::from_num(companies as i32) * fx!("3.5")
}

fn near_all(h: &Hand, ids: &[u64], at: V2, reach: Fx) -> usize {
    ids.iter().filter_map(|&id| h.band(id)).filter(|b| dist2(b.at, at) <= reach * reach).count()
}

/// Reasons to give up the plan, or to change it as it goes.
fn doubted(desk: &mut Desk, h: &Hand, mind: &mut Mind) -> bool {
    let Some(p) = mind.plan.clone() else { return false };
    let f = force(h, mind);
    for d in &p.doubts {
        match *d {
            Doubt::OddsBelow { pct } => {
                let now = chance_now(h, mind, &f, f.at);
                if now < pct && !f.bands.is_empty() {
                    let theirs = points(&foes_near(h, mind, f.at, fx!("26"), FRESH * 2)).round().to_num::<i32>().clamp(1, 99) as u8;
                    let ours = points(&f.bands).round().to_num::<i32>().clamp(0, 99) as u8;
                    let reason = Reason::Stronger { ours, theirs };
                    if dist(f.at, h.seat) > 30 {
                        strategist::close(h, mind, false, reason);
                        take_up(h, mind, strategist::recover(h, reason));
                    } else {
                        mind.wits.surprised = true;
                    }
                    return true;
                }
            }
            Doubt::HomeUnder { companies } => {
                let near = points(&foes_near(h, mind, h.seat, HOME, FRESH));
                if near >= Fx::from_num(companies) && dist(f.at, h.seat) > HOME {
                    mind.wits.surprised = true;
                }
            }
            Doubt::ThirstOver { thirst } => {
                let drinking = p.step().is_some_and(|s| matches!(s.step, Step::Drink { .. }));
                if f.thirst > Fx::from_num(thirst) && !drinking && p.steps.len() < PLAN_STEPS {
                    let ground = desk.study.ground();
                    let field = desk.study.measure(f.at, None, false, |_| 0);
                    if let Some((at, far)) = ground.spring(&field) {
                        let patience = (far / 2).to_num::<u64>() + 40;
                        let drink = step(Step::Drink { at: Tile::under(at) }, Test::Arrived, patience);
                        let mut next = p.clone();
                        next.steps.insert(usize::from(p.at), drink);
                        next.since = h.tick;
                        note(mind, h.tick, &p, Turn::Noted, Reason::Thirsty);
                        mind.plan = Some(next);
                        return false;
                    }
                }
            }
            Doubt::Pointless => {
                let site = mind.wits.holdings.iter().find(|s| s.site == p.subject);
                let ours = site.is_some_and(|s| s.owner == h.player || (s.owner != 0 && !h.hostile(s.owner)));
                let gone = p.against != 0 && !h.alive(p.against);
                if (p.goal == Goal::Claim && ours) || gone {
                    strategist::close(h, mind, true, p.reason);
                    return true;
                }
            }
            Doubt::After { tick } => {
                if h.tick > tick {
                    let reason = p.step().map_or(Reason::Growing, |s| Reason::StepFailed { step: s.step });
                    strategist::close(h, mind, false, reason);
                    return true;
                }
            }
        }
    }
    false
}

/// What has become of the present step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Going,
    Done,
    Failed,
}

fn carry_out(world: &mut World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let Some(p) = mind.plan.clone() else { return };
    let f = force(h, mind);
    let Some(now) = p.step().copied() else {
        let mut all = f.ids.clone();
        all.extend(&f.late);
        wait_together(desk, h, mind, &all);
        return;
    };
    follow(desk, h, mind, &p, &f);
    if f.ids.is_empty() && !matches!(now.step, Step::Scout { .. } | Step::Withdraw) {
        // Everybody is away on something else or gone.
        let stands = p.method == Method::Stand;
        if h.tick - p.since > 30 * SECOND && !stands {
            strategist::drop_plan(h, mind, Reason::Better);
        }
        return;
    }
    let late = h.tick - p.since > now.patience;
    let bid = |task, at: Tile| Bid { post: Post::Host, task, at: at.centre(), subject: 0 };
    let all = f.ids.len();
    let how = match now.step {
        Step::Muster { at, strength } => {
            let ready = water_at_home(desk, h, mind, &f.ids, Post::Host);
            send(desk, h, mind, &ready, bid(Task::Advance, at), &[]);
            let here = near_all(h, &f.ids, at.centre(), spread(all));
            if here >= usize::from(strength).min(all) || late { How::Done } else { How::Going }
        }
        Step::Move { to } | Step::Drink { at: to } => {
            let split = ferry::beach(h, mind, &f.ids, to.centre()).is_some();
            let there = !split && near_all(h, &f.ids, to.centre(), spread(all)) * 3 >= all * 2;
            let drinks = matches!(now.step, Step::Drink { .. });
            let watered = !drinks || f.thirst < 15;
            if there && !watered {
                // The line is wider than the pool: each goes down to it by itself.
                for &id in f.ids.iter().filter(|&&id| h.band(id).is_some_and(|b| b.thirst >= 15)) {
                    send(desk, h, mind, &[id], Bid { post: Post::Reserve, ..bid(Task::March, to) }, &[]);
                }
            } else {
                let next = leg(desk, h, mind, &f, to);
                send(desk, h, mind, &f.ids, bid(Task::Advance, next), &[]);
            }
            match () {
                () if there && watered => How::Done,
                () if late && near_all(h, &f.ids, to.centre(), fx!("20")) * 2 >= all => How::Done,
                // Thirsty men still march on: water was on the way, not the goal.
                () if late && drinks => How::Done,
                () if late => How::Failed,
                () => How::Going,
            }
        }
        Step::Hold { at } => {
            send(desk, h, mind, &f.ids, bid(Task::Hold, at), &[]);
            tested(world, h, mind, &p, now.test, late)
        }
        Step::Strike { at } => {
            strike(desk, h, mind, &p, at);
            let here = near_all(h, &f.ids, at.centre(), fx!("14")) * 2 >= all;
            match tested(world, h, mind, &p, now.test, late) {
                How::Done if here || late => How::Done,
                How::Failed => How::Failed,
                _ => How::Going,
            }
        }
        Step::Lurk { at, watch } => {
            send(desk, h, mind, &f.ids, bid(Task::March, at), &[]);
            let near = foes_near(h, mind, watch.centre(), fx!("9"), FRESH);
            let found = foes_near(h, mind, at.centre(), fx!("9"), FRESH);
            match () {
                () if !near.is_empty() || !found.is_empty() => How::Done,
                () if late => How::Failed,
                () => How::Going,
            }
        }
        Step::Feint { at } => {
            let (horse, _) = apart(h, &f.ids);
            let ground = desk.study.ground();
            let show = ground.stand_off(at.centre(), f.at, fx!("13"));
            send(desk, h, mind, &horse, Bid { post: Post::Screen, task: Task::Advance, at: show, subject: 0 }, &[]);
            let there = near_all(h, &horse, show, THERE) * 2 >= horse.len();
            let drawn = !foes_near(h, mind, at.centre(), fx!("9"), FRESH).is_empty();
            if there && drawn || late { How::Done } else { How::Going }
        }
        Step::Turn { at } => {
            let (horse, _) = apart(h, &f.ids);
            send(desk, h, mind, &horse, Bid { post: Post::Screen, task: Task::March, at: at.centre(), subject: 0 }, &[]);
            if late || near_all(h, &horse, at.centre(), THERE) * 2 >= horse.len() { How::Done } else { How::Going }
        }
        Step::Breach { target } | Step::Storm { target } => {
            assault(world, desk, h, mind, &p, target, matches!(now.step, Step::Storm { .. }));
            let within = matches!(now.step, Step::Breach { .. }) && (holds_gate(world, h, p.against).is_some() || over_wall(world, h, p.against));
            if within { How::Done } else { tested(world, h, mind, &p, now.test, late) }
        }
        Step::Offer { target } => {
            if get::<Siege>(world, target).is_some_and(|s| s.by == h.player && s.terms == Terms::None) {
                desk.orders.push(PlayerCommand::OfferTerms { place: target });
            }
            tested(world, h, mind, &p, now.test, late)
        }
        Step::Scout { at } => {
            wait_at_home(desk, h, mind, &f.ids);
            if eyes::current(h, mind, at.centre(), h.tick - p.made + 10 * SECOND) {
                How::Done
            } else if late {
                How::Failed
            } else {
                How::Going
            }
        }
        Step::Withdraw => {
            let home = rally(desk, h, mind);
            let rest = water_at_home(desk, h, mind, &f.ids, Post::Host);
            let away: Vec<u64> = rest.into_iter().filter(|&id| h.band(id).is_some_and(|b| dist(b.at, home) > 14)).collect();
            send_round(desk, h, mind, &away, Bid { post: Post::Host, task: Task::March, at: home, subject: 0 }, f.at);
            let sound = h.bands.iter().filter(|b| b.nerve > 60 && b.thirst < 20).count() * 3 >= h.bands.len() * 2;
            // Half a host sent out again is beaten again: the ranks fill first while
            // there is bread for it.
            let (men, size) = h.bands.iter().fold((0, 0), |n, b| (n.0 + b.men, n.1 + b.size));
            let filled = men * 5 >= size * 4 || h.skill.arts == 0 || h.has(saladin_sim::Good::Food) < 60;
            if away.is_empty() && sound && filled || late { How::Done } else { How::Going }
        }
        Step::Pitch { .. } | Step::Raise { .. } | Step::Draw { .. } => How::Done,
    };
    match how {
        How::Going => {}
        // Walls that held do not end a siege. To lie before them bleeds him too.
        How::Failed
            if p.method != Method::Starve
                && matches!(now.step, Step::Breach { .. } | Step::Storm { .. })
                && get::<Cause>(world, p.against).is_some_and(|c| c.beset(h.tick)) =>
        {
            let at = Tile::under(desk.study.ground().stand_off(p.place.centre(), f.at, fx!("26")));
            if let Some(p) = mind.plan.as_mut() {
                p.method = Method::Starve;
                p.steps = vec![step(Step::Hold { at }, Test::Elapsed, strategist::INVEST)];
                (p.at, p.since) = (0, h.tick);
            }
        }
        How::Failed => {
            strategist::close(h, mind, false, Reason::StepFailed { step: now.step });
        }
        How::Done => {
            let last = usize::from(p.at) + 1 >= p.steps.len();
            if last {
                if p.goal == Goal::Recover {
                    mind.wits.rest_until = h.tick + h.skill.mercy;
                }
                strategist::close(h, mind, true, p.reason);
            } else if let Some(p) = mind.plan.as_mut() {
                p.at += 1;
                p.since = h.tick;
                mind.wits.leg = None;
            }
        }
    }
}

/// The next corner for a host on the road. It goes from one to the next together:
/// an army that arrives one company at a time is beaten one company at a time.
fn leg(desk: &mut Desk, h: &Hand, mind: &mut Mind, f: &strategist::Force, to: Tile) -> Tile {
    if let Some(shore) = ferry::beach(h, mind, &f.ids, to.centre()) {
        mind.wits.leg = None;
        return Tile::under(shore);
    }
    let there = |at: Tile| near_all(h, &f.ids, at.centre(), spread(f.ids.len())) * 3 >= f.ids.len() * 2;
    if let Some(at) = mind.wits.leg.filter(|&at| at == to || !there(at)) {
        return at;
    }
    let way = corners(desk, h, mind, f.at, to.centre());
    let next = way.into_iter().find(|c| dist2(*c, f.at) > 256).map_or(to, Tile::under);
    mind.wits.leg = Some(next);
    next
}

/// Whoever was raised or healed after the host set out gathers at home, and goes
/// after it only as a body, to a place where it means to stay.
fn follow(desk: &mut Desk, h: &Hand, mind: &mut Mind, p: &Plan, f: &strategist::Force) {
    let late: Vec<_> = f.late.iter().filter_map(|&id| h.band(id)).map(Own::band).collect();
    let stays = p.goal == Goal::Besiege || p.goal == Goal::Claim && p.spot == Spot::Site(SiteKind::City);
    let there = dist2(f.at, p.place.centre()) < 1600;
    let away = f.late.iter().filter_map(|&id| h.band(id)).any(|b| dist(b.at, h.seat) > 40);
    if stays && there && (points(&late) >= 2 || away) {
        let from = h.band(f.late[0]).map_or(h.seat, |b| b.at);
        let told = duty(mind, f.late[0]).filter(|d| d.post == Post::Reserve && dist(d.at, f.at) < 12);
        let at = told.map_or(f.at, |d| d.at);
        send_round(desk, h, mind, &f.late, Bid { post: Post::Reserve, task: Task::Advance, at, subject: 0 }, from);
    } else {
        wait_at_home(desk, h, mind, &f.late);
    }
}

fn tested(world: &World, h: &Hand, mind: &Mind, p: &Plan, test: Test, late: bool) -> How {
    let ok = match test {
        Test::Arrived | Test::Elapsed => late,
        Test::Seen { at } => eyes::current(h, mind, at.centre(), 200),
        Test::Drawn { at, .. } => !foes_near(h, mind, at.centre(), fx!("10"), FRESH).is_empty() || late,
        Test::Fallen { target } => fallen(world, h.team, target),
        Test::Taken { site } => mind.wits.holdings.iter().any(|s| s.site == site && s.owner == h.player),
        Test::OddsAbove { pct: least } => {
            let f = force(h, mind);
            pct(&f.bands, &foes_near(h, mind, p.place.centre(), fx!("26"), FRESH)) >= least
        }
        // Whoever stands at home stands until nobody is left who made him.
        Test::Cleared { .. } if p.method == Method::Stand => {
            h.tick - p.since > 20 * SECOND && foes_near(h, mind, h.seat, HOME, FRESH * 4).is_empty()
        }
        // A place is saved once nobody is left who would raise the alarm again.
        Test::Cleared { at } => {
            let (reach, fresh) = if p.goal == Goal::Relieve { (SAVED, FRESH * 3) } else { (fx!("18"), FRESH * 2) };
            h.tick - p.since > 4 * SECOND && foes_near(h, mind, at.centre(), reach, fresh).is_empty()
        }
    };
    match () {
        () if ok => How::Done,
        () if late => How::Failed,
        () => How::Going,
    }
}

/// As far as its team knows, this piece no longer stands in the way.
fn fallen(world: &World, team: u8, id: u64) -> bool {
    let sight = world.resource::<Vision>().0.get(usize::from(team));
    sight.and_then(|s| s.recall(id)).is_none_or(|m| m.state != BuildState::Standing)
}

fn apart(h: &Hand, ids: &[u64]) -> (Vec<u64>, Vec<u64>) {
    ids.iter().partition(|&&id| h.band(id).is_some_and(|b| company_def(b.kind).role == Role::Horse))
}

/// Go for the enemy where he was last seen, the horse round the side of him when
/// that is the plan.
fn strike(desk: &mut Desk, h: &Hand, mind: &mut Mind, p: &Plan, at: Tile) {
    let f = force(h, mind);
    if let Some(shore) = ferry::beach(h, mind, &f.ids, at.centre()) {
        send(desk, h, mind, &f.ids, Bid { post: Post::Host, task: Task::Advance, at: shore, subject: 0 }, &[]);
        return;
    }
    let mark = mind
        .sightings
        .iter()
        .filter(|s| matches!(s.what, Seen::Company { .. }) && !s.lost && h.tick - s.tick <= FRESH * 2)
        .filter(|s| dist2(s.at, at.centre()) <= 900)
        .min_by_key(|s| (dist2(s.at, f.at), s.id))
        .map_or(at.centre(), |s| s.at);
    // Follow him, but do not chase every step he takes.
    let mark = match p.steps.get(usize::from(p.at)).map(|s| s.step) {
        Some(Step::Strike { .. }) => mind
            .wits
            .duties
            .iter()
            .find(|d| d.post == Post::Host && d.since > 0 && dist2(d.at, mark) < 36)
            .map_or(mark, |d| d.at),
        _ => mark,
    };
    let (horse, rest) = apart(h, &f.ids);
    let way = mark.sub(f.at);
    let far = way.len().max(Fx::ONE);
    let side = V2::new(way.y, -way.x).scale(fx!("15") / far);
    let round = p.method == Method::Flank && !horse.is_empty() && !rest.is_empty() && far > 18;
    if let Some(wing) = desk.study.ground().foothold(mark.add(side)).filter(|_| round) {
        send(desk, h, mind, &horse, Bid { post: Post::Screen, task: Task::Advance, at: wing, subject: 0 }, &[]);
        send(desk, h, mind, &rest, Bid { post: Post::Host, task: Task::Advance, at: mark, subject: 0 }, &[]);
        return;
    }
    send_round(desk, h, mind, &f.ids, Bid { post: Post::Host, task: Task::Advance, at: mark, subject: 0 }, f.at);
}

/// Engines and men with tools at the piece, bows behind them, horse further off
/// to meet whoever comes out.
/// One of our companies stands on a gatehouse of this lord and has it open.
fn holds_gate(world: &World, h: &Hand, lord: u64) -> Option<u64> {
    let sight = world.resource::<Vision>().0.get(usize::from(h.team))?;
    let opened = |id| sight.recall(id).is_some_and(|m| m.owner == lord && m.kind == BuildingKind::Gatehouse && m.open);
    h.bands.iter().find(|b| b.aloft >= 2 && opened(b.order.subject)).map(|b| b.id)
}

/// A company is up on this lord's wall where no gate can be reached: it goes down
/// into the castle by its ladders, and the others follow.
fn over_wall(world: &World, h: &Hand, lord: u64) -> bool {
    let sight = world.resource::<Vision>().0.get(usize::from(h.team));
    let walls: Vec<_> = sight.iter().flat_map(|s| &s.memory).filter(|w| w.owner == lord).copied().collect();
    let up = |b: &&Own| b.aloft * 2 > b.men && walls.iter().any(|w| w.id == b.order.subject);
    h.bands.iter().filter(up).any(|b| windlass(&walls, b.at).is_none())
}

fn assault(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind, p: &Plan, target: u64, storm: bool) {
    let sight = world.resource::<Vision>().0.get(usize::from(h.team));
    let Some(m) = sight.and_then(|s| s.recall(target)).copied() else { return };
    let f = force(h, mind);
    let at = saladin_sim::placement::centre(m.kind, m.at, m.facing);
    let climb = p.method == Method::Escalade && !storm && saladin_sim::fortress::ladders_reach(m.kind, m.level);
    let ground = desk.study.ground();
    // Whoever is up goes along the wall and opens the gate. While the rest go in by
    // it, one company sees to it that it stays open.
    let walls: Vec<_> = sight.iter().flat_map(|s| &s.memory).filter(|w| w.owner == m.owner).copied().collect();
    let storms = |b: &Own| matches!(company_def(b.kind).role, Role::Foot | Role::Horse);
    let keeper = holds_gate(world, h, m.owner).filter(|&k| f.ids.iter().filter_map(|&id| h.band(id)).any(|b| b.id != k && storms(b)));
    let gate_for = |b: &Own| {
        let up = b.aloft * 2 >= b.men && company_def(b.kind).role == Role::Foot;
        let goes = if storm { keeper == Some(b.id) } else { up };
        goes.then(|| windlass(&walls, b.at)).flatten()
    };
    for &id in &f.ids {
        let Some(b) = h.band(id) else { continue };
        let role = company_def(b.kind).role;
        let gate = gate_for(b).and_then(|g| walls.iter().find(|w| w.id == g));
        let bid = match role {
            _ if let Some(g) = gate => {
                let top = saladin_sim::placement::centre(g.kind, g.at, g.facing);
                Bid { post: Post::Host, task: Task::Occupy, at: top, subject: g.id }
            }
            Role::Foot if climb => Bid { post: Post::Host, task: Task::Occupy, at, subject: target },
            Role::Foot | Role::Engine => Bid { post: Post::Host, task: Task::Attack, at, subject: target },
            Role::Missile if storm && b.kind != saladin_sim::CompanyKind::Naffatun => {
                Bid { post: Post::Host, task: Task::Attack, at, subject: target }
            }
            Role::Missile if b.kind == saladin_sim::CompanyKind::Naffatun => {
                Bid { post: Post::Host, task: Task::Attack, at, subject: target }
            }
            Role::Missile => {
                Bid { post: Post::Host, task: Task::Hold, at: ground.stand_off(at, b.at, fx!("8")), subject: 0 }
            }
            Role::Horse if storm => Bid { post: Post::Host, task: Task::Attack, at, subject: target },
            _ => Bid { post: Post::Host, task: Task::Hold, at: ground.stand_off(at, b.at, fx!("14")), subject: 0 },
        };
        let settled = duty(mind, id).is_some_and(|d| d.since > 0 && d.subject == 0 && bid.subject == 0 && dist2(d.at, bid.at) < 100);
        if !settled {
            send(desk, h, mind, &[id], bid, &[]);
        }
    }
}

/// Where the host waits when it waits: before the gate, on the side the enemy
/// would come from.
pub fn rally(desk: &Desk, h: &Hand, mind: &Mind) -> V2 {
    let ground = desk.study.ground();
    let near = mind.wits.rivals.iter().min_by_key(|r| (dist2(r.seat.centre(), h.seat), r.player));
    let to = near.map_or(Tile::new(desk.map.size() / 2, desk.map.size() / 2), |r| r.came_by.unwrap_or(r.seat)).centre();
    let gate = h.standing(BuildingKind::Gatehouse).map(|p| p.b.centre()).min_by_key(|g| (dist2(*g, to), g.x, g.y));
    let before = gate.and_then(|gate| {
        let out = gate.sub(h.seat);
        let far = out.len().max(Fx::ONE);
        ground.foothold(h.seat.add(out.scale((far + fx!("7")) / far)))
    });
    before.unwrap_or_else(|| ground.stand_off(h.seat, to, Fx::from_num(RALLY)))
}

/// The host waits in the City while that is his: whoever holds it wins by
/// standing still, and half an army on either side of the country loses twice.
fn wait_together(desk: &mut Desk, h: &Hand, mind: &mut Mind, ids: &[u64]) {
    let city = mind.wits.holdings.iter().find(|s| s.kind == SiteKind::City && s.owner == h.player).map(|s| s.at.centre());
    let led: Fx = h.bands.iter().map(Own::points).sum();
    let Some(city) = city.filter(|_| h.skill.gathers && led >= 4 && h.tick >= mind.wits.rest_until) else {
        wait_at_home(desk, h, mind, ids);
        return;
    };
    let to = mind.wits.rivals.iter().min_by_key(|r| (dist2(r.seat.centre(), city), r.player)).map_or(h.seat, |r| r.seat.centre());
    let at = desk.study.ground().stand_off(city, to, fx!("9"));
    let (fit, unfit): (Vec<u64>, Vec<u64>) = ids.iter().copied().partition(|&id| {
        h.band(id).is_some_and(|b| b.men * 2 >= b.size && b.nerve > 45 && company_def(b.kind).role != Role::Engine)
    });
    let away: Vec<u64> = fit.into_iter().filter(|&id| h.band(id).is_some_and(|b| dist(b.at, at) > 10)).collect();
    if let Some(from) = away.first().and_then(|&id| h.band(id)).map(|b| b.at) {
        send_round(desk, h, mind, &away, Bid { post: Post::Reserve, task: Task::Advance, at, subject: 0 }, from);
    }
    wait_at_home(desk, h, mind, &unfit);
}

fn wait_at_home(desk: &mut Desk, h: &Hand, mind: &mut Mind, ids: &[u64]) {
    let at = rally(desk, h, mind);
    let post = |b: &Own| dist(b.at, at) > 14;
    let rest = water_at_home(desk, h, mind, ids, Post::Reserve);
    let away: Vec<u64> = rest.into_iter().filter(|&id| h.band(id).is_some_and(post)).collect();
    if away.is_empty() {
        return;
    }
    let from = h.band(away[0]).map_or(at, |b| b.at);
    send_round(desk, h, mind, &away, Bid { post: Post::Reserve, task: Task::Advance, at, subject: 0 }, from);
}

/// Beyond the gate there may be nothing to drink: whoever is dry goes in to the
/// nearest well and stays by it until he has had his fill. Gives back the others.
fn water_at_home(desk: &mut Desk, h: &Hand, mind: &mut Mind, ids: &[u64], post: Post) -> Vec<u64> {
    let reach = saladin_sim::water::CISTERN_REACH - Fx::ONE;
    let mut wells = vec![h.seat];
    wells.extend(h.standing(BuildingKind::Well).map(|w| w.b.centre()));
    let mut rest = Vec::new();
    for &id in ids {
        let Some(b) = h.band(id) else { continue };
        let well = wells.iter().copied().min_by_key(|w| (dist2(*w, b.at), w.x, w.y)).unwrap_or(h.seat);
        let by_it = dist2(b.at, well) < reach * reach;
        if dist(b.at, h.seat) >= 40 || b.thirst <= if by_it { 5 } else { 35 } {
            rest.push(id);
            continue;
        }
        let at = desk.study.ground().stand_off(well, b.at, fx!("4"));
        send(desk, h, mind, &[id], Bid { post, task: Task::March, at, subject: 0 }, &[]);
    }
    rest
}

/// Broken-down companies go home to be filled up, and come back when they are.
fn refit(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    for b in &h.bands {
        let worn = b.men * 2 < b.size;
        let on = duty(mind, b.id).filter(|d| d.post == Post::Refit).copied();
        let home = dist(b.at, h.seat) < 24;
        match on {
            None if worn && b.size >= 6 && !b.broken && !fights(h, mind, b) => {
                send(desk, h, mind, &[b.id], Bid { post: Post::Refit, task: Task::March, at: h.seat, subject: 0 }, &[]);
            }
            Some(d) if b.men * 6 >= b.size * 5 || h.tick - d.since.max(1) > 150 * SECOND && home => {
                mind.wits.duties.retain(|d| d.company != b.id);
                if b.refilling {
                    desk.orders.push(PlayerCommand::Refill { companies: vec![b.id], on: false });
                }
                continue;
            }
            _ => {}
        }
        // Whoever is at a store anyway is made whole while there is bread. On the
        // road new men would trail behind and hold the others up.
        let bread = h.has(saladin_sim::Good::Food) > 50 + h.heads * 2;
        let short = b.men < b.size && bread && home && !b.broken && !fights(h, mind, b) && b.size > i32::from(PATROL) * 2;
        if short != b.refilling {
            desk.orders.push(PlayerCommand::Refill { companies: vec![b.id], on: short });
        }
    }
}

/// Small bodies of one kind standing together are better as one.
fn rejoin(desk: &mut Desk, h: &Hand, mind: &Mind) {
    for (i, a) in h.bands.iter().enumerate() {
        let most = i32::from(company_def(a.kind).men);
        let whole = |b: &Own| !b.broken && b.host == 0 && !fights(h, mind, b);
        if a.men * 3 > most * 2 || !whole(a) || !free_for_plan(mind, a.id) {
            continue;
        }
        let with = h.bands[i + 1..].iter().find(|b| {
            b.kind == a.kind && whole(b) && free_for_plan(mind, b.id) && a.men + b.men <= most && dist2(a.at, b.at) < 100
        });
        if let Some(b) = with {
            desk.orders.push(PlayerCommand::Merge { into: a.id, from: vec![b.id] });
            return;
        }
    }
}

/// Somebody is always out looking. A question from the general goes first, then
/// whatever has not been seen for the longest and matters most.
fn scout(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    if !h.rules.has(saladin_sim::Rules::FOG) || h.secs() < 15 {
        return;
    }
    if mind.wits.question.is_some_and(|q| eyes::current(h, mind, q.centre(), 60 * SECOND)) {
        mind.wits.question = None;
        mind.wits.surprised = true;
    }
    let asked = mind.wits.question.map(Tile::centre);
    let on = mind.wits.duties.iter().find(|d| d.post == Post::Scout).copied();
    let Some(d) = on else {
        let rides = |b: &&Own| !matches!(company_def(b.kind).role, Role::Engine);
        let small = h.bands.iter().filter(rides).find(|b| b.men <= i32::from(PATROL) + 1 && !b.broken);
        let light = h
            .bands
            .iter()
            .filter(|b| !b.broken && company_def(b.kind).role == Role::Horse && free_for_plan(mind, b.id))
            .filter(|_| h.bands.len() >= 4 || asked.is_some())
            .min_by_key(|b| (std::cmp::Reverse(company_def(b.kind).speed), b.id));
        if let Some(b) = small.or(light) {
            assign(mind, b.id, Post::Scout, b.at, 0, 0);
        } else if h.tick >= mind.wits.scouted + 90 * SECOND || mind.wits.scouted == 0 {
            let from = h
                .bands
                .iter()
                .filter(|b| !b.broken && b.men >= i32::from(PATROL) + COMPANY_MIN as i32 + 4 && !fights(h, mind, b))
                .filter(|b| !matches!(company_def(b.kind).role, Role::Engine) && dist(b.at, h.seat) < 40)
                .max_by_key(|b| (company_def(b.kind).speed, std::cmp::Reverse(b.id)));
            if let Some(b) = from {
                mind.wits.scouted = h.tick;
                desk.orders.push(PlayerCommand::Split { company: b.id, men: PATROL });
            }
        }
        return;
    };
    let Some(b) = h.band(d.company) else { return };
    // While he runs from somebody he has other things to think of.
    if !foes_near(h, mind, b.at, captain::REACHED_FOR, FRESH).is_empty() {
        return;
    }
    let there = dist2(b.at, d.at) <= 36 || eyes::sees(world, h.team, d.at) && h.tick - d.since > 60 * SECOND;
    let tired = b.thirst > 70;
    // Somebody new stands near the road: go round him.
    let met = fights(h, mind, b) && h.tick - d.since > 6 * SECOND;
    if met {
        unsettle(mind, d.company);
    }
    if d.since > 0 && !there && !tired && !met && asked.is_none_or(|q| dist(d.at, q) < 20) && h.tick - d.since < 120 * SECOND {
        return;
    }
    let ground = desk.study.ground();
    if tired {
        let field = desk.study.measure(b.at, None, false, |_| 0);
        // A spring he stands at and still thirsts by is dry, or out of his reach.
        // Then he goes home, and does not think of it again on the way.
        let gap = dist2(b.at, d.at);
        let dry = d.since > 0 && (gap <= 1 || gap <= 36 && h.tick - d.since > 40 * SECOND);
        let homeward = d.since > 0 && dist2(d.at, h.seat) <= 9;
        let spring = ground.spring(&field).filter(|_| !dry && !homeward).map(|s| s.0);
        let at = spring.unwrap_or(h.seat);
        send(desk, h, mind, &[b.id], Bid { post: Post::Scout, task: Task::March, at, subject: 0 }, &[]);
        return;
    }
    let age = |seen: u64| if seen == 0 { 6000 } else { (h.tick - seen).min(6000) };
    let mut marks: Vec<(Fx, V2, V2)> = Vec::new();
    for r in &mind.wits.rivals {
        let at = r.seat.centre();
        let look = ground.stand_off(at, b.at, fx!("9"));
        marks.push((Fx::from_num(age(r.seen)) * if r.sure { 3 } else { 5 }, at, look));
    }
    for s in &mind.wits.holdings {
        if s.owner != h.player {
            marks.push((Fx::from_num(age(s.seen)), s.at.centre(), ground.stand_off(s.at.centre(), b.at, fx!("8"))));
        }
    }
    let field = desk.study.measure(b.at, None, false, |_| 0);
    let best = marks
        .into_iter()
        .filter_map(|(want, at, look)| {
            let far = ground.walk(&field, look)?;
            let asked = asked.is_some_and(|q| dist2(q, at) < 100);
            Some((want / (far + fx!("40")) + if asked { Fx::from_num(10_000) } else { Fx::ZERO }, look.x, look.y))
        })
        .filter(|m| m.0 > 3)
        .max();
    if let Some((_, x, y)) = best {
        let to = V2::new(x, y);
        send_round(desk, h, mind, &[b.id], Bid { post: Post::Scout, task: Task::March, at: to, subject: 0 }, b.at);
    }
}

/// Places nobody guards are taken by one company while the host does its work.
fn errands(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    if !h.rules.has(saladin_sim::Rules::CAMPAIGN) {
        return;
    }
    let mut busy = 0;
    for d in mind.wits.duties.clone() {
        if d.post != Post::Site {
            continue;
        }
        let site = mind.wits.holdings.iter().find(|s| s.site == d.subject);
        let done = site.is_none_or(|s| s.owner != 0 && !h.hostile(s.owner));
        let foes = foes_near(h, mind, d.at, fx!("20"), FRESH * 2);
        let ours = h.band(d.company).map(|b| [b.band()]);
        let hopeless = ours.is_some_and(|o| pct(&o, &foes) < h.ch.nerve);
        if done || hopeless || h.tick.saturating_sub(d.since.max(1)) > 200 * SECOND {
            mind.wits.duties.retain(|o| o.company != d.company);
            if !done {
                let place = Tile::under(d.at);
                mind.wits.lessons.push(Lesson { goal: Goal::Claim, method: Method::Direct, place, tick: h.tick });
            }
        } else {
            busy += 1;
            let at = d.at;
            send(desk, h, mind, &[d.company], Bid { post: Post::Site, task: Task::Advance, at, subject: d.subject }, &[]);
        }
    }
    let idle = mind.plan.as_ref().is_none_or(|p| matches!(p.goal, Goal::Settle | Goal::Fortify | Goal::Learn));
    let room = usize::from(h.skill.hands) - 1 + usize::from(idle);
    if busy >= room || h.tick < mind.wits.rest_until {
        return;
    }
    let threatened = points(&foes_near(h, mind, h.seat, HOME, FRESH * 2)) > 0;
    let free: Vec<&Own> = h
        .bands
        .iter()
        .filter(|b| {
            !b.broken && b.points() >= fx!("0.5") && b.thirst < 30 && free_for_plan(mind, b.id) && !fights(h, mind, b)
        })
        .filter(|b| !matches!(company_def(b.kind).role, Role::Engine))
        .collect();
    // The last company at home stays there unless nobody has been seen yet.
    let least = if h.secs() < 420 && mind.wits.near == Fx::ZERO { 1 } else { 2 };
    if threatened || free.len() < least {
        return;
    }
    let ground = desk.study.ground();
    let home = desk.field(h.seat);
    let taken: Vec<u64> = mind.wits.duties.iter().filter(|d| d.post == Post::Site).map(|d| d.subject).collect();
    let target = mind
        .wits
        .holdings
        .iter()
        .filter(|s| s.kind != SiteKind::City && !taken.contains(&s.site))
        .filter(|s| s.owner == 0 || h.hostile(s.owner) && (h.ch.reach >= 40 || free.len() >= MANY))
        .filter(|s| !mind.plan.as_ref().is_some_and(|p| p.subject == s.site))
        .filter(|s| foes_near(h, mind, s.at.centre(), fx!("22"), 60 * SECOND).is_empty())
        .filter(|s| !mind.wits.lessons.iter().any(|l| l.goal == Goal::Claim && dist2(l.place.centre(), s.at.centre()) < 100))
        .filter_map(|s| {
            let far = ground.walk(&home, s.at.centre())?;
            let theirs = mind.wits.rivals.iter().map(|r| dist(r.seat.centre(), s.at.centre())).min().unwrap_or(Fx::MAX);
            let likes = match s.kind {
                SiteKind::Village => 30,
                SiteKind::Khan => 24,
                _ => 0,
            } * (i32::from(h.ch.thrift) + 50) / 100;
            (far < 150 && theirs > 34).then(|| (far - Fx::from_num(likes), s.site, s.at, s.owner))
        })
        .min();
    let Some((_, site, at, owner)) = target else { return };
    // Whoever fights worst for the price goes; the best stay with the host.
    let who = free.iter().min_by_key(|b| {
        let def = company_def(b.kind);
        (dist(b.at, at.centre()) / 20 + Fx::from_num(def.hp * def.attack) / 400, b.id)
    });
    if let Some(b) = who {
        let (id, tick) = (b.id, h.tick);
        send_round(desk, h, mind, &[id], Bid { post: Post::Site, task: Task::Advance, at: at.centre(), subject: site }, b.at);
        let reason = if owner == 0 { Reason::Riches } else { Reason::Undefended { subject: site, seen: tick } };
        let mut side = strategist::settle(h, reason);
        let kind = mind.wits.holdings.iter().find(|s| s.site == site).map_or(SiteKind::Village, |s| s.kind);
        (side.goal, side.spot, side.place, side.against) = (Goal::Claim, Spot::Site(kind), at, owner);
        note(mind, tick, &side, Turn::Began, reason);
    }
}

/// So many companies with nothing to do take what the enemy leaves open, however
/// little their lord cares for distant places.
const MANY: usize = 6;

/// The City is held, not visited: about half the army stays there, chosen from
/// those already on the spot.
fn garrison(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let ours = |s: &&saladin_sim::mind::Holding| s.kind == SiteKind::City && s.owner == h.player;
    let Some(at) = mind.wits.holdings.iter().find(ours).map(|s| s.at.centre()) else {
        mind.wits.duties.retain(|d| d.post != Post::Wall);
        return;
    };
    let on: Vec<u64> = mind.wits.duties.iter().filter(|d| d.post == Post::Wall).map(|d| d.company).collect();
    let all: Fx = h.bands.iter().map(Own::points).sum();
    // One company keeps the gate while the host is out for a decision; whoever
    // leaves half his men behind for that has only half of them where it falls.
    let out = h.skill.arts > 0 && mind.plan.as_ref().is_some_and(|p| p.goal == Goal::Besiege);
    let want = if out { KEEPERS } else { (all / 2).max(fx!("2.5")) };
    let mut have: Fx = on.iter().filter_map(|&id| h.band(id)).map(Own::points).sum();
    let mut ids = on;
    if have + fx!("0.5") < want {
        let mut near: Vec<&Own> = h
            .bands
            .iter()
            .filter(|b| !b.broken && b.points() >= fx!("0.5") && free_for_plan(mind, b.id) && dist(b.at, at) < 30)
            // Nobody on his way somewhere with the host is held back at the gate.
            .filter(|b| !(out && duty(mind, b.id).is_some_and(|d| d.post == Post::Host)))
            .filter(|b| !matches!(company_def(b.kind).role, Role::Engine | Role::Horse))
            .collect();
        near.sort_by_key(|b| (dist2(b.at, at), b.id));
        for b in near {
            if have >= want {
                break;
            }
            have += b.points();
            ids.push(b.id);
        }
    }
    if out {
        ids.sort_by_key(|&id| h.band(id).map_or((Fx::MAX, id), |b| ((b.points() - KEEPERS).abs(), id)));
        ids.truncate(1);
        mind.wits.duties.retain(|d| d.post != Post::Wall || ids.contains(&d.company));
    }
    // Before the gate on the side he comes from, close enough to count as there.
    let to = mind.wits.rivals.iter().min_by_key(|r| (dist2(r.seat.centre(), at), r.player)).map_or(h.seat, |r| r.seat.centre());
    let post = desk.study.ground().stand_off(at, to, fx!("5"));
    // They go to the water one company at a time and stay until they have had
    // their fill.
    let drinks = |b: &&Own| duty(mind, b.id).is_some_and(|d| dist2(d.at, post) > 9) && b.thirst >= 10;
    let dry = ids.iter().filter_map(|&id| h.band(id)).filter(|b| !fights(h, mind, b));
    let dry = dry.clone().find(drinks).or_else(|| dry.filter(|b| b.thirst > 55).max_by_key(|b| (b.thirst, b.id)));
    if let Some(b) = dry {
        let field = desk.study.measure(b.at, None, false, |_| 0);
        if let Some((spring, _)) = desk.study.ground().spring(&field).filter(|s| s.1 < 60) {
            send(desk, h, mind, &[b.id], Bid { post: Post::Wall, task: Task::March, at: spring, subject: 0 }, &[]);
            ids.retain(|&id| id != b.id);
        }
    }
    send(desk, h, mind, &ids, Bid { post: Post::Wall, task: Task::Hold, at: post, subject: 0 }, &[]);
}

/// As many as it takes, and no more, go to meet whoever comes near home.
fn guard(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let foes = foes_near(h, mind, h.seat, HOME, FRESH * 2);
    let on: Vec<u64> = mind.wits.duties.iter().filter(|d| d.post == Post::Guard).map(|d| d.company).collect();
    let whole = mind.plan.as_ref().is_some_and(|p| matches!(p.reason, Reason::HomeThreatened { .. }));
    if foes.is_empty() || whole {
        mind.wits.duties.retain(|d| d.post != Post::Guard);
        return;
    }
    let mut party: Vec<&Own> = on.iter().filter_map(|&id| h.band(id)).filter(|b| !b.broken).collect();
    let weigh = |party: &[&Own]| pct(&party.iter().map(|b| b.band()).collect::<Vec<_>>(), &foes);
    if weigh(&party) < 75 {
        let mut near: Vec<&Own> = h
            .bands
            .iter()
            .filter(|b| !b.broken && b.host == 0 && dist(b.at, h.seat) < 50 && !h.overseas(b.at, h.seat) && free_for_plan(mind, b.id))
            .filter(|b| b.points() >= fx!("0.4") && !matches!(company_def(b.kind).role, Role::Engine))
            .collect();
        near.sort_by_key(|b| (dist2(b.at, h.seat), b.id));
        for b in near {
            if weigh(&party) >= 75 {
                break;
            }
            party.push(b);
        }
    }
    if weigh(&party) < h.ch.nerve {
        // More than a guard can deal with: the general must decide.
        mind.wits.duties.retain(|d| d.post != Post::Guard);
        return;
    }
    let mark = mind
        .sightings
        .iter()
        .filter(|s| matches!(s.what, Seen::Company { .. }) && !s.lost && h.tick - s.tick <= FRESH * 2)
        .filter(|s| dist2(s.at, h.seat) <= HOME * HOME && !h.overseas(s.at, h.seat))
        .min_by_key(|s| (dist2(s.at, h.seat), s.id))
        .map(|s| s.at);
    if let Some(at) = mark {
        let ids: Vec<u64> = party.iter().map(|b| b.id).collect();
        send(desk, h, mind, &ids, Bid { post: Post::Guard, task: Task::Advance, at, subject: 0 }, &[]);
    }
}

/// Odds, in hundredths, at which a company goes out to the mouth of a gallery
/// instead of digging toward it from within.
const SORTIE: u8 = 70;

/// Whether his own men can walk from one place near home to another.
fn way_out(world: &World, h: &Hand, from: Tile, to: Tile) -> bool {
    let (map, works) = (world.resource::<Map>(), world.resource::<Works>());
    let open = |t: Tile| {
        map.passable(Domain::Land, t)
            && works.met_by(h.team, t).is_none_or(|w| w.footing != Footing::Solid && !matches!(w.footing, Footing::Walkway(_) | Footing::Climb(_)))
    };
    let mut seen = std::collections::HashSet::from([from]);
    let mut edge = std::collections::VecDeque::from([from]);
    while let Some(t) = edge.pop_front() {
        if t == to {
            return true;
        }
        for next in [t.step(1, 0), t.step(-1, 0), t.step(0, 1), t.step(0, -1)] {
            if dist2(next.centre(), h.seat) < HOME * HOME && open(next) && seen.insert(next) {
                edge.push_back(next);
            }
        }
    }
    false
}

/// Whoever is heard digging under a wall is met there: by companies that go out
/// to the mouth when they can win it, and else from behind the wall, where each
/// man undoes a part of the work.
fn dig_to_meet(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let mut ours: Vec<u64> = world.resource::<Works>().taken().filter(|(_, c)| c.owner == h.player).map(|(_, c)| c.id).collect();
    ours.sort_unstable();
    ours.dedup();
    let heard = |id: &u64| get::<Mine>(world, *id).copied().filter(|m| m.told && h.hostile(m.by));
    let mut mines: Vec<(u64, Building, Mine)> = ours
        .into_iter()
        .filter_map(|id| Some((id, *get::<Building>(world, id)?, heard(&id)?)))
        .filter(|(_, b, _)| b.kind != BuildingKind::Keep)
        .collect();
    mines.sort_unstable_by_key(|(id, _, m)| (std::cmp::Reverse(m.done), *id));
    mines.truncate(2);
    mind.wits.duties.retain(|d| d.post != Post::Countermine || mines.iter().any(|m| m.0 == d.subject));
    let (map, works) = (world.resource::<Map>().clone(), world.resource::<Works>());
    for (id, b, mine) in mines {
        let open = |t: &Tile| map.passable(Domain::Land, *t) && works.cell(*t).is_none_or(|c| c.footing() == Footing::Open);
        let border = saladin_sim::placement::border(b.kind, b.at, b.facing).into_iter().filter(open);
        let Some(inside) = border.min_by_key(|t| (dist2(t.centre(), h.seat), *t)).filter(|t| *t != mine.mouth) else { continue };
        let on = |b: &&Own| duty(mind, b.id).is_some_and(|d| d.post == Post::Countermine && d.subject == id);
        let mut near: Vec<&Own> = h
            .bands
            .iter()
            .filter(|b| !b.broken && b.host == 0 && b.points() >= fx!("0.4") && company_def(b.kind).role == Role::Foot)
            .filter(|b| dist(b.at, h.seat) < HOME && (on(b) || free_for_plan(mind, b.id)))
            .collect();
        near.sort_by_key(|b| (!on(b), dist2(b.at, inside.centre()), b.id));
        near.truncate(2);
        let ids: Vec<u64> = near.iter().map(|b| b.id).collect();
        let foes = foes_near(h, mind, mine.mouth.centre(), fx!("14"), FRESH * 2);
        let wins = pct(&near.iter().map(|b| b.band()).collect::<Vec<_>>(), &foes) >= SORTIE && way_out(world, h, inside, mine.mouth);
        let (task, at) = if wins { (Task::Advance, mine.mouth) } else { (Task::March, inside) };
        send(desk, h, mind, &ids, Bid { post: Post::Countermine, task, at: at.centre(), subject: id }, &[]);
    }
}

/// Tiles from the mouth of a sally port within which something is worth going
/// out for.
const POUNCE: Fx = fx!("18");
/// Tiles round the prey within which others would come to its help.
const ESCORT: Fx = fx!("8");
/// Courage below which a company that has gone out turns home.
const SPENT: i32 = 45;

/// What stands before the walls within reach of a sally port and does badly at
/// arm's length: engines first, then bows. With the chance `with` has there.
fn prey(h: &Hand, mind: &Mind, port: V2, with: &Own) -> Option<(u64, V2, u8)> {
    mind.sightings
        .iter()
        .filter(|s| !s.lost && h.tick - s.tick <= FRESH * 2 && dist2(s.at, port) <= POUNCE * POUNCE && !h.walled(s.at, port))
        .filter_map(|s| {
            let Seen::Company { kind, .. } = s.what else { return None };
            let order = match company_def(kind).role {
                Role::Engine => 0,
                Role::Missile => 1,
                _ => return None,
            };
            let chance = pct(&[with.band()], &foes_near(h, mind, s.at, ESCORT, FRESH * 2));
            Some(((order, dist2(s.at, port), s.id), (s.id, s.at, chance)))
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, prey)| prey)
}

/// A company goes under the ground from the Keep to the sally port, falls on the
/// engines from behind, and is home again before the host has turned round.
fn sally(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let ports: Vec<(u64, V2)> = h.standing(BuildingKind::Postern).map(|p| (p.id, p.b.centre())).collect();
    mind.wits.duties.retain(|d| d.post != Post::Sally || h.keep.is_some() && ports.iter().any(|p| p.0 == d.subject));
    let Some((keep, _)) = h.keep else { return };
    let nerve = h.ch.nerve;
    for &(port, mouth) in &ports {
        let on = mind.wits.duties.iter().find(|d| d.post == Post::Sally && d.subject == port).copied();
        let Some(d) = on else {
            let fit = |b: &&Own| {
                !b.broken && b.points() >= fx!("0.6") && b.nerve >= 60 && company_def(b.kind).role == Role::Foot
                    && free_for_plan(mind, b.id)
                    && (b.host == keep || b.host == 0 && dist(b.at, h.seat) < HOME && h.walled(b.at, mouth) && !fights(h, mind, b))
            };
            let goes = h.bands.iter().filter(fit).filter_map(|b| {
                let (_, at, chance) = prey(h, mind, mouth, b)?;
                (chance >= nerve).then_some((std::cmp::Reverse(chance), dist2(b.at, h.seat), b.id, at))
            });
            if let Some((.., id, at)) = goes.min_by_key(|g| (g.0, g.1, g.2)) {
                assign(mind, id, Post::Sally, at, port, h.tick);
            }
            continue;
        };
        let Some(b) = h.band(d.company) else { continue };
        let homeward = d.at == mouth;
        let out = b.host == 0 && dist2(b.at, mouth) < dist2(b.at, h.seat);
        let mark = prey(h, mind, mouth, b).filter(|p| p.2.saturating_add(20) >= nerve && b.nerve >= SPENT && b.points() >= fx!("0.3"));
        let home = homeward || mark.is_none();
        if home && !out && b.host != port {
            mind.wits.duties.retain(|d| d.company != b.id);
            continue;
        }
        let at = mark.filter(|_| !home).map_or(mouth, |m| m.1);
        if let Some(d) = mind.wits.duties.iter_mut().find(|d| d.company == b.id) {
            (d.at, d.stood) = (at, (b.at, 0));
        }
        let intent = match mark.filter(|_| !home && (out || b.host == port)) {
            Some((foe, ..)) => Intent { subject: foe, ..Intent::to(Task::Attack, at) },
            None if out || b.host == port || b.host == keep && b.inside => Intent { subject: port, ..Intent::to(Task::Occupy, mouth) },
            None => Intent { subject: keep, ..Intent::to(Task::Occupy, h.seat) },
        };
        if !b.broken && (b.order.task, b.order.subject) != (intent.task, intent.subject) {
            desk.orders.push(PlayerCommand::Order { companies: vec![b.id], intent, queued: false });
        }
    }
}

/// Bows sent up the wall together stand this far apart along it.
const APART: i32 = 7;

/// A lord who will not meet his enemy in the open puts his bows on the wall on
/// the side the enemy stands, and calls them down when he is gone.
fn man_walls(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let stands = mind.plan.as_ref().is_some_and(|p| p.method == Method::Stand && matches!(p.reason, Reason::HomeThreatened { .. }));
    let foe = stands.then(|| strategist::nearest_foe(h, mind, h.seat, HOME)).flatten();
    let Some(foe) = foe else {
        mind.wits.duties.retain(|d| d.post != Post::Parapet);
        return;
    };
    let works = world.resource::<Works>();
    let mut walk: Vec<Tile> = works
        .taken()
        .filter(|(t, c)| {
            c.owner == h.player && c.kind == BuildingKind::Wall && c.state == BuildState::Standing && dist(t.centre(), h.seat) < HOME
        })
        .map(|(t, _)| t)
        .collect();
    // A wall that nobody has a way up to is only a wall.
    let ways: Vec<Tile> = works
        .taken()
        .filter(|(_, c)| {
            c.owner == h.player && c.state == BuildState::Standing && matches!(c.footing(), Footing::Climb(_) | Footing::Gate(_))
        })
        .map(|(t, _)| t)
        .collect();
    let apart = |a: Tile, b: Tile| (a.tx - b.tx).abs().max((a.ty - b.ty).abs());
    walk.retain(|t| ways.iter().any(|w| apart(*t, *w) <= APART));
    let bows: Vec<u64> = h
        .bands
        .iter()
        .filter(|b| !b.broken && b.host == 0 && company_def(b.kind).role == Role::Missile && dist(b.at, h.seat) < HOME)
        .filter(|b| free_for_plan(mind, b.id) || duty(mind, b.id).is_some_and(|d| d.post == Post::Parapet))
        .map(|b| b.id)
        .collect();
    let mut manned: Vec<Tile> = Vec::new();
    for id in bows {
        let post = duty(mind, id).filter(|d| d.post == Post::Parapet).map(|d| Tile::under(d.at));
        // Whoever stands up there stays while the enemy is before his stretch.
        let near = |t: &Tile| dist(t.centre(), foe.at);
        let free = walk.iter().filter(|t| manned.iter().all(|m| apart(**t, *m) >= APART));
        let best = free.min_by_key(|t| (near(t), **t)).copied();
        let kept = post.filter(|p| walk.contains(p) && best.is_none_or(|b| near(p) < near(&b) + fx!("10")));
        let Some(at) = kept.or(best) else { break };
        manned.push(at);
        send(desk, h, mind, &[id], Bid { post: Post::Parapet, task: Task::March, at: at.centre(), subject: 0 }, &[]);
    }
}

/// What the captain of the watch does for a lord who keeps his army to himself:
/// companies left idle at home go out to an enemy they can beat, stand before
/// the Keep against one they cannot, and go back where they stood afterwards.
pub fn watch(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    /// Places in a line lie this far from the spot the line was sent to.
    const LINE: Fx = fx!("16");
    let on: Vec<Duty> = mind.wits.duties.iter().filter(|d| d.post == Post::Guard).copied().collect();
    // Whoever has had other orders since is his lord's again.
    let ours = |d: &&Duty| {
        h.band(d.company).is_some_and(|b| !b.broken && (b.order.task == Task::Hold || dist(b.order.at, d.at) <= LINE || fights(h, mind, b)))
    };
    let on: Vec<Duty> = on.iter().filter(ours).copied().collect();
    let foes = foes_near(h, mind, h.seat, HOME, FRESH * 2);
    if foes.is_empty() {
        mind.wits.duties.clear();
        for d in on {
            let intent = Intent::to(Task::March, d.stood.0);
            desk.orders.push(PlayerCommand::Order { companies: vec![d.company], intent, queued: false });
        }
        return;
    }
    let mut party: Vec<&Own> = on.iter().filter_map(|d| h.band(d.company)).collect();
    let idle = |b: &&Own| {
        !b.broken && b.host == 0 && b.order.task == Task::Hold && b.points() >= fx!("0.4")
            && dist(b.at, h.seat) < 50 && !h.overseas(b.at, h.seat)
            && company_def(b.kind).role != Role::Engine && !on.iter().any(|d| d.company == b.id)
    };
    let mut near: Vec<&Own> = h.bands.iter().filter(idle).collect();
    near.sort_by_key(|b| (dist2(b.at, h.seat), b.id));
    let weigh = |party: &[&Own]| pct(&party.iter().map(|b| b.band()).collect::<Vec<_>>(), &foes);
    for b in near {
        if weigh(&party) >= 75 {
            break;
        }
        party.push(b);
    }
    let mark = mind
        .sightings
        .iter()
        .filter(|s| matches!(s.what, Seen::Company { .. }) && !s.lost && h.tick - s.tick <= FRESH * 2)
        .filter(|s| dist2(s.at, h.seat) <= HOME * HOME && !h.overseas(s.at, h.seat))
        .min_by_key(|s| (dist2(s.at, h.seat), s.id))
        .map(|s| s.at);
    let Some(foe) = mark.filter(|_| !party.is_empty()) else { return };
    let (task, at) = if weigh(&party) >= h.ch.nerve {
        (Task::Advance, foe)
    } else {
        (Task::March, desk.study.ground().stand_off(h.seat, foe, fx!("6")))
    };
    let posts: Vec<(u64, V2)> = party
        .iter()
        .map(|b| (b.id, on.iter().find(|d| d.company == b.id).map_or(b.at, |d| d.stood.0)))
        .collect();
    mind.wits.duties = on;
    let ids: Vec<u64> = posts.iter().map(|p| p.0).collect();
    send(desk, h, mind, &ids, Bid { post: Post::Guard, task, at, subject: 0 }, &[]);
    for d in &mut mind.wits.duties {
        if let Some((_, post)) = posts.iter().find(|p| p.0 == d.company) {
            d.stood.0 = *post;
        }
    }
}

/// Horse that is not needed elsewhere goes for wagons and outlying fields.
fn raid(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    for d in mind.wits.duties.clone() {
        if d.post != Post::Raid {
            continue;
        }
        let Some(b) = h.band(d.company) else { continue };
        let gone = get::<Caravan>(world, d.subject).is_none() && fallen(world, h.team, d.subject);
        let foes = foes_near(h, mind, b.at, fx!("20"), FRESH);
        let caught = pct(&[b.band()], &foes) < h.ch.nerve;
        if gone || caught || b.thirst > 75 || h.tick - d.since.max(1) > 90 * SECOND {
            mind.wits.duties.retain(|o| o.company != d.company);
            // What has been dealt with is no longer looked for.
            mind.sightings.retain(|s| !gone || s.id != d.subject);
            if !gone {
                let place = Tile::under(d.at);
                mind.wits.lessons.push(Lesson { goal: Goal::Raid, method: Method::Direct, place, tick: h.tick });
            }
        }
    }
    let on = mind.wits.duties.iter().filter(|d| d.post == Post::Raid).count();
    // What came to nothing here is not tried again at once.
    let sour = |mind: &Mind, at: V2| mind.wits.lessons.iter().any(|l| l.goal == Goal::Raid && dist2(l.place.centre(), at) < 625);
    if on + 1 >= usize::from(h.skill.hands).max(2) || h.tick < mind.wits.rest_until {
        return;
    }
    let idle = mind.plan.as_ref().is_none_or(|p| matches!(p.goal, Goal::Settle | Goal::Fortify | Goal::Learn));
    let fit = |b: &&Own| !b.broken && b.thirst < 40 && b.nerve > 50 && free_for_plan(mind, b.id) && !fights(h, mind, b);
    let wagon = mind
        .sightings
        .iter()
        .filter(|s| s.what == Seen::Caravan && h.tick - s.tick <= FRESH * 2 && !sour(mind, s.at))
        .filter_map(|s| {
            let guard = foes_near(h, mind, s.at, fx!("14"), FRESH * 2);
            let who = h.bands.iter().filter(fit).filter(|b| {
                let horse = company_def(b.kind).role == Role::Horse;
                !h.overseas(b.at, s.at) && dist(b.at, s.at) < if horse { 70 } else { 24 } && pct(&[b.band()], &guard) >= h.ch.nerve
            });
            let b = who.min_by_key(|b| (dist2(b.at, s.at), b.id))?;
            Some((dist2(b.at, s.at), s.id, s.at, s.owner, b.id))
        })
        .min_by_key(|w| (w.0, w.1));
    if let Some((_, id, at, owner, who)) = wagon {
        send(desk, h, mind, &[who], Bid { post: Post::Raid, task: Task::Attack, at, subject: id }, &[]);
        began_raid(h, mind, at, owner, Reason::Undefended { subject: id, seen: h.tick });
        return;
    }
    if h.ch.reach < 60 || !idle || h.secs() < 300 || on > 0 {
        return;
    }
    let Some(b) = h.bands.iter().filter(fit).find(|b| company_def(b.kind).role == Role::Horse && b.points() >= fx!("0.7")) else {
        return;
    };
    let Some(sight) = world.resource::<Vision>().0.get(usize::from(h.team)) else { return };
    let field = sight
        .memory
        .iter()
        .filter(|m| m.kind == BuildingKind::Farm && m.state == BuildState::Standing && h.hostile(m.owner))
        .map(|m| (saladin_sim::placement::centre(m.kind, m.at, m.facing), m.id, m.owner))
        .filter(|(at, ..)| foes_near(h, mind, *at, fx!("22"), 40 * SECOND).is_empty() && dist(*at, b.at) < 170 && !h.overseas(*at, b.at))
        .filter(|(at, ..)| !mind.wits.lessons.iter().any(|l| l.goal == Goal::Raid && dist2(l.place.centre(), *at) < 400))
        .min_by_key(|(at, id, _)| (dist2(*at, b.at), *id));
    if let Some((at, id, owner)) = field {
        let who = b.id;
        send_round(desk, h, mind, &[who], Bid { post: Post::Raid, task: Task::Attack, at, subject: id }, b.at);
        began_raid(h, mind, at, owner, Reason::Undefended { subject: id, seen: h.tick });
        mind.wits.lessons.push(Lesson {
            goal: Goal::Raid,
            method: Method::Direct,
            place: Tile::under(at),
            tick: h.tick,
        });
    }
}

fn began_raid(h: &Hand, mind: &mut Mind, at: V2, owner: u64, reason: Reason) {
    let mut side = strategist::settle(h, reason);
    (side.goal, side.spot, side.place, side.against) = (Goal::Raid, Spot::Field, Tile::under(at), owner);
    note(mind, h.tick, &side, Turn::Began, reason);
}
