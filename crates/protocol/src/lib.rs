//! The simulation as Bevy ECS, and everything that keeps many machines playing
//! the same one: commands in, a hash out.

pub mod commands;
pub mod components;
pub mod devctl;
pub mod digest;
pub mod invariants;
pub mod net;
pub mod net_msg;
pub mod net_tcp;
pub mod relay_core;
pub mod replay;
pub mod rows;
pub mod save;
pub mod setup;
pub mod systems;
pub mod works;

pub use commands::{CommandQueue, PlayerCommand, Refusal, Refusals, Why};
pub use components::*;
pub use net::{LocalRelay, local_relay, LockstepDriver, MemTransport, NetEvent, NetFailure, Recorder, SyncFailure, Transport};
pub use net_msg::{JoinIntent, LobbySeat, LobbyState, PROTOCOL_VERSION, RejectReason};
pub use net_tcp::{TcpTransport, run_relay, spawn_host_relay};
pub use replay::Replay;
pub use setup::{Control, MatchSetup, SeatSetup};
pub use works::Works;

use bevy_app::prelude::*;
use bevy_ecs::prelude::*;
use bevy_ecs::schedule::ScheduleLabel;
use saladin_sim::sight::Sight;
use saladin_sim::{GameMap, MAX_TEAMS, Rng, Rules, V2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const TICKS_PER_SECOND: u64 = 20;

/// Runs exactly once per lockstep tick.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SimSchedule;

/// The order of a tick. Sets run one after another; a set's systems belong to
/// the modules named in `systems`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SimSet {
    Command,
    Know,
    Think,
    March,
    Fight,
    Work,
    Campaign,
    Economy,
    Close,
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tick(pub u64);

/// Ground of the match. Immutable, never saved: its spec and digest are.
#[derive(Resource, Clone)]
pub struct Map(pub Arc<GameMap>);

impl std::ops::Deref for Map {
    type Target = GameMap;
    fn deref(&self) -> &GameMap {
        &self.0
    }
}

/// Every random draw in the match comes from here, in command order.
#[derive(Resource, Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SimRng(pub Rng);

impl Default for SimRng {
    fn default() -> SimRng {
        SimRng(Rng::new(0x5a1a_d1aa))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// Nobody is seated yet; time stands still.
    #[default]
    Forming,
    Running,
    Paused,
    Over,
}

#[derive(Resource, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Match {
    pub phase: Phase,
    pub rules: Rules,
    pub winner: Option<u8>,
    pub ended_at: u64,
}

/// What each team sees. The bots and the client's fog read nothing else.
#[derive(Resource, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vision(pub Vec<Sight>);

impl Default for Vision {
    fn default() -> Vision {
        Vision(vec![Sight::default(); usize::from(MAX_TEAMS)])
    }
}

impl Vision {
    pub fn sees(&self, team: u8, at: V2) -> bool {
        self.0.get(usize::from(team)).is_some_and(|s| s.sees(at))
    }

    /// Whether a team can make out this company, or this lone man, of another.
    pub fn spots(&self, team: u8, id: u64) -> bool {
        self.0.get(usize::from(team)).is_some_and(|s| s.spots(id))
    }
}

/// Orders the bots decided on last tick. They enter by the same door as a
/// player's, one tick later, so they are state and are saved.
#[derive(Resource, Clone, Debug, Default, Serialize, Deserialize)]
pub struct BotOrders(pub Vec<(u64, PlayerCommand)>);

/// What the bots have yet to hear of last tick, whose events are gone when they
/// come to think. State like their orders, or a match taken up again would go
/// another way.
#[derive(Resource, Clone, Debug, Default, Serialize, Deserialize)]
pub struct News(pub Vec<Event>);

/// The whole match folded into one number, refreshed at the end of every tick.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateHash(pub u64);

/// What happened this tick, for sound, effects and the chronicle. Cleared when
/// the next tick begins and never part of the hash.
#[derive(Resource, Default)]
pub struct Chronicle(pub Vec<Event>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Shot { by: u64, from: V2, to: V2, engine: bool },
    Fell { soldier: u64, company: u64, at: V2 },
    /// A charge threw this man off his feet. `Soldier::down` tells how long he lies.
    Thrown { soldier: u64, by: u64, at: V2 },
    Broke { company: u64 },
    Rallied { company: u64 },
    Shattered { company: u64 },
    CommanderDown { player: u64, by: u64 },
    Raised { company: u64 },
    Finished { building: u64 },
    /// A host has shut this lord up in his castle, or is gone again.
    Beset { player: u64, on: bool },
    /// A great work has reached this stage. Everybody hears of it.
    Hallowed { building: u64, owner: u64, stage: u8 },
    Razed { building: u64, owner: u64 },
    /// Men have begun to force the doors of a Keep.
    DoorsTried { place: u64, by: u64 },
    /// Digging was heard under a piece of a castle.
    Undermined { building: u64, by: u64 },
    /// A Keep was carried by storm and is his now, with the walls round it.
    Stormed { place: u64, from: u64, by: u64 },
    /// One ship drove her ram into another.
    Rammed { ship: u64, by: u64, at: V2 },
    /// A ship changed hands over the side.
    ShipTaken { ship: u64, from: u64, by: u64, at: V2 },
    HarbourShut { harbour: u64, by: u64 },
    SiteTaken { site: u64, by: u64 },
    TermsOffered { place: u64, by: u64 },
    TermsAnswered { place: u64, accepted: bool },
    CallOffered { player: u64 },
    Signal { from: u64, at: V2, kind: SignalKind },
    Gift { from: u64, to: u64, good: saladin_sim::Good, amount: i32 },
    RealmFell { player: u64 },
    Stewarded { player: u64 },
    Returned { player: u64 },
    /// Somebody has begun to take a held site, or to besiege the open City.
    SiteThreatened { site: u64, by: u64 },
    CaravanSent { caravan: u64, owner: u64 },
    CaravanTaken { owner: u64, by: u64, at: V2, gold: i32 },
    CaravanHome { owner: u64, gold: i32 },
    CouncilOpen { player: u64 },
    CallTaken { player: u64, call: saladin_sim::Call },
    /// The Fida'is have been sent for this player's commander.
    CommanderMarked { player: u64, by: u64 },
    CityHailed { player: u64 },
    /// A Keep has been taken whole, and its taker is praised for it at home.
    KeepHailed { player: u64, from: u64 },
    /// The Keep is lost and the realm is ruled from here now.
    SeatMoved { player: u64, at: V2 },
    /// A captive commander is back at his seat, for this much gold.
    CommanderHome { player: u64, ransom: i32 },
    /// Something built bars the way to where this company was sent.
    NoWay { company: u64 },
    /// The pay for a host beyond this realm's strength has run out, and men of
    /// this company are going home.
    Unpaid { player: u64, company: u64 },
    /// Another minute in which a town had no bread.
    Starves { player: u64 },
}

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tick>()
            .init_resource::<NextEntityId>()
            .init_resource::<SimRng>()
            .init_resource::<Match>()
            .init_resource::<Vision>()
            .init_resource::<BotOrders>()
            .init_resource::<News>()
            .init_resource::<GameIndex>()
            .init_resource::<Works>()
            .init_resource::<StateHash>()
            .init_resource::<Chronicle>()
            .init_resource::<systems::Wounds>()
            .init_resource::<systems::Shocks>()
            .init_resource::<Refusals>()
            .init_resource::<CommandQueue>()
            .insert_resource(rows::Rows::sim())
            .init_schedule(SimSchedule);
        app.edit_schedule(SimSchedule, systems::build);
    }
}

/// Take the match out of the world, so another can begin in it.
pub fn clear(world: &mut World) {
    let rows: Vec<Entity> = world.query_filtered::<Entity, With<GameId>>().iter(world).collect();
    for e in rows {
        world.despawn(e);
    }
    systems::forget(world);
    Works::rebuild(world);
    world.remove_resource::<Map>();
    world.insert_resource(Tick::default());
    world.insert_resource(NextEntityId::default());
    world.insert_resource(SimRng::default());
    world.insert_resource(Match::default());
    world.insert_resource(Vision::default());
    world.insert_resource(BotOrders::default());
    world.insert_resource(News::default());
    world.insert_resource(StateHash::default());
    world.insert_resource(Chronicle::default());
    world.insert_resource(Refusals::default());
    world.insert_resource(CommandQueue::default());
}

/// Advance the match by exactly one tick.
pub fn step(world: &mut World) {
    world.run_schedule(SimSchedule);
}
