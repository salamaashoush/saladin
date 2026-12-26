//! The lockstep clock of the running match.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use saladin_bridge::{Link, LocalPlayer, Notice, Outcome, Room, Screen};
use saladin_interface::state::{CatchingUp, Happened};
use saladin_protocol::net_msg::Msg;
use saladin_protocol::{
    Chronicle, GameId, LockstepDriver, Match, MemTransport, NetEvent, PlayerCommand, Realm, Refusals, TICKS_PER_SECOND,
    TcpTransport, Tick, Transport, devctl,
};

use super::{Happenings, LocalInput, Pace};
use crate::render::readiness::MatchPresentation;

pub const TICK: Duration = Duration::from_millis(1000 / TICKS_PER_SECOND);
/// Ticks one frame may play to make up lost time before it lets the time go.
const CATCH_UP: u32 = 5;
/// Batches in hand beyond which the match is being replayed to this machine
/// rather than played by it.
const FAR_BEHIND: u64 = 10;
const REPLAY_BUDGET: Duration = Duration::from_millis(12);
/// The same while the loading page is all there is to see.
const RETURN_BUDGET: Duration = Duration::from_millis(40);

/// Where the batches come from.
pub enum Line {
    /// A match on this machine alone.
    Alone(MemTransport),
    Wire(TcpTransport),
}

impl Line {
    fn transport(&mut self) -> &mut dyn Transport {
        match self {
            Self::Alone(line) => line,
            Self::Wire(line) => line,
        }
    }

    pub fn pause(&mut self, on: bool) {
        match self {
            Self::Alone(line) => line.control(PlayerCommand::Pause(on)),
            Self::Wire(line) => line.tell(&Msg::Pause { on }),
        }
    }

    /// Speaks for the other side of a match on this machine alone.
    pub fn speak_for(&mut self, player: u64, command: PlayerCommand) -> bool {
        matches!(self, Self::Alone(line) if line.speak_for(player, command))
    }

    pub fn tell(&mut self, message: &Msg) {
        if let Self::Wire(line) = self {
            line.tell(message);
        }
    }
}

#[derive(Resource)]
pub struct Session {
    pub driver: LockstepDriver,
    /// The network end is `Send` but not `Sync`.
    pub line: Mutex<Line>,
    /// When it was sat down to, which names its files.
    pub began: u64,
    /// The tick this machine joined at.
    pub first: u64,
    owed: Duration,
    waiting: Duration,
    /// Plays no tick, whatever the clock says.
    pub held: bool,
}

impl Session {
    pub fn new(driver: LockstepDriver, line: Line) -> Self {
        let first = driver.tick;
        Self { driver, line: Mutex::new(line), began: super::shelf::stamp(), first, owed: Duration::ZERO, waiting: Duration::ZERO, held: false }
    }

    /// How much of the next tick has already gone by, for a match taken up
    /// between two ticks.
    pub fn stand_at(&mut self, overstep: Duration) {
        self.owed = overstep.min(TICK);
    }

    pub fn networked(&self) -> bool {
        matches!(*self.line.lock().expect("the line is only used on this thread"), Line::Wire(_))
    }
}

