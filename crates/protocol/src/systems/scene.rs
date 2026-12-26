//! What the eye should see of a town: who does what, with what on his shoulder,
//! and which mill turns. It reads rows alone and never writes.

use crate::*;
use bevy_ecs::prelude::*;
use saladin_sim::farming::REAP_SECS;
use saladin_sim::labour::{haul, work_of, work_to_raise};
use saladin_sim::structures::Pen;
use saladin_sim::{BuildState, BuildingKind, Calling, Fx, Good, Goods, NodeKind, V2, Wait};

/// What somebody is about, one entry for each way he would move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Resting,
    Walking,
    /// Walking under a load.
    Carrying,
    Felling,
    Digging,
    Butchering,
    Tending,
    Reaping,
    Building,
    Mending,
    /// At the stone, the oven, the anvil or the pitch kettle.
    Crafting,
    /// Out in a boat, at the oars or at the nets.
    Rowing,
    Netting,
    /// Running from the enemy.
    Fleeing,
    /// Inside a building, out of sight.
    Within,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor {
    pub id: u64,
    pub owner: u64,
    pub at: V2,
    pub heading: u8,
    pub doing: Doing,
    pub load: Option<(Good, i32)>,
    /// What he works at, for the tool in his hand.
    pub work: u64,
    pub wait: Option<Wait>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bustle {
    pub id: u64,
    pub owner: u64,
    pub kind: BuildingKind,
    /// People at work there now.
    pub hands: i32,
    /// The sails turn, the oven smokes, the hammer rings, the boats are out.
    pub working: bool,
    /// How far the piece of work, the harvest or the building itself has come,
    /// from zero to one.
    pub done: Fx,
    /// Heaps by the door: what waits to be used, and what is finished.
    pub input: Goods,
    pub output: i32,
    pub ripe: bool,
    /// Part of the materials that lie on the site, while it is being raised.
    pub delivered: Option<Fx>,
    pub burning: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scene {
    /// By id.
    pub people: Vec<Actor>,
    /// By id, all but finished walls and roads.
    pub places: Vec<Bustle>,
}

/// Fill `out`, keeping its buffers.
pub fn scene(world: &World, out: &mut Scene) {
    out.people.clear();
    out.places.clear();
    type Place<'a> = (
        (&'a GameId, &'a Owner, &'a Building, Has<Burning>),
        (Option<&'a Raising>, Option<&'a Workshop>, Option<&'a Field>),
    );
    if let Some(mut q) = world.try_query::<Place>() {
        for ((id, o, b, burning), (raising, shop, field)) in q.iter(world) {
            if b.def().pen == Pen::Line && raising.is_none() && !burning || b.state == BuildState::Rubble {
                continue;
            }
            let job = raising.map(|r| {
                let (price, secs) = if b.standing() { work_to_raise(b.kind, b.level + 1) } else { work_of(b.kind, b.level) };
                let (all, here) = (price.0.iter().sum(), r.paid.0.iter().sum());
                (part(r.done, secs), part(Fx::from_num::<i32>(here), Fx::from_num::<i32>(all)))
            });
            let turn = shop.map(|s| part(s.progress, turn_secs(b.kind)));
            out.places.push(Bustle {
                id: id.0,
                owner: o.0,
                kind: b.kind,
                hands: 0,
                working: false,
                done: job.map(|j| j.0).or(turn).or(field.map(|f| part(Fx::from_num(f.crop), Fx::from_num(f.cap)))).unwrap_or(Fx::ZERO),
                input: shop.map_or(Goods::NONE, |s| s.input),
                output: shop.map_or(0, |s| s.output),
                ripe: field.is_some_and(|f| f.ripe),
                delivered: job.map(|j| j.1),
                burning,
            });
        }
    }
    out.places.sort_unstable_by_key(|p| p.id);
    type Soul<'a> = (&'a GameId, &'a Owner, &'a Body, &'a Settler, Has<Housed>);
    if let Some(mut q) = world.try_query::<Soul>() {
        for (id, o, body, s, housed) in q.iter(world) {
            let place = out.places.binary_search_by_key(&s.work, |p| p.id).ok();
            let doing = if housed { Doing::Within } else { doing(world, s, place.map(|p| &out.places[p])) };
            if let Some(p) = place.filter(|_| matches!(s.errand, Errand::Working | Errand::Afloat(_))) {
                out.places[p].hands += 1;
                out.places[p].working |= !matches!(doing, Doing::Resting);
            }
            out.people.push(Actor {
                id: id.0,
                owner: o.0,
                at: body.pos,
                heading: body.heading,
                doing,
                load: s.load,
                work: s.work,
                wait: s.wait,
            });
        }
    }
    out.people.sort_unstable_by_key(|p| p.id);
}

fn doing(world: &World, s: &Settler, place: Option<&Bustle>) -> Doing {
    if s.errand == Errand::Sheltering {
        return Doing::Fleeing;
    }
    if let Errand::Afloat(trip) = s.errand {
        return if trip.leg == Leg::Netting { Doing::Netting } else { Doing::Rowing };
    }
    if s.wait.is_some() || s.errand == Errand::Idle {
        return Doing::Resting;
    }
    if s.errand != Errand::Working {
        return if s.load.is_some() { Doing::Carrying } else { Doing::Walking };
    }
    match (s.calling, place) {
        (Calling::Building, Some(p)) => if p.delivered.is_some() { Doing::Building } else { Doing::Mending },
        (_, Some(p)) if p.kind == BuildingKind::Farm => if p.ripe { Doing::Reaping } else { Doing::Tending },
        (_, Some(p)) if p.done > Fx::ZERO => Doing::Crafting,
        (_, Some(_)) => Doing::Resting,
        (_, None) => match get::<Node>(world, s.work).map(|n| n.kind) {
            Some(NodeKind::Timber) => Doing::Felling,
            Some(NodeKind::Herd) => Doing::Butchering,
            Some(_) => Doing::Digging,
            None => Doing::Resting,
        },
    }
}

fn part(n: Fx, of: Fx) -> Fx {
    if of > Fx::ZERO { (n / of).clamp(Fx::ZERO, Fx::ONE) } else { Fx::ONE }
}

fn turn_secs(kind: BuildingKind) -> Fx {
    match kind {
        BuildingKind::PitchWorks => haul(NodeKind::Pitch).2,
        _ => saladin_sim::structure_def(kind).recipe.map_or(REAP_SECS, |r| r.secs),
    }
}

/// A great work in progress or finished. No fog hides one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Great {
    pub building: u64,
    pub owner: u64,
    /// Stages finished.
    pub stage: u8,
    /// Part of the next stage done.
    pub next: Fx,
}

impl Great {
    pub fn finished(&self) -> bool {
        usize::from(self.stage) == saladin_sim::structures::GREAT_CAUSE.len()
    }
}

pub fn great_works(world: &World) -> Vec<Great> {
    let mut out = Vec::new();
    if let Some(mut q) = world.try_query::<(&GameId, &Owner, &Building, Option<&Raising>)>() {
        for (id, o, b, r) in q.iter(world).filter(|q| q.2.kind == BuildingKind::GreatWork) {
            let stage = if b.standing() { b.level } else { 0 };
            let secs = if b.standing() { work_to_raise(b.kind, b.level + 1).1 } else { work_of(b.kind, 1).1 };
            out.push(Great { building: id.0, owner: o.0, stage, next: r.map_or(Fx::ZERO, |r| part(r.done, secs)) });
        }
    }
    out.sort_unstable_by_key(|g| g.building);
    out
}
