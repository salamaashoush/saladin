//! Leads whoever is face to face with the enemy.

use super::eyes::{CONTACT, FRESH, HOME, faces, foes_near, weigh};
use super::hand::{Hand, Own};
use super::marshal::{duty, led, unsettle};
use super::strategist::pct;
use super::Desk;
use crate::*;
use saladin_sim::companies::Role;
use saladin_sim::mind::{Method, Post, Seen, Step};
use saladin_sim::planner::battle::{Field, Foe, Friend, Move, Stance, lead as line};
use saladin_sim::planner::odds::Band;
use saladin_sim::{Drill, Fx, Intent, Task, V2, company_def, dist, dist2, fx};

/// Companies this near each other fight one battle.
const TOGETHER: Fx = fx!("20");
/// A new place this near the old one is not worth an order.
const SAME: Fx = fx!("3");
/// An enemy this near a scout reaches for him, and he runs.
pub(super) const REACHED_FOR: Fx = fx!("10");
/// Whoever has got this near to where he fled is there.
const SAFE: Fx = fx!("8");

pub fn lead(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind) {
    let foes: Vec<(Foe, Band)> = mind
        .sightings
        .iter()
        .filter(|s| h.tick - s.tick <= FRESH && !s.lost)
        .filter_map(|s| {
            let Seen::Company { kind, men } = s.what else { return None };
            Some((Foe { id: s.id, kind, at: s.at, men: i32::from(men), going: s.going }, weigh(h, s)?))
        })
        .collect();
    if foes.is_empty() {
        return;
    }
    // Whoever has slipped out by the sally port is there for one thing only.
    let sallies: Vec<u64> = mind.wits.duties.iter().filter(|d| d.post == Post::Sally).map(|d| d.company).collect();
    let led = |b: &Own| b.host == 0 && !sallies.contains(&b.id);
    let near = |b: &Own| foes.iter().any(|(f, _)| meets(h, b, f));
    let mut left: Vec<u64> = h.bands.iter().filter(|b| led(b) && near(b)).map(|b| b.id).collect();
    if left.is_empty() {
        return;
    }
    mind.wits.fought = h.tick;
    while let Some(first) = left.first().copied() {
        // Everybody near enough to help belongs to the same battle.
        let mut group = vec![first];
        let mut i = 0;
        while let Some(&id) = group.get(i) {
            i += 1;
            let Some(at) = h.band(id).map(|b| b.at) else { continue };
            for b in h.bands.iter().filter(|b| led(b) && dist2(b.at, at) <= TOGETHER * TOGETHER) {
                if !group.contains(&b.id) {
                    group.push(b.id);
                }
            }
        }
        left.retain(|id| !group.contains(id));
        fight(world, desk, h, mind, &group, &foes);
    }
}

fn meets(h: &Hand, b: &Own, f: &Foe) -> bool {
    faces(f.at, f.men, f.going, b.at, company_def(b.kind).role == Role::Horse) && !h.overseas(f.at, b.at) && !h.walled(f.at, b.at)
}

