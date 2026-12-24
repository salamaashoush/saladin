//! Lays a `GameMap` from the present seed-keyed generator. Everything that knows
//! about composed seeds stops here.

use super::*;
use crate::biomes::Biome;
use crate::constants::{FOOD_YIELD, STONE_YIELD, TREE_WOOD, WORLD_SIZE};
use crate::content::{ResourceType, node_kinds};
use crate::rng::hash2_u32;
use crate::terrain::*;
use crate::worldgrid::world_grid;

/// Iron and pitch a seat is sure to find at a walk from its Keep.
const KIT_IRON: usize = 2;
const KIT_PITCH: usize = 1;
const KIT_NEAR: i32 = 18;
const KIT_FAR: i32 = 40;
const ORE_YIELD: i32 = 200;

pub(super) fn generate(spec: MapSpec) -> GameMap {
    let seed = compose_seed(spec.seed, spec.theatre as u8);
    let grid = world_grid(seed);
    let size = WORLD_SIZE;
    let n = (size * size) as usize;
    let land = passable_grid(seed).to_vec();
    let sea = sailable_grid(seed).to_vec();

    let tiles = (0..n)
        .map(|i| {
            let (cover, slope) = (grid.biome[i], grid.slope[i]);
            let facet = if sea[i] {
                Facet::Bed
            } else if cover == Biome::Cliff {
                Facet::Scarp
            } else if grid.tile_h[i] > crate::fx!("0.72") {
                Facet::Crest
            } else if slope > BUILD_SLOPE_MAX {
                Facet::Slope
            } else if cover == Biome::Sand {
                Facet::Shore
            } else {
                Facet::Flat
            };
            TileInfo {
                cover,
                facet,
                province: 0,
                slope,
                soil: grid.fertility[i],
                ore: grid.ore[i],
                rain: grid.moisture[i],
                road: false,
            }
        })
        .collect();

    let seats: Vec<Seat> = (0..usize::from(spec.players.clamp(1, 8)))
        .map(|slot| {
            let p = find_keep_site(seed, slot, KEEP_FOOTPRINT);
            Seat { keep: Tile::under(p), region: region_at(seed, p.x, p.y) }
        })
        .collect();

    let mut scattered = scatter_nodes(seed, &node_kinds());
    let extra = fair_start_nodes(seed, &scattered, seats.len(), TREE_WOOD, STONE_YIELD, FOOD_YIELD);
    scattered.extend(extra);
    let near_seat = |p: V2| {
        seats.iter().any(|s| dist2(s.keep.centre(), p) <= FAIR_RADIUS * FAIR_RADIUS)
    };
    let nodes = scattered
        .iter()
        .map(|s| {
            let kind = match s.res_type {
                ResourceType::Wood => NodeKind::Timber,
                ResourceType::Gold => NodeKind::Gold,
                ResourceType::Food if sea[tile_index(size, s.pos)] => NodeKind::Fish,
                ResourceType::Food => NodeKind::Herd,
                // Whole patches turn to iron, so a deposit is one thing.
                ResourceType::Stone if !near_seat(s.pos) && patch_hash(seed, s.pos).is_multiple_of(3) => {
                    NodeKind::Iron
                }
                ResourceType::Stone => NodeKind::Stone,
            };
            NodeSeed { kind, pos: s.pos, amount: s.yield_, regen: s.regen }
        })
        .collect();

    let mut map = GameMap {
        spec,
        size,
        tiles,
        main_sea: Some(main_water_body(seed)).filter(|&r| r != NO_REGION),
        land: Going { open: land, cost: move_cost_grid(seed).to_vec(), region: region_grid(seed).to_vec() },
        sea: Going { open: sea, cost: vec![Fx::ONE; n], region: water_region_grid(seed).to_vec() },
        buildable: buildable_grid(seed).to_vec(),
        curved_banks: grid.surface().is_some(),
        surface: grid.surface().cloned().unwrap_or_else(|| sampled_surface(seed)),
        plan: MapPlan {
            provinces: vec![Province { anchor: Tile::new(size / 2, size / 2) }],
            ..MapPlan::default()
        },
        seats,
        nodes,
        digest: 0,
    };
    top_up_kits(&mut map, seed);
    map.plan.sites = sites::place(&map);
    map
}

/// Seeds whose banks follow tile edges have no stored surface, so read one off
/// their height functions on the same half-tile lattice.
fn sampled_surface(seed: u64) -> SurfaceGrid {
    let half = crate::fx!("0.5");
    let cells = WORLD_SIZE * 2;
    let at = |v: i32| Fx::from_num(v) * half;
    let inside = |v: i32| at(v.clamp(0, cells - 1)) + half / 2;
    // Water in the four half-tile cells that meet at a vertex.
    let level = |x: i32, y: i32| {
        [(-1, -1), (0, -1), (-1, 0), (0, 0)]
            .iter()
            .filter_map(|&(dx, dy)| water_surface_at(seed, inside(x + dx), inside(y + dy)))
            .max()
    };
    let side = (cells + 1) as usize;
    let mut ground = Vec::with_capacity(side * side);
    let mut water = Vec::with_capacity(side * side);
    for y in 0..=cells {
        for x in 0..=cells {
            let g = ground_surface_at(seed, at(x), at(y));
            ground.push(g);
            water.push(level(x, y).unwrap_or(g));
        }
    }
    let wet = |i: i32| water_surface_at(seed, inside(i % cells), inside(i / cells)).is_some();
    let wettable: Vec<bool> = (0..cells * cells).map(wet).collect();
    let diagonals = vec![false; wettable.len()];
    SurfaceGrid::new(side, half, ground, water, wettable, diagonals)
}

fn tile_index(size: i32, p: V2) -> usize {
    let t = Tile::under(p);
    (t.ty * size + t.tx) as usize
}

fn patch_hash(seed: u64, p: V2) -> u32 {
    let t = Tile::under(p);
    hash2_u32(t.tx.div_euclid(12), t.ty.div_euclid(12), seed as u32 ^ 0x1207)
}

/// Every seat gets the same count of iron and pitch in the same walking band.
fn top_up_kits(map: &mut GameMap, seed: u64) {
    let mut taken: std::collections::BTreeSet<Tile> =
        map.nodes.iter().map(|n| Tile::under(n.pos)).collect();
    for seat in map.seats.clone() {
        let home = seat.keep.centre();
        let mut spots: Vec<(u32, Tile)> = Vec::new();
        for dy in -KIT_FAR..=KIT_FAR {
            for dx in -KIT_FAR..=KIT_FAR {
                let t = seat.keep.step(dx, dy);
                let d2 = dx * dx + dy * dy;
                if (KIT_NEAR * KIT_NEAR..=KIT_FAR * KIT_FAR).contains(&d2)
                    && map.buildable(t)
                    && !taken.contains(&t)
                    && map.connected(Domain::Land, home, t.centre())
                {
                    spots.push((hash2_u32(t.tx, t.ty, seed as u32 ^ 0x9d17), t));
                }
            }
        }
        spots.sort_unstable();
        let kinds = [(NodeKind::Iron, KIT_IRON), (NodeKind::Pitch, KIT_PITCH)];
        let wanted = kinds.iter().flat_map(|&(k, n)| std::iter::repeat_n(k, n));
        for (kind, (_, t)) in wanted.zip(spots) {
            taken.insert(t);
            map.nodes.push(NodeSeed { kind, pos: t.centre(), amount: ORE_YIELD, regen: 0 });
        }
    }
}
