//! Transport-agnostic relay brain: many concurrent ROOMS, each its own lobby +
//! lockstep batch stream. The TCP and WebSocket relays are thin socket loops
//! around this — they hand every decoded `Msg` to a `ClientHandle` and drain a
//! per-client mailbox. Both sides of an internet match connect OUTBOUND to a
//! relay running this, so NAT traversal needs zero configuration.

use crate::PlayerCommand;
use crate::net_msg::{
    JoinIntent, LobbyPlayer, Msg, PROTOCOL_VERSION, ROOM_CODE_ALPHABET, ROOM_CODE_LEN,
    RejectReason, normalize_room_code,
};
use saladin_sim::{AiDifficulty, Faction};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

pub const MAX_ROOM_PLAYERS: usize = 8;
/// AI seats get ids in this range so they never collide with relay-assigned
/// human ids (which start at 1 and count up per room).
const AI_ID_BASE: u64 = 1000;

struct Seat {
    player: LobbyPlayer,
    mailbox: Option<Sender<Msg>>, // None for AI seats
}

struct Room {
    seats: Vec<Seat>,
    host: u64,
    started: bool,
    seed: u64,
    preset: u8,
    next_player: u64,
    next_ai: u64,
    subs: HashMap<(u64, u64), Vec<PlayerCommand>>,
    next_tick: u64,
    bootstrap: Vec<(u64, Vec<PlayerCommand>)>,
    sync: crate::net::HashVerifier,
}

impl Room {
    fn new(seed: u64) -> Self {
        Room {
            seats: Vec::new(),
            host: 0,
            started: false,
            seed,
            preset: 0,
            next_player: 1,
            next_ai: AI_ID_BASE,
            subs: HashMap::new(),
            next_tick: 0,
            bootstrap: Vec::new(),
            sync: crate::net::HashVerifier::default(),
        }
    }

    fn humans(&self) -> impl Iterator<Item = &Seat> {
        self.seats.iter().filter(|s| !s.player.is_ai)
    }

    fn roster(&self) -> Vec<LobbyPlayer> {
        self.seats.iter().map(|s| s.player.clone()).collect()
    }

    fn broadcast(&self, m: &Msg) {
        for s in &self.seats {
            if let Some(tx) = &s.mailbox {
                let _ = tx.send(m.clone());
            }
        }
    }

    fn broadcast_roster(&self) {
        let players = self.roster();
        for s in &self.seats {
            if let Some(tx) = &s.mailbox {
                let _ = tx.send(Msg::Roster {
                    you: s.player.id,
                    host: self.host,
                    players: players.clone(),
                    seed: self.seed,
                    preset: self.preset,
                });
            }
        }
    }

    /// Flush every complete tick in order. Only HUMAN seats submit — AI runs
    /// inside every client's deterministic sim, not on the relay.
    fn flush_batches(&mut self) {
        if self.sync.failure().is_some() { return; }
        let mut ids: Vec<u64> = self.humans().map(|s| s.player.id).collect();
        if ids.is_empty() { return; }
        ids.sort_unstable();
        while ids.iter().all(|&id| self.subs.contains_key(&(self.next_tick, id))) {
            if let Some(failure) = self.sync.advance(&ids, self.next_tick + 1) {
                self.broadcast(&Msg::SyncFailure { failure });
                return;
            }
            // Waiting uses live seats; accepted input survives its sender leaving.
            let mut senders: Vec<_> = self.subs.keys().filter_map(|&(tick, id)| (tick == self.next_tick).then_some(id)).collect();
            senders.sort_unstable();
            let mut entries = std::mem::take(&mut self.bootstrap);
            for id in senders {
                let mut commands = self.subs.remove(&(self.next_tick, id)).unwrap();
                if let Some((_, initial)) = entries.iter_mut().find(|(player, _)| *player == id) {
                    initial.append(&mut commands);
                } else {
                    entries.push((id, commands));
                }
            }
            entries.sort_unstable_by_key(|(id, _)| *id);
            self.broadcast(&Msg::Batch { tick: self.next_tick, entries });
            self.next_tick += 1;
        }
    }