fn fight(world: &World, desk: &mut Desk, h: &Hand, mind: &mut Mind, group: &[u64], all: &[(Foe, Band)]) {
    let bands: Vec<_> = group.iter().filter_map(|&id| h.band(id)).collect();
    let men: i32 = bands.iter().map(|b| b.men).sum();
    if men == 0 {
        return;
    }
    let sum = bands.iter().fold(V2::ZERO, |a, b| a.add(b.at.scale(Fx::from_num(b.men))));
    let middle = V2::new(sum.x / i64::from(men), sum.y / i64::from(men));
    let here: Vec<&(Foe, Band)> =
        all.iter().filter(|(f, _)| bands.iter().any(|b| dist(b.at, f.at) <= CONTACT + fx!("6"))).collect();
    if here.is_empty() {
        return;
    }
    let ours: Vec<Band> = bands.iter().filter(|b| !b.broken).map(|b| b.band()).collect();
    let mut theirs: Vec<Band> = here.iter().map(|f| f.1).collect();
    // Friends of our side count as well as our own.
    let mut with = ours.clone();
    let known = allies_near(world, h, middle);
    with.extend(known);
    let home = dist(middle, h.seat) < HOME * fx!("0.6");
    if home {
        // Towers, the Keep and men still coming out of the yards.
        theirs.iter_mut().for_each(|b| b.heart *= fx!("0.85"));
    }
    let chance = pct(&with, &theirs);
    let post = group.iter().filter_map(|&id| duty(mind, id)).map(|d| d.post).find(|p| *p == Post::Scout);
    if post.is_some() && group.len() == 1 && !here.iter().any(|(f, _)| dist2(f.at, middle) <= REACHED_FOR * REACHED_FOR) {
        // A scout who has seen them goes round; only one they reach for runs.
        return;
    }
    let clash = here.iter().any(|(f, _)| bands.iter().any(|b| dist2(b.at, f.at) <= 16));
    let nerve = i32::from(h.ch.nerve);
    // Once blows are struck it takes more to turn away: men die with their backs
    // to the enemy.
    let least = nerve - 12 - if clash { 10 } else { 0 } - if home { 14 } else { 0 };
    let step = mind.plan.as_ref().and_then(|p| p.step().map(|s| (p.method, s.step)));
    let standing = matches!(step, Some((Method::Stand, _)));
    let horse = |kind| company_def(kind).role == Role::Horse;
    let outrun = here.iter().all(|(f, _)| horse(f.kind)) && !bands.iter().any(|b| horse(b.kind));
    let inside = matches!(step, Some((_, Step::Breach { .. } | Step::Storm { .. })));
    let stance = match () {
        () if post.is_some() && group.len() == 1 => Stance::Leave,
        () if i32::from(chance) < least => Stance::Leave,
        () if standing && !clash => Stance::Stand,
        // Riders are not run down on foot.
        () if outrun && !clash => Stance::Stand,
        () if i32::from(chance) < nerve && !clash => Stance::Stand,
        () => Stance::Press,
    };
    if stance == Stance::Leave && home && h.ch.pride < 90 && clash {
        mind.wits.surprised = true;
    }
    // Breaking in goes on while others keep the garrison off.
    let busy = |id: u64| {
        inside && h.band(id).is_some_and(|b| {
            matches!(company_def(b.kind).role, Role::Engine | Role::Foot)
                && b.order.subject != 0
                && b.order.task != Task::Hold
                && !here.iter().any(|(f, _)| dist2(f.at, b.at) <= 25)
        })
    };
    let second = pick_reserve(h, group);
    let friends: Vec<Friend> = bands
        .iter()
        .filter(|b| !busy(b.id))
        .map(|b| Friend {
            id: b.id,
            kind: b.kind,
            at: b.at,
            men: b.men,
            nerve: b.nerve,
            broken: b.broken,
            fresh: b.fresh,
            second: second == Some(b.id),
        })
        .collect();
    // Whoever is on his way off is let go.
    let foes: Vec<Foe> = here.iter().map(|f| f.0).filter(|f| bands.iter().any(|b| meets(h, b, f))).collect();
    let refuge = refuge(desk, h, mind, middle);
    let field = Field { stance, post: middle, refuge, ours: &friends, foes: &foes, craft: h.skill.craft };
    let mut moves = Vec::new();
    line(&field, &mut moves);
    for (id, m) in moves {
        if let Some(b) = h.band(id).filter(|b| !b.broken) {
            tell(desk, h, mind, b, m);
        }
    }
}

/// Strength of allies fighting beside us, whom we see as well as our own.
fn allies_near(world: &World, h: &Hand, at: V2) -> Vec<Band> {
    let Some(mut all) = world.try_query::<(&GameId, &Owner, &Company, &Route, &Nerve, &Men)>() else {
        return Vec::new();
    };
    let mut out: Vec<(u64, Band)> = all
        .iter(world)
        .filter(|(_, o, _, r, n, _)| {
            o.0 != h.player && !h.hostile(o.0) && !n.broken && dist2(r.anchor, at) <= TOGETHER * TOGETHER
        })
        .map(|(id, _, c, _, n, m)| {
            (id.0, Band { kind: c.kind, men: Fx::from_num(m.iter().count() as i32), heart: (n.now / 100).min(Fx::ONE) })
        })
        .collect();
    out.sort_unstable_by_key(|b| b.0);
    out.into_iter().map(|b| b.1).collect()
}

