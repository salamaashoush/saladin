//! Grid worldgen pipeline — the authority for every tile's height, biome,
//! climate, soil and ore. Built once per seed, cached + leaked like
//! `passable_grid`.
//!
//! Stages (all deterministic fixed-point; ties broken by cell index):
//!   1. tectonics + corner height field: plate crust decides where land is and
//!      where ranges rise, warped fbm supplies the detail (`terrain::height_at`)
//!   2. thermal erosion sweeps: talus transport softens noise spikes into
//!      coherent slopes (double-buffered, order-independent). The talus angle
//!      rises with elevation, so foothills grade into smooth debris aprons
//!      while summits keep their crags; midway through, the pass noise carves
//!      notches through the ranges so a crossing is real low ground
//!   3. hydraulic incision: two stream-power passes cut the drainage network
//!      into the land, so valleys are carved BY the rivers that later run in
//!      them and ridges sharpen between them
//!   4. depression filling (Barnes priority-flood) + basins: wet basins hold
//!      lakes, arid basins evaporate into salt pans
//!   5. D8 flow routing + accumulation: rain follows steepest descent;
//!      accumulation picks out real drainage trunks
//!   6. rivers: high-accumulation land becomes channel (Ford where a hashed
//!      crossing allows it), with deltas and marsh where a trunk meets the sea
//!   7. climate: latitude temperature with an elevation lapse rate, and
//!      precipitation from an advected moisture parcel (see `climate.rs`)
//!   8. soil + ore: alluvium along the drainage, mineralization along the
//!      orogenic seams
//!   8b. slope: the world-space drop per tile of the exact surface the client
//!      meshes — ONE field that decides the Cliff/Mountain label, and through
//!      the label passability, move cost, buildability and keep siting. What
//!      you SEE is where you can walk, by construction.
//!   9. classify: Whittaker(temperature x precipitation) for the lowlands,
//!      climate-aware highlands, Cliff/Mountain wherever the ground falls away
//!      too fast for a walker, and the arid/basin refinements (dunes, hammada,
//!      oasis, wadi). Every climate and iso-line boundary is offset by the
//!      ecotone noise first, so neighbouring biomes interdigitate instead of
//!      meeting along the exact contour of a very smooth field.

use crate::biomes::Biome;
use crate::climate::{ClimateArchetype, ClimateField, climate_archetype, snow_line};
use crate::constants::WORLD_SIZE;
use crate::math::{Fx, fx_sqrt};
use crate::noise::fbm;
use crate::plates::Plates;
use crate::rng::hash2;
use crate::terrain::{SEA, height_at, seed_base, seed_bias, seed_generation};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub struct Hydrology {
    pub surface: Option<crate::surface::SurfaceGrid>,
    pub channels: crate::channels::ChannelField,
    pub runoff: Vec<Fx>,
    pub balance: crate::WaterBalance,
    pub available_moisture: Vec<Fx>,
}

pub struct WorldGrid {
    pub hydrology: Option<Hydrology>,
    /// (N+1)^2 corner heights, post-erosion + river carving — bilinear
    /// interpolation of these is THE height surface everyone sees.
    pub corner_h: Vec<Fx>,
    /// N^2 per-tile biome.
    pub biome: Vec<Biome>,
    /// N^2 per-tile moisture (0..1) — the precipitation field, kept under the
    /// old name because gameplay and render both read it.
    pub moisture: Vec<Fx>,
    /// N^2 per-tile center height (average of the 4 carved corners).
    pub tile_h: Vec<Fx>,
    /// Local water surface in raw height-field units; read only on wet tiles.
    pub water_level: Vec<Fx>,
    /// Rainfall accumulated from the upstream catchment, not just its area.
    pub discharge: Vec<Fx>,
    /// N^2 world-space DROP to the lowest D8 neighbour, measured on the exact
    /// surface the client meshes — the coupling between what the camera shows
    /// and what a walker may cross. Cliff/Mountain labels, move cost,
    /// buildability and keep siting all derive from this one field.
    ///
    /// It is the drop and not the absolute step because a tile is only ON a
    /// wall if the ground falls away FROM it; the valley floor at the foot of
    /// a scarp is flat ground you can stand on.
    pub slope: Vec<Fx>,
    /// N^2 orogenic belt weight 0..1 — the rock's identity under the tile.
    pub belt: Vec<Fx>,
    /// N^2 per-tile temperature 0..1 (1 = hottest).
    pub temp: Vec<Fx>,
    /// N^2 soil fertility 0..1 — what a farm yields on this tile.
    pub fertility: Vec<Fx>,
    /// N^2 ore potential 0..1 — where gold and rich stone can be found.
    pub ore: Vec<Fx>,
    /// The climate regime this seed rolled.
    pub climate: &'static ClimateArchetype,
    /// Prevailing wind, for render dressing and dune orientation.
    pub wind: (i32, i32),
}

const N: usize = WORLD_SIZE as usize;
impl WorldGrid {
    pub fn surface(&self) -> Option<&crate::surface::SurfaceGrid> {
        self.hydrology.as_ref().and_then(|h|h.surface.as_ref())
    }
    pub fn channels(&self) -> Option<&crate::channels::ChannelField> {
        self.hydrology.as_ref().map(|hydrology| &hydrology.channels)
    }
}

const C: usize = N + 1;

// thermal erosion: material moves where the slope exceeds the talus angle.
// The angle RISES with elevation — low ground grades into smooth debris
// aprons (the foothill skirt) while summits keep their crags.
const EROSION_SWEEPS: usize = 10;
const TALUS_LOW: Fx = crate::fx!("0.022");
const TALUS_GAIN: Fx = crate::fx!("0.14");
const EROSION_K: Fx = crate::fx!("0.24");

// hydraulic incision: h -= K * sqrt(accumulation) * slope, twice
const INCISION_PASSES: usize = 2;
const INCISION_K: Fx = crate::fx!("0.0016");
const INCISION_MAX: Fx = crate::fx!("0.035");

// rivers: accumulation threshold (scaled down by the preset's river_gain)
const RIVER_ACC_BASE: Fx = crate::fx!("260");
const RIVER_WIDE_MUL: Fx = crate::fx!("5");
const FORD_HASH_T: Fx = crate::fx!("0.74");
const CARVE_MAX: Fx = crate::fx!("0.05");

