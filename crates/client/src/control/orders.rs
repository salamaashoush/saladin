//! From a press on the ground to a command, and what each verb means.

use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{Mode, Notice, OrderGiven, Selection, Verb};
use saladin_protocol::commands::{men_of, stations};
use saladin_protocol::{
    Building, Company, Housed, Node, Orders, Owner, PlayerCommand, Policy, Raising, Route, Site, Why, Works,
};
use saladin_sim::companies::Role;
use saladin_sim::formation::heading_of;
use saladin_sim::fortress::ladders_reach;
use saladin_sim::structures::structure_def;
use saladin_sim::{BuildingKind, Drill, Fx, Intent, Shape, Task, Tile, V2, company_def};

use super::feedback::{ATTACK, Echo, MARCH};
use super::pointer::{DRAG, to_sim};
use super::{me, owner, row, select, send, team_of};

/// A press that may become a line: the first point is its middle, the second
/// the end of one wing.
#[derive(Clone, Copy, Debug)]
pub struct Front {
    pub from: Vec3,
    pub to: Vec3,
    pub from_screen: Vec2,
    pub to_screen: Vec2,
    /// The row pressed on.
    pub target: Option<u64>,
    pub verb: Option<Verb>,
}

impl Front {
    /// The way the line faces and how wide it stands, once it has been dragged.
    /// Drawing the front to the right makes it face away from the player.
    pub fn drawn(&self) -> Option<(u8, Fx)> {
        let along = (self.to - self.from).xz();
        if self.from_screen.distance(self.to_screen) < DRAG * 2.0 || along.length() < 0.8 {
            return None;
        }
        let away = V2::new(Fx::from_num(along.y), Fx::from_num(-along.x));
        Some((heading_of(away), Fx::from_num(along.length() * 2.0)))
    }
}

pub fn queueing(world: &World) -> bool {
    select::shift(world)
}

/// Whether a team mate, or the player himself, owns this row.
fn friendly(world: &World, id: u64) -> bool {
    let whose = owner(world, id);
    whose == me(world) || (whose != 0 && team_of(world, whose) == team_of(world, me(world)))
}

fn hull(world: &World, company: u64) -> bool {
    row::<Company>(world, company).is_some_and(|c| company_def(c.kind).role == Role::Hull)
}

/// Whether nothing but engines is selected.
pub fn engines_out(world: &World) -> bool {
    let companies = &world.resource::<Selection>().companies;
    let engine = |id: &u64| row::<Company>(world, *id).is_some_and(|c| company_def(c.kind).role == Role::Engine);
    !companies.is_empty() && companies.iter().all(engine)
}

pub fn hostile_work(world: &World, id: u64) -> bool {
    row::<Building>(world, id).is_some() && owner(world, id) != 0 && !friendly(world, id)
}

/// The shape the selection stands in now, so an order does not undress it.
fn shape_of(world: &World, companies: &[u64]) -> Shape {
    companies.first().and_then(|id| row::<Orders>(world, *id)).map_or(Shape::Line, |orders| orders.now.shape)
}

/// What a press here asks of the selected companies.
fn meaning(world: &World, front: &Front, companies: &[u64]) -> Intent {
    let mut at = to_sim(front.from);
    let shape = shape_of(world, companies);
    let plain = |task, at| Intent { shape, ..Intent::to(task, at) };
    if let Some((facing, width)) = front.drawn() {
        let task = match front.verb {
            Some(Verb::Advance) => Task::Advance,
            Some(Verb::Patrol) => Task::Patrol,
            Some(Verb::Withdraw) => Task::Withdraw,
            _ => Task::March,
        };
        // A column has no front to stretch.
        let width = if shape == Shape::Line { width } else { Fx::ZERO };
        return Intent { facing: Some(facing), width, ..plain(task, at) };
    }
    let about = |task, subject| Intent { subject, ..plain(task, to_sim(front.from)) };
    // A place is taken by standing in it, so a click on one is a click on its ground.
    let place = |id: u64| owner(world, id) == 0 || row::<Site>(world, id).is_some();
    let target = front.target.map(|id| super::company_of(world, id).unwrap_or(id)).filter(|id| !place(*id));
    match (front.verb, target) {
        (Some(Verb::Guard), Some(id)) if friendly(world, id) && !companies.contains(&id) => {
            return about(Task::Guard, id);
        }
        (Some(Verb::Patrol), _) => return plain(Task::Patrol, at),
        (Some(Verb::Withdraw), _) => return plain(Task::Withdraw, at),
        (_, Some(id)) if !friendly(world, id) => return about(Task::Attack, id),
        (Some(Verb::Advance), _) => return plain(Task::Advance, at),
        (None, Some(id)) => {
            let enters = row::<Building>(world, id).is_some_and(|b| b.standing() && structure_def(b.kind).garrison > 0);
            if enters || (hull(world, id) && !companies.contains(&id)) {
                return about(Task::Occupy, id);
            }
            if let Some(place) = saladin_protocol::commands::place_of_subject(world, id) {
                at = place;
            }
        }
        _ => {}
    }
    let team = team_of(world, me(world));
    let ditch = world.resource::<Works>().cell(Tile::under(at)).filter(|c| c.kind == BuildingKind::Ditch && Some(c.team) != team);
    match ditch {
        Some(ditch) => about(Task::Fill, ditch.id),
        None => plain(Task::March, at),
    }
}

