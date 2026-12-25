//! The match behind the words: one world, one line to the relay, and a clock.

use crate::orders::Order;
use crate::{brief, orders};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use saladin_bridge::{BridgePlugin, LocalPlayer, Room, Screen, Sighted};
use saladin_interface::facts::FactsPlugin;
use saladin_interface::facts::tell::{Tidings, Weight};
use saladin_interface::facts::war::WarFacts;
use saladin_interface::state::Happened;
use saladin_protocol::net_msg::Msg;
use saladin_protocol::{
    Chronicle, JoinIntent, LockstepDriver, Map, Match, MatchSetup, NetEvent, Phase, PlayerCommand, Refusals, Replay, SimPlugin,
    TICKS_PER_SECOND, TcpTransport, Tick, Transport, spawn_host_relay, step, systems,
};
use saladin_sim::{Difficulty, Faction, GameMap, Persona, Rules, Theatre};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const TICK: Duration = Duration::from_millis(1000 / TICKS_PER_SECOND);
/// Ticks between an order and its effect.
const DELAY: u64 = 4;
/// Longest a call is kept waiting on the wall clock. Many callers give up on a
/// tool after a minute.
const PATIENCE: Duration = Duration::from_secs(45);
/// Seconds of the match before news may cut a wait short.
const UNDISTURBED: u64 = 8;
/// Time the world may take from the callers before it looks up.
const STINT: Duration = Duration::from_millis(40);

/// How the match clock goes for this seat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// Time runs on while the player thinks. For matches with people in them.
    Live,
    /// The match stands still until the player lets time pass, and then runs
    /// this many times faster than life. Everybody else waits with it.
    Patient(f32),
}

#[derive(Clone, Debug)]
pub struct Bot {
    pub difficulty: Difficulty,
    pub persona: Persona,
    pub faction: Faction,
}

#[derive(Clone, Debug)]
pub struct Hosting {
    pub seed: u64,
    pub theatre: Theatre,
    pub bots: Vec<Bot>,
    /// Seats to wait for, this one and the bots included.
    pub seats: usize,
}

#[derive(Clone, Debug)]
pub struct Table {
    /// Where the relay is; none to run one here, for a match alone with bots.
    pub address: Option<String>,
    pub room: Option<String>,
    pub name: String,
    pub faction: Faction,
    pub team: Option<u8>,
    pub pace: Pace,
    /// Set by whoever lays the map and starts the match.
    pub hosting: Option<Hosting>,
    pub replay: Option<PathBuf>,
    /// The tick after which this seat plays no more.
    pub until: Option<u64>,
}

type Look = Box<dyn FnOnce(&mut World) -> Result<String, String> + Send>;

pub enum Ask {
    Sit(Box<Table>),
    /// Give these orders, let so many seconds pass, and tell what happened.
    Turn { orders: Vec<Order>, seconds: u64 },
    /// Answer from the world as it stands.
    Read(Look),
    /// Leave the match, if there is one, with its record kept.
    Leave,
}

type Answer = Result<String, String>;
type Letter = (Ask, oneshot::Sender<Answer>);

/// The callers' end. The match lives in a thread of its own.
#[derive(Clone)]
pub struct Desk(Sender<Letter>);

impl Desk {
    pub fn open() -> Desk {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("match".into()).spawn(move || Keeper::new(rx).run()).expect("a thread for the match");
        Desk(tx)
    }

    pub async fn ask(&self, ask: Ask) -> Answer {
        let (tx, rx) = oneshot::channel();
        self.0.send((ask, tx)).map_err(|_| "The match has crashed. Start the server again.".to_string())?;
        rx.await.map_err(|_| "The match has crashed. Start the server again.".to_string())?
    }
}

/// An order on its way, by its place among those sent with one tick.
struct Sent {
    tick: u64,
    nth: u16,
    of: usize,
    what: String,
}

/// Somebody is waiting for time to pass.
struct Waiting {
    began: u64,
    until: u64,
    since: Instant,
    given: Vec<orders::Outcome>,
    reply: oneshot::Sender<Answer>,
}

enum Stage {
    Away,
    Lobby { table: Table, started: bool },
    Playing,
}