// classification bands
const BEACH_BAND: Fx = crate::fx!("0.020");
const HILL_T: Fx = crate::fx!("0.55");
const MOUNTAIN_T: Fx = crate::fx!("0.72");
/// World-space rise per tile over which ground stops being walkable. Slope is
/// measured on the meshed surface, so a face that renders as a wall IS a wall.
/// Calibrated off the printed slope histogram (`worldstat`), never guessed.
pub const CLIFF_SLOPE: Fx = crate::fx!("1.05");
/// A summit is only a Mountain if it is also steep; gentle high ground stays
/// Alpine/Hills and stays walkable, which is what makes saddles the route.
const MOUNT_SLOPE: Fx = crate::fx!("0.55");
/// How much a tile of climb adds to its movement cost.
pub const CLIMB_COST: Fx = crate::fx!("1.6");
const PASS_SCALE: Fx = crate::fx!("0.045");
const PASS_T: Fx = crate::fx!("0.6");
/// How deep a pass notch cuts into a range, in normalized height.
const PASS_DEPTH: Fx = crate::fx!("0.10");
const RAMP_SCALE: Fx = crate::fx!("0.06");
const RAMP_T: Fx = crate::fx!("0.64");
/// The ramp channel scales the cliff threshold between these multiples.
/// `RAMP_HI` is the HARD ceiling: nothing steeper than
/// `CLIFF_SLOPE * RAMP_HI / cliff_gain` is walkable on any tile, anywhere.
const RAMP_LO: Fx = crate::fx!("0.7");
pub const RAMP_HI: Fx = crate::fx!("2.0");

// arid refinements
/// Precipitation under which a channel only runs after a storm.
const WADI_T: Fx = crate::fx!("0.17");
/// Dryness over which a closed basin evaporates into a salt pan.
const SALT_DRYNESS: Fx = crate::fx!("0.50");
/// Sand seas need flat ground, no rain and a long dry fetch.
const DUNE_SCALE: Fx = crate::fx!("0.035");
const DUNE_T: Fx = crate::fx!("0.52");
/// Desert within reach of fresh water greens up.
const OASIS_REACH: i32 = 3;
/// Soil rich enough that the shore is green mud, not sand.
const SHORE_GREEN_T: Fx = crate::fx!("0.42");
/// Dune fetch and dryness a coast needs before its beach climbs into dunes.
const SHORE_DUNE_T: Fx = crate::fx!("0.55");
const SHORE_DUNE_P: Fx = crate::fx!("0.34");

/// The gentlest drop this map can label `Cliff`.
pub fn cliff_slope_min(seed: u64) -> Fx {
    let g = seed_bias(seed).cliff_gain;
    if g > Fx::ZERO {
        CLIFF_SLOPE * RAMP_LO / g
    } else {
        Fx::MAX
    }
}

/// The steepest ground that can ever be walkable on this map. Above this the
/// ramp channel cannot save a tile — what renders as a wall IS a wall.
pub fn max_walkable_slope(seed: u64) -> Fx {
    let g = seed_bias(seed).cliff_gain;
    if g > Fx::ZERO {
        CLIFF_SLOPE * RAMP_HI / g
    } else {
        Fx::MAX
    }
}

const D4: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
const D8: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

#[inline]
fn tidx(tx: usize, ty: usize) -> usize {
    ty * N + tx
}

#[inline]
fn cidx(cx: usize, cy: usize) -> usize {
    cy * C + cx
}

fn tile_height(corner: &[Fx], tx: usize, ty: usize) -> Fx {
    (corner[cidx(tx, ty)]
        + corner[cidx(tx + 1, ty)]
        + corner[cidx(tx, ty + 1)]
        + corner[cidx(tx + 1, ty + 1)])
        / crate::fx!("4")
}

fn retile(corner: &[Fx], tile_h: &mut [Fx]) {
    for (i, h) in tile_h.iter_mut().enumerate() {
        *h = tile_height(corner, i % N, i / N);
    }
}

/// Sink the four corners under a tile to at most `bed`.
fn carve(corner: &mut [Fx], tx: usize, ty: usize, bed: Fx) {
    for (cx, cy) in [(tx, ty), (tx + 1, ty), (tx, ty + 1), (tx + 1, ty + 1)] {
        let ci = cidx(cx, cy);
        if corner[ci] > bed {
            corner[ci] = bed;
        }
    }
}

/// Raise the four corners under a tile to at least `floor_h`.
fn raise(corner: &mut [Fx], tx: usize, ty: usize, floor_h: Fx) {
    for (cx, cy) in [(tx, ty), (tx + 1, ty), (tx, ty + 1), (tx + 1, ty + 1)] {
        let ci = cidx(cx, cy);
        if corner[ci] < floor_h {
            corner[ci] = floor_h;
        }
    }
}

/// Barnes priority-flood: every land cell ends with a monotone path to the map
/// border, and the amount each cell had to be raised is how deep a closed
/// basin was.
fn flood_fill_depressions(tile_h: &[Fx], diagonals: bool) -> Vec<Fx> {
    let eps = Fx::from_bits(1 << 8);
    let mut filled: Vec<Fx> = tile_h.to_vec();
    let mut visited = vec![false; N * N];
    let mut heap: BinaryHeap<Reverse<(Fx, u32)>> = BinaryHeap::new();
    for ty in 0..N {
        for tx in 0..N {
            if tx == 0 || ty == 0 || tx == N - 1 || ty == N - 1 {
                let i = tidx(tx, ty);
                visited[i] = true;
                heap.push(Reverse((filled[i], i as u32)));
            }
        }
    }
    while let Some(Reverse((level, i))) = heap.pop() {
        let (tx, ty) = ((i as usize) % N, (i as usize) / N);
        for &(dx, dy) in if diagonals { &D8[..] } else { &D4[..] } {
            let (nx, ny) = (tx as i32 + dx, ty as i32 + dy);
            if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                continue;
            }
            let j = tidx(nx as usize, ny as usize);
            if visited[j] {
                continue;
            }
            visited[j] = true;
            if filled[j] < level + eps {
                filled[j] = level + eps;
            }
            heap.push(Reverse((filled[j], j as u32)));
        }
    }
    filled
}

