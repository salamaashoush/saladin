//! Deterministic lockstep. Only commands cross the wire; every peer applies the
//! same batch on the same tick and simulates the rest, so a match costs its
//! inputs and never its armies.

use crate::commands::RELAY;
use crate::{CommandQueue, PlayerCommand, Replay, StateHash, step};
use bevy_ecs::prelude::World;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

pub type Batch = Vec<(u64, Vec<PlayerCommand>)>;

pub const MAX_INPUT_DELAY: u64 = 64;
pub const HASH_INTERVAL: u64 = 20;
/// Commands one player may send for one tick.
pub const MAX_COMMANDS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
            Self::Disconnected(_) => "The connection to the relay was lost.",
        }
    }
}

/// News of the connection for the interface. Never sim state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetEvent {
    PeerLeft(u64),
    PeerBack(u64),
    Chat { from: u64, text: String },
    Fatal(NetFailure),
}

/// Carries one peer's input to a future tick and brings back complete batches.
pub trait Transport {
    fn submit(&mut self, tick: u64, player: u64, commands: Vec<PlayerCommand>);
    /// The whole batch for `tick`, or `None` until it is complete.
    fn batch(&mut self, tick: u64) -> Option<Batch>;
    /// First tick whose batch has not arrived.
    fn head(&self) -> u64;
    /// A peer that came back submits from here. `None` while it only watches.
    fn active_from(&self) -> Option<u64> {
        Some(0)
    }
    /// Ask to take the seat again, once caught up. False while it is too soon.
    fn resume(&mut self) -> bool {
        true
    }
    /// The relay needs this machine's match, for somebody who missed it.
    fn wants_snapshot(&mut self) -> bool {
        false
    }
    /// The match as it stands just before `tick`.
    fn give_snapshot(&mut self, _tick: u64, _save: Vec<u8>) {}
    fn report_state(&mut self, _completed_tick: u64, _hash: u64) {}
    fn failure(&mut self) -> Option<NetFailure> {
        None
    }
    fn take_events(&mut self) -> Vec<NetEvent> {
        Vec::new()
    }
}

// Hash agreement

/// A peer whose input counts, and the first tick it counts for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Live {
    pub player: u64,
    pub from: u64,
}

#[derive(Default)]
struct HashVerifier {
    verified: u64,
    pending: BTreeMap<u64, BTreeMap<u64, u64>>,
    /// The hash everybody had, at each interval.
    agreed: Vec<(u64, u64)>,
    failure: Option<SyncFailure>,
}

impl HashVerifier {
    fn fail(&mut self, failure: SyncFailure) -> Option<SyncFailure> {
        self.failure = Some(failure.clone());
        Some(failure)
    }

    fn report(&mut self, player: u64, tick: u64, hash: u64, live: &[Live], next: u64) -> Option<SyncFailure> {
        if self.failure.is_some()
            || !live.iter().any(|l| l.player == player)
            || tick <= self.verified
            || tick > next
            || !tick.is_multiple_of(HASH_INTERVAL)
        {
            return None;
        }
        let reports = self.pending.entry(tick).or_default();
        reports.entry(player).or_insert(hash);
        let first = reports.values().next().copied();
        if reports.values().any(|v| Some(*v) != first) {
            let reports = reports.iter().map(|(&id, &hash)| (id, hash)).collect();
            return self.fail(SyncFailure::Mismatch { completed_tick: tick, reports });
        }
        self.advance(live, next)
    }

    fn advance(&mut self, live: &[Live], next: u64) -> Option<SyncFailure> {
        if self.failure.is_some() || live.is_empty() {
            return None;
        }
        loop {
            let due = self.verified + HASH_INTERVAL;
            if due > next {
                return None;
            }
            // Somebody still catching up owes no report for the past.
            let got = self.pending.get(&due);
            let missing: Vec<u64> = live
                .iter()
                .filter(|l| l.from < due && !got.is_some_and(|r| r.contains_key(&l.player)))
                .map(|l| l.player)
                .collect();
            if !missing.is_empty() {
                // An honest peer is never further behind than its input lead.
                if next > due + MAX_INPUT_DELAY {
                    return self.fail(SyncFailure::MissingReports { completed_tick: due, players: missing });
                }
                return None;
            }
            if let Some(hash) = self.pending.remove(&due).and_then(|r| r.into_values().next()) {
                self.agreed.push((due, hash));
            }
            self.verified = due;
        }
    }
}

