//! Lockstep over TCP. The transport needs every frame, in order, which is what
//! TCP is. The relay runs inside a hosting client or alone on a server.

use crate::PlayerCommand;
use crate::net::{Batch, NetEvent, NetFailure, SyncFailure, Transport};
use crate::net_msg::{JoinIntent, LobbyState, Msg, PROTOCOL_VERSION, RejectReason, decode, encode};
use crate::relay_core::Rooms;
use std::collections::HashMap;
use std::io::{Error, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const MAX_FRAME: usize = 16 * 1024 * 1024;

fn write_msg(s: &mut TcpStream, m: &Msg) -> std::io::Result<()> {
    let bytes = encode(m);
    s.write_all(&(bytes.len() as u32).to_le_bytes())?;
    s.write_all(&bytes)
}

fn read_msg(s: &mut TcpStream) -> std::io::Result<Msg> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_FRAME {
        return Err(Error::other("oversized frame"));
    }
    let mut buf = vec![0u8; n];
    s.read_exact(&mut buf)?;
    decode(&buf).map_err(Error::other)
}

#[derive(Default)]
struct ClientState {
    lobby: LobbyState,
    batches: HashMap<u64, Batch>,
    /// Ticks below this are complete; one missing above was empty.
    head: u64,
    /// Batches before this came as history, where empty ones are left out.
    history: u64,
    active_from: Option<u64>,
    /// Where to begin, for those who do not begin at the start.
    opening: Option<(u64, Option<Vec<u8>>)>,
    agreed: HashMap<u64, u64>,
    /// Hashes of this machine nobody has confirmed yet.
    claimed: HashMap<u64, u64>,
    proved: bool,
    wanted: bool,
    events: Vec<NetEvent>,
    failure: Option<NetFailure>,
}

impl ClientState {
    fn fail(&mut self, failure: NetFailure) {
        if self.failure.is_none() {
            self.events.push(NetEvent::Fatal(failure.clone()));
            self.failure = Some(failure);
        }
    }

    /// Hold what this machine made of the match against what the players did.
    /// Somebody who came by a save must agree once before he may join in, or
    /// he would stop the match for everyone.
    fn compare(&mut self) {
        let Self { claimed, agreed, .. } = self;
        let both: Vec<(u64, u64, u64)> =
            claimed.iter().filter_map(|(tick, mine)| Some((*tick, *mine, *agreed.get(tick)?))).collect();
        for (tick, mine, theirs) in both {
            self.claimed.remove(&tick);
            self.agreed.remove(&tick);
            if mine == theirs {
                self.proved = true;
            } else {
                let reports = vec![(crate::commands::RELAY, theirs), (self.lobby.you, mine)];
                self.fail(NetFailure::Sync(SyncFailure::Mismatch { completed_tick: tick, reports }));
            }
        }
    }

    fn hear(&mut self, m: Msg) {
        match m {
            Msg::Batch { tick, batch } => {
                self.batches.insert(tick, batch);
                self.head = self.head.max(tick + 1);
            }
            Msg::History { from, save, until, batches, agreed } => {
                self.batches.extend(batches);
                self.agreed.extend(agreed);
                (self.head, self.history) = (until, until);
                self.proved = save.is_none();
                self.opening = Some((from, save));
            }
            Msg::Agreed { tick, hash } => {
                self.agreed.insert(tick, hash);
                self.compare();
            }
            Msg::WantSnapshot => self.wanted = true,
            Msg::ActiveFrom { tick } => self.active_from = Some(tick),
            Msg::PeerLeft { player } => self.events.push(NetEvent::PeerLeft(player)),
            Msg::PeerBack { player } => self.events.push(NetEvent::PeerBack(player)),
            Msg::Said { from, text } => self.events.push(NetEvent::Chat { from, text }),
            Msg::SyncFailure { failure } => self.fail(NetFailure::Sync(failure)),
            m => self.lobby.apply(m),
        }
    }
}

/// A client's end. A thread of its own keeps the state fresh.
pub struct TcpTransport {
    stream: TcpStream,
    state: Arc<Mutex<ClientState>>,
    /// Came for a seat of its own, rather than to return or to watch.
    fresh: bool,
    watching: bool,
}

impl TcpTransport {
    pub fn connect(addr: &str, name: &str, intent: JoinIntent) -> std::io::Result<TcpTransport> {
        let to = addr
            .to_socket_addrs()
            .map_err(|e| Error::other(format!("bad address '{addr}': {e}")))?
            .next()
            .ok_or_else(|| Error::other(format!("'{addr}' leads nowhere")))?;
        let mut stream = TcpStream::connect_timeout(&to, Duration::from_secs(5))?;
        stream.set_nodelay(true)?;
        let watching = matches!(intent, JoinIntent::Spectate { .. });
        let fresh = !watching && !matches!(intent, JoinIntent::Rejoin { .. });
        write_msg(&mut stream, &Msg::Hello { name: name.to_string(), intent })?;
        let state: Arc<Mutex<ClientState>> = Arc::default();
        state.lock().unwrap().lobby.connected = true;
        let mut reader = stream.try_clone()?;
        let shared = state.clone();
        std::thread::spawn(move || {
            loop {
                match read_msg(&mut reader) {
                    Ok(m) => shared.lock().unwrap().hear(m),
                    Err(e) => {
                        let mut s = shared.lock().unwrap();
                        s.lobby.connected = false;
                        s.lobby.error.get_or_insert(e.to_string());
                        s.fail(NetFailure::Disconnected(e.to_string()));
                        return;
                    }
                }
            }
        });
        Ok(TcpTransport { stream, state, fresh, watching })
    }