/// D8 steepest-descent routing over a depression-filled surface, plus the
/// upslope area draining through every cell.
fn route_flow(filled: &[Fx], ocean: &[bool]) -> (Vec<i32>, Vec<Fx>) {
    let mut flow: Vec<i32> = vec![-1; N * N];
    for ty in 0..N {
        for tx in 0..N {
            let i = tidx(tx, ty);
            if ocean[i] {
                continue; // ocean cells absorb
            }
            let mut best = filled[i];
            for (dx, dy) in D8 {
                let (nx, ny) = (tx as i32 + dx, ty as i32 + dy);
                if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                    continue;
                }
                let j = tidx(nx as usize, ny as usize);
                if filled[j] < best {
                    best = filled[j];
                    flow[i] = j as i32;
                }
            }
        }
    }
    let mut order: Vec<u32> = (0..(N * N) as u32).collect();
    order.sort_unstable_by_key(|&i| (Reverse(filled[i as usize]), i));
    let mut acc: Vec<Fx> = vec![Fx::ONE; N * N];
    for &i in &order {
        let i = i as usize;
        if flow[i] >= 0 {
            let a = acc[i];
            acc[flow[i] as usize] += a;
        }
    }
    (flow, acc)
}

fn level_basins(mask: &[bool], levels: &mut [Fx]) {
    let mut visited = vec![false; N * N];
    let mut cells = Vec::new();
    for start in 0..N * N {
        if !mask[start] || visited[start] {
            continue;
        }
        cells.clear();
        cells.push(start);
        visited[start] = true;
        let mut head = 0;
        let mut level = levels[start];
        while head < cells.len() {
            let i = cells[head];
            head += 1;
            level = level.min(levels[i]);
            for (dx, dy) in D8 {
                let (x, y) = ((i % N) as i32 + dx, (i / N) as i32 + dy);
                if x < 0 || y < 0 || x >= N as i32 || y >= N as i32 {
                    continue;
                }
                let j = tidx(x as usize, y as usize);
                if mask[j] && !visited[j] {
                    visited[j] = true;
                    cells.push(j);
                }
            }
        }
        for &i in &cells {
            levels[i] = level;
        }
    }
}

fn ocean_mask(height: &[Fx], sea: Fx) -> Vec<bool> {
    let mut ocean = vec![false; N * N];
    let mut queue = std::collections::VecDeque::new();
    for y in 0..N {
        for x in 0..N {
            let i = tidx(x, y);
            if (x == 0 || y == 0 || x == N - 1 || y == N - 1) && height[i] < sea {
                ocean[i] = true;
                queue.push_back(i);
            }
        }
    }
    while let Some(i) = queue.pop_front() {
        for (dx, dy) in D8 {
            let (x, y) = ((i % N) as i32 + dx, (i / N) as i32 + dy);
            if x < 0 || y < 0 || x >= N as i32 || y >= N as i32 {
                continue;
            }
            let j = tidx(x as usize, y as usize);
            if !ocean[j] && height[j] < sea {
                ocean[j] = true;
                queue.push_back(j);
            }
        }
    }
    ocean
}

fn hydraulic_floodplain(
    ground: &[Fx],
    sources: impl IntoIterator<Item = (usize, Fx)>,
    reach: i32,
    max_rise: Fx,
) -> (Vec<i32>, Vec<Fx>) {
    let mut distance = vec![i32::MAX; N * N];
    let mut level = vec![Fx::MIN; N * N];
    let mut current = vec![Fx::MIN; N * N];
    let mut next = vec![Fx::MIN; N * N];
    let mut current_cells = Vec::new();
    let mut next_cells = Vec::new();
    for (i, head) in sources {
        if current[i] == Fx::MIN {
            current_cells.push(i);
        }
        current[i] = current[i].max(head);
        distance[i] = 0;
        level[i] = current[i];
    }
    for steps in 1..=reach {
        if current_cells.is_empty() {
            break;
        }
        for &i in &current_cells {
            for (dx, dy) in D4 {
                let (x, y) = ((i % N) as i32 + dx, (i / N) as i32 + dy);
                if x < 0 || y < 0 || x >= N as i32 || y >= N as i32 {
                    continue;
                }
                let j = tidx(x as usize, y as usize);
                if ground[j] > current[i] + max_rise {
                    continue;
                }
                if next[j] == Fx::MIN {
                    next_cells.push(j);
                }
                next[j] = next[j].max(current[i]);
            }
        }
        for &i in &next_cells {
            if distance[i] == i32::MAX {
                distance[i] = steps;
                level[i] = next[i];
            }
        }
        // A shorter path with lower water cannot dominate a later, higher head.
        for &i in &current_cells {
            current[i] = Fx::MIN;
        }
        std::mem::swap(&mut current, &mut next);
        std::mem::swap(&mut current_cells, &mut next_cells);
        next_cells.clear();
    }
    (distance, level)
}