/// The intent under the hand right now, for the ghost.
pub fn preview(world: &World, front: &Front) -> Option<(Vec<u64>, Intent)> {
    let companies = &world.resource::<Selection>().companies;
    if companies.is_empty() || front.verb == Some(Verb::Unload) {
        return None;
    }
    Some((companies.clone(), meaning(world, front, companies)))
}

/// The button came up: say it.
pub fn finish(world: &mut World, front: &Front) {
    let selection = world.resource::<Selection>().clone();
    let queued = queueing(world);
    let at = to_sim(front.from);
    if front.verb == Some(Verb::Unload) {
        return unload(world, &selection, at);
    }
    if !selection.settlers.is_empty() && front.verb.is_none() && front.target.is_some() {
        put_to_work_on(world, selection.settlers.clone(), front.target);
    }
    if selection.commander {
        let with = front.target.and_then(|id| super::company_of(world, id)).filter(|id| owner(world, *id) == me(world));
        let command = match with {
            Some(with) => PlayerCommand::Ride { with, to: None },
            None => PlayerCommand::Ride { with: 0, to: Some(at) },
        };
        send(world, command);
        world.resource_mut::<Echo>().mark(at, MARCH);
        if selection.companies.is_empty() {
            super::feedback::answer_commander(world);
        }
    }
    let companies = if selection.companies.is_empty() {
        let mut of: Vec<u64> = selection.men.first().and_then(|man| super::company_of(world, *man)).into_iter().collect();
        of.dedup();
        of
    } else {
        selection.companies.clone()
    };
    if !companies.is_empty() {
        let intent = meaning(world, front, &companies);
        let (climbers, others) = parted(world, front.verb, companies, &intent);
        if !climbers.is_empty() {
            give(world, climbers, Intent { task: Task::Occupy, ..intent }, queued, front.verb);
        }
        if !others.is_empty() {
            give(world, others, intent, queued, front.verb);
        }
    }
}

/// Sent against a low wall, foot goes over it with ladders while bows and
/// engines work on it from where they are. Told to advance on it, everybody
/// tears it down.
fn parted(world: &World, verb: Option<Verb>, companies: Vec<u64>, intent: &Intent) -> (Vec<u64>, Vec<u64>) {
    let wall = row::<Building>(world, intent.subject).filter(|b| b.standing()).map(|b| (b.kind, b.level));
    companies.into_iter().partition(|id| {
        row::<Company>(world, *id).is_some_and(|c| intent.task == Task::Attack && climbs(company_def(c.kind).role, verb, wall))
    })
}

fn climbs(role: Role, verb: Option<Verb>, wall: Option<(BuildingKind, u8)>) -> bool {
    role == Role::Foot && verb.is_none() && wall.is_some_and(|(kind, level)| ladders_reach(kind, level))
}

/// Sends an order and answers it at once. The same order on the same spot in
/// quick succession is one order; the first already stands.
pub fn give(world: &mut World, companies: Vec<u64>, intent: Intent, queued: bool, verb: Option<Verb>) {
    let places = match stations(world, me(world), companies.clone(), &intent) {
        Ok(places) => places,
        Err(why) => {
            world.write_message(Notice::Refused { why, at: Some(intent.at) });
            return;
        }
    };
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let hostile = matches!(intent.task, Task::Attack | Task::Advance);
    let mut echo = world.resource_mut::<Echo>();
    let again = !queued && echo.repeats(&companies, &intent, now);
    echo.mark(intent.at, if hostile { ATTACK } else { MARCH });
    echo.stand(places, intent.shape);
    world.write_message(OrderGiven {
        companies: companies.clone(),
        verb,
        at: Some(intent.at),
        queued,
        shape: intent.shape,
    });
    if !again {
        send(world, PlayerCommand::Order { companies, intent, queued });
    }
}

pub fn at(world: &mut World, at: V2, queued: bool) {
    let companies = world.resource::<Selection>().companies.clone();
    if companies.is_empty() {
        if world.resource::<Selection>().commander {
            super::feedback::answer_commander(world);
            send(world, PlayerCommand::Ride { with: 0, to: Some(at) });
        }
        return;
    }
    let shape = shape_of(world, &companies);
    give(world, companies, Intent { shape, ..Intent::to(Task::March, at) }, queued, None);
}