// Ordering

/// Turns submissions into one agreed series of batches and remembers it, so
/// anybody may be brought up to date from the start. The network relay and a
/// match on one machine share this.
#[derive(Default)]
pub struct Sequencer {
    live: Vec<Live>,
    waiting: BTreeMap<(u64, u64), Vec<PlayerCommand>>,
    control: Vec<PlayerCommand>,
    /// Words put in the mouth of a player who has no line of his own.
    lent: Vec<(u64, PlayerCommand)>,
    next: u64,
    log: Vec<(u64, Batch)>,
    sync: HashVerifier,
}

impl Sequencer {
    pub fn next_tick(&self) -> u64 {
        self.next
    }

    /// Every batch that was not empty, in order.
    pub fn log(&self) -> &[(u64, Batch)] {
        &self.log
    }

    /// What everybody's match hashed to, at each interval so far.
    pub fn agreed(&self) -> &[(u64, u64)] {
        &self.sync.agreed
    }

    pub fn failure(&self) -> Option<&SyncFailure> {
        self.sync.failure.as_ref()
    }

    pub fn is_live(&self, player: u64) -> bool {
        self.live.iter().any(|l| l.player == player)
    }

    pub fn anyone(&self) -> bool {
        !self.live.is_empty()
    }

    /// Wait for this player's input from tick `from` on.
    pub fn join(&mut self, player: u64, from: u64) {
        if player != RELAY && !self.is_live(player) {
            self.live.push(Live { player, from: from.max(self.next) });
            self.live.sort_unstable_by_key(|l| l.player);
        }
    }

    /// Stop waiting for him. What he already sent still counts.
    pub fn leave(&mut self, player: u64) {
        self.live.retain(|l| l.player != player);
    }

    /// The relay's own word, given on the next tick to complete.
    pub fn control(&mut self, command: PlayerCommand) {
        self.control.push(command);
    }

    /// Speaks for a player nobody is waiting for, on the next tick to complete.
    pub fn speak_for(&mut self, player: u64, command: PlayerCommand) -> bool {
        let silent = player != RELAY && !self.is_live(player) && !command.relay_only();
        if silent {
            self.lent.push((player, command));
        }
        silent
    }

    pub fn submit(&mut self, player: u64, tick: u64, mut commands: Vec<PlayerCommand>) {
        let Some(live) = self.live.iter().find(|l| l.player == player) else { return };
        if tick < self.next || tick < live.from || tick > self.next + MAX_INPUT_DELAY {
            return;
        }
        commands.truncate(MAX_COMMANDS);
        commands.retain(|c| !c.relay_only());
        self.waiting.entry((tick, player)).or_insert(commands);
    }

    /// The next batch, if everyone it waits for has spoken.
    pub fn close(&mut self) -> Option<(u64, Batch)> {
        let tick = self.next;
        let ready = self.live.iter().all(|l| l.from > tick || self.waiting.contains_key(&(tick, l.player)));
        if self.failure().is_some() || !self.anyone() || !ready {
            return None;
        }
        if self.sync.advance(&self.live, tick + 1).is_some() {
            return None;
        }
        self.next += 1;
        let later = self.waiting.split_off(&(tick + 1, 0));
        let mut batch: Batch = Vec::new();
        if !self.control.is_empty() {
            batch.push((RELAY, std::mem::take(&mut self.control)));
        }
        let sent = std::mem::replace(&mut self.waiting, later);
        batch.extend(sent.into_iter().filter(|(_, c)| !c.is_empty()).map(|((_, player), c)| (player, c)));
        batch.extend(self.lent.drain(..).map(|(player, command)| (player, vec![command])));
        batch.sort_by_key(|(player, _)| *player);
        if !batch.is_empty() {
            self.log.push((tick, batch.clone()));
        }
        Some((tick, batch))
    }

    pub fn report(&mut self, player: u64, completed_tick: u64, hash: u64) -> Option<SyncFailure> {
        self.sync.report(player, completed_tick, hash, &self.live, self.next)
    }