/// One steady company of foot is held back when there are enough others.
fn pick_reserve(h: &Hand, group: &[u64]) -> Option<u64> {
    let foot: Vec<_> = group
        .iter()
        .filter_map(|&id| h.band(id))
        .filter(|b| !b.broken && company_def(b.kind).role == Role::Foot)
        .collect();
    if foot.len() < 3 || h.skill.craft < 60 {
        return None;
    }
    foot.iter().max_by_key(|b| (company_def(b.kind).hp, std::cmp::Reverse(b.id))).map(|b| b.id)
}

/// Away from them, homeward where the way home is not through them.
fn refuge(desk: &Desk, h: &Hand, mind: &Mind, at: V2) -> V2 {
    let far = dist(at, h.seat);
    if far < 12 {
        return h.seat;
    }
    let ground = desk.study.ground();
    let step = |to: V2| ground.stand_off(at, to, Fx::from_num(18).min(far));
    let home = step(h.seat);
    if foes_near(h, mind, home, fx!("9"), FRESH).is_empty() {
        return home;
    }
    let way = h.seat.sub(at);
    let side = V2::new(way.y, -way.x);
    [side, V2::new(-side.x, -side.y), V2::new(-way.x, -way.y)]
        .into_iter()
        .map(|d| step(at.add(d)))
        .find(|&p| foes_near(h, mind, p, fx!("9"), FRESH).is_empty())
        .unwrap_or(home)
}

fn tell(desk: &mut Desk, h: &Hand, mind: &mut Mind, b: &Own, m: Move) {
    if m != Move::Keep {
        led(mind, b.id, h.tick);
    }
    let one = vec![b.id];
    let now = b.order;
    let at_place = |task: Task, at: V2| now.task == task && now.subject == 0 && dist2(now.at, at) <= SAME * SAME;
    let (order, drill) = match m {
        Move::Keep => return,
        Move::Hold { at, facing } => {
            let known = at_place(Task::Hold, at);
            let intent = Intent { facing: Some(facing), ..Intent::to(Task::Hold, at) };
            ((!known).then_some(intent), None)
        }
        Move::Brace { at, facing } => {
            let set = now.task == Task::Hold && dist2(now.at, at) <= SAME * SAME;
            let intent = Intent { facing: Some(facing), ..Intent::to(Task::Hold, at) };
            ((!set || now.facing != facing).then_some(intent), b.fresh.then_some(Drill::Brace))
        }
        Move::Strike { foe } => {
            let known = now.task == Task::Attack && now.subject == foe;
            ((!known).then_some(Intent { subject: foe, ..Intent::to(Task::Attack, b.at) }), None)
        }
        Move::Charge { foe } => {
            let known = now.task == Task::Attack && now.subject == foe;
            let intent = Intent { subject: foe, ..Intent::to(Task::Attack, b.at) };
            ((!known).then_some(intent), Some(Drill::Charge))
        }
        Move::Swing { at } => ((!at_place(Task::March, at)).then_some(Intent::to(Task::March, at)), None),
        Move::Back { to } => {
            // Riders who can play the trick make a trap of it.
            let feign = b.fresh
                && b.nerve > 60
                && h.side == saladin_sim::Faction::Ayyubid
                && company_def(b.kind).role == Role::Horse
                && h.sly(60);
            let near = |p: V2| dist2(p, to) <= SAFE * SAFE;
            let going = now.task == Task::March && near(now.at) || now.task == Task::Hold && near(b.at);
            ((!going).then_some(Intent::to(Task::March, to)), feign.then_some(Drill::Feign))
        }
    };
    if order.is_none() && drill.is_none() {
        return;
    }
    unsettle(mind, b.id);
    if let Some(intent) = order {
        desk.orders.push(PlayerCommand::Order { companies: one.clone(), intent, queued: false });
    }
    if let Some(drill) = drill {
        desk.orders.push(PlayerCommand::Drill { companies: one, drill });
    }
}