    /// Came back, or came to watch, and has to live through what he missed.
    pub fn returning(&self) -> bool {
        !self.fresh
    }

    /// The tick to begin at and the save to begin from, once the relay has
    /// sent them. Given once.
    pub fn opening(&mut self) -> Option<(u64, Option<Vec<u8>>)> {
        if self.fresh { Some((0, None)) } else { self.state.lock().unwrap().opening.take() }
    }

    pub fn lobby(&self) -> LobbyState {
        self.state.lock().unwrap().lobby.clone()
    }

    /// Anything a client may say outside the tick stream: seats, bots, map,
    /// start, `MapReady`, pause, chat.
    pub fn tell(&mut self, m: &Msg) {
        if let Err(e) = write_msg(&mut self.stream, m) {
            self.state.lock().unwrap().fail(NetFailure::Disconnected(e.to_string()));
        }
    }
}

impl Drop for TcpTransport {
    /// The reader thread holds the same socket, so closing this end alone would
    /// leave the seat taken.
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

impl Transport for TcpTransport {
    fn submit(&mut self, tick: u64, _player: u64, commands: Vec<PlayerCommand>) {
        if self.failure().is_none() {
            self.tell(&Msg::Submit { tick, commands });
        }
    }

    fn batch(&mut self, tick: u64) -> Option<Batch> {
        let mut s = self.state.lock().unwrap();
        if s.failure.is_some() {
            return None;
        }
        let batch = s.batches.remove(&tick);
        if tick < s.history { Some(batch.unwrap_or_default()) } else { batch }
    }

    fn head(&self) -> u64 {
        self.state.lock().unwrap().head
    }

    fn active_from(&self) -> Option<u64> {
        if self.fresh { Some(0) } else { self.state.lock().unwrap().active_from }
    }

    fn resume(&mut self) -> bool {
        let ready = !self.watching && self.state.lock().unwrap().proved;
        if ready {
            self.tell(&Msg::Resume);
        }
        ready
    }

    fn wants_snapshot(&mut self) -> bool {
        std::mem::take(&mut self.state.lock().unwrap().wanted)
    }

    fn give_snapshot(&mut self, tick: u64, save: Vec<u8>) {
        self.tell(&Msg::Snapshot { tick, save });
    }

    fn report_state(&mut self, completed_tick: u64, hash: u64) {
        if self.failure().is_some() {
            return;
        }
        if self.active_from().is_some_and(|from| completed_tick > from) || self.fresh {
            self.tell(&Msg::StateReport { completed_tick, hash });
        } else {
            let mut s = self.state.lock().unwrap();
            s.claimed.insert(completed_tick, hash);
            s.compare();
        }
    }

    fn failure(&mut self) -> Option<NetFailure> {
        self.state.lock().unwrap().failure.clone()
    }

    fn take_events(&mut self) -> Vec<NetEvent> {
        std::mem::take(&mut self.state.lock().unwrap().events)
    }
}

fn serve(listener: TcpListener) {
    let rooms: Arc<Rooms> = Arc::default();
    for stream in listener.incoming().flatten() {
        let rooms = rooms.clone();
        std::thread::spawn(move || attend(stream, &rooms));
    }
}

/// One connection from handshake to goodbye. An error at any point is a
/// disconnect, which the caller of a dead socket cannot be told about.
fn attend(mut reader: TcpStream, rooms: &Arc<Rooms>) {
    if reader.set_nodelay(true).is_err() || reader.set_read_timeout(Some(Duration::from_secs(10))).is_err() {
        return;
    }
    let refuse = |mut s: TcpStream, reason| {
        let _ = write_msg(&mut s, &Msg::Reject { reason });
    };
    // Even a stranger gets an answer: it leads with this build's version, which
    // is how he learns why.
    let Ok(hello) = read_msg(&mut reader) else { return refuse(reader, RejectReason::BadHandshake) };
    if reader.set_read_timeout(None).is_err() {
        return;
    }
    let Ok(mut writer) = reader.try_clone() else { return };
    let (tx, rx) = mpsc::channel::<Msg>();
    let handle = match rooms.join(&hello, tx) {
        Ok(handle) => handle,
        Err(reason) => return refuse(reader, reason),
    };
    std::thread::spawn(move || {
        while let Ok(m) = rx.recv() {
            if write_msg(&mut writer, &m).is_err() {
                return;
            }
        }
    });
    while let Ok(m) = read_msg(&mut reader) {
        handle.handle(m);
    }
    handle.disconnect();
}

/// Serve rooms until the process ends.
pub fn run_relay(addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    println!("relay on {} speaking protocol {PROTOCOL_VERSION}", listener.local_addr()?);
    serve(listener);
    Ok(())
}

/// Serve in the background and say which address was bound, so port zero works.
pub fn spawn_host_relay(addr: &str) -> std::io::Result<std::net::SocketAddr> {
    let listener = TcpListener::bind(addr)?;
    let bound = listener.local_addr()?;
    std::thread::spawn(move || serve(listener));
    Ok(bound)
}
