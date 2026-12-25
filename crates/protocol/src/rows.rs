//! The one list of what sim state is. Saving, hashing, desync reports and the
//! devctl dump all walk it, so they cannot disagree about what matters.

use crate::digest::Digest;
use crate::{BotOrders, GameId, Match, NextEntityId, SimRng, Tick, Vision};
use bevy_ecs::component::{ComponentId, Mutable};
use bevy_ecs::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub type Apply = Box<dyn FnOnce(&mut World) + Send>;

#[derive(Clone, Copy)]
pub struct Row {
    pub name: &'static str,
    pub digest: fn(&mut World) -> u64,
    pub save: fn(&mut World) -> Vec<u8>,
    /// Decode everything first, so a bad file changes nothing.
    pub load: fn(&[u8]) -> Option<Apply>,
    /// Rows by id; a resource is under zero.
    pub dump: fn(&World) -> Vec<(u64, Value)>,
    /// The row of one id. Nothing for a resource.
    pub one: fn(&World, u64) -> Option<Value>,
    /// `None` until the type is first used, and for resources.
    pub component: fn(&World) -> Option<ComponentId>,
}

#[derive(Resource, Clone, Default)]
pub struct Rows(pub Vec<Row>);

impl Rows {
    pub fn sim() -> Rows {
        let mut r = Rows::default();
        r.resource::<Tick>();
        r.resource::<NextEntityId>();
        r.resource::<SimRng>();
        r.resource::<Match>();
        r.resource::<Vision>();
        r.resource::<BotOrders>();
        r.resource::<crate::News>();
        crate::components::rows(&mut r);
        r
    }

    pub fn component<T: Component + Serialize + DeserializeOwned>(&mut self) {
        self.push(Row {
            name: short_name::<T>(),
            digest: |world| world.run_system_cached(component_digest::<T>).expect("a read-only system"),
            save: |world| {
                let mut rows: Vec<(u64, &T)> =
                    world.query::<(&GameId, &T)>().iter(world).map(|(id, t)| (id.0, t)).collect();
                rows.sort_unstable_by_key(|r| r.0);
                bitcode::serialize(&rows).expect("sim state serializes")
            },
            load: |bytes| {
                let rows: Vec<(u64, T)> = bitcode::deserialize(bytes).ok()?;
                Some(Box::new(move |world| {
                    for (id, row) in rows {
                        if let Some(e) = crate::entity(world, id) {
                            world.entity_mut(e).insert(row);
                        }
                    }
                }))
            },
            dump: |world| {
                let Some(mut q) = world.try_query::<(&GameId, &T)>() else { return Vec::new() };
                let mut rows: Vec<(u64, Value)> = q
                    .iter(world)
                    .map(|(id, t)| (id.0, serde_json::to_value(t).expect("sim state serializes")))
                    .collect();
                rows.sort_unstable_by_key(|r| r.0);
                rows
            },
            one: |world, id| serde_json::to_value(crate::get::<T>(world, id)?).ok(),
            component: |world| world.component_id::<T>(),
        });
    }

    pub fn resource<T: Resource<Mutability = Mutable> + Serialize + DeserializeOwned>(&mut self) {
        self.push(Row {
            name: short_name::<T>(),
            digest: |world| Digest::of(name_seed::<T>(), world.resource::<T>()),
            save: |world| bitcode::serialize(world.resource::<T>()).expect("sim state serializes"),
            load: |bytes| {
                let value: T = bitcode::deserialize(bytes).ok()?;
                Some(Box::new(move |world| world.insert_resource(value)))
            },
            dump: |world| {
                vec![(0, serde_json::to_value(world.resource::<T>()).expect("sim state serializes"))]
            },
            one: |_, _| None,
            component: |_| None,
        });
    }

    fn push(&mut self, row: Row) {
        assert!(self.0.iter().all(|r| r.name != row.name), "{} is listed twice", row.name);
        self.0.push(row);
    }
}

fn short_name<T>() -> &'static str {
    let full = std::any::type_name::<T>();
    full.rsplit("::").next().unwrap_or(full)
}

fn name_seed<T>() -> u64 {
    Digest::of(0, short_name::<T>())
}

/// Adding per-row digests makes the sum independent of archetype order, which
/// differs between a live world and a loaded one.
fn component_digest<T: Component + Serialize>(rows: Query<(&GameId, &T)>, mut seed: Local<Option<u64>>) -> u64 {
    let seed = *seed.get_or_insert_with(name_seed::<T>);
    rows.iter().fold(seed, |sum, (id, row)| sum.wrapping_add(Digest::of(seed ^ id.0, row)))
}

/// Digest of every row type, by name: what two machines compare to find out
/// which one of them drifted.
pub fn digests(world: &mut World) -> Vec<(&'static str, u64)> {
    let rows = world.resource::<Rows>().clone();
    rows.0.iter().map(|r| (r.name, (r.digest)(world))).collect()
}

pub fn fold(digests: &[(&'static str, u64)]) -> u64 {
    digests.iter().fold(Digest(0), |mut d, (_, v)| {
        d.word(*v);
        d
    }).0
}