fn build(seed: u64) -> WorldGrid {
    if seed_generation(seed) >= 3 {
        return crate::hydrology::build(seed);
    }
    let base = seed_base(seed);
    let bias = seed_bias(seed);
    let sea = SEA + bias.sea_shift;
    let modern = seed_generation(seed) > 0;
    let clim = climate_archetype(seed);
    let plates = Plates::new(seed);
    let geography = (seed_generation(seed) >= 2).then(|| crate::geography::Geography::new(base));

    // ── 1. corner heights over the plate field ──────────────────────────────
    let mut corner: Vec<Fx> = vec![Fx::ZERO; C * C];
    for cy in 0..C {
        for cx in 0..C {
            corner[cidx(cx, cy)] = height_at(
                &plates,
                geography.as_ref(),
                base,
                bias,
                modern,
                Fx::from_num(cx as i32),
                Fx::from_num(cy as i32),
            );
        }
    }

    // ── 2. thermal erosion (double-buffered, order-independent) ─────────────
    let mut next = corner.clone();
    let sweep = |corner: &mut Vec<Fx>, next: &mut Vec<Fx>, n: usize| {
        for _ in 0..n {
            for cy in 1..C - 1 {
                for cx in 1..C - 1 {
                    let i = cidx(cx, cy);
                    let h = corner[i];
                    if h < sea {
                        continue; // seabed keeps its noise — only land erodes
                    }
                    let mut low = h;
                    let mut low_i = i;
                    for (dx, dy) in D4 {
                        let j = cidx((cx as i32 + dx) as usize, (cy as i32 + dy) as usize);
                        if corner[j] < low {
                            low = corner[j];
                            low_i = j;
                        }
                    }
                    let drop = h - low;
                    let talus = TALUS_LOW + (h - sea).max(Fx::ZERO) * TALUS_GAIN;
                    if drop > talus {
                        let moved = (drop - talus) * EROSION_K;
                        next[i] -= moved;
                        next[low_i] += moved;
                    }
                }
            }
            corner.copy_from_slice(next);
        }
    };
    sweep(&mut corner, &mut next, EROSION_SWEEPS - 3);

    // ── 2b. passes: a crossing has to BE low ground, not a relabelled wall ──
    for cy in 0..C {
        for cx in 0..C {
            let i = cidx(cx, cy);
            let high = ((corner[i] - HILL_T) * crate::fx!("5")).clamp(Fx::ZERO, Fx::ONE);
            if high <= Fx::ZERO {
                continue;
            }
            let pv = fbm(
                Fx::from_num(cx as i32) * PASS_SCALE + Fx::from_num(17),
                Fx::from_num(cy as i32) * PASS_SCALE + Fx::from_num(23),
                base ^ 0x9a55,
                3,
            );
            let t = ((pv - PASS_T) * crate::fx!("5")).clamp(Fx::ZERO, Fx::ONE);
            corner[i] -= PASS_DEPTH * t * t * (crate::fx!("3") - crate::fx!("2") * t) * high;
        }
    }
    next.copy_from_slice(&corner);
    sweep(&mut corner, &mut next, 3);

    let mut tile_h: Vec<Fx> = vec![Fx::ZERO; N * N];
    retile(&corner, &mut tile_h);

    // ── 3. hydraulic incision ───────────────────────────────────────────────
    // Rivers cut their own valleys: stream power (upslope area x local slope)
    // lowers the bed, which sharpens the ridges between drainages and gives
    // the later river pass a trench to run in instead of a plateau lip.
    for _ in 0..INCISION_PASSES {
        let filled = flood_fill_depressions(&tile_h, modern);
        let ocean = if modern {
            ocean_mask(&tile_h, sea)
        } else {
            tile_h.iter().map(|&h| h < sea).collect()
        };
        let (flow, acc) = route_flow(&filled, &ocean);
        for ty in 0..N {
            for tx in 0..N {
                let i = tidx(tx, ty);
                if ocean[i] || flow[i] < 0 {
                    continue;
                }
                let down = flow[i] as usize;
                let slope = (tile_h[i] - tile_h[down]).max(Fx::ZERO);
                let cut = (INCISION_K * fx_sqrt(acc[i]) * slope).min(INCISION_MAX);
                if cut > Fx::ZERO {
                    carve(&mut corner, tx, ty, tile_h[i] - cut);
                }
            }
        }
        retile(&corner, &mut tile_h);
    }

    // ── 4. depressions: lakes where it rains, salt pans where it does not ───
    // Channel carving lowers shared bank corners; it must not turn inland
    // riverbanks into ocean deltas or erase the soil-bearing substrate.
    let substrate = modern.then(|| tile_h.clone());
    let ocean = if modern {
        ocean_mask(&tile_h, sea)
    } else {
        tile_h.iter().map(|&h| h < sea).collect()
    };
    let mut water_level = vec![sea; N * N];
    let filled = flood_fill_depressions(&tile_h, modern);
    const BASIN_DEPTH: Fx = crate::fx!("0.022");
    let mut lake = vec![false; N * N];
    let mut salt = vec![false; N * N];
    for ty in 0..N {
        for tx in 0..N {
            let i = tidx(tx, ty);
            if ocean[i] || filled[i] - tile_h[i] <= BASIN_DEPTH {
                continue;
            }
            if crate::climate::coarse_dryness(clim, ty) > SALT_DRYNESS {
                salt[i] = true;
            } else {
                lake[i] = true;
                water_level[i] = filled[i];
            }
        }
    }
    if modern {
        level_basins(&lake, &mut water_level);
    }
    for ty in 0..N {
        for tx in 0..N {
            let i = tidx(tx, ty);
            if lake[i] {
                // the bed sits below its banks so the lake reads as real water
                let bed = tile_h[i] - crate::fx!("0.01");
                carve(
                    &mut corner,
                    tx,
                    ty,
                    if modern {
                        bed
                    } else {
                        bed.min(sea - crate::fx!("0.012"))
                    },
                );
            } else if salt[i] {
                // a sabkha is a flat pan at the basin floor, not a hole
                let pan = filled[i].max(sea + crate::fx!("0.006"));
                carve(&mut corner, tx, ty, pan);
                raise(&mut corner, tx, ty, pan);
            }
        }
    }
    retile(&corner, &mut tile_h);

    // ── 5. flow over the final surface ──────────────────────────────────────
    let filled = flood_fill_depressions(&tile_h, modern);
    let legacy_ocean = (!modern).then(|| tile_h.iter().map(|&h| h < sea).collect::<Vec<_>>());
    let (flow, acc) = route_flow(&filled, legacy_ocean.as_ref().unwrap_or(&ocean));

    // ── 6. rivers, deltas and marsh ─────────────────────────────────────────
    let mut river = vec![false; N * N];
    let mut wide = vec![false; N * N];
    let mut marsh = vec![false; N * N];
    let mut channel_source: Vec<usize> = (0..N * N).collect();
    if bias.river_gain > Fx::ZERO {
        let th = RIVER_ACC_BASE / bias.river_gain;
        let wide_th = th * RIVER_WIDE_MUL;
        for i in 0..N * N {
            let land = if modern { !ocean[i] } else { tile_h[i] >= sea };
            if land && !salt[i] && !lake[i] && acc[i] >= th {
                river[i] = true;
                wide[i] = acc[i] >= wide_th;
            }
        }
        for ty in 1..N - 1 {
            for tx in 1..N - 1 {
                let i = tidx(tx, ty);
                if !wide[i] {
                    continue;
                }
                let mut low_j = i;
                let mut low = tile_h[i];
                for (dx, dy) in D4 {
                    let j = tidx((tx as i32 + dx) as usize, (ty as i32 + dy) as usize);
                    if !river[j]
                        && (!modern || (!lake[j] && !salt[j] && !ocean[j]))
                        && (modern || tile_h[j] >= sea)
                        && tile_h[j] < low
                    {
                        low = tile_h[j];
                        low_j = j;
                    }
                }
                if low_j != i {
                    river[low_j] = true;
                    channel_source[low_j] = i;
                }
            }
        }
        for ty in 0..N {
            for tx in 0..N {
                let i = tidx(tx, ty);
                if !river[i] {
                    continue;
                }
                let catchment = if modern { channel_source[i] } else { i };
                let depth = (fx_sqrt(acc[catchment]) * crate::fx!("0.004")).min(CARVE_MAX);
                water_level[i] = (filled[i] - depth / crate::fx!("4")).max(sea);
                let bed = tile_h[i] - depth;
                carve(
                    &mut corner,
                    tx,
                    ty,
                    if modern {
                        bed
                    } else {
                        bed.min(sea - crate::fx!("0.012"))
                    },
                );
            }
        }
        retile(&corner, &mut tile_h);

        // deltas: where a big trunk reaches the sea over flat ground it spreads
        // into reed marsh — the richest soil and the worst place to build
        for ty in 1..N - 1 {
            for tx in 1..N - 1 {
                let i = tidx(tx, ty);
                let seawater = if modern { ocean[i] } else { tile_h[i] < sea };
                if seawater || river[i] || lake[i] || salt[i] {
                    continue;
                }
                if tile_h[i] > sea + crate::fx!("0.05") {
                    continue;
                }
                let mut near_trunk = false;
                let mut near_sea = false;
                for (dx, dy) in D8 {
                    let j = tidx((tx as i32 + dx) as usize, (ty as i32 + dy) as usize);
                    near_trunk |= wide[j];
                    near_sea |= if modern { ocean[j] } else { tile_h[j] < sea };
                }
                if near_trunk && near_sea {
                    marsh[i] = true;
                }
            }
        }
    }

    // ── 7. climate ──────────────────────────────────────────────────────────
    let water_mask: Vec<bool> = (0..N * N)
        .map(|i| {
            let seawater = if modern { ocean[i] } else { tile_h[i] < sea };
            seawater || river[i] || lake[i]
        })
        .collect();
    let ClimateField { temp, precip, wind } = crate::climate::build(
        seed,
        clim,
        &tile_h,
        &|i| water_mask[i],
        bias.moist_shift,
        sea,
    );
    let mut discharge = precip.clone();
    let mut perennial = vec![false; N * N];
    let mut order: Vec<usize> = (0..N * N).collect();
    order.sort_unstable_by_key(|&i| (Reverse(filled[i]), i));
    for &i in &order {
        if flow[i] >= 0 {
            let rain = discharge[i];
            discharge[flow[i] as usize] += rain;
        }
    }
    if modern {
        let tidal = ocean_mask(&tile_h, sea);
        let wet_flow = if bias.river_gain > Fx::ZERO {
            RIVER_ACC_BASE / bias.river_gain * WADI_T
        } else {
            Fx::MAX
        };
        for i in 0..N * N {
            perennial[i] = river[i] && (discharge[channel_source[i]] >= wet_flow || tidal[i]);
        }
        for cy in 0..C {
            for cx in 0..C {
                let mut level: Option<Fx> = None;
                let mut lake_level: Option<Fx> = None;
                for dy in [-1, 0] {
                    for dx in [-1, 0] {
                        let (tx, ty) = (cx as i32 + dx, cy as i32 + dy);
                        if tx < 0 || ty < 0 || tx >= N as i32 || ty >= N as i32 {
                            continue;
                        }
                        let i = tidx(tx as usize, ty as usize);
                        if lake[i] {
                            lake_level =
                                Some(lake_level.map_or(water_level[i], |v| v.min(water_level[i])));
                        }
                        if ocean[i] || lake[i] || perennial[i] {
                            level = Some(level.map_or(water_level[i], |v| v.min(water_level[i])));
                        }
                    }
                }
                if let Some(level) = lake_level.or(level) {
                    corner[cidx(cx, cy)] = level;
                }
            }
        }
        retile(&corner, &mut tile_h);
    }

    // ── 8. soil and ore ─────────────────────────────────────────────────────
    // Fertility follows the water: floodplains and deltas carry the alluvium,
    // volcanic arcs weather into good soil, steep or frozen ground carries
    // none. Ore follows the plate seams that actually mineralize.
    // How far the floodplain reaches from fresh water, in tiles.
    const FLOODPLAIN_REACH: i32 = 7;
    let (to_water, flood_level) = if modern {
        let sources = (0..N * N).filter_map(|i| {
            ((river[i] && perennial[i]) || lake[i] || marsh[i])
                .then_some((i, if marsh[i] { tile_h[i] } else { water_level[i] }))
        });
        hydraulic_floodplain(
            substrate.as_ref().unwrap(),
            sources,
            FLOODPLAIN_REACH,
            BASIN_DEPTH,
        )
    } else {
        let mut to_water: Vec<i32> = vec![i32::MAX; N * N];
        let mut flood_level = vec![Fx::MIN; N * N];
        let mut queue: std::collections::VecDeque<u32> = std::collections::VecDeque::new();
        for i in 0..N * N {
            if (river[i] && (!modern || perennial[i])) || lake[i] || marsh[i] {
                to_water[i] = 0;
                flood_level[i] = if marsh[i] { tile_h[i] } else { water_level[i] };
                queue.push_back(i as u32);
            }
        }
        while let Some(i) = queue.pop_front() {
            let i = i as usize;
            if to_water[i] >= FLOODPLAIN_REACH {
                continue;
            }
            let (tx, ty) = (i % N, i / N);
            for (dx, dy) in D4 {
                let (nx, ny) = (tx as i32 + dx, ty as i32 + dy);
                if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                    continue;
                }
                let j = tidx(nx as usize, ny as usize);
                if modern && substrate.as_ref().unwrap()[j] > flood_level[i] + BASIN_DEPTH {
                    continue;
                }
                if to_water[j] > to_water[i] + 1 {
                    to_water[j] = to_water[i] + 1;
                    flood_level[j] = flood_level[i];
                    queue.push_back(j as u32);
                }
            }
        }
        (to_water, flood_level)
    };

    let mut fertility = vec![Fx::ZERO; N * N];
    let mut ore = vec![Fx::ZERO; N * N];
    let mut belt = vec![Fx::ZERO; N * N];
    let mut habitat_moisture = precip.clone();
    let reach = Fx::from_num(FLOODPLAIN_REACH);
    for ty in 0..N {
        for tx in 0..N {
            let i = tidx(tx, ty);
            let p = plates.sample(Fx::from_num(tx as i32), Fx::from_num(ty as i32));
            ore[i] = (p.ore * crate::fx!("0.75") + p.belt * crate::fx!("0.25")).min(Fx::ONE);
            belt[i] = p.belt;
            if (modern && ocean[i]) || (!modern && tile_h[i] < sea) {
                continue;
            }
            // Relief over a 3-tile window, not the corner step inside one tile:
            // an incised channel leaves steep corners on its own banks, which is
            // exactly where the alluvium is.
            // The carved channel itself is not "relief" — a bank beside a river
            // is the flattest, richest ground there is.
            let mut relief = Fx::ZERO;
            for (dx, dy) in D4 {
                let (nx, ny) = (
                    (tx as i32 + dx).clamp(0, N as i32 - 1),
                    (ty as i32 + dy).clamp(0, N as i32 - 1),
                );
                let j = tidx(nx as usize, ny as usize);
                let seawater = if modern { ocean[j] } else { tile_h[j] < sea };
                if river[j] || lake[j] || marsh[j] || seawater {
                    continue;
                }
                let ground = substrate.as_ref().unwrap_or(&tile_h);
                relief = relief.max((ground[j] - ground[i]).abs());
            }
            let flat =
                (Fx::ONE - (relief * crate::fx!("10")).min(crate::fx!("0.88"))).max(Fx::ZERO);
            let flood = if to_water[i] <= FLOODPLAIN_REACH {
                Fx::ONE - Fx::from_num(to_water[i]) / reach
            } else {
                Fx::ZERO
            };
            habitat_moisture[i] = (precip[i] + flood * crate::fx!("0.42")).min(Fx::ONE);
            let alluvial = (fx_sqrt(acc[i]) * crate::fx!("0.012")).min(Fx::ONE);
            let warm = if temp[i] < crate::fx!("0.22") {
                crate::fx!("0.35")
            } else {
                Fx::ONE
            };
            let f = (crate::fx!("0.10")
                + flood * crate::fx!("0.42")
                + alluvial * crate::fx!("0.14")
                + precip[i] * crate::fx!("0.30")
                + p.belt * crate::fx!("0.08"))
                * flat
                * warm;
            fertility[i] = if marsh[i] {
                (f + crate::fx!("0.25")).min(Fx::ONE)
            } else {
                f.min(Fx::ONE)
            };
        }
    }

    // ── 8b. slope of the meshed surface ─────────────────────────────────────
    let surf: Vec<Fx> = tile_h
        .iter()
        .map(|&h| crate::terrain::surface_height(h, bias.elev_gain))
        .collect();
    let mut slope = vec![Fx::ZERO; N * N];
    for ty in 0..N {
        for tx in 0..N {
            let i = tidx(tx, ty);
            let mut s = Fx::ZERO;
            for (dx, dy) in D8 {
                let (nx, ny) = (tx as i32 + dx, ty as i32 + dy);
                if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                    continue;
                }
                s = s.max(surf[i] - surf[tidx(nx as usize, ny as usize)]);
            }
            slope[i] = s.max(Fx::ZERO);
        }
    }

    // ── 9. classify ─────────────────────────────────────────────────────────
    let mut biome: Vec<Biome> = vec![Biome::DeepWater; N * N];
    let deep_margin = crate::fx!("0.06");
    let cliff_t = if bias.cliff_gain > Fx::ZERO {
        CLIFF_SLOPE / bias.cliff_gain
    } else {
        Fx::MAX
    };
    // Whether a CHANNEL runs year round is decided by the rain on the country
    // it drains, never by the rain over the channel — the parcel sweep treats
    // every water tile as a moisture source, so a channel always reads wet.
    let land_precip = |tx: usize, ty: usize| -> Fx {
        let (mut sum, mut n) = (Fx::ZERO, 0i32);
        for (dx, dy) in D8 {
            let (nx, ny) = (tx as i32 + dx, ty as i32 + dy);
            if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                continue;
            }
            let j = tidx(nx as usize, ny as usize);
            let seawater = if modern { ocean[j] } else { tile_h[j] < sea };
            if seawater || river[j] || lake[j] || marsh[j] {
                continue;
            }
            sum += precip[j];
            n += 1;
        }
        if n == 0 {
            precip[tidx(tx, ty)]
        } else {
            sum / Fx::from_num(n)
        }
    };
    for ty in 0..N {
        let snow_h = snow_line(clim, ty);
        for tx in 0..N {
            let i = tidx(tx, ty);
            let h = tile_h[i];
            let t = temp[i];
            let p = if modern {
                habitat_moisture[i]
            } else {
                precip[i]
            };
            let x = Fx::from_num(tx as i32);
            let y = Fx::from_num(ty as i32);
            // ONE steepness verdict per tile, and every walkable label defers
            // to it: a gorge is never forded, a scarp never grows a beach.
            // The ramp channel modulates the THRESHOLD rather than vetoing the
            // verdict, so openings are organic AND nothing above
            // `cliff_t * RAMP_HI` is ever walkable.
            let steep = slope[i] > cliff_t * RAMP_LO && {
                let ramp = fbm(
                    x * RAMP_SCALE + Fx::from_num(13),
                    y * RAMP_SCALE + Fx::from_num(29),
                    base ^ 0xc11f,
                    3,
                );
                let open = (ramp - RAMP_T + crate::fx!("0.2")) * crate::fx!("3");
                let open = open.clamp(Fx::ZERO, Fx::ONE);
                let t = cliff_t
                    * (RAMP_LO
                        + (RAMP_HI - RAMP_LO)
                            * open
                            * open
                            * (crate::fx!("3") - crate::fx!("2") * open));
                slope[i] > t
            };

            if salt[i] && !steep {
                biome[i] = Biome::SaltFlat;
                continue;
            }
            if lake[i] {
                biome[i] = Biome::Lake;
                continue;
            }
            if river[i] {
                biome[i] = if modern && !perennial[i] {
                    if steep { Biome::Cliff } else { Biome::Wadi }
                } else if steep {
                    Biome::River
                } else if !modern && land_precip(tx, ty) < WADI_T {
                    Biome::Wadi
                } else if hash2(tx as i32, ty as i32, base ^ 0xf00d) > FORD_HASH_T && !wide[i] {
                    Biome::Ford
                } else {
                    Biome::River
                };
                continue;
            }
            if marsh[i] && !steep {
                biome[i] = if land_precip(tx, ty) < WADI_T {
                    Biome::SaltFlat
                } else {
                    Biome::Marsh
                };
                continue;
            }
            if modern && ocean[i] {
                biome[i] = if substrate.as_ref().unwrap()[i] < sea - deep_margin {
                    Biome::DeepWater
                } else {
                    Biome::ShallowWater
                };
                continue;
            }
            if !modern && h < sea - deep_margin {
                biome[i] = Biome::DeepWater;
                continue;
            }
            if !modern && h < sea {
                biome[i] = Biome::ShallowWater;
                continue;
            }
            // Snow line and hill line are iso-lines of a smooth field too, so
            // they get the same wander the climate axes do or they read as
            // drawn contours.
            let iso = crate::climate::ecotone_h(x, y, base);
            // A summit is a Mountain only where it is also STEEP: plateaus,
            // shoulders and the carved saddles fall through and stay walkable,
            // which is what makes a pass a route instead of a relabel. Below
            // the mountain line the same steepness reads as a scarp.
            if h > MOUNTAIN_T && slope[i] > MOUNT_SLOPE {
                biome[i] = Biome::Mountain;
                continue;
            }
            if steep {
                biome[i] = Biome::Cliff;
                continue;
            }
            // Snow is what the high ground WEARS, not what makes it a barrier.
            // Testing it after the steepness rules means a crag above the snow
            // line is Mountain or Cliff and stops an army, while a snowfield is
            // exactly what it looks like: open ground that is slow to cross.
            if h > snow_h + iso {
                biome[i] = Biome::Snow;
                continue;
            }
            if modern
                && to_water[i] <= 2
                && t > crate::fx!("0.22")
                && substrate.as_ref().unwrap()[i] <= flood_level[i] + BASIN_DEPTH / crate::fx!("2")
            {
                biome[i] = Biome::Marsh;
                continue;
            }
            // A shore is not one beige stamp: sand needs sediment and a dry
            // back-shore, a fertile or marshy coast is green mud, and where the
            // dune fetch runs the beach climbs into a dune shore. Steep coasts
            // never get here at all — they were labelled Cliff above.
            if h < sea + BEACH_BAND + iso * crate::fx!("0.5") {
                let muddy = fertility[i] > SHORE_GREEN_T
                    || D8.iter().any(|(dx, dy)| {
                        let (nx, ny) = (tx as i32 + dx, ty as i32 + dy);
                        nx >= 0
                            && ny >= 0
                            && nx < N as i32
                            && ny < N as i32
                            && marsh[tidx(nx as usize, ny as usize)]
                    });
                if !muddy {
                    let (fx_s, fy_s) = if wind.0 != 0 {
                        (crate::fx!("0.4"), Fx::ONE)
                    } else {
                        (Fx::ONE, crate::fx!("0.4"))
                    };
                    let dv = fbm(
                        x * DUNE_SCALE * fx_s,
                        y * DUNE_SCALE * fy_s,
                        base ^ 0xd07e,
                        3,
                    );
                    biome[i] = if dv > SHORE_DUNE_T && p < SHORE_DUNE_P {
                        Biome::Dunes
                    } else {
                        Biome::Sand
                    };
                    continue;
                }
            }
            if h > HILL_T + iso {
                biome[i] = crate::climate::highland(t, p, clim.tree_line, h, x, y, base);
                continue;
            }
            biome[i] = crate::climate::whittaker(t, p, x, y, base);
        }
    }

    // ── 9b. arid refinement: one desert is not another ──────────────────────
    // Sand seas need flat ground and a dry fetch, stone pavement takes the
    // slopes, and anywhere the water table surfaces the desert greens up.
    let mut refined = biome.clone();
    for ty in 0..N {
        for tx in 0..N {
            let i = tidx(tx, ty);
            if biome[i] != Biome::Desert {
                continue;
            }
            let mut fresh_near = false;
            'scan: for dy in -OASIS_REACH..=OASIS_REACH {
                for dx in -OASIS_REACH..=OASIS_REACH {
                    let (nx, ny) = (tx as i32 + dx, ty as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                        continue;
                    }
                    if crate::biomes::biome_is_fresh_water(biome[tidx(nx as usize, ny as usize)]) {
                        fresh_near = true;
                        break 'scan;
                    }
                }
            }
            if fresh_near || fertility[i] > crate::fx!("0.46") {
                refined[i] = Biome::Oasis;
                continue;
            }
            let c00 = corner[cidx(tx, ty)];
            let c10 = corner[cidx(tx + 1, ty)];
            let c01 = corner[cidx(tx, ty + 1)];
            let c11 = corner[cidx(tx + 1, ty + 1)];
            let step = c00.max(c10).max(c01).max(c11) - c00.min(c10).min(c01).min(c11);
            if step > crate::fx!("0.016") || tile_h[i] > crate::fx!("0.58") {
                refined[i] = Biome::Hammada;
                continue;
            }
            // dunes march downwind of the driest ground: a stretched noise
            // field aligned with the prevailing wind reads as barchan trains
            let (sx, sy) = if wind.0 != 0 {
                (crate::fx!("0.4"), Fx::ONE)
            } else {
                (Fx::ONE, crate::fx!("0.4"))
            };
            let dv = fbm(
                Fx::from_num(tx as i32) * DUNE_SCALE * sx,
                Fx::from_num(ty as i32) * DUNE_SCALE * sy,
                base ^ 0xd07e,
                3,
            );
            if dv > DUNE_T {
                refined[i] = Biome::Dunes;
            }
        }
    }

    WorldGrid {
        hydrology: None,
        corner_h: corner,
        biome: refined,
        moisture: precip,
        tile_h,
        water_level,
        discharge,
        slope,
        belt,
        temp,
        fertility,
        ore,
        climate: clim,
        wind,
    }
}