struct Keeper {
    letters: Receiver<Letter>,
    app: App,
    stage: Stage,
    line: Option<TcpTransport>,
    driver: Option<LockstepDriver>,
    pace: Pace,
    replay: Option<PathBuf>,
    until: u64,
    saved: bool,
    due: Instant,
    sent: Vec<Sent>,
    waiting: Option<Waiting>,
    /// Tidings and chat already told.
    told: u64,
    heard: usize,
}

impl Keeper {
    fn new(letters: Receiver<Letter>) -> Keeper {
        Keeper {
            letters,
            app: App::new(),
            stage: Stage::Away,
            line: None,
            driver: None,
            pace: Pace::Live,
            replay: None,
            until: u64::MAX,
            saved: false,
            due: Instant::now(),
            sent: Vec::new(),
            waiting: None,
            told: 0,
            heard: 0,
        }
    }

    fn run(mut self) {
        loop {
            let nap = match self.stage {
                Stage::Away => Duration::from_secs(3600),
                _ => Duration::from_millis(2),
            };
            match self.letters.recv_timeout(nap) {
                Ok((ask, reply)) => self.hear(ask, reply),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return self.keep_record(),
            }
            self.wait_for_start();
            self.play();
            self.settle();
        }
    }

    fn hear(&mut self, ask: Ask, reply: oneshot::Sender<Answer>) {
        match ask {
            Ask::Sit(table) => {
                let _ = reply.send(self.sit(*table));
            }
            Ask::Read(read) => {
                let answer = match self.stage {
                    Stage::Playing => read(self.app.world_mut()),
                    _ => Err(self.not_yet()),
                };
                let _ = reply.send(answer);
            }
            Ask::Leave => {
                self.keep_record();
                (self.line, self.driver, self.stage) = (None, None, Stage::Away);
                self.end_wait(Err("You have left the match.".into()));
                let _ = reply.send(Ok("You have left.".into()));
            }
            Ask::Turn { orders, seconds } => {
                if self.waiting.is_some() {
                    let _ = reply.send(Err("Another turn is still running. Wait for its answer.".into()));
                    return;
                }
                if matches!(self.stage, Stage::Away) || matches!(self.stage, Stage::Lobby { .. }) && !orders.is_empty() {
                    let _ = reply.send(Err(self.not_yet()));
                    return;
                }
                let now = self.now();
                if now >= self.until {
                    let _ = reply.send(Err("TIME IS UP. The match has run as long as was agreed. Stop here.".into()));
                    return;
                }
                let given = self.give(orders);
                let until = (now + seconds.max(1) * TICKS_PER_SECOND).min(self.until);
                self.waiting = Some(Waiting { began: now, until, since: Instant::now(), given, reply });
            }
        }
    }

    fn now(&self) -> u64 {
        self.app.world().get_resource::<Tick>().map_or(0, |t| t.0)
    }

    fn not_yet(&self) -> String {
        match &self.stage {
            Stage::Away => "You are not in a match. Call `join_match` or `host_match` first.".into(),
            Stage::Lobby { .. } => format!("The match has not started. {}", self.lobby()),
            Stage::Playing => "The match is running.".into(),
        }
    }

    fn lobby(&self) -> String {
        let Some(line) = &self.line else { return String::new() };
        let state = line.lobby();
        if let Some(why) = &state.error {
            return format!("The line to the match is broken: {why}");
        }
        let Some(lobby) = &state.lobby else { return "Waiting for the relay.".into() };
        let seat = |s: &saladin_protocol::LobbySeat| {
            let kind = if s.is_bot() { "bot" } else if s.ready { "ready" } else { "not ready" };
            format!("{} ({:?}, team {}, {kind})", s.setup.name, s.setup.faction, s.setup.team + 1)
        };
        let seats: Vec<String> = lobby.seats.iter().map(seat).collect();
        let code = if state.room_code.as_deref().unwrap_or("").is_empty() { String::new() } else { format!(" Room code {}.", state.room_code.as_deref().unwrap_or("")) };
        format!("Seats: {}.{code} The host starts the match when all are ready. Call `turn` to wait for it.", seats.join("; "))
    }

