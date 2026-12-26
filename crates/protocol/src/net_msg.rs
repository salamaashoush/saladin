//! Everything a relay and its clients say to each other. Each frame leads with
//! the protocol version, so a stranger is told apart before he is parsed.

use crate::net::{Batch, SyncFailure};
use crate::{Control, MatchSetup, PlayerCommand, SeatSetup};
use saladin_sim::{Difficulty, Faction, MAX_TEAMS, MapSpec, Persona, Rules, Theatre};
use serde::{Deserialize, Serialize};

/// Raise on every change to the wire or to the rules of the sim: peers that
/// agree on the bytes and not on what a tick does would drift apart unseen.
pub const PROTOCOL_VERSION: u16 = 57;

pub const ROOM_CODE_LEN: usize = 6;
/// No 0/O or 1/I/L, which people misread.
pub const ROOM_CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
pub const MAX_CHAT: usize = 200;

pub fn normalize_room_code(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum JoinIntent {
    /// The relay's own room: a game hosted on a local network.
    Direct,
    CreateRoom,
    JoinRoom { code: String },
    /// Back to a seat left mid-match, proved by the token given with it.
    Rejoin { code: String, token: u64 },
    Spectate { code: String },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    RoomNotFound,
    RoomFull,
    MatchStarted,
    BadHandshake,
    NotYourSeat,
    /// Some machine lays different ground from the same seed.
    GroundDiffers,
}

impl std::fmt::Display for RejectReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RejectReason::RoomNotFound => "Room not found. Check the code",
            RejectReason::RoomFull => "The room is full",
            RejectReason::MatchStarted => "The match has already started",
            RejectReason::BadHandshake => "The relay did not understand this game",
            RejectReason::NotYourSeat => "That seat is not yours to return to",
            RejectReason::GroundDiffers => "The players' games make different maps. Check that all run the same version",
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LobbySeat {
    pub setup: SeatSetup,
    pub ready: bool,
}

impl LobbySeat {
    pub fn is_bot(&self) -> bool {
        self.setup.control != Control::Human
    }
}

/// The room before the match, as everybody in it sees it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Lobby {
    pub host: u64,
    pub seats: Vec<LobbySeat>,
    pub watchers: u8,
    pub seed: u64,
    pub theatre: Theatre,
    pub rules: Rules,
}

impl Lobby {
    /// Everyone is ready and there are two sides to the quarrel.
    pub fn may_start(&self) -> bool {
        let sides = self.seats.iter().any(|s| s.setup.team != self.seats[0].setup.team);
        sides && self.seats.iter().all(|s| s.ready || s.is_bot())
    }

    pub fn setup(&self) -> MatchSetup {
        MatchSetup {
            map: MapSpec { seed: self.seed, theatre: self.theatre, players: self.seats.len() as u8 },
            rules: self.rules,
            seats: self.seats.iter().map(|s| s.setup.clone()).collect(),
        }
    }

    /// The lowest team nobody is on, so newcomers start as rivals.
    pub fn free_team(&self) -> u8 {
        (0..MAX_TEAMS).find(|t| self.seats.iter().all(|s| s.setup.team != *t)).unwrap_or(0)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Msg {
    // To the relay
    /// The first frame of every connection.
    Hello { name: String, intent: JoinIntent },
    SetSeat { faction: Faction, team: u8 },
    SetReady { ready: bool },
    // The host only
    AddBot { difficulty: Difficulty, persona: Persona, faction: Faction, team: u8 },
    RemoveBot { player: u64 },
    SetMap { seed: u64, theatre: Theatre, rules: Rules },
    Start,
    /// My ground is laid and this is its digest.
    MapReady { digest: u64 },
    Submit { tick: u64, commands: Vec<PlayerCommand> },
    StateReport { completed_tick: u64, hash: u64 },
    /// I have caught up; wait for my input again.
    Resume,
    /// The match just before `tick`, as `WantSnapshot` asked.
    Snapshot { tick: u64, save: Vec<u8> },
    Pause { on: bool },
    Say { text: String },

    // To a client
    Reject { reason: RejectReason },
    /// Which seat is yours, and the token to come back to it with. A watcher
    /// is player zero.
    Seated { code: String, player: u64, token: u64 },
    Lobby(Lobby),
    /// The match is fixed. Lay the ground, report its digest, and play when
    /// batches come.
    Welcome { setup: MatchSetup },
    /// The match so far, for somebody who missed it: a save taken before tick
    /// `from`, or none when that is the first; every batch before `until` that
    /// was not empty; and the hashes to measure himself against.
    History { from: u64, save: Option<Vec<u8>>, until: u64, batches: Vec<(u64, Batch)>, agreed: Vec<(u64, u64)> },
    /// The hash the players had, for those who only follow.
    Agreed { tick: u64, hash: u64 },
    /// Somebody missed the match; send it as it stands.
    WantSnapshot,
    Batch { tick: u64, batch: Batch },
    /// Submit from this tick on.
    ActiveFrom { tick: u64 },
    PeerLeft { player: u64 },
    PeerBack { player: u64 },
    Said { from: u64, text: String },
    SyncFailure { failure: SyncFailure },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    Version { theirs: u16 },
    Malformed,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::Version { theirs } => {
                write!(f, "Version mismatch: this game speaks {PROTOCOL_VERSION}, the other side {theirs}")
            }
            FrameError::Malformed => write!(f, "An unreadable message arrived"),
        }
    }
}

impl std::error::Error for FrameError {}

pub fn encode(msg: &Msg) -> Vec<u8> {
    let mut frame = PROTOCOL_VERSION.to_le_bytes().to_vec();
    frame.extend(bitcode::serialize(msg).expect("a message serializes"));
    frame
}

pub fn decode(frame: &[u8]) -> Result<Msg, FrameError> {
    let (version, payload) = frame.split_first_chunk().ok_or(FrameError::Malformed)?;
    let theirs = u16::from_le_bytes(*version);
    if theirs != PROTOCOL_VERSION {
        return Err(FrameError::Version { theirs });
    }
    bitcode::deserialize(payload).map_err(|_| FrameError::Malformed)
}

/// The connection as the interface shows it.
#[derive(Clone, Debug, Default)]
pub struct LobbyState {
    pub connected: bool,
    pub you: u64,
    pub token: u64,
    pub room_code: Option<String>,
    pub lobby: Option<Lobby>,
    /// Set once the match is fixed.
    pub setup: Option<MatchSetup>,
    pub error: Option<String>,
}

impl LobbyState {
    pub fn is_host(&self) -> bool {
        self.you != 0 && self.lobby.as_ref().is_some_and(|l| l.host == self.you)
    }

    pub fn me(&self) -> Option<&LobbySeat> {
        self.lobby.as_ref()?.seats.iter().find(|s| s.setup.player == self.you)
    }

    pub fn apply(&mut self, m: Msg) {
        match m {
            Msg::Seated { code, player, token } => {
                (self.room_code, self.you, self.token) = (Some(code), player, token);
            }
            Msg::Lobby(lobby) => self.lobby = Some(lobby),
            Msg::Welcome { setup } => self.setup = Some(setup),
            Msg::Reject { reason } => {
                self.connected = false;
                self.error = Some(reason.to_string());
            }
            _ => {}
        }
    }
}