    fn past(&self, tick: u64) -> Option<Batch> {
        (tick < self.next).then(|| {
            self.log.binary_search_by_key(&tick, |l| l.0).map_or(Vec::new(), |i| self.log[i].1.clone())
        })
    }
}

// The driver

/// Input delay bounds the governor keeps to, in ticks.
pub const DELAY_MIN: u64 = 2;
pub const DELAY_MAX: u64 = 12;
/// Ticks without a stall, and with ticks to spare, before trying a shorter delay.
const CALM: u64 = 400;

/// Drives one machine through the agreed ticks, sending its input `delay` ticks
/// ahead.
pub struct LockstepDriver {
    pub local_player: u64,
    pub tick: u64,
    delay: u64,
    /// Lets the delay follow the connection.
    pub adaptive: bool,
    next_submit: u64,
    pending: Vec<PlayerCommand>,
    stalled: bool,
    calm: u64,
    asked_back: bool,
    failure: Option<NetFailure>,
    recording: Option<Recorder>,
}

/// A recording that somebody besides the driver may read while it grows.
pub type Recorder = Arc<Mutex<Replay>>;

fn held(recorder: &Recorder) -> std::sync::MutexGuard<'_, Replay> {
    recorder.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl LockstepDriver {
    pub fn new(local_player: u64, delay: u64) -> LockstepDriver {
        LockstepDriver::from(local_player, delay, 0)
    }

    /// Take up a match already restored to just before `tick`.
    pub fn from(local_player: u64, delay: u64, tick: u64) -> LockstepDriver {
        LockstepDriver {
            local_player,
            tick,
            delay: delay.clamp(1, MAX_INPUT_DELAY),
            adaptive: false,
            next_submit: tick,
            pending: Vec::new(),
            stalled: false,
            calm: 0,
            asked_back: false,
            failure: None,
            recording: None,
        }
    }

    /// Keep a replay of everything this driver applies from here on.
    pub fn record(&mut self, replay: Replay) {
        self.recording = Some(Arc::new(Mutex::new(replay)));
    }

    pub fn recording(&self) -> Option<Replay> {
        self.recording.as_ref().map(|replay| held(replay).clone())
    }

    /// The recording itself, which goes on growing. It holds each batch before
    /// the batch is played, so it outlives a tick that never ends.
    pub fn recorder(&self) -> Option<Recorder> {
        self.recording.clone()
    }

    pub fn delay(&self) -> u64 {
        self.delay
    }

    pub fn set_delay(&mut self, delay: u64) {
        self.delay = delay.clamp(1, MAX_INPUT_DELAY);
    }

    pub fn push(&mut self, command: PlayerCommand) {
        if !self.is_halted() {
            self.pending.push(command);
        }
    }

    pub fn failure(&self) -> Option<&NetFailure> {
        self.failure.as_ref()
    }

    pub fn is_halted(&self) -> bool {
        self.failure.is_some()
    }

    /// The tick a command pushed now will be applied on.
    pub fn submission_tick(&self) -> u64 {
        self.next_submit.max(self.tick + self.delay)
    }

    /// Ticks known to be complete and not yet played here.
    pub fn behind(&self, transport: &dyn Transport) -> u64 {
        transport.head().saturating_sub(self.tick)
    }

    /// Play one tick, or return false when its batch has not arrived.
    pub fn advance(&mut self, world: &mut World, transport: &mut dyn Transport) -> bool {
        if self.halted_by(transport) {
            return false;
        }
        if transport.wants_snapshot() {
            transport.give_snapshot(self.tick, crate::save::save(world));
        }
        self.speak(transport);
        if self.halted_by(transport) {
            return false;
        }
        let Some(batch) = transport.batch(self.tick) else {
            self.stalled = true;
            return false;
        };
        self.govern(transport);
        if let Some(r) = &self.recording {
            held(r).note(self.tick, &batch);
        }
        let queue = &mut world.resource_mut::<CommandQueue>().0;
        for (sender, commands) in batch {
            queue.extend(commands.into_iter().map(|c| (sender, c)));
        }
        step(world);
        self.tick += 1;
        if let Some(r) = &self.recording {
            held(r).length = world.resource::<crate::Tick>().0;
        }
        if self.tick.is_multiple_of(HASH_INTERVAL) {
            let hash = world.resource::<StateHash>().0;
            if let Some(r) = &self.recording {
                held(r).seal(self.tick, hash);
            }
            transport.report_state(self.tick, hash);
            self.halted_by(transport);
        }
        true
    }

    fn halted_by(&mut self, transport: &mut dyn Transport) -> bool {
        if self.failure.is_none() {
            self.failure = transport.failure();
        }
        self.is_halted()
    }

    /// Send every tick up to the delay, exactly once each. Waiting orders go in
    /// the earliest of them.
    fn speak(&mut self, transport: &mut dyn Transport) {
        let Some(from) = transport.active_from() else {
            if !self.asked_back && self.behind(transport) <= DELAY_MIN {
                self.asked_back = transport.resume();
            }
            return;
        };
        self.next_submit = self.next_submit.max(from);
        while self.next_submit <= self.tick + self.delay {
            let commands = std::mem::take(&mut self.pending);
            transport.submit(self.next_submit, self.local_player, commands);
            self.next_submit += 1;
        }
    }

    /// A steady delay beats a varying one, so it moves one tick at a time.
    fn govern(&mut self, transport: &dyn Transport) {
        let stalled = std::mem::take(&mut self.stalled);
        if !self.adaptive {
            return;
        }
        if stalled {
            self.calm = 0;
            self.delay = (self.delay + 1).min(DELAY_MAX.max(self.delay));
        } else if self.behind(transport) >= 2 {
            self.calm += 1;
            if self.calm >= CALM && self.delay > DELAY_MIN {
                self.calm = 0;
                self.delay -= 1;
            }
        } else {
            self.calm = 0;
        }
    }
}

