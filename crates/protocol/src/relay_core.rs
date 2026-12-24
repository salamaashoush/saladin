//! The relay without its sockets: many rooms, each a lobby and then a match.
//! Everybody connects outward to it, so nobody has to open a port.

use crate::net::Sequencer;
use crate::net_msg::*;
use crate::{Control, FIRST_ID, MatchSetup, PlayerCommand, SeatSetup, TICKS_PER_SECOND};
use saladin_sim::{Faction, MAX_PLAYERS, MAX_TEAMS, Rules, Theatre};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

pub const MAX_WATCHERS: usize = 4;
/// How long a dropped player's realm waits for him before a bot minds it.
pub const STEWARD_AFTER: u64 = 60 * TICKS_PER_SECOND;
/// A match shorter than this is quicker to play again than to send.
const SNAPSHOT_WORTH: u64 = 30 * TICKS_PER_SECOND;
/// How long one snapshot serves whoever asks next.
const SNAPSHOT_KEEPS: u64 = 60 * TICKS_PER_SECOND;
const MAX_NAME: usize = 24;

struct Seat {
    lobby: LobbySeat,
    token: u64,
    mailbox: Option<Sender<Msg>>,
    digest: Option<u64>,
    dropped_at: Option<u64>,
    stewarded: bool,
}

struct Watcher {
    key: u64,
    mailbox: Sender<Msg>,
}

struct Room {
    seats: Vec<Seat>,
    watchers: Vec<Watcher>,
    host: u64,
    seed: u64,
    theatre: Theatre,
    rules: Rules,
    next_player: u64,
    setup: Option<MatchSetup>,
    agreed: bool,
    seq: Sequencer,
    /// The match as one player had it just before a tick.
    snapshot: Option<(u64, Vec<u8>)>,
    /// Who was asked for the next one, and who waits for it.
    asked: Option<u64>,
    newcomers: Vec<Sender<Msg>>,
    /// How many agreed hashes the watchers have heard.
    spread: usize,
}

impl Room {
    fn new(seed: u64) -> Room {
        Room {
            seats: Vec::new(),
            watchers: Vec::new(),
            host: 0,
            seed,
            theatre: Theatre::default(),
            rules: Rules::default(),
            next_player: 1,
            setup: None,
            agreed: false,
            seq: Sequencer::default(),
            snapshot: None,
            asked: None,
            newcomers: Vec::new(),
            spread: 0,
        }
    }

    fn started(&self) -> bool {
        self.setup.is_some()
    }

