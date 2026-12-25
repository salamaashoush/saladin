//! Speaks for the bot: to its allies, to those who shut it in or are shut in by
//! it, and to whoever offers help from home.

use super::eyes::{FRESH, HOME, foes_near};
use super::hand::{Hand, Own};
use super::marshal::{duty, engaged};
use super::{Desk, strategist};
use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::mind::{Goal, Post, Seen, Want};
use saladin_sim::planner::ground::off_line;
use saladin_sim::planner::odds::points;
use saladin_sim::{Call, Choice, Fx, Good, Persona, V2, company_def, dist, fx};

const SECOND: u64 = TICKS_PER_SECOND;
/// Least ticks between two words to its allies.
const HUSH: u64 = 25 * SECOND;
/// Goods it never gives away, and the most it gives at once.
const KEEP_BACK: i32 = 120;
const GIFT: i32 = 100;

pub fn speak(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    council(world, desk, h);
    calls(desk, h, mind);
    terms(world, desk, h, mind);
    commander(desk, h, mind);
    if h.allies().next().is_some() {
        allies(desk, h, mind);
    }
}

fn council(world: &World, desk: &mut Desk, h: &Hand) {
    if get::<Council>(world, h.player).and_then(|c| c.open).is_some() {
        // The first of each pair is for war in the field, the second for the
        // country and the long siege.
        let choice = match h.persona {
            Persona::Raider | Persona::Zealot => Choice::First,
            Persona::Steward | Persona::Besieger => Choice::Second,
        };
        desk.orders.push(PlayerCommand::Choose { choice });
    }
}

fn calls(desk: &mut Desk, h: &Hand, mind: &Mind) {
    let Some(offer) = h.cause.offer else { return };
    let pressed = points(&foes_near(h, mind, h.seat, HOME, FRESH * 3)) >= 1;
    let away = mind.plan.as_ref().is_some_and(|p| matches!(p.goal, Goal::Besiege | Goal::Claim | Goal::Meet));
    let rank = |c: Call| match c {
        Call::Fleet | Call::Emirs => if pressed { 90 } else { 60 },
        Call::Loan => if h.has(Good::Gold) < 100 { 70 } else { 30 },
        Call::Alms => if h.has(Good::Gold) < 100 { 72 } else { 35 },
        Call::Masons => 40 + i32::from(h.ch.stone) / 4,
        Call::Vow => if away { 65 } else { 40 },
        Call::Pilgrims => 45 + i32::from(h.ch.thrift) / 5,
        Call::WaterTrain => if away { 55 } else { 25 },
        Call::Guides => 35 + i32::from(h.ch.guile) / 4,
        Call::Fidais => 30 + i32::from(h.ch.guile) / 3,
    };
    if let Some(&call) = offer.calls.iter().max_by_key(|&&c| (rank(c), std::cmp::Reverse(c as u8))) {
        desk.orders.push(PlayerCommand::Answer { call });
    }
}

/// Shut in with no hope of relief, a sensible lord takes good terms for a place
/// that is not his last.
fn terms(world: &World, desk: &mut Desk, h: &Hand, mind: &Mind) {
    for p in &h.buildings {
        let Some(s) = get::<Siege>(world, p.id) else { continue };
        if !matches!(s.terms, Terms::Offered { .. }) {
            continue;
        }
        let foes = foes_near(h, mind, p.b.centre(), fx!("30"), FRESH * 2);
        let f = strategist::force(h, mind);
        let hope = strategist::pct(&f.bands, &foes);
        let last = p.b.kind == saladin_sim::BuildingKind::Keep;
        let accept = !last && h.ch.pride < 60 && hope < 30;
        desk.orders.push(PlayerCommand::AnswerTerms { place: p.id, accept });
    }
}

/// The commander rides with his best company when it is worth the risk to him,
/// and never at the head of a lost cause. His capture costs more than any
/// company, so he is gone before those around him give way.
fn commander(desk: &mut Desk, h: &Hand, mind: &Mind) {
    let Some((_, at, c)) = h.commander else { return };
    if c.fate != Fate::Free {
        return;
    }
    let with = h.band(c.with);
    let foes: Vec<V2> = mind
        .sightings
        .iter()
        .filter(|s| matches!(s.what, Seen::Company { .. }) && h.tick - s.tick <= FRESH * 2 && !s.lost && dist(s.at, at) < 70)
        .map(|s| s.at)
        .collect();
    let close = foes_near(h, mind, at, DANGER, FRESH * 2);
    if !close.is_empty() {
        let guard: Vec<_> = h.bands.iter().filter(|b| !b.broken && b.host == 0 && dist(b.at, at) < 14).map(Own::band).collect();
        let shaken = with.is_some_and(|b| b.broken || b.nerve < 55 || b.men * 2 < b.size);
        if strategist::pct(&guard, &close) < SAFE - h.ch.pride / 4 || shaken || with.is_none() && guard.is_empty() {
            let clear = |p: V2| foes.iter().all(|&f| dist(f, p) > 20);
            let going = c.with == 0 && c.goal.is_some_and(|g| dist(g, at) > 6 && clear(g) && open_road(&foes, at, g));
            if !going && let Some(to) = way_out(desk, h, &foes, at) {
                desk.orders.push(PlayerCommand::Ride { with: 0, to: Some(to) });
            }
            return;
        }
    }
    let hope = mind.plan.as_ref().map_or(0, |p| p.hope);
    let out = mind.plan.as_ref().is_some_and(|p| {
        matches!(p.goal, Goal::Meet | Goal::Besiege | Goal::Relieve) || p.goal == Goal::Claim && hope < 99
    });
    let brave = hope >= 100 - h.ch.pride.min(60);
    // He does not go aboard: whoever is bound over the sea goes without him.
    let stays = |b: &Own| !h.overseas(b.at, h.seat) && duty(mind, b.id).is_none_or(|d| !h.overseas(d.at, h.seat));
    let fit = |b: &&Own| {
        !b.broken
            && stays(b)
            && b.nerve > 55
            && b.host == 0
            && b.men >= 6
            && matches!(company_def(b.kind).role, Role::Foot | Role::Horse)
            && duty(mind, b.id).is_none_or(|d| matches!(d.post, Post::Host | Post::Reserve | Post::Guard))
    };
    if with.is_some_and(|b| fit(&b)) && (out && brave || engaged(h, mind, at, false)) {
        return;
    }
    let best = |reach: i32| {
        let near = h.bands.iter().filter(fit).filter(|b| dist(b.at, at) < reach && open_road(&foes, at, b.at));
        near.max_by_key(|b| (company_def(b.kind).hp * b.men / 20, company_def(b.kind).speed, std::cmp::Reverse(b.id)))
    };
    let away = dist(at, h.seat) > 14;
    if out && brave && let Some(b) = best(60) {
        desk.orders.push(PlayerCommand::Ride { with: b.id, to: None });
    } else if away && c.goal.is_none() && open_road(&foes, at, h.seat) {
        desk.orders.push(PlayerCommand::Ride { with: 0, to: Some(h.seat) });
    } else if away && with.is_none() && c.goal.is_none() && let Some(b) = best(40) {
        desk.orders.push(PlayerCommand::Ride { with: b.id, to: None });
    }
}

