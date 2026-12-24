//! The deterministic core of Saladin: the ground, the tables and the pure rules.
//! Fixed point only, so every peer computes the same bits.

pub mod battle_line;
pub mod biomes;
pub mod cause;
pub mod combat;
pub mod companies;
pub mod constants;
pub mod elevation;
pub mod enums;
pub mod farming;
pub mod flow;
pub mod formation;
pub mod fortress;
pub mod goods;
pub mod labour;
pub mod map;
pub mod market;
pub mod prospect;
pub mod math;
pub mod mind;
pub mod mood;
pub mod nerve;
pub mod orders;
pub mod passes;
pub mod pathfinding;
pub mod placement;
pub mod planner;
pub mod rng;
pub mod rules;
pub mod sight;
pub mod spatial;
pub mod steer;
pub mod structures;
pub mod supply;
pub mod water;

// The present generator. Gameplay reaches it only through `map::GameMap`.
mod basins;
pub mod channels;
pub mod climate;
pub mod content;
mod geography;
mod geomorphology;
mod hydrology;
pub mod noise;
pub mod plates;
pub mod presets;
pub mod surface;
pub mod terrain;
pub mod worldgrid;

pub use basins::WaterBalance;
pub use biomes::Biome;
pub use companies::{CompanyDef, CompanyKind, Role, Standard, Trait, company_def, strength_of};
pub use constants::WORLD_SIZE;
pub use cause::{Boon, Call, Choice, Grant, Moment, Toll};
pub use enums::{ArmorClass, DamageType, Difficulty, Faction, Persona};
pub use fortress::Layer;
pub use goods::{Good, Goods};
pub use labour::{Calling, Wait};
pub use map::{
    GameMap, KEEP_FOOTPRINT, MapSpec, NodeKind, NodeSeed, RegionId, Seat, SiteKind, SiteSeed,
    Theatre, Tile,
};
pub use math::{Fnv1a, Fx, ONE, V2, ZERO, dist, dist2, fx_sqrt, step_toward};
pub use mood::{Ration, Tax};
pub use orders::{Drill, Intent, Order, Shape, Task};
pub use passes::{Corridor, Passes};
pub use pathfinding::{AStar, Ground, Spot, Way};
pub use placement::Fault;
pub use rng::{Rng, hash2, hash2_u32};
pub use rules::{MAX_PLAYERS, MAX_TEAMS, Rules, hostile};
pub use spatial::Buckets;
pub use structures::{BuildState, BuildingKind, GateStance, StructureDef, structure_def};
pub use terrain::Domain;