    fn seat(&mut self, player: u64) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|s| s.lobby.setup.player == player)
    }

    fn present(&self) -> impl Iterator<Item = &Seat> {
        self.seats.iter().filter(|s| s.mailbox.is_some())
    }

    fn lobby(&self) -> Lobby {
        Lobby {
            host: self.host,
            seats: self.seats.iter().map(|s| s.lobby.clone()).collect(),
            watchers: self.watchers.len() as u8,
            seed: self.seed,
            theatre: self.theatre,
            rules: self.rules,
        }
    }

    fn tell_all(&self, m: &Msg) {
        let seats = self.seats.iter().filter_map(|s| s.mailbox.as_ref());
        for tx in seats.chain(self.watchers.iter().map(|w| &w.mailbox)) {
            // A closed mailbox belongs to a socket that is about to report itself.
            let _ = tx.send(m.clone());
        }
    }

    fn show_lobby(&self) {
        self.tell_all(&Msg::Lobby(self.lobby()));
    }

    fn take_seat(&mut self, control: Control, name: String, faction: Faction, team: u8) -> u64 {
        let player = self.next_player;
        self.next_player += 1;
        let ready = control != Control::Human;
        let setup = SeatSetup { player, name, faction, team: team.min(MAX_TEAMS - 1), control };
        self.seats.push(Seat {
            lobby: LobbySeat { setup, ready },
            token: 0,
            mailbox: None,
            digest: None,
            dropped_at: None,
            stewarded: false,
        });
        player
    }

    fn start(&mut self) {
        let setup = self.lobby().setup();
        self.seq.control(PlayerCommand::Begin(setup.clone()));
        let players: Vec<u64> = self.present().map(|s| s.lobby.setup.player).collect();
        players.into_iter().for_each(|p| self.seq.join(p, 0));
        self.tell_all(&Msg::Welcome { setup: setup.clone() });
        self.setup = Some(setup);
    }

    /// Nothing is played until every machine has laid the same ground.
    fn compare_ground(&mut self) {
        if self.agreed || !self.started() {
            return;
        }
        let digests: Vec<Option<u64>> = self.present().map(|s| s.digest).collect();
        let known: Vec<u64> = digests.iter().flatten().copied().collect();
        if known.windows(2).any(|w| w[0] != w[1]) {
            self.tell_all(&Msg::Reject { reason: RejectReason::GroundDiffers });
            return;
        }
        self.agreed = !known.is_empty() && known.len() == digests.len();
        self.flush();
    }

    fn flush(&mut self) {
        if !self.agreed {
            return;
        }
        loop {
            let now = self.seq.next_tick();
            for s in &mut self.seats {
                if s.dropped_at.is_some_and(|t| now >= t + STEWARD_AFTER) && !s.stewarded {
                    s.stewarded = true;
                    self.seq.control(PlayerCommand::Steward { player: s.lobby.setup.player });
                }
            }
            let Some((tick, batch)) = self.seq.close() else { break };
            self.tell_all(&Msg::Batch { tick, batch });
        }
        if let Some(failure) = self.seq.failure() {
            self.tell_all(&Msg::SyncFailure { failure: failure.clone() });
        }
        self.spread_hashes();
    }

    /// Those who follow without a say in the hashes measure themselves by them.
    fn spread_hashes(&mut self) {
        let agreed = self.seq.agreed();
        for &(tick, hash) in &agreed[self.spread..] {
            let returning = self.seats.iter().filter(|s| !self.seq.is_live(s.lobby.setup.player));
            let boxes = returning.filter_map(|s| s.mailbox.as_ref()).chain(self.watchers.iter().map(|w| &w.mailbox));
            for tx in boxes {
                let _ = tx.send(Msg::Agreed { tick, hash });
            }
        }
        self.spread = agreed.len();
    }

    /// Bring somebody up to date, by a snapshot if the match is long.
    fn welcome_late(&mut self, mailbox: Sender<Msg>) {
        if !self.started() {
            return;
        }
        let next = self.seq.next_tick();
        let fresh = self.snapshot.as_ref().is_some_and(|(tick, _)| next < tick + SNAPSHOT_KEEPS);
        if next < SNAPSHOT_WORTH || fresh {
            self.catch_up(&mailbox);
        } else {
            self.newcomers.push(mailbox);
            self.ask_for_snapshot();
        }
    }

    fn ask_for_snapshot(&mut self) {
        if self.asked.is_some() || self.newcomers.is_empty() {
            return;
        }
        let player = |s: &&Seat| self.seq.is_live(s.lobby.setup.player);
        let Some(seat) = self.present().find(player) else {
            // Nobody plays. The commands alone still tell the whole match.
            std::mem::take(&mut self.newcomers).iter().for_each(|m| self.catch_up(m));
            return;
        };
        let _ = seat.mailbox.as_ref().expect("he is present").send(Msg::WantSnapshot);
        self.asked = Some(seat.lobby.setup.player);
    }

    /// The match so far, to one mailbox.
    fn catch_up(&self, mailbox: &Sender<Msg>) {
        let Some(setup) = &self.setup else { return };
        let _ = mailbox.send(Msg::Welcome { setup: setup.clone() });
        let (from, save) = self.snapshot.clone().map_or((0, None), |(tick, save)| (tick, Some(save)));
        let _ = mailbox.send(Msg::History {
            from,
            save,
            until: self.seq.next_tick(),
            batches: self.seq.log().iter().filter(|b| b.0 >= from).cloned().collect(),
            agreed: self.seq.agreed().iter().filter(|h| h.0 > from).copied().collect(),
        });
    }
}

/// All rooms of one relay.
#[derive(Default)]
pub struct Rooms {
    rooms: Mutex<HashMap<String, Arc<Mutex<Room>>>>,
    nonce: AtomicU64,
}

impl Rooms {
    /// Hard to guess, for codes and seat tokens. Never sim state, so the
    /// system's own randomness is fine here.
    fn secret(&self) -> u64 {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(self.nonce.fetch_add(1, Ordering::Relaxed));
        h.finish().max(1)
    }

