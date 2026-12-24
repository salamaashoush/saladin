use crate::net::Batch;
use crate::{CommandQueue, StateHash, step};
use bevy_ecs::prelude::*;
use saladin_sim::MapSpec;
use serde::{Deserialize, Serialize};

const MAGIC: &[u8; 4] = b"SLDR";

/// A whole match as its inputs, with a hash now and then to prove that it plays
/// back as it was played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replay {
    pub map: MapSpec,
    pub ticks: u64,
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
        Replay { map, ticks: 0, batches: Vec::new(), hashes: Vec::new() }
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
