//! Deterministic Bevy simulation layer for Saladin. ECS components mirror the
//! old SpacetimeDB tables; systems run in a dedicated `SimSchedule` driven one
//! fixed step at a time (by the server loop or, under lockstep, by the netcode),
//! so every client re-simulates to a bit-identical state. No wall-clock time, no
//! `rand` — all gameplay math goes through `saladin_sim` (fixed-point).

pub mod commands;
pub mod components;
#[cfg(not(target_arch = "wasm32"))]
pub mod devctl;
pub mod net;
pub mod net_msg;
#[cfg(not(target_arch = "wasm32"))]
pub mod net_tcp;
pub mod net_ws;
#[cfg(not(target_arch = "wasm32"))]
pub mod relay_core;
pub mod save;
pub mod systems;

#[cfg(not(target_arch = "wasm32"))]
pub use devctl::{DevctlLink, DevctlPlugin};
#[cfg(not(target_arch = "wasm32"))]
pub use net_tcp::{TcpTransport, run_relay, spawn_host_relay};
#[cfg(not(target_arch = "wasm32"))]
pub use net_ws::run_relay_ws;
pub use net_msg::{
    JoinIntent, LobbyPlayer, LobbyState, PROTOCOL_VERSION, ROOM_CODE_ALPHABET, ROOM_CODE_LEN,
    RejectReason, normalize_room_code,
};
pub use net_ws::WsTransport;

pub use commands::{CommandQueue, PlayerCommand, apply_commands, scatter_world_nodes};
pub use components::*;
pub use net::{LockstepDriver, MemTransport, NetEvent, NetFailure, SyncFailure, RelayState, SharedRelay, Transport, shared_relay};

use bevy_app::prelude::*;
use bevy_ecs::prelude::*;
use bevy_ecs::schedule::ScheduleLabel;
use bevy_platform::collections::HashMap;
use saladin_sim::{AStar, MatchStatus, Rng, match_simulates};

/// The schedule that advances the simulation exactly one base tick (50 ms of
/// game time). Run it N times to simulate N ticks — deterministically.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SimSchedule;

/// System ordering within one base tick. Explicit + chained so parallel system
/// execution can never reorder mutations (a lockstep determinism requirement).
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SimSet {
    Index,
    Movement,
    Gather,
    Combat,
    Economy,
    Brain,
    Research,
    Cleanup,
}

/// Monotonic base-tick counter. Drives sub-rate scheduling and is part of the
/// state hash.
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct Tick(pub u64);

/// Source of fresh, deterministic `GameId`s. Every client allocates in the same
/// order, so ids match across the lockstep group.
#[derive(Resource, Clone, Copy, Debug)]
pub struct NextEntityId(pub u64);

impl Default for NextEntityId {
    fn default() -> Self {
        NextEntityId(1)
    }
}

impl NextEntityId {
    pub fn alloc(&mut self) -> u64 {
        let id = self.0;
        self.0 += 1;
        id
    }
}

/// `GameId` → `Entity` lookup, maintained each tick. Uses bevy_platform's fixed
/// hasher so iteration/order is deterministic.
#[derive(Resource, Default)]
pub struct GameIndex(pub HashMap<u64, Entity>);

impl GameIndex {
    pub fn get(&self, id: u64) -> Option<Entity> {
        self.0.get(&id).copied()
    }
}

/// World generation parameters, fixed at match start. The seed carries the
/// map preset in its top bits (`saladin_sim::compose_seed`).
#[derive(Resource, Clone, Debug)]
pub struct WorldConfig {
    pub seed: u64,
}

impl Default for WorldConfig {
    fn default() -> Self {
        WorldConfig { seed: 1 }
    }
}

/// Reusable A* + reachability-flood scratch so pathfinding never reallocates
/// per unit.
#[derive(Resource, Default)]
pub struct PathScratch(pub AStar, pub saladin_sim::Flood);

impl PathScratch {
    pub(crate) fn route<P: Fn(i32, i32) -> bool>(
        &mut self,
        seed: u64,
        domain: saladin_sim::Domain,
        passable: &P,
        from: saladin_sim::V2,
        to: saladin_sim::V2,
        max_expansions: usize,
    ) -> Vec<saladin_sim::V2> {
        use saladin_sim::*;
        let (regions, region) = match domain {
            Domain::Land => (region_grid(seed), region_at(seed, from.x, from.y)),
            Domain::Sea => (water_region_grid(seed), water_region_at(seed, from.x, from.y)),
        };
        let blocked_goal = !passable(to.x.to_num(), to.y.to_num());
        let goal = if !blocked_goal {
            Some(to)
        } else {
            approach_tile_in(regions, region, passable, from, to, 3)
        };
        let cost = |x, y| match domain {
            Domain::Land => move_cost_at(seed, x, y),
            Domain::Sea => Fx::ONE,
        };
        let continuous = worldgrid::world_grid(seed).channels().is_some();
        let search = |astar: &mut AStar, target: V2| {
            if continuous {
                astar.find_path_validated_in(passable, &cost, from.x, from.y, target.x, target.y,
                    max_expansions, Smoothing::Exact, &|a, b| domain_segment_clear(seed, domain, a, b))
            } else {
                astar.find_path_costed_in(passable, &cost, from.x, from.y, target.x, target.y,
                    max_expansions, Smoothing::Exact)
            }
        };
        let mut route = goal.map(|target| search(&mut self.0, target)).unwrap_or_default();
        if route.is_empty() && blocked_goal
            && let Some(approach) = nearest_reachable_passable_grid(
                &mut self.1, passable, from, to, max_expansions)
            && !approach.truncated
        {
            route = search(&mut self.0, approach.at);
        }
        route
    }
}