/// Per-seed world grid, computed once and leaked (same memo pattern as
/// `passable_grid` — a process touches a handful of seeds at most).
pub fn world_grid(seed: u64) -> &'static WorldGrid {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    thread_local! {
        static LAST: Cell<(u64, Option<&'static WorldGrid>)> = const { Cell::new((u64::MAX, None)) };
    }
    let (last_seed, last) = LAST.with(|c| c.get());
    if last_seed == seed
        && let Some(g) = last
    {
        return g;
    }

    static GRIDS: OnceLock<Mutex<HashMap<u64, &'static WorldGrid>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = grids.lock().unwrap();
    let grid: &'static WorldGrid = match g.get(&seed) {
        Some(&grid) => grid,
        None => {
            let leaked: &'static WorldGrid = Box::leak(Box::new(build(seed)));
            g.insert(seed, leaked);
            leaked
        }
    };
    LAST.with(|c| c.set((seed, Some(grid))));
    grid
}

/// Bilinear height at fractional tile coordinates, clamped to the grid edge
/// (everything outside is the guaranteed ocean ring anyway).
pub fn height_bilinear(grid: &WorldGrid, x: Fx, y: Fx) -> Fx {
    if let Some(hydrology) = &grid.hydrology {
        return hydrology.channels.visible_height(crate::V2::new(x, y));
    }
    let max = Fx::from_num((N - 1) as i32);
    let x = x.clamp(Fx::ZERO, max);
    let y = y.clamp(Fx::ZERO, max);
    let x0 = x.floor();
    let y0 = y.floor();
    let fx_ = x - x0;
    let fy = y - y0;
    let cx = x0.to_num::<i32>() as usize;
    let cy = y0.to_num::<i32>() as usize;
    let h00 = grid.corner_h[cidx(cx, cy)];
    let h10 = grid.corner_h[cidx(cx + 1, cy)];
    let h01 = grid.corner_h[cidx(cx, cy + 1)];
    let h11 = grid.corner_h[cidx(cx + 1, cy + 1)];
    let top = h00 + (h10 - h00) * fx_;
    let bot = h01 + (h11 - h01) * fx_;
    top + (bot - top) * fy
}