    fn permits(&self, sender: u64, command: &PlayerCommand) -> bool {
        if command.issuer() != sender { return false; }
        match command {
            PlayerCommand::Join { .. } | PlayerCommand::AddAi { .. } => false,
            PlayerCommand::Pause { .. } | PlayerCommand::Resume { .. } => false,
            _ => true,
        }
    }

    fn all_ready(&self) -> bool {
        self.humans().all(|s| s.player.ready)
    }
}

/// All rooms on one relay. `Direct` joins land in the unnamed default room
/// (the LAN host/join path); `CreateRoom`/`JoinRoom` use coded rooms.
pub struct Rooms {
    rooms: Mutex<HashMap<String, Arc<Mutex<Room>>>>,
    code_nonce: AtomicU64,
}

impl Default for Rooms {
    fn default() -> Self {
        Rooms { rooms: Mutex::new(HashMap::new()), code_nonce: AtomicU64::new(0) }
    }
}

impl Rooms {
    /// Room codes only need to be unguessable-ish and unique per relay; this is
    /// not sim code, so wall clock is fine as entropy.
    fn fresh_code(&self, taken: &HashMap<String, Arc<Mutex<Room>>>) -> String {
        loop {
            let nonce = self.code_nonce.fetch_add(1, Ordering::Relaxed);
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0);
            let mut x = t ^ nonce.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut code = String::with_capacity(ROOM_CODE_LEN);
            for _ in 0..ROOM_CODE_LEN {
                x ^= x >> 33;
                x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
                x ^= x >> 33;
                code.push(ROOM_CODE_ALPHABET[(x % ROOM_CODE_ALPHABET.len() as u64) as usize] as char);
            }
            if !taken.contains_key(&code) {
                return code;
            }
        }
    }

    /// Process a handshake. On success the seat is created, the client gets
    /// `RoomInfo` + `Roster`, and the caller receives a handle for the rest of
    /// the connection's life.
    pub fn join(
        self: &Arc<Self>,
        hello: &Msg,
        mailbox: Sender<Msg>,
    ) -> Result<ClientHandle, RejectReason> {
        let Msg::Hello { version, name, intent } = hello else {
            return Err(RejectReason::BadHandshake);
        };
        if *version != PROTOCOL_VERSION {
            return Err(RejectReason::VersionMismatch { server: PROTOCOL_VERSION, client: *version });
        }

        let mut rooms = self.rooms.lock().unwrap();
        let (code, room_arc) = match intent {
            JoinIntent::Direct => {
                let r = rooms.entry(String::new()).or_insert_with(|| Arc::new(Mutex::new(Room::new(1))));
                (String::new(), r.clone())
            }
            JoinIntent::CreateRoom => {
                let code = self.fresh_code(&rooms);
                let r = Arc::new(Mutex::new(Room::new(1)));
                rooms.insert(code.clone(), r.clone());
                (code, r)
            }
            JoinIntent::JoinRoom { code } => {
                let code = normalize_room_code(code);
                match rooms.get(&code) {
                    Some(r) => (code, r.clone()),
                    None => return Err(RejectReason::RoomNotFound),
                }
            }
        };
        drop(rooms);

        let id = {
            let mut room = room_arc.lock().unwrap();
            if room.started {
                return Err(RejectReason::MatchStarted);
            }
            if room.seats.len() >= MAX_ROOM_PLAYERS {
                return Err(RejectReason::RoomFull);
            }
            let id = room.next_player;
            room.next_player += 1;
            if room.humans().count() == 0 {
                room.host = id;
            }
            let display = if name.trim().is_empty() { format!("Player {id}") } else { name.trim().to_string() };
            room.seats.push(Seat {
                player: LobbyPlayer {
                    id,
                    name: display,
                    faction: Faction::Ayyubid,
                    ready: false,
                    is_ai: false,
                    ai_difficulty: AiDifficulty::Normal,
                },
                mailbox: Some(mailbox.clone()),
            });
            let _ = mailbox.send(Msg::RoomInfo { code: code.clone() });
            room.broadcast_roster();
            println!("room '{code}': player {id} joined ({} seats)", room.seats.len());
            id
        };

        Ok(ClientHandle { rooms: self.clone(), room: room_arc, code, id })
    }
}