    fn sit(&mut self, table: Table) -> Answer {
        self.keep_record();
        let own = table.address.is_none();
        let address = match &table.address {
            Some(a) if a.contains(':') => a.clone(),
            Some(a) => format!("{a}:5000"),
            None => spawn_host_relay("127.0.0.1:0").map_err(|e| format!("No relay could be started: {e}"))?.to_string(),
        };
        let intent = match (&table.room, &table.hosting) {
            (Some(code), _) if !code.trim().is_empty() => JoinIntent::JoinRoom { code: code.clone() },
            _ => JoinIntent::Direct,
        };
        let line = TcpTransport::connect(&address, &table.name, intent).map_err(|e| format!("Nobody answers at {address}: {e}"))?;
        let started = Instant::now();
        while line.lobby().lobby.is_none() {
            if let Some(why) = line.lobby().error {
                return Err(format!("The match refused you: {why}"));
            }
            if started.elapsed() > Duration::from_secs(5) {
                return Err("The relay does not speak.".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut line = line;
        let team = table.team.unwrap_or_else(|| line.lobby().me().map_or(0, |s| s.setup.team));
        line.tell(&Msg::SetSeat { faction: table.faction, team });
        if let Some(h) = &table.hosting {
            line.tell(&Msg::SetMap { seed: h.seed, theatre: h.theatre, rules: Rules::ALL });
            for (n, bot) in h.bots.iter().enumerate() {
                let team = (team + 1 + n as u8) % saladin_sim::MAX_PLAYERS as u8;
                line.tell(&Msg::AddBot { difficulty: bot.difficulty, persona: bot.persona, faction: bot.faction, team });
            }
        }
        line.tell(&Msg::SetReady { ready: true });
        self.app = App::new();
        self.driver = None;
        self.sent.clear();
        (self.told, self.heard, self.saved) = (0, 0, false);
        self.pace = table.pace;
        self.replay = table.replay.clone();
        self.until = table.until.unwrap_or(u64::MAX);
        self.line = Some(line);
        self.stage = Stage::Lobby { table, started: false };
        std::thread::sleep(Duration::from_millis(100));
        Ok(if own { "You host a match on this machine. It starts at once; call `turn` or `look`.".into() } else { self.lobby() })
    }

    fn wait_for_start(&mut self) {
        let Stage::Lobby { table, started } = &mut self.stage else { return };
        let line = self.line.as_mut().expect("a lobby has a line");
        let state = line.lobby();
        if let Some(why) = state.error.clone().or_else(|| line.failure().map(|f| f.player_message().to_string())) {
            self.line = None;
            self.stage = Stage::Away;
            self.end_wait(Err(format!("The room is gone: {why}")));
            return;
        }
        if let (Some(h), Some(lobby)) = (&table.hosting, &state.lobby)
            && !*started
            && state.is_host()
            && lobby.seats.len() >= h.seats
            && lobby.may_start()
        {
            *started = true;
            line.tell(&Msg::Start);
        }
        if let Some(setup) = state.setup.clone() {
            self.begin(&setup, state.you);
            return;
        }
        if self.waiting.as_ref().is_some_and(|w| w.since.elapsed() > PATIENCE) {
            let lobby = self.lobby();
            self.end_wait(Ok(lobby));
        }
    }

    fn begin(&mut self, setup: &MatchSetup, you: u64) {
        let map = Arc::new(GameMap::generate(setup.map));
        self.line.as_mut().expect("in the room").tell(&Msg::MapReady { digest: map.digest() });
        let team = setup.seats.iter().find(|s| s.player == you).map_or(0, |s| s.team);
        self.app = world_for(Map(map), LocalPlayer { id: you, team });
        let mut driver = LockstepDriver::new(you, DELAY);
        driver.record(Replay::new(setup.map));
        self.driver = Some(driver);
        self.due = Instant::now();
        self.stage = Stage::Playing;
        if let Some(w) = &mut self.waiting {
            // Time spent in the lobby is no time of the match.
            (w.until, w.began, w.since) = (w.until.min(w.began + TICKS_PER_SECOND * 2), 0, Instant::now());
        }
    }

    fn give(&mut self, orders: Vec<Order>) -> Vec<orders::Outcome> {
        let mut out = Vec::new();
        let Some(driver) = &mut self.driver else { return out };
        let world = self.app.world_mut();
        world.resource_mut::<orders::Mason>().new_turn();
        for order in orders {
            let of = out.len();
            let what = order.what();
            let mut outcome = orders::Outcome { what: what.clone(), done: 0, sent: 0, refused: Vec::new() };
            if let Order::Say { text } = &order {
                self.line.as_mut().expect("in a match").tell(&Msg::Say { text: text.clone() });
                out.push(orders::Outcome { sent: 1, done: 1, ..outcome });
                continue;
            }
            match orders::commands(world, &order) {
                Ok(commands) => {
                    let tick = driver.submission_tick();
                    for command in commands {
                        let nth = self.sent.iter().filter(|s| s.tick == tick).count() as u16;
                        self.sent.push(Sent { tick, nth, of, what: what.clone() });
                        driver.push(command);
                        outcome.sent += 1;
                    }
                }
                Err(why) => outcome.refused.push(why),
            }
            out.push(outcome);
        }
        out
    }

    fn play(&mut self) {
        if !matches!(self.stage, Stage::Playing) {
            return;
        }
        let started = Instant::now();
        while started.elapsed() < STINT {
            let line = self.line.as_mut().expect("in a match");
            let driver = self.driver.as_mut().expect("in a match");
            let world = self.app.world_mut();
            let (over, now) = (world.resource::<Match>().phase == Phase::Over, world.resource::<Tick>().0);
            let owed = match self.pace {
                Pace::Live => driver.behind(line) > DELAY || Instant::now() >= self.due,
                Pace::Patient(_) => {
                    // The first tick seats everybody.
                    let going = now == 0 || self.waiting.as_ref().is_some_and(|w| now < w.until);
                    going && Instant::now() >= self.due
                }
            };
            if !owed || over {
                break;
            }
            let played = driver.tick;
            if !driver.advance(world, line) {
                self.due = Instant::now();
                break;
            }
            let step = match self.pace {
                Pace::Live => TICK,
                Pace::Patient(speed) => TICK.div_f32(speed.max(0.1)),
            };
            self.due = (self.due + step).max(Instant::now().checked_sub(TICK * 5).unwrap_or(self.due));
            self.after(played);
        }
        let line = self.line.as_mut().expect("in a match");
        let said: Vec<(u64, String)> = line
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                NetEvent::Chat { from, text } => Some((from, text)),
                _ => None,
            })
            .collect();
        self.app.world_mut().resource_mut::<Room>().chat.extend(said);
    }

    /// Pass on what the tick brought before the next one clears it.
    fn after(&mut self, played: u64) {
        let world = self.app.world_mut();
        let me = *world.resource::<LocalPlayer>();
        let tick = world.resource::<Tick>().0;
        let refused: Vec<(u16, String)> = world
            .resource::<Refusals>()
            .0
            .iter()
            .filter(|r| r.player == me.id)
            .filter_map(|r| Some((r.nth?, r.why.to_string())))
            .collect();
        for sent in self.sent.extract_if(.., |s| s.tick <= played) {
            let why = refused.iter().find(|r| r.0 == sent.nth).map(|r| r.1.clone());
            let Some(outcome) = self.waiting.as_mut().and_then(|w| w.given.get_mut(sent.of)).filter(|o| o.what == sent.what) else { continue };
            match why {
                Some(why) => outcome.refused.push(why),
                None => outcome.done += 1,
            }
        }
        let events: Vec<_> = world.resource::<Chronicle>().0.clone();
        for event in events {
            world.write_message(Happened { tick, event });
        }
        if tick.is_multiple_of(10) {
            let known = systems::known(world, me.team);
            world.resource_mut::<Sighted>().set_if_neq(Sighted(known));
        }
        self.app.update();
    }

    fn settle(&mut self) {
        let playing = matches!(self.stage, Stage::Playing);
        if !playing {
            return;
        }
        let failure = self.driver.as_ref().and_then(|d| d.failure()).map(|f| f.player_message().to_string());
        let world = self.app.world();
        let over = world.resource::<Match>().phase == Phase::Over;
        if over {
            self.keep_record();
        }
        let Some(w) = &self.waiting else { return };
        let world = self.app.world();
        let now = world.resource::<Tick>().0;
        let news = now >= w.began + UNDISTURBED * TICKS_PER_SECOND && self.disturbed();
        if let Some(why) = failure {
            self.end_wait(Err(format!("The match was lost: {why}")));
        } else if over || now >= w.until || news || w.since.elapsed() > PATIENCE {
            let late = !over && !news && now < w.until;
            let given = std::mem::take(&mut self.waiting.as_mut().expect("looked at above").given);
            let mut text = orders::told(&given);
            if late {
                text += "Time is up before the seconds you asked for had passed: another player is still thinking. Call `turn` again.\n";
            }
            text += &brief::news(self.app.world(), &mut self.told, &mut self.heard);
            text += &brief::state(self.app.world_mut());
            if now >= self.until {
                text += "\nTIME IS UP. The match has run as long as was agreed. Stop here.\n";
            }
            // Whoever calls may stop this program without a word.
            self.keep_record();
            self.end_wait(Ok(text));
        }
    }

    /// Whether something was told that cannot wait.
    fn disturbed(&self) -> bool {
        let world = self.app.world();
        let me = world.resource::<LocalPlayer>().id;
        let grave = world.resource::<Tidings>().all.iter().any(|t| t.id >= self.told && t.weight == Weight::Grave);
        let spoken = world.resource::<Room>().chat.iter().skip(self.heard).any(|c| c.0 != me);
        let war = world.resource::<WarFacts>();
        let asked = war.offer.is_some_and(|o| o.1 <= 40 && o.1 > 38) || war.sieges.iter().any(|s| s.mine && (28..=30).contains(&s.answer_in));
        grave || spoken || asked
    }

    fn end_wait(&mut self, answer: Answer) {
        if let Some(w) = self.waiting.take() {
            let _ = w.reply.send(answer);
        }
    }

    fn keep_record(&mut self) {
        let Some(path) = self.replay.as_ref().filter(|_| !self.saved) else { return };
        let Some(replay) = self.driver.as_ref().and_then(|d| d.recording()) else { return };
        self.saved = self.app.world().resource::<Match>().phase == Phase::Over;
        if let Err(e) = std::fs::write(path, replay.encode()) {
            eprintln!("the replay was not kept: {e}");
        }
        let world = self.app.world();
        let banners: Vec<_> = world
            .resource::<WarFacts>()
            .banners
            .iter()
            .map(|b| serde_json::json!({"name": b.name, "team": b.team, "cause": b.cause, "places": b.sites, "fallen": b.fallen}))
            .collect();
        let game = world.resource::<Match>();
        let result = serde_json::json!({
            "seconds": world.resource::<Tick>().0 / TICKS_PER_SECOND,
            "team": world.resource::<LocalPlayer>().team,
            "over": game.phase == Phase::Over,
            "winner": game.winner,
            "banners": banners,
        });
        if let Err(e) = std::fs::write(path.with_extension("json"), result.to_string()) {
            eprintln!("the result was not kept: {e}");
        }
    }
}

/// A world that plays the match and reads it as one player's side does, with
/// nothing drawn.
pub fn world_for(map: Map, me: LocalPlayer) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, BridgePlugin, SimPlugin, FactsPlugin));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(TICK));
    app.insert_resource(orders::Mason::survey(&map));
    app.insert_resource(map).insert_resource(me);
    app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Loading);
    app.update();
    app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Playing);
    app.update();
    app
}

/// One tick without a line, for tests.
pub fn tick(app: &mut App, commands: Vec<(u64, PlayerCommand)>) {
    app.world_mut().resource_mut::<saladin_protocol::CommandQueue>().0.extend(commands);
    step(app.world_mut());
    let team = app.world().resource::<LocalPlayer>().team;
    let known = systems::known(app.world(), team);
    app.world_mut().insert_resource(Sighted(known));
    app.update();
}