// One machine

pub type LocalRelay = Arc<Mutex<Sequencer>>;

/// A relay in memory for these players, with the match's first word in it.
pub fn local_relay(players: &[u64], begin: Option<PlayerCommand>) -> LocalRelay {
    let mut s = Sequencer::default();
    players.iter().for_each(|&p| s.join(p, 0));
    s.control.extend(begin);
    Arc::new(Mutex::new(s))
}

/// A transport over a relay in the same process: single player, and tests.
pub struct MemTransport {
    relay: LocalRelay,
    player: u64,
    taken: VecDeque<u64>,
}

impl MemTransport {
    pub fn new(relay: LocalRelay, player: u64) -> MemTransport {
        MemTransport { relay, player, taken: VecDeque::new() }
    }

    /// A second reader of the same relay, from the first tick.
    pub fn again(&self) -> MemTransport {
        MemTransport::new(self.relay.clone(), self.player)
    }

    pub fn control(&self, command: PlayerCommand) {
        self.relay.lock().unwrap().control(command);
    }

    pub fn speak_for(&self, player: u64, command: PlayerCommand) -> bool {
        self.relay.lock().unwrap().speak_for(player, command)
    }
}

impl Transport for MemTransport {
    fn submit(&mut self, tick: u64, player: u64, commands: Vec<PlayerCommand>) {
        if player == self.player {
            let mut relay = self.relay.lock().unwrap();
            relay.submit(player, tick, commands);
            while relay.close().is_some() {}
        }
    }

    fn batch(&mut self, tick: u64) -> Option<Batch> {
        if self.taken.contains(&tick) {
            return None;
        }
        let mut relay = self.relay.lock().unwrap();
        while relay.close().is_some() {}
        let batch = relay.past(tick)?;
        self.taken.push_back(tick);
        if self.taken.len() > 8 {
            self.taken.pop_front();
        }
        Some(batch)
    }

    fn head(&self) -> u64 {
        self.relay.lock().unwrap().next
    }

    fn report_state(&mut self, completed_tick: u64, hash: u64) {
        self.relay.lock().unwrap().report(self.player, completed_tick, hash);
    }