pub fn put_to_work(world: &mut World, settlers: Vec<u64>) {
    let target = super::pointer::under(world);
    put_to_work_on(world, settlers, target);
}

fn put_to_work_on(world: &mut World, settlers: Vec<u64>, target: Option<u64>) {
    let works = target.filter(|id| {
        row::<Node>(world, *id).is_some() || (row::<Building>(world, *id).is_some() && owner(world, *id) == me(world))
    });
    let ground = world.resource::<super::pointer::Pointer>().ground.map(to_sim);
    let Some(work) = works else {
        world.write_message(Notice::Refused { why: Why::Nothing, at: ground });
        return;
    };
    if let Some(at) = ground {
        world.resource_mut::<Echo>().mark(at, MARCH);
    }
    super::feedback::answer_settlers(world, work);
    send(world, PlayerCommand::Assign { settlers, work });
}

fn unload(world: &mut World, selection: &Selection, at: V2) {
    let mut housed = world.query::<&Housed>();
    let hosts: std::collections::BTreeSet<u64> = housed.iter(world).map(|h| h.host).collect();
    let mut asked = false;
    for host in selection.companies.iter().copied().chain(selection.building) {
        // Those aboard a hull are kept by the man at the helm.
        let within = men_of(world, host).into_iter().map(|m| m.0).chain([host]).find(|id| hosts.contains(id));
        if let Some(host) = within {
            send(world, PlayerCommand::Unload { host, to: at });
            asked = true;
        }
    }
    if asked {
        world.resource_mut::<Echo>().mark(at, MARCH);
    } else {
        world.write_message(Notice::Refused { why: Why::Nothing, at: Some(at) });
    }
}

fn say(world: &mut World, companies: Vec<u64>, verb: Verb) {
    let shape = shape_of(world, &companies);
    world.write_message(OrderGiven { companies, verb: Some(verb), at: None, queued: false, shape });
}

/// Where these companies are bound, taken as one body.
fn standing(world: &World, companies: &[u64]) -> Option<(V2, u8, Task)> {
    let orders: Vec<_> = companies.iter().filter_map(|id| Some(row::<Orders>(world, *id)?.now)).collect();
    let n = Fx::from_num(orders.len().max(1) as i32);
    let at = orders.iter().fold(V2::ZERO, |a, o| a.add(V2::new(o.at.x / n, o.at.y / n)));
    let first = orders.first()?;
    // An order about somebody cannot be told again without him.
    let task = if first.subject == 0 { first.task } else { Task::Hold };
    Some((at, first.facing, task))
}

