//! Sim state. One file per group of facts; each lists its own rows, and a row
//! that is listed is saved, hashed, compared and dumped.

mod army;
mod campaign;
mod castle;
mod realm;
mod town;

pub use army::*;
pub use campaign::*;
pub use castle::*;
pub use realm::*;
pub use town::*;

use crate::rows::Rows;
use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::prelude::*;
use bevy_ecs::world::DeferredWorld;
use bevy_platform::collections::HashMap;
use saladin_sim::{Layer, V2};
use serde::{Deserialize, Serialize};

pub(crate) fn rows(r: &mut Rows) {
    r.component::<Owner>();
    r.component::<Body>();
    r.component::<Health>();
    r.component::<Housed>();
    army::rows(r);
    town::rows(r);
    realm::rows(r);
    campaign::rows(r);
    castle::rows(r);
}

/// The name every peer knows an entity by. A Bevy `Entity` differs between
/// machines and never enters state.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[component(immutable, on_insert = index_id, on_remove = forget_id)]
pub struct GameId(pub u64);

fn index_id(mut world: DeferredWorld, ctx: HookContext) {
    let id = world.get::<GameId>(ctx.entity).expect("just inserted").0;
    world.resource_mut::<GameIndex>().0.insert(id, ctx.entity);
}

fn forget_id(mut world: DeferredWorld, ctx: HookContext) {
    let id = world.get::<GameId>(ctx.entity).expect("about to go").0;
    world.resource_mut::<GameIndex>().0.remove(&id);
}

#[derive(Resource, Default)]
pub struct GameIndex(HashMap<u64, Entity>);

impl GameIndex {
    pub fn get(&self, id: u64) -> Option<Entity> {
        self.0.get(&id).copied()
    }
}

/// Ids below this belong to players, whose realm carries the player's own id.
pub const FIRST_ID: u64 = 1024;

#[derive(Resource, Clone, Copy, Debug, Serialize, Deserialize)]
pub struct NextEntityId(pub u64);

impl Default for NextEntityId {
    fn default() -> NextEntityId {
        NextEntityId(FIRST_ID)
    }
}

/// Spawn a sim entity under the next id.
pub fn spawn(world: &mut World, bundle: impl Bundle) -> u64 {
    let mut next = world.resource_mut::<NextEntityId>();
    let id = next.0;
    next.0 += 1;
    world.spawn((GameId(id), bundle));
    id
}

pub fn entity(world: &World, id: u64) -> Option<Entity> {
    world.resource::<GameIndex>().get(id)
}

pub fn get<T: Component>(world: &World, id: u64) -> Option<&T> {
    world.get::<T>(entity(world, id)?)
}

pub fn get_mut<T: Component<Mutability = bevy_ecs::component::Mutable>>(
    world: &mut World,
    id: u64,
) -> Option<Mut<'_, T>> {
    let e = entity(world, id)?;
    world.get_mut::<T>(e)
}

pub fn despawn(world: &mut World, id: u64) {
    if let Some(e) = entity(world, id) {
        world.despawn(e);
    }
}

/// Which player an entity belongs to; zero is nobody.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner(pub u64);

/// Anything that stands somewhere and can move.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Body {
    pub pos: V2,
    pub heading: u8,
    pub layer: Layer,
}

impl Body {
    pub fn at(pos: V2, heading: u8) -> Body {
        Body { pos, heading, layer: Layer::Ground }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub hp: i32,
    pub max: i32,
}

impl Health {
    pub fn full(max: i32) -> Health {
        Health { hp: max, max }
    }
}

/// Inside a building or aboard a hull: not marching, not a target of its own,
/// and carried wherever the host goes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Housed {
    pub host: u64,
}