    fn failure(&mut self) -> Option<NetFailure> {
        self.relay.lock().unwrap().failure().cloned().map(NetFailure::Sync)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq(players: &[u64]) -> Sequencer {
        let mut s = Sequencer::default();
        players.iter().for_each(|&p| s.join(p, 0));
        s
    }

    fn alarm() -> Vec<PlayerCommand> {
        vec![PlayerCommand::Alarm { on: true }]
    }

    #[test]
    fn only_a_player_without_a_line_can_be_spoken_for() {
        let mut s = seq(&[1]);
        assert!(!s.speak_for(1, PlayerCommand::Capitulate));
        assert!(!s.speak_for(2, PlayerCommand::Pause(true)));
        assert!(s.speak_for(2, PlayerCommand::Capitulate));
        s.submit(1, 0, alarm());
        let (_, batch) = s.close().unwrap();
        assert_eq!(batch.iter().map(|b| b.0).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(s.log().len(), 1, "a recording has to hold it too");
    }

    #[test]
    fn a_tick_waits_for_everyone_and_comes_out_in_player_order() {
        let mut s = seq(&[2, 1]);
        s.submit(2, 0, alarm());
        assert!(s.close().is_none(), "a tick closed on partial input");
        s.submit(1, 0, alarm());
        let (tick, batch) = s.close().unwrap();
        assert_eq!((tick, batch.iter().map(|b| b.0).collect::<Vec<_>>()), (0, vec![1, 2]));
        assert!(s.close().is_none());
    }

    #[test]
    fn late_double_and_far_input_changes_nothing() {
        let mut s = seq(&[1]);
        s.submit(1, 0, vec![]);
        s.close().unwrap();
        s.submit(1, 0, alarm());
        s.submit(1, 1, vec![]);
        s.submit(1, 1, alarm());
        s.submit(1, 2 + MAX_INPUT_DELAY, alarm());
        s.submit(9, 2, alarm());
        assert_eq!(s.close(), Some((1, vec![])));
        assert!(s.waiting.is_empty() && s.log.is_empty());
    }

    #[test]
    fn nobody_can_speak_for_the_relay() {
        let mut s = seq(&[1]);
        s.submit(1, 0, vec![PlayerCommand::Pause(true), PlayerCommand::Capitulate]);
        assert_eq!(s.close().unwrap().1, vec![(1, vec![PlayerCommand::Capitulate])]);
        s.control(PlayerCommand::Pause(true));
        s.submit(1, 1, vec![]);
        assert_eq!(s.close().unwrap().1, vec![(RELAY, vec![PlayerCommand::Pause(true)])]);
    }

    #[test]
    fn what_a_player_sent_counts_after_he_is_gone() {
        let mut s = seq(&[1, 2]);
        s.submit(2, 0, alarm());
        s.leave(2);
        s.submit(1, 0, vec![]);
        assert_eq!(s.close().unwrap().1, vec![(2, alarm())]);
    }

    #[test]
    fn a_wrong_hash_and_a_missing_one_both_stop_the_match() {
        let mut s = seq(&[1, 2]);
        let play = |s: &mut Sequencer, ticks: u64| {
            for _ in 0..ticks {
                let t = s.next;
                s.submit(1, t, vec![]);
                s.submit(2, t, vec![]);
                s.close();
            }
        };
        play(&mut s, 20);
        assert_eq!(s.report(1, 20, 7), None);
        assert_eq!(s.report(2, 20, 7), None);
        play(&mut s, 20);
        s.report(1, 40, 1);
        s.leave(1);
        let failure = SyncFailure::Mismatch { completed_tick: 40, reports: vec![(1, 1), (2, 2)] };
        assert_eq!(s.report(2, 40, 2), Some(failure), "a leaver's last word must still count");

        let mut s = seq(&[1, 2]);
        play(&mut s, 20);
        s.report(1, 20, 7);
        play(&mut s, 100);
        assert_eq!(s.failure(), Some(&SyncFailure::MissingReports { completed_tick: 20, players: vec![2] }));
        assert!(s.sync.pending.len() <= 5, "unverified history grew without bound");
    }

    #[test]
    fn a_returning_player_owes_nothing_for_the_past() {
        let mut s = seq(&[1]);
        for t in 0..50 {
            s.submit(1, t, vec![]);
            s.close().unwrap();
        }
        s.report(1, 20, 1);
        s.report(1, 40, 1);
        s.join(2, 60);
        for t in 50..60 {
            s.submit(1, t, vec![]);
            assert!(s.close().is_some(), "the others waited for him before he was back");
        }
        s.submit(1, 60, vec![]);
        assert!(s.close().is_none());
        s.submit(2, 60, vec![]);
        assert!(s.close().is_some());
        assert!(s.report(1, 60, 1).is_none() && s.failure().is_none());
    }
}
