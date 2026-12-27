use crate::rows::{Apply, Rows};
use crate::{GameId, Map, StateHash, Works};
use bevy_ecs::prelude::*;
use saladin_sim::{GameMap, MapSpec};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Only this version is read. Raise it whenever a row changes shape.
pub const SAVE_VERSION: u16 = 28;
const MAGIC: &[u8; 4] = b"SLDN";

#[derive(Serialize, Deserialize)]
struct Body {
    map: MapSpec,
    ground: u64,
    hash: u64,
    ids: Vec<u64>,
    rows: Vec<(String, Vec<u8>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    NotASave,
    Version(u16),
    Damaged,
    /// This build lays different ground for the same map.
    Ground,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::NotASave => write!(f, "This is not a saved game"),
            SaveError::Version(v) => write!(f, "Saved by another version of the game ({v})"),
            SaveError::Damaged => write!(f, "The saved game is damaged"),
            SaveError::Ground => write!(f, "The saved game was played on ground this version no longer makes"),
        }
    }
}

impl std::error::Error for SaveError {}

pub fn save(world: &mut World) -> Vec<u8> {
    let rows = world.resource::<Rows>().clone();
    let mut ids: Vec<u64> = world.query::<&GameId>().iter(world).map(|id| id.0).collect();
    ids.sort_unstable();
    let body = Body {
        map: world.resource::<Map>().spec(),
        ground: world.resource::<Map>().digest(),
        hash: world.resource::<StateHash>().0,
        ids,
        rows: rows.0.iter().map(|r| (r.name.to_string(), (r.save)(world))).collect(),
    };
    let mut out = MAGIC.to_vec();
    out.extend(SAVE_VERSION.to_le_bytes());
    out.extend(bitcode::serialize(&body).expect("sim state serializes"));
    out
}

/// A save that has been read but not yet put into a world.
pub struct Loaded(Body);

impl Loaded {
    /// Whether this build reads what begins like this.
    pub fn opens(head: &[u8]) -> bool {
        head.strip_prefix(MAGIC).is_some_and(|rest| rest.starts_with(&SAVE_VERSION.to_le_bytes()))
    }

    pub fn read(bytes: &[u8]) -> Result<Loaded, SaveError> {
        let rest = bytes.strip_prefix(MAGIC).ok_or(SaveError::NotASave)?;
        let (version, body) = rest.split_first_chunk().ok_or(SaveError::Damaged)?;
        let version = u16::from_le_bytes(*version);
        if version != SAVE_VERSION {
            return Err(SaveError::Version(version));
        }
        bitcode::deserialize(body).map(Loaded).map_err(|_| SaveError::Damaged)
    }

    /// Lay this first, off the render thread, then `restore`.
    pub fn map(&self) -> MapSpec {
        self.0.map
    }

    /// Replace the world's match. On an error the world is untouched.
    pub fn restore(self, world: &mut World, map: Arc<GameMap>) -> Result<(), SaveError> {
        if map.digest() != self.0.ground {
            return Err(SaveError::Ground);
        }
        let rows = world.resource::<Rows>().clone();
        if rows.0.len() != self.0.rows.len() {
            return Err(SaveError::Damaged);
        }
        let mut applies: Vec<Apply> = Vec::with_capacity(rows.0.len());
        for (row, (name, bytes)) in rows.0.iter().zip(&self.0.rows) {
            let apply = (row.name == name).then(|| (row.load)(bytes)).flatten();
            applies.push(apply.ok_or(SaveError::Damaged)?);
        }
        let old: Vec<Entity> = world.query_filtered::<Entity, With<GameId>>().iter(world).collect();
        for e in old {
            world.despawn(e);
        }
        crate::systems::forget(world);
        world.insert_resource(Map(map));
        for id in self.0.ids {
            world.spawn(GameId(id));
        }
        for apply in applies {
            apply(world);
        }
        world.insert_resource(StateHash(self.0.hash));
        Works::rebuild(world);
        Ok(())
    }
}
