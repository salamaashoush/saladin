use crate::net::Batch;
use crate::save::{Loaded, SaveError};
use crate::{CommandQueue, Map, StateHash, step};
use bevy_ecs::prelude::*;
use saladin_sim::{GameMap, MapSpec};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const MAGIC: &[u8; 4] = b"SLDR";

/// A whole match as its inputs, with a hash now and then to prove that it plays
/// back as it was played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replay {
    pub map: MapSpec,
    /// The first tick it holds, and one past the last.
    pub first: u64,
    pub ticks: u64,
    /// The match clock at its end. It stands still while the match is paused.
    pub length: u64,
    /// The saved match it goes on from; empty when it starts with the seating.
    opening: Vec<u8>,
    batches: Vec<(u64, Batch)>,
    hashes: Vec<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayError {
    NotAReplay,
    /// Recorded by a build whose rules may differ.
    Version(u16),
    Damaged,
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReplayError::NotAReplay => write!(f, "This is not a replay"),
            ReplayError::Version(v) => write!(f, "Recorded by another version of the game ({v})"),
            ReplayError::Damaged => write!(f, "The replay is damaged"),
        }
    }
}

impl std::error::Error for ReplayError {}

impl Replay {
    pub fn new(map: MapSpec) -> Replay {
        Replay { map, first: 0, ticks: 0, length: 0, opening: Vec::new(), batches: Vec::new(), hashes: Vec::new() }
    }

    /// Everything after a save taken just before tick `first`.
    pub fn after(save: Vec<u8>, first: u64) -> Result<Replay, SaveError> {
        let map = Loaded::read(&save)?.map();
        Ok(Replay { first, ticks: first, opening: save, ..Replay::new(map) })
    }

    /// Put an empty world where the recording starts.
    pub fn open(&self, world: &mut World, map: Arc<GameMap>) -> Result<(), SaveError> {
        if self.opening.is_empty() {
            world.insert_resource(Map(map));
            return Ok(());
        }
        Loaded::read(&self.opening)?.restore(world, map)
    }

    pub(crate) fn note(&mut self, tick: u64, batch: &Batch) {
        self.ticks = tick + 1;
        if !batch.is_empty() {
            self.batches.push((tick, batch.clone()));
        }
    }

    pub(crate) fn seal(&mut self, tick: u64, hash: u64) {
        self.hashes.push((tick, hash));
    }

    /// Play tick `at` into `world`. False when the world has drifted from what
    /// was recorded.
    pub fn play(&self, world: &mut World, at: u64) -> bool {
        if let Ok(i) = self.batches.binary_search_by_key(&at, |b| b.0) {
            let queue = &mut world.resource_mut::<CommandQueue>().0;
            for (sender, commands) in &self.batches[i].1 {
                queue.extend(commands.iter().map(|c| (*sender, c.clone())));
            }
        }
        step(world);
        let hash = world.resource::<StateHash>().0;
        self.hashes.binary_search_by_key(&(at + 1), |h| h.0).map_or(true, |i| self.hashes[i].1 == hash)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(crate::PROTOCOL_VERSION.to_le_bytes());
        out.extend(bitcode::serialize(self).expect("a replay serializes"));
        out
    }

    /// Whether this build plays what begins like this.
    pub fn opens(head: &[u8]) -> bool {
        head.strip_prefix(MAGIC).is_some_and(|rest| rest.starts_with(&crate::PROTOCOL_VERSION.to_le_bytes()))
    }

    pub fn decode(bytes: &[u8]) -> Result<Replay, ReplayError> {
        let rest = bytes.strip_prefix(MAGIC).ok_or(ReplayError::NotAReplay)?;
        let (version, body) = rest.split_first_chunk().ok_or(ReplayError::Damaged)?;
        let version = u16::from_le_bytes(*version);
        if version != crate::PROTOCOL_VERSION {
            return Err(ReplayError::Version(version));
        }
        bitcode::deserialize(body).map_err(|_| ReplayError::Damaged)
    }
}
