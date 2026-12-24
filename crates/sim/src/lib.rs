//! The deterministic core of Saladin: the ground, the tables and the pure rules.
//! Fixed point only, so every peer computes the same bits.

pub mod biomes;
pub mod constants;
pub mod enums;
pub mod map;
pub mod math;
pub mod pathfinding;
pub mod rng;
pub mod spatial;
pub mod surface;
pub mod worldgen;

pub use biomes::Biome;
pub use constants::WORLD_SIZE;
pub use map::{
    Domain, GameMap, KEEP_FOOTPRINT, MapSpec, NodeKind, NodeSeed, RegionId, Seat, SiteKind, SiteSeed,
    Theatre, Tile,
};
pub use math::{Fnv1a, Fx, ONE, V2, ZERO, dist, dist2, fx_sqrt, step_toward};
pub use pathfinding::{AStar, MAX_EXPANSIONS, Smoothing, clear_straight_line};
pub use rng::{Rng, hash2, hash2_u32};
