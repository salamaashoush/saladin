//! Speaks for the bot: to its allies, to those who shut it in or are shut in by
//! it, and to whoever offers help from home.

use super::eyes::{FRESH, HOME, foes_near};
use super::hand::{Hand, Own};
use super::marshal::{duty, engaged};
use super::{Desk, strategist};
use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::mind::{Goal, Post, Want};
use saladin_sim::planner::odds::points;
use saladin_sim::{Call, Choice, Fx, Good, Persona, company_def, dist, fx};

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
/// and never at the head of a lost cause.
fn commander(desk: &mut Desk, h: &Hand, mind: &Mind) {
    let Some((_, at, c)) = h.commander else { return };
    if c.fate != Fate::Free {
        return;
    }
    let hope = mind.plan.as_ref().map_or(0, |p| p.hope);
    let out = mind.plan.as_ref().is_some_and(|p| {
        matches!(p.goal, Goal::Meet | Goal::Besiege | Goal::Relieve) || p.goal == Goal::Claim && hope < 99
    });
    let brave = hope >= 100 - h.ch.pride.min(60);
    let fit = |b: &&Own| {
        !b.broken
            && b.nerve > 45
            && b.host == 0
            && b.men >= 6
            && matches!(company_def(b.kind).role, Role::Foot | Role::Horse)
            && duty(mind, b.id).is_none_or(|d| matches!(d.post, Post::Host | Post::Reserve | Post::Guard))
    };
    let with = h.band(c.with);
    if out && brave {
        if with.is_some_and(|b| fit(&b)) {
            return;
        }
        let best = h.bands.iter().filter(fit).filter(|b| dist(b.at, at) < 60).max_by_key(|b| {
            (company_def(b.kind).hp * b.men / 20, company_def(b.kind).speed, std::cmp::Reverse(b.id))
        });
        if let Some(b) = best {
            desk.orders.push(PlayerCommand::Ride { with: b.id, to: None });
        }
    } else if with.is_some_and(|b| b.broken || (!out && !engaged(h, mind, b.at)))
        || with.is_none() && dist(at, h.seat) > 14 && c.goal.is_none()
    {
        desk.orders.push(PlayerCommand::Ride { with: 0, to: Some(h.seat) });
    }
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