/// One connected client's view into its room. The socket loop calls `handle`
/// per decoded frame and `disconnect` when the socket dies.
pub struct ClientHandle {
    rooms: Arc<Rooms>,
    room: Arc<Mutex<Room>>,
    code: String,
    id: u64,
}

impl ClientHandle {
    pub fn handle(&self, msg: Msg) {
        let mut room = self.room.lock().unwrap();
        match msg {
            Msg::SetFaction { faction } => {
                if room.started { return; }
                if let Some(s) = room.seats.iter_mut().find(|s| s.player.id == self.id) {
                    s.player.faction = faction;
                }
                room.broadcast_roster();
            }
            Msg::SetReady { ready } => {
                if room.started { return; }
                if let Some(s) = room.seats.iter_mut().find(|s| s.player.id == self.id) {
                    s.player.ready = ready;
                }
                room.broadcast_roster();
            }
            Msg::AddAi { difficulty, faction } => {
                if room.host == self.id && !room.started && room.seats.len() < MAX_ROOM_PLAYERS {
                    let id = room.next_ai;
                    room.next_ai += 1;
                    room.seats.push(Seat {
                        player: LobbyPlayer {
                            id,
                            name: format!("AI {}", id - AI_ID_BASE + 1),
                            faction,
                            ready: true,
                            is_ai: true,
                            ai_difficulty: difficulty,
                        },
                        mailbox: None,
                    });
                    room.broadcast_roster();
                }
            }
            Msg::RemoveAi { id } => {
                if room.host == self.id && !room.started {
                    room.seats.retain(|s| !(s.player.is_ai && s.player.id == id));
                    room.broadcast_roster();
                }
            }
            Msg::SetMap { seed, preset } => {
                if room.host == self.id && !room.started {
                    room.seed = seed;
                    room.preset = preset;
                    room.broadcast_roster();
                }
            }
            Msg::Start => {
                if room.host == self.id && !room.started && room.all_ready() {
                    room.started = true;
                    room.bootstrap = room.seats.iter().map(|s| {
                        let p = &s.player;
                        let command = if p.is_ai {
                            PlayerCommand::AddAi { player_id: p.id, host: room.host,
                                difficulty: p.ai_difficulty, faction: p.faction, match_id: 1 }
                        } else {
                            PlayerCommand::Join { player_id: p.id, name: p.name.clone(), faction: p.faction, match_id: 1 }
                        };
                        (p.id, vec![command])
                    }).collect();
                    room.bootstrap.sort_unstable_by_key(|(id, _)| *id);
                    let m = Msg::Welcome { seed: room.seed, preset: room.preset, players: room.roster() };
                    println!(
                        "room '{}': match started, seed {} preset {} ({} seats)",
                        self.code, room.seed, room.preset, room.seats.len()
                    );
                    room.broadcast(&m);
                }
            }
            Msg::Submit { tick, player_id, mut cmds } => {
                if !room.started || room.sync.failure().is_some() || player_id != self.id || tick < room.next_tick
                    || tick > room.next_tick.saturating_add(crate::net::MAX_INPUT_DELAY)
                    || !room.humans().any(|s| s.player.id == self.id) {
                    return;
                }
                cmds.retain(|command| room.permits(self.id, command));
                room.subs.entry((tick, self.id)).or_insert(cmds);
                room.flush_batches();
            }
            Msg::StateReport { completed_tick, hash } => {
                if !room.started { return; }
                let live: Vec<_> = room.humans().map(|s| s.player.id).collect();
                let next_tick = room.next_tick;
                if let Some(failure) = room.sync.report(self.id, completed_tick, hash, &live, next_tick) {
                    room.broadcast(&Msg::SyncFailure { failure });
                }
            }
            _ => {}
        }
    }

