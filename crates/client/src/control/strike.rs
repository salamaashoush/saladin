//! Taking down: a click pulls down one building, a pull along a castle marks
//! every piece the hand goes over and takes them down together.

use std::collections::BTreeSet;

use bevy::prelude::*;
use saladin_bridge::{BuildHint, Mode};
use saladin_protocol::commands::{MAX_LIST, recovers};
use saladin_protocol::{Building, Owner, PlayerCommand, Works};
use saladin_sim::placement::{covered, is_curtain, line_tiles};
use saladin_sim::structures::{Pen as PenKind, structure_def};
use saladin_sim::{BuildState, BuildingKind, Goods, Tile};

use super::build::Presses;
use super::pointer::{Pointer, to_sim, under};
use super::{me, row, send};

#[derive(Resource, Default)]
pub struct Strike {
    /// Where the hand last was while the button is held.
    held: Option<Tile>,
    marked: BTreeSet<u64>,
    /// The ground of what would go, for its outline.
    pub tiles: Vec<Tile>,
}

fn is_castle(kind: BuildingKind) -> bool {
    structure_def(kind).pen == PenKind::Line || is_curtain(kind) || kind == BuildingKind::Stair
}

/// A building of his own that may come down.
fn own(world: &World, id: u64) -> Option<Building> {
    let mine = row::<Owner>(world, id)?.0 == me(world);
    row::<Building>(world, id).copied().filter(|b| mine && b.kind != BuildingKind::Keep && b.state != BuildState::Rubble)
}

fn on(world: &World, t: Tile) -> Option<u64> {
    let (works, mine) = (world.resource::<Works>(), me(world));
    let id = works.plan(mine, t).or_else(|| works.cell(t).filter(|c| c.owner == mine).map(|c| c.id))?;
    own(world, id).map(|_| id)
}

/// The piece meant and the tile the hand is at. A high wall is meant by its
/// face, not by the ground that shows behind it.
fn meant(world: &World) -> Option<(Option<u64>, Tile)> {
    let ground = Tile::under(to_sim(world.resource::<Pointer>().ground?));
    let seen = under(world).and_then(|id| Some((id, own(world, id)?)));
    Some(match seen {
        Some((id, b)) => (Some(id), Tile::under(b.centre())),
        None => (on(world, ground), ground),
    })
}

pub fn pointer(world: &mut World, presses: Presses) {
    if presses.back {
        if world.resource_mut::<Strike>().held.take().is_none() {
            world.insert_resource(Mode::Select);
        }
        world.resource_mut::<Strike>().marked.clear();
        return;
    }
    if presses.up && world.resource_mut::<Strike>().held.take().is_some() {
        let marked = std::mem::take(&mut world.resource_mut::<Strike>().marked);
        if !marked.is_empty() {
            send(world, PlayerCommand::Demolish { buildings: marked.into_iter().collect() });
        }
    }
    let Some((id, at)) = meant(world) else { return };
    if presses.down {
        let mut strike = world.resource_mut::<Strike>();
        strike.held = Some(at);
        strike.marked = id.into_iter().collect();
    }
    let Some(was) = world.resource::<Strike>().held.filter(|was| *was != at) else { return };
    let passed = line_tiles(&[was, at], 1).into_iter().filter_map(|t| on(world, t)).chain(id);
    let passed: Vec<u64> = passed.filter(|id| own(world, *id).is_some_and(|b| is_castle(b.kind))).collect();
    let mut strike = world.resource_mut::<Strike>();
    strike.held = Some(at);
    for id in passed {
        if strike.marked.len() < MAX_LIST {
            strike.marked.insert(id);
        }
    }
}

/// Says what would come down and what it would bring back.
pub fn measure(world: &mut World) {
    if *world.resource::<Mode>() != Mode::Raze {
        if !world.resource::<Strike>().tiles.is_empty() || world.resource::<Strike>().held.is_some() {
            world.insert_resource(Strike::default());
            world.resource_mut::<BuildHint>().set_if_neq(BuildHint::default());
        }
        return;
    }
    let held = world.resource::<Strike>().held.is_some();
    let hand = if world.resource::<Pointer>().covered && !held { None } else { meant(world) };
    let going: Vec<(u64, Building)> = {
        let strike = world.resource::<Strike>();
        let ids: Vec<u64> = if held { strike.marked.iter().copied().collect() } else { hand.and_then(|h| h.0).into_iter().collect() };
        ids.into_iter().filter_map(|id| Some((id, own(world, id)?))).collect()
    };
    let mut cost = Goods::NONE;
    going.iter().for_each(|(id, _)| cost.add_all(&recovers(world, *id)));
    let hint = BuildHint { tiles: going.len(), cost, affordable: true, at: hand.map(|h| h.1), ..default() };
    world.resource_mut::<BuildHint>().set_if_neq(hint);
    world.resource_mut::<Strike>().tiles = going.iter().flat_map(|(_, b)| covered(b.kind, b.at, b.facing)).collect();
}