pub fn advance(world: &mut World) {
    let commands = std::mem::take(&mut world.resource_mut::<LocalInput>().0);
    *world.resource_mut::<Happenings>() = Happenings::default();
    let mut session = world.remove_resource::<Session>().expect("the run condition asked for it");
    let Session { driver, line, owed, waiting, first, held, .. } = &mut session;
    let returning = world.contains_resource::<CatchingUp>();
    let line = line.get_mut().expect("the line is only used on this thread");
    for command in commands {
        driver.push(command);
    }
    let alone = matches!(line, Line::Alone(_));
    let ready = world.get_resource::<MatchPresentation>().is_none_or(|shown| shown.ready);
    let delta = world.resource::<Time>().delta();
    // The first tick seats everybody; the rest wait until there is something
    // to look at.
    if alone && !ready && world.resource::<Tick>().0 > 0 {
        *owed = Duration::ZERO;
    } else if !*held {
        *owed = (*owed + delta).min(TICK * CATCH_UP);
    }
    if alone && !ready && world.resource::<Tick>().0 == 0 {
        *owed = TICK;
    }
    let started = Instant::now();
    let mut stalled = false;
    loop {
        let replayed = !alone && driver.behind(line.transport()) > FAR_BEHIND && started.elapsed() < if returning { RETURN_BUDGET } else { REPLAY_BUDGET };
        if *held || !replayed && *owed < TICK {
            break;
        }
        if !driver.advance(world, line.transport()) {
            stalled = true;
            *owed = (*owed).min(TICK);
            break;
        }
        *owed = owed.saturating_sub(TICK);
        devctl::capture_feedback(world);
        let events = std::mem::take(&mut world.resource_mut::<Chronicle>().0);
        let refusals = std::mem::take(&mut world.resource_mut::<Refusals>().0);
        let tick = world.resource::<Tick>().0;
        world.write_message_batch(events.iter().map(|event| Happened { tick, event: *event }));
        if returning {
            continue;
        }
        let mut told = world.resource_mut::<Happenings>();
        told.events.extend(events);
        told.refusals.extend(refusals);
    }
    if returning {
        let behind = driver.behind(line.transport());
        let done = driver.tick - *first;
        world.insert_resource(CatchingUp { done, of: done + behind });
        if behind <= FAR_BEHIND && driver.tick > *first {
            world.remove_resource::<CatchingUp>();
            world.resource_mut::<NextState<Screen>>().set(Screen::Playing);
        }
    }
    if world.resource::<LocalPlayer>().id == 0 {
        super::reel::watching_live(world);
    }
    *waiting = if stalled { *waiting + delta } else { Duration::ZERO };
    world.resource_mut::<Pace>().overstep = owed.min(&mut TICK.clone()).as_secs_f32();

    let mut link = Link {
        networked: !alone,
        delay: driver.delay(),
        waiting: waiting.as_secs() as u32,
        away: std::mem::take(&mut world.resource_mut::<Link>().away),
        broken: driver.failure().map(|failure| failure.player_message().to_string()),
    };
    let mut said = Vec::new();
    for event in line.transport().take_events() {
        match event {
            NetEvent::PeerLeft(id) => link.away.push(id),
            NetEvent::PeerBack(id) => link.away.retain(|away| *away != id),
            NetEvent::Chat { from, text } => said.push((from, text)),
            NetEvent::Fatal(failure) => {
                error!("the match stopped: {failure:?}");
                link.broken = Some(failure.player_message().to_string());
            }
        }
    }
    world.insert_resource(session);
    world.resource_mut::<Link>().set_if_neq(link);
    if !said.is_empty() {
        world.resource_mut::<Room>().chat.extend(said);
    }
    let me = world.resource::<LocalPlayer>().id;
    let refused: Vec<Notice> = world
        .resource::<Happenings>()
        .refusals
        .iter()
        .filter(|r| r.player == me)
        .map(|r| Notice::Refused { why: r.why, at: r.at })
        .collect();
    world.write_message_batch(refused);
}

/// Who won, as this player sees it.
pub fn judge(
    game: Res<Match>,
    local: Res<LocalPlayer>,
    realms: Query<(&GameId, &Realm)>,
    mut outcome: ResMut<Outcome>,
) {
    // Whoever has fallen may still win by his allies.
    let fallen = realms.iter().any(|(id, realm)| id.0 == local.id && realm.fallen_at.is_some())
        && !realms.iter().any(|(_, realm)| realm.team == local.team && realm.fallen_at.is_none());
    let now = match game.winner {
        Some(_) if local.id == 0 => Outcome::Watched,
        Some(team) if team == local.team => Outcome::Won,
        Some(_) => Outcome::Lost,
        None if fallen => Outcome::Lost,
        None => Outcome::Undecided,
    };
    if outcome.set_if_neq(now) && now != Outcome::Undecided {
        // There is nothing left to come back to.
        super::shelf::forget();
    }
}