/// The deterministic state checksum of the most recent tick (desync detection).
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct StateHash(pub u64);

/// One ranged strike this combat tick, for the client's arrow-arc visuals.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub shooter: u64,
    pub from: saladin_sim::V2,
    pub to: saladin_sim::V2,
    /// Mangonel boulder (ballistic arc + impact dust) instead of an arrow.
    pub stone: bool,
}

/// Render-only firing events from the most recent combat tick. Replaces the old
/// SpacetimeDB `shot` event table: combat refills it each combat tick, the
/// client drains it. Never part of the state hash (visual only — though under
/// lockstep it is identical on every client anyway).
#[derive(Resource, Default)]
pub struct ShotEvents(pub Vec<Shot>);

/// Why the last batch of commands refused what a player asked for, so the HUD
/// can say it instead of silently doing nothing. Refilled every tick by
/// `apply_commands`; never part of the state hash (the `ShotEvents` rule).
#[derive(Resource, Default)]
pub struct CommandFeedback(pub Vec<(u64, saladin_sim::PlaceError)>);

/// Deterministic gameplay RNG (train-spawn jitter etc.). Seeded with a fixed
/// constant so every lockstep client draws the identical stream — commands are
/// applied in the same order everywhere, so the streams stay aligned.
#[derive(Resource, Clone, Copy, Debug)]
pub struct SimRng(pub Rng);

impl Default for SimRng {
    fn default() -> Self {
        SimRng(Rng::new(0x5a1a_d1aa))
    }
}

/// Per-player running totals for the victory/defeat screen, maintained by the
/// sim as it trains/kills/banks (deterministic — same on every client, but
/// never part of the state hash).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlayerStats {
    pub trained: u32,
    pub lost: u32,
    pub gathered: u64,
}

#[derive(Resource, Default)]
pub struct MatchStats(pub HashMap<u64, PlayerStats>);

impl MatchStats {
    pub fn of(&mut self, player: u64) -> &mut PlayerStats {
        self.0.entry(player).or_default()
    }
}

/// What each bot's brain SAW on its last beat, for devctl's planner query.
///
/// Published by `ai_brain` at the point the numbers are computed, never
/// re-derived: a debugger that reconstructs the planner's inputs from the world
/// is a second implementation, and the moment it disagrees it is worse than
/// nothing. The resource only exists when devctl is listening, so a normal run
/// pays one `Option` check per brain beat and no clone at all.
#[derive(Resource, Default)]
pub struct BotDebug(pub HashMap<u64, BotThoughts>);

/// One bot's view of itself, as its own planner assembled it.
#[derive(Clone, Debug)]
pub struct BotThoughts {
    pub tick: u64,
    pub state: saladin_sim::PlannerState,
    pub tuning: saladin_sim::PlannerTuning,
    pub crisis: bool,
    pub food_emergency: bool,
    pub food_surplus: bool,
    pub food_cushion: i32,
    pub scarce_build: saladin_sim::ResourceType,
    pub on_food: i32,
    pub want_food: i32,
    pub idle_bias: Option<saladin_sim::ResourceType>,
    pub labour: saladin_sim::FieldLabour,
    pub build: Option<saladin_sim::BuildDecision>,
    pub trade: Option<saladin_sim::TradeDecision>,
    pub phase: saladin_sim::AiPhase,
}

/// `match_id → status` snapshot, rebuilt each tick from the `MatchInfo` rows so
/// every sub-rate system can cheaply skip entities in Paused/Ended matches.
#[derive(Resource, Default)]
pub struct MatchStatuses(pub HashMap<u64, MatchStatus>);

impl MatchStatuses {
    /// A match with no row simulates (keeps bare test worlds running).
    pub fn simulates(&self, match_id: u64) -> bool {
        self.0.get(&match_id).copied().is_none_or(match_simulates)
    }
}

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tick>()
            .init_resource::<NextEntityId>()
            .init_resource::<GameIndex>()
            .init_resource::<WorldConfig>()
            .init_resource::<PathScratch>()
            .init_resource::<StateHash>()
            .init_resource::<SimRng>()
            .init_resource::<MatchStatuses>()
            .init_resource::<MatchStats>()
            .init_resource::<ShotEvents>()
            .init_resource::<CommandFeedback>()
            .init_resource::<CommandQueue>()
            .init_schedule(SimSchedule);

        systems::register(app);
    }
}

/// Advance the simulation exactly one base tick.
pub fn step(world: &mut World) {
    world.run_schedule(SimSchedule);
}

/// Run condition: true every `n` base ticks (for sub-rate systems).
pub fn every(n: u64) -> impl FnMut(Res<Tick>) -> bool + Clone {
    move |tick: Res<Tick>| tick.0 % n == 0
}