/// Enemies this near the commander are his concern, and the chance of the men
/// round him below which he leaves them to it.
const DANGER: Fx = fx!("17");
const SAFE: u8 = 80;

/// Whether a rider can go straight there without passing under their spears.
fn open_road(foes: &[V2], from: V2, to: V2) -> bool {
    let near = |f: V2| {
        let (way, rel) = (to.sub(from), f.sub(from));
        let ahead = way.x * rel.x + way.y * rel.y;
        ahead > Fx::ZERO && dist(f, to) < dist(from, to) + fx!("9") && off_line(f, from, to) < 9
    };
    !foes.iter().any(|&f| near(f))
}

/// Where the commander is furthest from trouble for the least riding: with men
/// who are not in it, at a store, or out in the country.
fn way_out(desk: &Desk, h: &Hand, foes: &[V2], at: V2) -> Option<V2> {
    let ground = desk.study.ground();
    let mut to: Vec<(V2, i32)> = vec![(h.seat, 10)];
    to.extend(h.bands.iter().filter(|b| !b.broken && b.host == 0 && b.men >= 6).map(|b| (b.at, 25)));
    to.extend(h.buildings.iter().filter(|p| p.b.standing() && p.b.def().store).map(|p| (p.b.centre(), 5)));
    for (x, y) in [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)] {
        let out = at.add(V2::new(Fx::from_num(x * 10), Fx::from_num(y * 10)));
        to.push((ground.stand_off(at, out, Fx::from_num(30)), 0));
    }
    to.into_iter()
        .filter(|(p, _)| dist(*p, at) > 6)
        .map(|(p, likes)| {
            let safe = foes.iter().map(|&f| dist(f, p)).min().unwrap_or(Fx::from_num(60)).min(Fx::from_num(60));
            let road = if open_road(foes, at, p) { 0 } else { 40 };
            (safe - dist(at, p) / 4 + Fx::from_num(likes - road), p.x, p.y)
        })
        .max()
        .map(|(_, x, y)| V2::new(x, y))
}

fn allies(desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let tick = h.tick;
    // What they asked for comes before anything it has to say itself.
    for i in 0..mind.wits.asks.len() {
        let a = mind.wits.asks[i];
        if a.answered {
            continue;
        }
        match (a.want, a.good) {
            (Want::Need, Some(good)) => {
                let spare = h.has(good) - KEEP_BACK;
                if spare >= 40 && tick >= mind.wits.gave + 30 * SECOND {
                    mind.wits.gave = tick;
                    mind.wits.asks[i].answered = true;
                    desk.orders.push(PlayerCommand::Tribute { to: a.player, good, amount: spare.min(GIFT) });
                }
            }
            (Want::Look, _) => {
                // Its own scout goes there: the place is asked after like any
                // other that nobody has seen for long.
                for s in mind.wits.holdings.iter_mut().filter(|s| dist(s.at.centre(), a.at) < 20) {
                    s.seen = 0;
                }
                mind.wits.asks[i].answered = true;
            }
            _ => {}
        }
    }
    if tick < mind.wits.spoke + HUSH {
        return;
    }
    let near = points(&foes_near(h, mind, h.seat, HOME, FRESH * 2));
    let ours: Fx = h.bands.iter().filter(|b| dist(b.at, h.seat) < 60).map(Own::points).sum();
    let say = if near > ours && near >= 1 {
        Some((h.seat, SignalKind::Help))
    } else if let Some(p) = mind.plan.as_ref().filter(|p| {
        matches!(p.goal, Goal::Besiege | Goal::Meet) && p.made > mind.wits.spoke && p.against != 0
    }) {
        Some((p.place.centre(), SignalKind::Attack))
    } else {
        [Good::Food, Good::Wood, Good::Stone, Good::Gold]
            .into_iter()
            .find(|&g| h.has(g) < 10 && h.secs() > 240 && tick > mind.wits.spoke + 90 * SECOND)
            .map(|g| (h.seat, SignalKind::Need(g)))
    };
    if let Some((at, kind)) = say {
        mind.wits.spoke = tick;
        desk.orders.push(PlayerCommand::Signal { at, kind });
    }
}