    pub fn disconnect(&self) {
        let empty = {
            let mut room = self.room.lock().unwrap();
            room.seats.retain(|s| s.player.id != self.id);
            println!("room '{}': player {} left ({} seats remain)", self.code, self.id, room.seats.len());
            if !room.started {
                if room.host == self.id {
                    let next_host = room.humans().next().map(|s| s.player.id).unwrap_or(0);
                    room.host = next_host;
                }
                room.broadcast_roster();
            } else {
                // remaining players' ticks complete without the leaver
                room.broadcast(&Msg::PeerLeft { id: self.id });
                let live: Vec<_> = room.humans().map(|s| s.player.id).collect();
                let next_tick = room.next_tick;
                if let Some(failure) = room.sync.advance(&live, next_tick) {
                    room.broadcast(&Msg::SyncFailure { failure });
                }
                room.flush_batches();
            }
            room.humans().count() == 0
        };
        if empty {
            let mut rooms = self.rooms.rooms.lock().unwrap();
            // re-check under the registry lock: someone may have joined between
            let still_empty =
                self.room.lock().unwrap().humans().count() == 0;
            if still_empty {
                rooms.remove(&self.code);
                println!("room '{}' closed", self.code);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver};

    fn join(rooms: &Arc<Rooms>, name: &str) -> (ClientHandle, Receiver<Msg>) {
        let (send, recv) = mpsc::channel();
        let client = rooms.join(&Msg::Hello { version: PROTOCOL_VERSION, name: name.into(), intent: JoinIntent::Direct }, send).unwrap();
        (client, recv)
    }

    fn started() -> (Arc<Rooms>, ClientHandle, ClientHandle, Receiver<Msg>, Receiver<Msg>) {
        let rooms = Arc::new(Rooms::default());
        let (a, ar) = join(&rooms, "Salama");
        let (b, br) = join(&rooms, "Opponent");
        a.handle(Msg::SetReady { ready: true });
        b.handle(Msg::SetReady { ready: true });
        a.handle(Msg::Start);
        ar.try_iter().for_each(drop);
        br.try_iter().for_each(drop);
        (rooms, a, b, ar, br)
    }

    #[test]
    fn a_connection_cannot_submit_another_players_tick_or_orders() {
        let (_, a, b, ar, _) = started();
        a.handle(Msg::Submit { tick: 0, player_id: b.id, cmds: vec![] });
        a.handle(Msg::Submit { tick: 0, player_id: a.id, cmds: vec![PlayerCommand::AutoGather { player_id: b.id }] });
        assert!(!ar.try_iter().any(|m| matches!(m, Msg::Batch { .. })), "a forged submission completed the other player's tick");
        b.handle(Msg::Submit { tick: 0, player_id: b.id, cmds: vec![] });
        let batch = ar.try_iter().find_map(|m| if let Msg::Batch { entries, .. } = m { Some(entries) } else { None }).unwrap();
        assert_eq!(batch.len(), 2);
        assert!(batch.iter().all(|(id, cmds)| matches!(cmds.as_slice(),
            [PlayerCommand::Join { player_id, .. }] if player_id == id)),
            "only canonical identities may survive the forged input");
    }

    #[test]
    fn flushed_inputs_are_released_and_late_duplicates_are_ignored() {
        let (_, a, b, ar, _) = started();
        for tick in 0..100 {
            a.handle(Msg::Submit { tick, player_id: a.id, cmds: vec![] });
            b.handle(Msg::Submit { tick, player_id: b.id, cmds: vec![] });
            if (tick + 1).is_multiple_of(crate::net::HASH_INTERVAL) {
                a.handle(Msg::StateReport { completed_tick: tick + 1, hash: tick });
                b.handle(Msg::StateReport { completed_tick: tick + 1, hash: tick });
            }
        }
        assert_eq!(ar.try_iter().filter(|m| matches!(m, Msg::Batch { .. })).count(), 100);
        assert!(a.room.lock().unwrap().subs.is_empty(), "completed ticks must not accumulate for the whole match");
        a.handle(Msg::Submit { tick: 0, player_id: a.id, cmds: vec![] });
        assert!(a.room.lock().unwrap().subs.is_empty());
    }

    #[test]
    fn a_running_room_keeps_its_roster_and_bounds_future_submissions() {
        let (_, a, b, ar, _) = started();
        a.handle(Msg::Submit { tick: 0, player_id: a.id, cmds: vec![] });
        b.handle(Msg::Submit { tick: 0, player_id: b.id, cmds: vec![] });
        ar.try_iter().for_each(drop);
        a.handle(Msg::SetFaction { faction: Faction::Crusader });
        a.handle(Msg::SetReady { ready: false });
        a.handle(Msg::Submit { tick: u64::MAX, player_id: a.id, cmds: vec![] });
        {
            let room = a.room.lock().unwrap();
            assert_eq!(room.seats[0].player.faction, Faction::Ayyubid);
            assert!(room.seats[0].player.ready);
            assert!(room.subs.is_empty());
        }
        a.handle(Msg::Submit { tick: 1, player_id: a.id, cmds: vec![
            PlayerCommand::Pause { player_id: a.id },
            PlayerCommand::AddAi { player_id: 1000, host: a.id, difficulty: AiDifficulty::Hard, faction: Faction::Ayyubid, match_id: 1 },
            PlayerCommand::AutoGather { player_id: a.id },
        ] });
        b.handle(Msg::Submit { tick: 1, player_id: b.id, cmds: vec![] });
        let commands: Vec<_> = ar.try_iter().filter_map(|m| if let Msg::Batch { entries, .. } = m { Some(entries) } else { None })
            .flatten().flat_map(|(_, commands)| commands).collect();
        assert!(matches!(commands.as_slice(), [PlayerCommand::AutoGather { player_id: 1 }]));
    }

    #[test]
    fn human_and_ai_seats_share_the_map_player_limit() {
        let rooms = Arc::new(Rooms::default());
        let (host, _) = join(&rooms, "Salama");
        for _ in 1..MAX_ROOM_PLAYERS {
            host.handle(Msg::AddAi { difficulty: AiDifficulty::Normal, faction: Faction::Ayyubid });
        }
        let (send, _) = mpsc::channel();
        let result = rooms.join(&Msg::Hello { version: PROTOCOL_VERSION, name: "Opponent".into(), intent: JoinIntent::Direct }, send);
        assert!(matches!(result, Err(RejectReason::RoomFull)));
        assert_eq!(host.room.lock().unwrap().seats.len(), MAX_ROOM_PLAYERS);
    }

    #[test]
    fn the_last_disconnect_closes_a_running_room_without_flushing_empty_ticks() {
        let (rooms, a, b, _, _) = started();
        a.disconnect();
        let (done, recv) = mpsc::channel();
        std::thread::spawn(move || { b.disconnect(); done.send(()).unwrap(); });
        recv.recv_timeout(std::time::Duration::from_secs(2)).expect("the last disconnect must terminate");
        assert!(rooms.rooms.lock().unwrap().is_empty());
    }

    #[test]
    fn accepted_orders_survive_a_disconnect_before_the_guest_catches_up() {
        let rooms = Arc::new(Rooms::default());
        let (host, hr) = join(&rooms, "Salama");
        let (guest, gr) = join(&rooms, "Opponent");
        host.handle(Msg::AddAi { difficulty: AiDifficulty::Hard, faction: Faction::Crusader });
        host.handle(Msg::SetReady { ready: true });
        guest.handle(Msg::SetReady { ready: true });
        host.handle(Msg::Start);
        hr.try_iter().for_each(drop); gr.try_iter().for_each(drop);
        for tick in 0..2 { host.handle(Msg::Submit { tick, player_id: host.id, cmds: vec![] }); }
        host.handle(Msg::Submit { tick: 2, player_id: host.id, cmds: vec![
            PlayerCommand::AutoGather { player_id: host.id },
            PlayerCommand::Train { player_id: host.id, kind: saladin_sim::UnitKind::Peasant },
        ] });
        host.disconnect();
        for tick in 0..5 { guest.handle(Msg::Submit { tick, player_id: guest.id, cmds: vec![] }); }
        let batches: Vec<_> = gr.try_iter().filter_map(|m| match m {
            Msg::Batch { tick, entries } => Some((tick, entries)), _ => None,
        }).collect();
        assert_eq!(batches.len(), 5, "the departed host must not block later ticks");
        let entries = &batches.iter().find(|(tick, _)| *tick == 2).unwrap().1;
        assert_eq!(entries.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [host.id, guest.id]);
        assert!(matches!(&entries[0].1[..], [PlayerCommand::AutoGather { player_id: 1 }, PlayerCommand::Train { player_id: 1, kind: saladin_sim::UnitKind::Peasant }]),
            "accepted orders disappeared with the host");
        assert!(host.room.lock().unwrap().subs.is_empty(), "delivered leaver input was retained");
        host.handle(Msg::Submit { tick: 5, player_id: host.id, cmds: vec![PlayerCommand::AutoGather { player_id: host.id }] });
        assert!(host.room.lock().unwrap().subs.is_empty(), "a departed connection submitted new input");
    }


    #[test]
    fn frozen_roster_bootstraps_when_the_host_leaves_before_submitting() {
        let rooms = Arc::new(Rooms::default());
        let (host, _) = join(&rooms, "Salama");
        let (guest, received) = join(&rooms, "Opponent");
        host.handle(Msg::AddAi { difficulty: AiDifficulty::Hard, faction: Faction::Crusader });
        host.handle(Msg::SetReady { ready: true }); guest.handle(Msg::SetReady { ready: true });
        host.handle(Msg::Start);
        host.disconnect();
        for tick in 0..4 { guest.handle(Msg::Submit { tick, player_id: guest.id, cmds: vec![] }); }
        let messages: Vec<_> = received.try_iter().collect();
        let welcome = messages.iter().position(|m| matches!(m, Msg::Welcome { .. })).unwrap();
        let first = messages.iter().position(|m| matches!(m, Msg::Batch { tick: 0, .. })).unwrap();
        assert!(welcome < first, "simulation arrived before the frozen roster");
        let bootstrap: Vec<_> = messages.iter().filter_map(|m| if let Msg::Batch { entries, .. } = m { Some(entries) } else { None })
            .flatten().flat_map(|(_, commands)| commands.iter()).collect();
        assert!(matches!(bootstrap.as_slice(), [
            PlayerCommand::Join { player_id: 1, .. }, PlayerCommand::Join { player_id: 2, .. },
            PlayerCommand::AddAi { player_id: 1000, host: 1, .. },
        ]), "the first batch must initialize the whole frozen roster exactly once: {bootstrap:?}");
    }


    #[test]
    fn clients_cannot_reinitialize_the_frozen_roster() {
        let rooms = Arc::new(Rooms::default());
        let (host, received) = join(&rooms, "Salama");
        let (guest, _) = join(&rooms, "Opponent");
        host.handle(Msg::AddAi { difficulty: AiDifficulty::Hard, faction: Faction::Crusader });
        host.handle(Msg::SetReady { ready: true }); guest.handle(Msg::SetReady { ready: true });
        host.handle(Msg::Start);
        let repeated = vec![
            PlayerCommand::Join { player_id: host.id, name: "Salama".into(), faction: Faction::Crusader, match_id: 1 },
            PlayerCommand::AddAi { player_id: 1000, host: host.id, difficulty: AiDifficulty::Hard, faction: Faction::Crusader, match_id: 1 },
        ];
        for tick in 0..2 {
            host.handle(Msg::Submit { tick, player_id: host.id, cmds: repeated.clone() });
            guest.handle(Msg::Submit { tick, player_id: guest.id, cmds: vec![] });
        }
        let commands: Vec<_> = received.try_iter().filter_map(|m| match m {
            Msg::Batch { entries, .. } => Some(entries), _ => None,
        }).flatten().flat_map(|(_, commands)| commands).collect();
        assert!(matches!(commands.as_slice(), [
            PlayerCommand::Join { player_id: 1, faction: Faction::Ayyubid, .. },
            PlayerCommand::Join { player_id: 2, faction: Faction::Ayyubid, .. },
            PlayerCommand::AddAi { player_id: 1000, host: 1, difficulty: AiDifficulty::Hard, faction: Faction::Crusader, .. },
        ]), "client input changed or repeated the canonical roster: {commands:?}");
    }

}