/// Per-tile lookups for `sample_terrain` (clamped like the height read).
pub fn tile_lookup(grid: &WorldGrid, x: Fx, y: Fx) -> (Biome, Fx) {
    let i = tile_index(x, y);
    (grid.biome[i], grid.moisture[i])
}

/// Flat index of the tile containing a world position, clamped in bounds.
pub fn tile_index(x: Fx, y: Fx) -> usize {
    let max = Fx::from_num((N - 1) as i32);
    let tx = x.clamp(Fx::ZERO, max).floor().to_num::<i32>() as usize;
    let ty = y.clamp(Fx::ZERO, max).floor().to_num::<i32>() as usize;
    tidx(tx, ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_basin_below_sea_level_drains_through_its_spill() {
        let sea = crate::fx!("0.38");
        let mut ground = vec![Fx::ONE; N * N];
        for x in 0..8 {
            ground[tidx(x, 10)] = crate::fx!("0.30") + Fx::from_num(x) * crate::fx!("0.02");
        }
        let basin = tidx(8, 10);
        let spill = tidx(7, 10);
        ground[basin] = crate::fx!("0.20");
        ground[tidx(9, 10)] = crate::fx!("0.56");
        let ocean = ocean_mask(&ground, sea);
        let filled = flood_fill_depressions(&ground, true);
        assert!(!ocean[basin]);
        assert!(filled[basin] > sea);
        let (flow, acc) = route_flow(&filled, &ocean);
        assert_eq!(flow[basin], spill as i32);
        assert!(acc[spill] > acc[basin]);
        assert_eq!(flow[tidx(0, 10)], -1);

        let legacy_ocean: Vec<_> = ground.iter().map(|&h| h < sea).collect();
        assert_eq!(route_flow(&filled, &legacy_ocean).0[basin], -1);
    }

    #[test]
    fn higher_floodwater_crosses_ground_already_reached_by_a_lower_source() {
        let low = tidx(10, 10);
        let middle = tidx(11, 10);
        let target = tidx(11, 11);
        let low_level = crate::fx!("0.40");
        let high_level = crate::fx!("0.50");
        for high_x in [12, 13] {
            let high = tidx(high_x, 10);
            let mut ground = vec![Fx::ONE; N * N];
            ground[low] = low_level;
            ground[high] = high_level;
            ground[target] = crate::fx!("0.45");
            for x in 11..high_x {
                ground[tidx(x, 10)] = crate::fx!("0.39");
            }
            let sources = [(low, low_level), (high, high_level)];
            let (distance, level) = hydraulic_floodplain(&ground, sources, 7, crate::fx!("0.022"));
            let reversed =
                hydraulic_floodplain(&ground, sources.into_iter().rev(), 7, crate::fx!("0.022"));
            assert!(
                distance == reversed.0 && level == reversed.1,
                "source order changed the floodplain"
            );
            assert_eq!(distance[target], (high_x - 10) as i32);
            assert_eq!(level[target], high_level);
            assert_eq!(distance[middle], 1);
            assert_eq!(
                level[middle],
                if high_x == 12 { high_level } else { low_level }
            );
            assert_eq!(distance[low], 0);
            assert_eq!(level[low], low_level);
            if high_x == 13 {
                let (short, _) = hydraulic_floodplain(&ground, sources, 2, crate::fx!("0.022"));
                assert_eq!(
                    short[target],
                    i32::MAX,
                    "water exceeded its propagation budget"
                );
            }
        }
    }
}