/// A verb pressed on a key or a button.
pub fn obey(world: &mut World, verb: Verb) {
    let selection = world.resource::<Selection>().clone();
    let companies = selection.companies.clone();
    if verb.wants_target() {
        if selection.marches() || (verb == Verb::Unload && selection.building.is_some()) {
            world.insert_resource(Mode::Target(verb));
        }
        return;
    }
    let drill = |on: Drill| {
        let already = companies.iter().all(|id| row::<saladin_protocol::DrillState>(world, *id).is_some_and(|d| d.drill == on));
        PlayerCommand::Drill { companies: companies.clone(), drill: if already { Drill::None } else { on } }
    };
    match verb {
        Verb::Hold => {
            for &id in &companies {
                let Some((route, orders)) = row::<Route>(world, id).zip(row::<Orders>(world, id)) else { continue };
                let intent = Intent {
                    facing: Some(route.heading),
                    shape: orders.now.shape,
                    ..Intent::to(Task::Hold, route.anchor)
                };
                send(world, PlayerCommand::Order { companies: vec![id], intent, queued: false });
            }
            if !companies.is_empty() {
                say(world, companies, verb);
            }
        }
        Verb::Charge | Verb::Brace | Verb::Feign if !companies.is_empty() => {
            let command = drill(match verb {
                Verb::Charge => Drill::Charge,
                Verb::Brace => Drill::Brace,
                _ => Drill::Feign,
            });
            send(world, command);
            say(world, companies, verb);
        }
        Verb::NextShape => {
            let Some((at, facing, task)) = standing(world, &companies) else { return };
            let shape = match shape_of(world, &companies) {
                Shape::Line => Shape::Column,
                Shape::Column => Shape::Wedge,
                Shape::Wedge => Shape::Square,
                Shape::Square => Shape::Line,
            };
            give(world, companies, Intent { facing: Some(facing), shape, ..Intent::to(task, at) }, false, Some(verb));
        }
        Verb::Split => {
            let until = world.resource::<Time<Real>>().elapsed_secs_f64() + 3.0;
            for &company in &companies {
                let Some(kind) = row::<Company>(world, company).map(|c| c.kind) else { continue };
                let men = men_of(world, company).len() / 2;
                world.resource_mut::<select::Parting>().parents.push((company, kind, until));
                send(world, PlayerCommand::Split { company, men: men as u8 });
            }
        }
        Verb::Merge => merge(world, &companies),
        Verb::Detach if !selection.men.is_empty() => {
            let of = super::company_of(world, selection.men[0]);
            if let Some((company, kind)) = of.and_then(|id| Some((id, row::<Company>(world, id)?.kind))) {
                let until = world.resource::<Time<Real>>().elapsed_secs_f64() + 3.0;
                world.resource_mut::<select::Parting>().parents.push((company, kind, until));
                world.insert_resource(Selection { companies: vec![company], ..default() });
            }
            send(world, PlayerCommand::Detach { men: selection.men });
        }
        Verb::Refill if !companies.is_empty() => {
            let on = companies.iter().any(|id| row::<Company>(world, *id).is_some_and(|c| !c.refilling));
            send(world, PlayerCommand::Refill { companies: companies.clone(), on });
            say(world, companies, verb);
        }
        Verb::Dismantle => {
            if let Some(building) = selection.building {
                let unfinished = row::<Raising>(world, building).is_some();
                send(world, match unfinished {
                    true => PlayerCommand::Cancel { building, whole: false },
                    false => PlayerCommand::Demolish { building },
                });
            }
            for company in companies {
                send(world, PlayerCommand::Disband { company });
            }
        }
        Verb::Alarm => {
            let mine = me(world);
            let on = row::<Policy>(world, mine).is_some_and(|p| !p.alarm);
            send(world, PlayerCommand::Alarm { on });
        }
        Verb::IdleSettlers => select::pick(world, Pick::IdleSettlers),
        Verb::Home => {
            let mine = me(world);
            let mut all = world.query::<(&Owner, &Building)>();
            let keep = all.iter(world).find(|(o, b)| o.0 == mine && b.kind == BuildingKind::Keep).map(|(_, b)| b.centre());
            if let Some(at) = keep {
                select::look(world, at);
            }
        }
        Verb::LastAlert => {
            if let Some(at) = world.resource::<super::keys::Alert>().0 {
                select::look(world, at);
            }
        }
        _ => {}
    }
}

/// Companies of a kind close up into the largest of them, as many as fit.
fn merge(world: &mut World, companies: &[u64]) {
    let mut kinds: std::collections::BTreeMap<u8, Vec<(usize, u64)>> = Default::default();
    for &id in companies {
        if let Some(c) = row::<Company>(world, id) {
            kinds.entry(c.kind as u8).or_default().push((men_of(world, id).len(), id));
        }
    }
    let mut merged = false;
    for (_, mut alike) in kinds {
        alike.sort_unstable_by_key(|(men, id)| (std::cmp::Reverse(*men), *id));
        let (mut total, into) = alike[0];
        let mut from = Vec::new();
        for (men, id) in &alike[1..] {
            if total + men <= saladin_sim::companies::COMPANY_MAX {
                total += men;
                from.push(*id);
            }
        }
        if !from.is_empty() {
            merged = true;
            send(world, PlayerCommand::Merge { into, from });
        }
    }
    if !merged {
        world.write_message(Notice::Refused { why: Why::TooMany, at: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(to: Vec3) -> Front {
        Front { from: Vec3::ZERO, to, from_screen: Vec2::ZERO, to_screen: Vec2::splat(99.0), target: None, verb: None }
    }

    #[test]
    fn only_foot_climbs_and_only_a_low_wall() {
        let low = Some((BuildingKind::Wall, 1));
        assert!(climbs(Role::Foot, None, low));
        assert!(!climbs(Role::Foot, Some(Verb::Advance), low), "told to tear it down");
        assert!(!climbs(Role::Foot, None, Some((BuildingKind::Wall, 2))));
        assert!(!climbs(Role::Foot, None, Some((BuildingKind::Gatehouse, 1))));
        for role in [Role::Missile, Role::Horse, Role::Engine] {
            assert!(!climbs(role, None, low), "{role:?}");
        }
    }

    #[test]
    fn a_front_drawn_to_the_right_faces_up_the_screen() {
        // East on the map with north, which is -z, ahead.
        let (facing, width) = front(Vec3::X * 6.0).drawn().unwrap();
        let ahead = saladin_sim::formation::heading_dir(facing);
        assert!(ahead.y < -Fx::ONE / 2, "{ahead:?}");
        assert_eq!(width, Fx::from_num(12));
        let (back, _) = front(Vec3::X * -6.0).drawn().unwrap();
        assert_eq!((back + 8) % 16, facing);
        assert!(front(Vec3::X * 0.3).drawn().is_none(), "a shaky click is still a click");
    }
}