    fn fresh_code(&self, taken: &HashMap<String, Arc<Mutex<Room>>>) -> String {
        loop {
            let mut x = self.secret();
            let mut code = String::with_capacity(ROOM_CODE_LEN);
            for _ in 0..ROOM_CODE_LEN {
                code.push(ROOM_CODE_ALPHABET[(x % ROOM_CODE_ALPHABET.len() as u64) as usize] as char);
                x /= ROOM_CODE_ALPHABET.len() as u64;
            }
            if !taken.contains_key(&code) {
                return code;
            }
        }
    }

    /// Answer a handshake. The handle speaks for the connection from then on.
    pub fn join(self: &Arc<Self>, hello: &Msg, mailbox: Sender<Msg>) -> Result<ClientHandle, RejectReason> {
        let Msg::Hello { name, intent } = hello else { return Err(RejectReason::BadHandshake) };
        let mut rooms = self.rooms.lock().unwrap();
        let find = |code: &str| {
            let code = normalize_room_code(code);
            rooms.get(&code).cloned().map(|r| (code, r)).ok_or(RejectReason::RoomNotFound)
        };
        let (code, room) = match intent {
            JoinIntent::Direct => {
                let room = rooms.entry(String::new()).or_insert_with(|| Arc::new(Mutex::new(Room::new(1))));
                (String::new(), room.clone())
            }
            JoinIntent::CreateRoom => {
                let code = self.fresh_code(&rooms);
                let room = Arc::new(Mutex::new(Room::new(1)));
                rooms.insert(code.clone(), room.clone());
                (code, room)
            }
            JoinIntent::JoinRoom { code } | JoinIntent::Rejoin { code, .. } | JoinIntent::Spectate { code } => {
                find(code)?
            }
        };

        let mut r = room.lock().unwrap();
        let handle = |who| ClientHandle { rooms: self.clone(), room: room.clone(), code: code.clone(), who };
        match intent {
            JoinIntent::Spectate { .. } => {
                if r.watchers.len() >= MAX_WATCHERS {
                    return Err(RejectReason::RoomFull);
                }
                let key = self.secret();
                let _ = mailbox.send(Msg::Seated { code: code.clone(), player: 0, token: 0 });
                r.watchers.push(Watcher { key, mailbox: mailbox.clone() });
                r.welcome_late(mailbox);
                if !r.started() {
                    r.show_lobby();
                }
                Ok(handle(Who::Watcher(key)))
            }
            JoinIntent::Rejoin { token, .. } => {
                let seat = r.seats.iter_mut().find(|s| s.token == *token && *token != 0 && s.mailbox.is_none());
                let seat = seat.ok_or(RejectReason::NotYourSeat)?;
                let player = seat.lobby.setup.player;
                seat.mailbox = Some(mailbox.clone());
                let _ = mailbox.send(Msg::Seated { code: code.clone(), player, token: *token });
                r.welcome_late(mailbox);
                Ok(handle(Who::Player(player)))
            }
            _ => {
                if r.started() {
                    return Err(RejectReason::MatchStarted);
                }
                if r.seats.len() >= MAX_PLAYERS {
                    return Err(RejectReason::RoomFull);
                }
                let team = r.lobby().free_team();
                let shown = match name.trim() {
                    "" => format!("Player {}", r.next_player),
                    n => n.chars().take(MAX_NAME).collect(),
                };
                let player = r.take_seat(Control::Human, shown, Faction::default(), team);
                if r.present().next().is_none() {
                    r.host = player;
                }
                let token = self.secret();
                let seat = r.seat(player).expect("just seated");
                (seat.token, seat.mailbox) = (token, Some(mailbox.clone()));
                let _ = mailbox.send(Msg::Seated { code: code.clone(), player, token });
                r.show_lobby();
                Ok(handle(Who::Player(player)))
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Who {
    Player(u64),
    Watcher(u64),
}

/// One connection's part in its room.
pub struct ClientHandle {
    rooms: Arc<Rooms>,
    room: Arc<Mutex<Room>>,
    code: String,
    who: Who,
}

impl ClientHandle {
    pub fn handle(&self, msg: Msg) {
        let Who::Player(me) = self.who else { return };
        let mut r = self.room.lock().unwrap();
        if r.started() {
            self.in_match(&mut r, me, msg);
        } else {
            self.in_lobby(&mut r, me, msg);
        }
    }

    fn in_lobby(&self, r: &mut Room, me: u64, msg: Msg) {
        let host = r.host == me;
        match msg {
            Msg::SetSeat { faction, team } => {
                if let Some(s) = r.seat(me) {
                    (s.lobby.setup.faction, s.lobby.setup.team) = (faction, team.min(MAX_TEAMS - 1));
                }
            }
            Msg::SetReady { ready } => {
                if let Some(s) = r.seat(me) {
                    s.lobby.ready = ready;
                }
            }
            Msg::AddBot { difficulty, persona, faction, team } if host && r.seats.len() < MAX_PLAYERS => {
                if r.next_player < FIRST_ID {
                    r.take_seat(Control::Bot { difficulty, persona }, format!("{persona:?}"), faction, team);
                }
            }
            Msg::RemoveBot { player } if host => {
                r.seats.retain(|s| !(s.lobby.is_bot() && s.lobby.setup.player == player));
            }
            Msg::SetMap { seed, theatre, rules } if host => {
                (r.seed, r.theatre, r.rules) = (seed, theatre, rules);
                // What they agreed to has changed.
                r.seats.iter_mut().filter(|s| !s.lobby.is_bot()).for_each(|s| s.lobby.ready = false);
            }
            Msg::Start if host && r.lobby().may_start() => return r.start(),
            Msg::Say { text } => return say(r, me, text),
            _ => return,
        }
        r.show_lobby();
    }

    fn in_match(&self, r: &mut Room, me: u64, msg: Msg) {
        match msg {
            Msg::MapReady { digest } => {
                if let Some(s) = r.seat(me) {
                    s.digest.get_or_insert(digest);
                }
                r.compare_ground();
            }
            Msg::Submit { tick, commands } => {
                r.seq.submit(me, tick, commands);
                r.flush();
            }
            Msg::StateReport { completed_tick, hash } => {
                if let Some(failure) = r.seq.report(me, completed_tick, hash) {
                    r.tell_all(&Msg::SyncFailure { failure });
                }
                r.spread_hashes();
            }
            Msg::Snapshot { tick, save } if r.asked == Some(me) && tick <= r.seq.next_tick() => {
                r.asked = None;
                r.snapshot = Some((tick, save));
                std::mem::take(&mut r.newcomers).iter().for_each(|m| r.catch_up(m));
            }
            Msg::Resume if !r.seq.is_live(me) => {
                // Late enough for the news to reach him and his answer to return.
                let tick = r.seq.next_tick() + crate::net::DELAY_MAX;
                r.seq.join(me, tick);
                let Some(s) = r.seat(me) else { return };
                s.dropped_at = None;
                if let Some(tx) = &s.mailbox {
                    let _ = tx.send(Msg::ActiveFrom { tick });
                }
                let minded = std::mem::take(&mut s.stewarded);
                if minded {
                    r.seq.control(PlayerCommand::Return { player: me });
                }
                r.tell_all(&Msg::PeerBack { player: me });
            }
            Msg::Pause { on } => r.seq.control(PlayerCommand::Pause(on)),
            Msg::Say { text } => say(r, me, text),
            _ => {}
        }
    }

    pub fn disconnect(&self) {
        let mut rooms = self.rooms.rooms.lock().unwrap();
        let mut r = self.room.lock().unwrap();
        match self.who {
            Who::Watcher(key) => r.watchers.retain(|w| w.key != key),
            Who::Player(me) if r.started() => {
                let now = r.seq.next_tick();
                r.seq.leave(me);
                if let Some(s) = r.seat(me) {
                    s.mailbox = None;
                    s.dropped_at = Some(now);
                }
                r.tell_all(&Msg::PeerLeft { player: me });
                r.compare_ground();
                r.flush();
                if r.asked == Some(me) {
                    r.asked = None;
                    r.ask_for_snapshot();
                }
            }
            Who::Player(me) => {
                r.seats.retain(|s| s.lobby.setup.player != me);
                if r.host == me {
                    let next = r.present().next().map_or(0, |s| s.lobby.setup.player);
                    r.host = next;
                }
                r.show_lobby();
            }
        }
        if r.present().next().is_none() {
            rooms.remove(&self.code);
        }
    }
}

fn say(r: &Room, from: u64, text: String) {
    let text: String = text.chars().filter(|c| !c.is_control()).take(MAX_CHAT).collect();
    if !text.trim().is_empty() {
        r.tell_all(&Msg::Said { from, text });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    fn enter(rooms: &Arc<Rooms>, name: &str, intent: JoinIntent) -> Result<(ClientHandle, Receiver<Msg>), RejectReason> {
        let (tx, rx) = channel();
        rooms.join(&Msg::Hello { name: name.into(), intent }, tx).map(|h| (h, rx))
    }

    fn state(rx: &Receiver<Msg>) -> LobbyState {
        let mut s = LobbyState { connected: true, ..Default::default() };
        rx.try_iter().for_each(|m| s.apply(m));
        s
    }

    #[test]
    fn rooms_are_found_by_code_and_do_not_mix() {
        let rooms = Arc::new(Rooms::default());
        let (_a, ra) = enter(&rooms, "Salama", JoinIntent::CreateRoom).unwrap();
        let (_b, rb) = enter(&rooms, "Salama", JoinIntent::CreateRoom).unwrap();
        let (a, b) = (state(&ra), state(&rb));
        assert_ne!(a.room_code, b.room_code);
        let code = a.room_code.unwrap().to_lowercase();
        let (_c, rc) = enter(&rooms, "", JoinIntent::JoinRoom { code }).unwrap();
        assert_eq!(state(&rc).lobby.unwrap().seats.len(), 2);
        assert_eq!(state(&rb).lobby, None, "news crossed between rooms");
        let none = enter(&rooms, "", JoinIntent::JoinRoom { code: "NOPE22".into() });
        assert_eq!(none.err(), Some(RejectReason::RoomNotFound));
    }

    #[test]
    fn bots_and_people_share_the_seats_and_only_the_host_decides() {
        let rooms = Arc::new(Rooms::default());
        let (host, rh) = enter(&rooms, "Salama", JoinIntent::Direct).unwrap();
        let (guest, rg) = enter(&rooms, "Guest", JoinIntent::Direct).unwrap();
        let bot = || Msg::AddBot {
            difficulty: Default::default(),
            persona: Default::default(),
            faction: Faction::Crusader,
            team: 3,
        };
        guest.handle(bot());
        assert_eq!(state(&rg).lobby.unwrap().seats.len(), 2);
        for _ in 0..10 {
            host.handle(bot());
        }
        let l = state(&rh).lobby.unwrap();
        assert_eq!(l.seats.len(), MAX_PLAYERS);
        let mut ids: Vec<u64> = l.seats.iter().map(|s| s.setup.player).collect();
        ids.dedup();
        assert_eq!(ids.len(), MAX_PLAYERS);
        assert_eq!(enter(&rooms, "", JoinIntent::Direct).err(), Some(RejectReason::RoomFull));
        host.handle(Msg::Start);
        assert!(state(&rh).setup.is_none(), "started with nobody ready");
        host.handle(Msg::SetReady { ready: true });
        guest.handle(Msg::SetReady { ready: true });
        guest.handle(Msg::Start);
        assert!(state(&rh).setup.is_none(), "a guest started the match");
        host.handle(Msg::Start);
        assert!(state(&rh).setup.unwrap().sound());
    }

    #[test]
    fn a_match_does_not_begin_on_different_ground() {
        let rooms = Arc::new(Rooms::default());
        let (a, ra) = enter(&rooms, "Salama", JoinIntent::Direct).unwrap();
        let (b, _rb) = enter(&rooms, "Guest", JoinIntent::Direct).unwrap();
        a.handle(Msg::SetReady { ready: true });
        b.handle(Msg::SetReady { ready: true });
        a.handle(Msg::Start);
        for h in [&a, &b] {
            h.handle(Msg::Submit { tick: 0, commands: vec![] });
        }
        assert!(!ra.try_iter().any(|m| matches!(m, Msg::Batch { .. })), "played before the ground was compared");
        a.handle(Msg::MapReady { digest: 1 });
        b.handle(Msg::MapReady { digest: 2 });
        let told: Vec<Msg> = ra.try_iter().collect();
        assert!(told.iter().any(|m| matches!(m, Msg::Reject { reason: RejectReason::GroundDiffers })));
        assert!(!told.iter().any(|m| matches!(m, Msg::Batch { .. })));
    }

    #[test]
    fn an_empty_room_closes_and_the_host_passes_on() {
        let rooms = Arc::new(Rooms::default());
        let (a, _ra) = enter(&rooms, "Salama", JoinIntent::Direct).unwrap();
        let (b, rb) = enter(&rooms, "Guest", JoinIntent::Direct).unwrap();
        a.disconnect();
        assert!(state(&rb).is_host());
        b.disconnect();
        assert!(rooms.rooms.lock().unwrap().is_empty());
    }
}
