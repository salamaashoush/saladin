//! Deterministic lockstep core. The transport ships only `PlayerCommand`s; every
//! peer applies the same ordered batch each tick and re-simulates — so a match of
//! any unit count costs `players × inputs` on the wire, never `entities`. This is
//! the model the whole port is built for. The driver is transport-agnostic; an
//! in-memory transport proves it in tests, a TCP one (net_tcp) plays it for real.

use crate::{CommandQueue, PlayerCommand, StateHash, step};
use bevy_ecs::prelude::World;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// Out-of-band connection news for the client UI (never sim state).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SyncFailure {
    Mismatch { completed_tick: u64, reports: Vec<(u64, u64)> },
    MissingReports { completed_tick: u64, players: Vec<u64> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetFailure {
    Sync(SyncFailure),
    Disconnected(String),
}

impl NetFailure {
    pub fn player_message(&self) -> &'static str {
        match self {
            Self::Sync(SyncFailure::Mismatch { .. }) => "The players' games no longer agree. The match has stopped.",
            Self::Sync(SyncFailure::MissingReports { .. }) => "The match stopped because synchronization could not be verified.",
            Self::Disconnected(_) => "The connection to the relay was lost. The match has stopped.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetEvent {
    PeerLeft(u64),
    Fatal(NetFailure),
}

/// Carries each peer's inputs for a future tick and returns the complete,
/// deterministically-ordered batch for a tick once every peer has submitted.
pub trait Transport {
    fn submit(&mut self, tick: u64, player_id: u64, cmds: Vec<PlayerCommand>);
    /// All peers' inputs for `tick` (sorted by player id) if everyone submitted,
    /// else `None` (the sim must stall — never advance on partial input).
    fn batch(&mut self, tick: u64) -> Option<Vec<(u64, Vec<PlayerCommand>)>>;
    fn report_state(&mut self, _completed_tick: u64, _hash: u64) {}
    fn failure(&mut self) -> Option<NetFailure> { None }
    /// Drain connection events (peer drops etc.) for UI banners.
    fn take_events(&mut self) -> Vec<NetEvent> {
        Vec::new()
    }
}

/// Drives one client through lockstep ticks. Local input is buffered and shipped
/// `delay` ticks ahead so the batch for the current tick is usually already in.
pub const MAX_INPUT_DELAY: u64 = 64;
pub const HASH_INTERVAL: u64 = 20;

#[derive(Default)]
pub(crate) struct HashVerifier {
    verified: u64,
    pending: BTreeMap<u64, BTreeMap<u64, u64>>,
    failure: Option<SyncFailure>,
}

impl HashVerifier {
    pub(crate) fn failure(&self) -> Option<&SyncFailure> { self.failure.as_ref() }

    fn fail(&mut self, failure: SyncFailure) -> Option<SyncFailure> {
        self.failure = Some(failure.clone());
        Some(failure)
    }

    pub(crate) fn report(&mut self, player: u64, completed_tick: u64, hash: u64, live: &[u64], next_tick: u64) -> Option<SyncFailure> {
        if self.failure.is_some() || !live.contains(&player) || completed_tick <= self.verified
            || completed_tick > next_tick || !completed_tick.is_multiple_of(HASH_INTERVAL)
        {
            return None;
        }
        let reports = self.pending.entry(completed_tick).or_default();
        reports.entry(player).or_insert(hash);
        if reports.values().any(|value| *value != *reports.values().next().unwrap()) {
            let reports = reports.iter().map(|(&id, &hash)| (id, hash)).collect();
            return self.fail(SyncFailure::Mismatch { completed_tick, reports });
        }
        self.advance(live, next_tick)
    }

    pub(crate) fn advance(&mut self, live: &[u64], next_tick: u64) -> Option<SyncFailure> {
        if self.failure.is_some() || live.is_empty() { return None; }
        loop {
            let expected = self.verified + HASH_INTERVAL;
            if !self.pending.get(&expected).is_some_and(|reports| live.iter().all(|id| reports.contains_key(id))) { break; }
            self.pending.remove(&expected);
            self.verified = expected;
        }
        let expected = self.verified + HASH_INTERVAL;
        // An honest delayed peer cannot be farther behind than its input lead.
        // Expiring unverified evidence would hide a missing report indefinitely.
        if next_tick > expected.saturating_add(MAX_INPUT_DELAY) {
            let reports = self.pending.get(&expected);
            let mut players: Vec<_> = live.iter().copied().filter(|id| reports.is_none_or(|r| !r.contains_key(id))).collect();
            players.sort_unstable();
            return self.fail(SyncFailure::MissingReports { completed_tick: expected, players });
        }
        None
    }
}

pub struct LockstepDriver {
    pub local_player: u64,
    pub delay: u64,
    pub tick: u64,
    pending: Vec<PlayerCommand>,
    primed: bool,
    submitted: Option<u64>,
    failure: Option<NetFailure>,
}

impl LockstepDriver {
    pub fn new(local_player: u64, delay: u64) -> Self {
        LockstepDriver { local_player, delay: delay.clamp(1, MAX_INPUT_DELAY), tick: 0, pending: Vec::new(), primed: false, submitted: None, failure: None }
    }

    /// Queue a local intent for the next outgoing submission.
    pub fn push(&mut self, cmd: PlayerCommand) {
        if !self.is_halted() { self.pending.push(cmd); }
    }

    pub fn failure(&self) -> Option<&NetFailure> { self.failure.as_ref() }

    pub fn is_halted(&self) -> bool { self.failure.is_some() }

    fn halted_by(&mut self, transport: &mut dyn Transport) -> bool {
        if self.failure.is_none() { self.failure = transport.failure(); }
        self.is_halted()
    }

    pub fn submission_tick(&self) -> u64 {
        let tick = self.tick + self.delay;
        tick + u64::from(self.submitted == Some(tick))
    }

    /// Try to advance one lockstep tick. Submits local input for `tick+delay`,
    /// then applies + steps the batch for `tick` if it is complete. Returns false
    /// (stall) when the batch hasn't arrived yet.
    pub fn advance(&mut self, world: &mut World, transport: &mut dyn Transport) -> bool {
        if self.halted_by(transport) { return false; }
        if !self.primed {
            // seed the first `delay` ticks (nobody submits for them) so their
            // batches complete immediately
            for t in 0..self.delay {
                if self.halted_by(transport) { return false; }
                transport.submit(t, self.local_player, Vec::new());
            }
            self.primed = true;
        }
        let submit_tick = self.tick + self.delay;
        if self.submitted != Some(submit_tick) {
            if self.halted_by(transport) { return false; }
            let local = std::mem::take(&mut self.pending);
            transport.submit(submit_tick, self.local_player, local);
            self.submitted = Some(submit_tick);
        }
        if self.halted_by(transport) { return false; }

        match transport.batch(self.tick) {
            Some(batch) => {
                if self.halted_by(transport) { return false; }
                let cq = &mut world.resource_mut::<CommandQueue>().0;
                for (_pid, cmds) in batch {
                    cq.extend(cmds);
                }
                step(world);
                self.tick += 1;
                if self.tick.is_multiple_of(HASH_INTERVAL) {
                    transport.report_state(self.tick, world.resource::<StateHash>().0);
                    self.halted_by(transport);
                }
                true
            }
            None => false,
        }
    }
}

// ── in-memory transport (tests + single-process hotseat) ─────────────────────

#[derive(Default)]
pub struct RelayState {
    players: Vec<u64>,
    subs: HashMap<(u64, u64), Vec<PlayerCommand>>,
    delivered: HashMap<u64, std::collections::HashSet<u64>>,
    next_tick: u64,
    sync: HashVerifier,
}

impl RelayState {
    pub fn new(players: Vec<u64>) -> Self {
        RelayState { players, subs: HashMap::new(), delivered: HashMap::new(), next_tick: 0, sync: HashVerifier::default() }
    }

    fn submit(&mut self, tick: u64, pid: u64, cmds: Vec<PlayerCommand>) {
        self.subs.entry((tick, pid)).or_insert(cmds);
    }

    fn batch(&mut self, tick: u64, player: u64) -> Option<Vec<(u64, Vec<PlayerCommand>)>> {
        if self.sync.failure().is_some() || !self.players.contains(&player) || self.delivered.get(&tick).is_some_and(|ids| ids.contains(&player)) {
            return None;
        }
        let mut out = Vec::with_capacity(self.players.len());
        for &p in &self.players {
            out.push((p, self.subs.get(&(tick, p))?.clone()));
        }
        let next = self.next_tick.max(tick + 1);
        if self.sync.advance(&self.players, next).is_some() { return None; }
        self.next_tick = next;
        out.sort_by_key(|(p, _)| *p);
        let delivered = self.delivered.entry(tick).or_default();
        delivered.insert(player);
        if delivered.len() == self.players.len() {
            for &id in &self.players { self.subs.remove(&(tick, id)); }
            self.delivered.remove(&tick);
        }
        Some(out)
    }
}

pub type SharedRelay = Arc<Mutex<RelayState>>;

pub fn shared_relay(players: Vec<u64>) -> SharedRelay {
    Arc::new(Mutex::new(RelayState::new(players)))
}

/// A transport backed by a shared in-process relay — every peer in the test (or
/// a hotseat) holds one cloned handle.
pub struct MemTransport {
    relay: SharedRelay,
    player: Option<u64>,
}

impl MemTransport {
    pub fn new(relay: SharedRelay) -> Self {
        MemTransport { relay, player: None }
    }
}

impl Transport for MemTransport {
    fn submit(&mut self, tick: u64, player_id: u64, cmds: Vec<PlayerCommand>) {
        let player = self.player.get_or_insert(player_id);
        if *player == player_id { self.relay.lock().unwrap().submit(tick, player_id, cmds); }
    }
    fn batch(&mut self, tick: u64) -> Option<Vec<(u64, Vec<PlayerCommand>)>> {
        self.relay.lock().unwrap().batch(tick, self.player?)
    }
    fn report_state(&mut self, completed_tick: u64, hash: u64) {
        let Some(player) = self.player else { return };
        let mut relay = self.relay.lock().unwrap();
        let live = relay.players.clone();
        let next_tick = relay.next_tick;
        relay.sync.report(player, completed_tick, hash, &live, next_tick);
    }
    fn failure(&mut self) -> Option<NetFailure> {
        self.relay.lock().unwrap().sync.failure().cloned().map(NetFailure::Sync)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_batches_live_until_every_peer_has_consumed_them() {
        let mut relay = RelayState::new(vec![1, 2]);
        for tick in 0..200 {
            relay.submit(tick, 1, vec![PlayerCommand::AutoGather { player_id: 1 }]);
            relay.submit(tick, 2, vec![]);
            let first = relay.batch(tick, 1).unwrap();
            assert_eq!(first[0].1.len(), 1);
            assert!(relay.batch(tick, 1).is_none());
            assert_eq!(relay.subs.len(), 2);
            let second = relay.batch(tick, 2).unwrap();
            assert_eq!(second[0].1.len(), 1);
            assert!(relay.subs.is_empty());
            assert!(relay.delivered.is_empty());
            if (tick + 1).is_multiple_of(HASH_INTERVAL) {
                relay.sync.report(1, tick + 1, tick, &[1, 2], tick + 1);
                relay.sync.report(2, tick + 1, tick, &[1, 2], tick + 1);
            }
        }
    }

    #[test]
    fn matching_hash_checkpoints_release_history_even_when_one_peer_lags() {
        let mut verifier = HashVerifier::default();
        for completed in (HASH_INTERVAL..=2000).step_by(HASH_INTERVAL as usize) {
            let next = completed + MAX_INPUT_DELAY;
            assert!(verifier.report(1, completed, completed, &[1, 2], next).is_none());
            assert_eq!(verifier.pending.len(), 1);
            assert!(verifier.report(2, completed, completed, &[1, 2], next).is_none());
            assert!(verifier.pending.is_empty());
            assert_eq!(verifier.verified, completed);
        }
    }

    #[test]
    fn unverified_hash_history_cannot_grow_past_the_input_window() {
        let mut verifier = HashVerifier::default();
        let bound = HASH_INTERVAL + MAX_INPUT_DELAY;
        for completed in (HASH_INTERVAL..=bound).step_by(HASH_INTERVAL as usize) {
            assert!(verifier.report(1, completed, completed, &[1, 2], bound).is_none());
        }
        assert!(verifier.pending.len() <= (MAX_INPUT_DELAY / HASH_INTERVAL + 2) as usize);
        assert!(verifier.advance(&[1, 2], bound).is_none());
        assert_eq!(verifier.advance(&[1, 2], bound + 1), Some(SyncFailure::MissingReports {
            completed_tick: HASH_INTERVAL, players: vec![2],
        }));
    }

    #[test]
    fn a_departed_peers_accepted_hash_remains_comparable() {
        let mut verifier = HashVerifier::default();
        assert!(verifier.report(1, HASH_INTERVAL, 7, &[1, 2], HASH_INTERVAL).is_none());
        assert!(verifier.advance(&[2], HASH_INTERVAL).is_none());
        assert_eq!(verifier.report(2, HASH_INTERVAL, 8, &[2], HASH_INTERVAL),
            Some(SyncFailure::Mismatch { completed_tick: HASH_INTERVAL, reports: vec![(1, 7), (2, 8)] }));
    }

}
